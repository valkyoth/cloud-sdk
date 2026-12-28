use super::*;
extern crate alloc;
use alloc::format;
use cloud_sdk::pagination::CursorDigest;

fn policy() -> PageLimits {
    limits(5, 10, 500)
}

fn next<'a>(input: &[u8], scratch: &'a mut [u8], tag: u8) -> NextCursor<'a> {
    // Synthetic digest labels let the tests force collisions and changed digests.
    let mut source = input.to_vec();
    let token = fixture(NextCursor::transfer_from(
        scope(),
        &mut source,
        scratch,
        policy(),
        |bytes| {
            assert_eq!(bytes, input);
            CursorDigest::new([tag; 32])
        },
    ));
    assert!(source.iter().all(|b| *b == 0));
    token
}

fn pager<'a>(
    kind: CursorKind,
    total: TotalSource,
    current: &'a mut [u8],
    history: &'a mut [u8],
) -> CursorPager<'static, 'a> {
    fixture(CursorPager::new(
        scope(),
        kind,
        fixture(PageSize::standard(2)),
        total,
        policy(),
        current,
        history,
    ))
}

#[test]
fn exact_token_roundtrip_short_continuation_and_cleanup() -> Result<(), ProgressError> {
    let mut current = [0xaa; 64];
    let mut history = [0xbb; 240];
    let mut scratch = [0xcc; 64];
    {
        let mut pages = pager(
            CursorKind::PageToken,
            TotalSource::Body,
            &mut current,
            &mut history,
        );
        let first = pending(pages.next_request(scope())?);
        assert_eq!(first.kind(), CursorKind::PageToken);
        assert_eq!(first.size(), 2);
        assert_eq!(first.remaining_bytes(), 500);
        first.with_cursor(|cursor| assert!(cursor.is_none()));
        let input = b"private+token/02%3D==";
        let token = next(input, &mut scratch, 1);
        assert_eq!(format!("{token:?}"), "NextCursor([redacted])");
        let progress = first.accept(page(1, 25, Some(3)), Some(token), None)?;
        assert!(!progress.complete);
        assert_eq!(scratch, [0; 64]);
        let second = pending(pages.next_request(scope())?);
        assert_eq!(second.remaining_bytes(), 475);
        second.with_cursor(|cursor| assert_eq!(cursor, Some(input.as_slice())));
        let last = second.accept(page(2, 45, Some(3)), None, None)?;
        assert_eq!(
            last,
            PageProgress {
                pages: 2,
                items: 3,
                body_bytes: 70,
                total: Some(3),
                complete: true
            }
        );
        assert!(pages.next_request(scope())?.is_none());
    }
    assert_eq!(current, [0; 64]);
    assert_eq!(history, [0; 240]);
    Ok(())
}

#[test]
fn rejects_stalled_cyclic_and_inconsistent_history() -> Result<(), ProgressError> {
    for (input, digest, failure) in [
        (b"second".as_slice(), 2, PaginationError::CursorCycle),
        (b"first", 1, PaginationError::CursorCycle),
        (b"first", 3, PaginationError::CursorDigestChanged),
        (b"third", 2, PaginationError::CursorDigestCollision),
    ] {
        let mut current = [1; 64];
        let mut history = [1; 160];
        let mut scratch = [1; 64];
        {
            let mut pages = pager(
                CursorKind::Opaque,
                TotalSource::Absent,
                &mut current,
                &mut history,
            );
            for (input, tag) in [(b"first".as_slice(), 1), (b"second", 2)] {
                let request = pending(pages.next_request(scope())?);
                request.accept(
                    page(1, 10, None),
                    Some(next(input, &mut scratch, tag)),
                    None,
                )?;
            }
            let before = pages.progress();
            let request = pending(pages.next_request(scope())?);
            let result = request.accept(
                page(1, 10, None),
                Some(next(input, &mut scratch, digest)),
                None,
            );
            assert_eq!(result, Err(ProgressError::Pagination(failure)));
            assert_eq!(pages.progress(), before);
            assert!(pages.next_request(scope()).is_err());
        }
        assert!(
            current
                .iter()
                .chain(&history)
                .chain(&scratch)
                .all(|b| *b == 0)
        );
    }
    Ok(())
}

#[test]
fn malformed_states_never_reach_the_digest_callback() {
    for bad in [
        b"".as_slice(),
        b"\0",
        b"bad value",
        b"\xff",
        b"bad\r\n",
        b"a\\b",
        b"https://other.invalid/next",
        b"//other.invalid",
        b"/path",
        b"?next=cursor",
        b"token#frag",
        &[b'a'; 65],
    ] {
        let mut source = bad.to_vec();
        let mut scratch = [7; 64];
        let result =
            NextCursor::transfer_from(scope(), &mut source, &mut scratch, policy(), |_| {
                unreachable!("malformed token reached the digest callback")
            });
        assert!(result.is_err());
        drop(result);
        assert!(source.iter().chain(&scratch).all(|b| *b == 0));
    }
}

#[test]
fn after_requires_a_matching_flag_and_canonical_last_id() -> Result<(), ProgressError> {
    let id = b"00000000-0000-4000-8000-000000000001";
    let mut current = [0; 64];
    let mut history = [0; 180];
    let mut scratch = [0; 64];
    for (input, flag) in [
        (None, Some(true)),
        (Some(id.as_slice()), None),
        (Some(id.as_slice()), Some(false)),
        (Some(b"not-a-uuid".as_slice()), Some(true)),
    ] {
        let mut pages = pager(
            CursorKind::After,
            TotalSource::Absent,
            &mut current,
            &mut history,
        );
        let request = pending(pages.next_request(scope())?);
        let cursor = input.map(|bytes| next(bytes, &mut scratch, 1));
        assert_eq!(
            request.accept(page(1, 10, None), cursor, flag),
            Err(ProgressError::InvalidCursor)
        );
    }
    let mut pages = pager(
        CursorKind::After,
        TotalSource::Absent,
        &mut current,
        &mut history,
    );
    pending(pages.next_request(scope())?).accept(
        page(2, 20, None),
        Some(next(id, &mut scratch, 1)),
        Some(true),
    )?;
    let request = pending(pages.next_request(scope())?);
    request.with_cursor(|bytes| assert_eq!(bytes, Some(id.as_slice())));
    assert!(
        request
            .accept(page(1, 10, None), None, Some(false))?
            .complete
    );
    Ok(())
}

#[test]
fn inadequate_storage_and_history_exhaustion_clear_all_buffers() -> Result<(), ProgressError> {
    let mut current = [8; 63];
    let mut history = [8; 32];
    let size = PageSize::standard(2)?;
    let result = CursorPager::new(
        scope(),
        CursorKind::PageToken,
        size,
        TotalSource::Absent,
        policy(),
        &mut current,
        &mut history,
    );
    assert_eq!(
        result.err(),
        Some(ProgressError::Pagination(PaginationError::OutputTooSmall))
    );
    assert!(current.iter().chain(&history).all(|b| *b == 0));
    let mut current = [8; 64];
    let result = CursorPager::new(
        scope(),
        CursorKind::After,
        PageSize::bounded(101, 1000)?,
        TotalSource::Absent,
        policy(),
        &mut current,
        &mut history,
    );
    assert_eq!(result.err(), Some(ProgressError::PageRange));
    assert!(current.iter().chain(&history).all(|b| *b == 0));
    let mut scratch = [8; 64];
    {
        let mut pages = pager(
            CursorKind::PageToken,
            TotalSource::Absent,
            &mut current,
            &mut history,
        );
        let request = pending(pages.next_request(scope())?);
        let cursor = next(b"first", &mut scratch, 1);
        assert_eq!(
            request.accept(page(2, 20, None), Some(cursor), None),
            Err(ProgressError::Pagination(
                PaginationError::HistoryBudgetExceeded
            ))
        );
        assert_eq!(pages.progress(), PageProgress::default());
    }
    assert!(
        current
            .iter()
            .chain(&history)
            .chain(&scratch)
            .all(|b| *b == 0)
    );
    Ok(())
}

#[test]
fn invalid_or_cancelled_page_erases_staged_state_without_committing_it() -> Result<(), ProgressError>
{
    for (count, total, expected) in [
        (0, 5, Some(PaginationError::EmptyPageWithContinuation)),
        (1, 6, Some(PaginationError::TraversalChanged)),
        (3, 5, Some(PaginationError::InvalidEntryCount)),
        (1, 5, None),
    ] {
        let mut current = [9; 64];
        let mut history = [9; 128];
        let mut scratch = [9; 64];
        {
            let mut pages = pager(
                CursorKind::PageToken,
                TotalSource::Body,
                &mut current,
                &mut history,
            );
            let first = pending(pages.next_request(scope())?);
            let before = first.accept(
                page(1, 20, Some(5)),
                Some(next(b"a", &mut scratch, 1)),
                None,
            )?;
            let request = pending(pages.next_request(scope())?);
            match expected {
                Some(error) => {
                    let cursor = next(b"b", &mut scratch, 2);
                    assert_eq!(
                        request.accept(page(count, 20, Some(total)), Some(cursor), None),
                        Err(ProgressError::Pagination(error))
                    );
                }
                None => drop(request),
            }
            assert_eq!(pages.progress(), before);
            assert!(pages.next_request(scope()).is_err());
        }
        assert!(
            current
                .iter()
                .chain(&history)
                .chain(&scratch)
                .all(|b| *b == 0)
        );
    }
    Ok(())
}

#[test]
fn no_token_is_terminal_only_at_the_exact_total() -> Result<(), ProgressError> {
    for (count, total, send_token) in [(1, 2, false), (2, 1, false), (2, 2, true)] {
        let mut current = [0; 64];
        let mut history = [0; 128];
        let mut scratch = [0; 64];
        let mut pages = pager(
            CursorKind::PageToken,
            TotalSource::Body,
            &mut current,
            &mut history,
        );
        let token = send_token.then(|| next(b"a", &mut scratch, 1));
        let result =
            pending(pages.next_request(scope())?).accept(page(count, 10, Some(total)), token, None);
        assert_eq!(
            result,
            Err(ProgressError::Pagination(
                PaginationError::InvalidEntryCount
            ))
        );
        assert_eq!(pages.progress(), PageProgress::default());
    }
    Ok(())
}

#[test]
fn supplied_starting_token_seeds_history_and_not_progress() -> Result<(), ProgressError> {
    let mut current = [8; 64];
    let mut history = [8; 128];
    let mut scratch = [8; 64];
    for (prior, repeat, failure) in [
        (4, false, None),
        (4, true, Some(PaginationError::CursorCycle)),
        (u64::MAX, false, Some(PaginationError::InvalidEntryCount)),
    ] {
        let mut pages = pager(
            CursorKind::PageToken,
            TotalSource::Body,
            &mut current,
            &mut history,
        )
        .start_after(next(b"initial", &mut scratch, 1), prior)?;
        assert_eq!(pages.progress(), PageProgress::default());
        let request = pending(pages.next_request(scope())?);
        request.with_cursor(|v| assert_eq!(v, Some(b"initial".as_slice())));
        let cursor = repeat.then(|| next(b"initial", &mut scratch, 1));
        let result = request.accept(page(1, 21, Some(if repeat { 6 } else { 5 })), cursor, None);
        match failure {
            Some(error) => {
                assert_eq!(result, Err(ProgressError::Pagination(error)));
                assert_eq!(pages.progress(), PageProgress::default());
            }
            None => {
                assert_eq!(
                    result?,
                    PageProgress {
                        pages: 1,
                        items: 1,
                        body_bytes: 21,
                        total: Some(5),
                        complete: true,
                    }
                );
            }
        }
    }
    assert!(
        current
            .iter()
            .chain(&history)
            .chain(&scratch)
            .all(|b| *b == 0)
    );
    Ok(())
}

#[test]
fn only_a_new_traversal_can_take_one_positive_prefix() -> Result<(), ProgressError> {
    let mut current = [8; 64];
    let mut history = [8; 128];
    let mut scratch = [8; 64];
    for (prior, seed, cancel, expected) in [
        (0, false, false, ProgressError::InvalidCursor),
        (2, true, false, ProgressError::InvalidCursor),
        (2, false, true, ProgressError::Cancelled),
    ] {
        let mut pages = pager(
            CursorKind::Opaque,
            TotalSource::Absent,
            &mut current,
            &mut history,
        );
        if seed {
            pages = pages.start_after(next(b"initial", &mut scratch, 1), 1)?;
        }
        if cancel {
            pages.cancel();
        }
        let result = pages.start_after(next(b"later", &mut scratch, 2), prior);
        assert_eq!(result.err(), Some(expected));
    }
    assert!(
        current
            .iter()
            .chain(&history)
            .chain(&scratch)
            .all(|b| *b == 0)
    );
    Ok(())
}

#[test]
fn cross_account_or_oversized_token_cannot_enter_history() -> Result<(), ProgressError> {
    let mut current = [8; 64];
    let mut history = [8; 128];
    let mut scratch = [8; 65];
    for (source, len, error) in [
        (foreign(), 4, ProgressError::ScopeMismatch),
        (
            scope(),
            65,
            ProgressError::Pagination(PaginationError::StateTooLong),
        ),
    ] {
        let mut pages = pager(
            CursorKind::Opaque,
            TotalSource::Absent,
            &mut current,
            &mut history,
        );
        assert_eq!(
            pages.next_request(foreign()).err(),
            Some(ProgressError::ScopeMismatch)
        );
        let enlarged = PageLimits::new(PaginationLimits::new(1, 10, 65)?, 500)?;
        let mut decoded = alloc::vec![b'a'; len];
        let token =
            NextCursor::transfer_from(source, &mut decoded, &mut scratch, enlarged, |_| {
                CursorDigest::new([1; 32])
            })?;
        let request = pending(pages.next_request(scope())?);
        assert_eq!(
            request.accept(page(1, 4, None), Some(token), None),
            Err(error)
        );
        assert_eq!(
            pages.next_request(scope()).err(),
            Some(ProgressError::Cancelled)
        );
        assert_eq!(pages.progress(), PageProgress::default());
        assert!(decoded.iter().all(|byte| *byte == 0));
    }
    assert!(
        current
            .iter()
            .chain(&history)
            .chain(&scratch)
            .all(|b| *b == 0)
    );
    Ok(())
}
