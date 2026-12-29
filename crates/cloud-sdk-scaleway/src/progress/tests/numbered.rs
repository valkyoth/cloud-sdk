use super::*;
use cloud_sdk::pagination::SnapshotPolicy;

fn numbered(source: TotalSource, policy: PageLimits) -> NumberedPager<'static> {
    fixture(NumberedPager::new(
        scope(),
        SizeParameter::PageSize,
        fixture(PageSize::standard(2)),
        source,
        policy,
    ))
}

fn core(error: PaginationError) -> ProgressError {
    ProgressError::Pagination(error)
}

#[test]
fn size_and_position_profiles_are_bounded() -> Result<(), ProgressError> {
    assert_eq!(PageSize::standard(0), Err(ProgressError::PageRange));
    assert_eq!(PageSize::standard(100)?.get(), 100);
    assert_eq!(PageSize::standard(101), Err(ProgressError::PageRange));
    assert_eq!(PageSize::bounded(1000, 1000)?.get(), 1000);
    assert_eq!(PageSize::bounded(1, 1001), Err(ProgressError::PageRange));
    assert_eq!(PageSize::bounded(51, 50), Err(ProgressError::PageRange));
    assert_eq!(
        PageLimits::new(PaginationLimits::new(1, 1, 1)?, 0),
        Err(ProgressError::ByteBudget)
    );
    let policy = limits(2, 2000, 5000);
    assert_eq!(
        NumberedPager::new(
            scope(),
            SizeParameter::PerPage,
            PageSize::bounded(101, 1000)?,
            TotalSource::Header,
            policy,
        )
        .err(),
        Some(ProgressError::PageRange)
    );
    assert_eq!(
        NumberedPager::starting_at(
            scope(),
            SizeParameter::PageSize,
            PageSize::standard(1)?,
            TotalSource::Absent,
            policy,
            PageNumber::new(2_147_483_648)?,
        )
        .err(),
        Some(ProgressError::PageRange)
    );
    let mut last = NumberedPager::starting_at(
        scope(),
        SizeParameter::PageSize,
        PageSize::standard(1)?,
        TotalSource::Absent,
        policy,
        PageNumber::new(2_147_483_647)?,
    )?;
    assert_eq!(
        pending(last.next_request(scope())?).accept(page(1, 1, None)),
        Err(ProgressError::PageRange)
    );
    assert_eq!(last.progress(), PageProgress::default());
    Ok(())
}

#[test]
fn exact_full_final_page_needs_no_speculative_request() -> Result<(), ProgressError> {
    let mut pager = numbered(TotalSource::Body, limits(2, 4, 25));
    let first = pending(pager.next_request(scope())?);
    assert_eq!(first.page().get(), 1);
    assert_eq!(first.size(), ("page_size", 2));
    assert_eq!(first.remaining_bytes(), 25);
    let snapshot = SnapshotId::new(b"stable")?;
    let progress = first.accept_echo(
        PageNumber::new(1)?,
        2,
        page(2, 10, Some(4)).with_snapshot(snapshot),
    )?;
    assert_eq!(
        progress,
        PageProgress {
            pages: 1,
            items: 2,
            body_bytes: 10,
            total: Some(4),
            complete: false
        }
    );
    let second = pending(pager.next_request(scope())?);
    assert_eq!(second.page().get(), 2);
    assert_eq!(second.remaining_bytes(), 15);
    let progress = second.accept(page(2, 15, Some(4)).with_snapshot(snapshot))?;
    assert_eq!(
        progress,
        PageProgress {
            pages: 2,
            items: 4,
            body_bytes: 25,
            total: Some(4),
            complete: true
        }
    );
    assert!(pager.next_request(scope())?.is_none());
    assert!(pager.next_request(scope())?.is_none());
    Ok(())
}

#[test]
fn header_total_and_short_page_profiles_do_not_mix() -> Result<(), ProgressError> {
    let policy = limits(3, 10, 1000);
    let mut headers = [0; 128];
    let mut fields = ResponseHeaders::new(&mut headers);
    push(&mut fields, "X-tOtal-Count", b"5");
    let mut pager = NumberedPager::starting_at(
        scope(),
        SizeParameter::PerPage,
        PageSize::standard(2)?,
        TotalSource::Header,
        policy,
        PageNumber::new(3)?,
    )?;
    let last = pending(pager.next_request(scope())?);
    assert_eq!(last.size(), ("per_page", 2));
    let result = last.accept(PageObservation::new(scope(), 1, 8, None, &fields)?)?;
    assert_eq!(result.total, Some(5));
    assert_eq!(result.items, 1);
    assert!(result.complete);
    let mut short = numbered(TotalSource::Absent, policy);
    assert!(
        !pending(short.next_request(scope())?)
            .accept(page(2, 10, None))?
            .complete
    );
    assert!(
        pending(short.next_request(scope())?)
            .accept(page(0, 2, None))?
            .complete
    );
    let mut either = numbered(TotalSource::Either, policy);
    pending(either.next_request(scope())?).accept(PageObservation::new(
        scope(),
        2,
        10,
        Some(5),
        &fields,
    )?)?;
    for (profile, total, error) in [
        (TotalSource::Header, Some(1), ProgressError::MissingTotal),
        (TotalSource::Body, None, ProgressError::MissingTotal),
        (TotalSource::Either, None, ProgressError::MissingTotal),
        (TotalSource::Absent, Some(1), ProgressError::UnexpectedTotal),
    ] {
        let mut bad = numbered(profile, policy);
        assert_eq!(
            pending(bad.next_request(scope())?).accept(page(1, 10, total)),
            Err(error)
        );
        assert_eq!(bad.progress(), PageProgress::default());
        assert!(bad.next_request(scope()).is_err());
    }
    Ok(())
}

#[test]
fn response_mismatches_and_cancellation_stop_without_advancing() -> Result<(), ProgressError> {
    let policy = limits(3, 20, 1000);
    for (position, size, error) in [
        (2, 2, PaginationError::UnexpectedPosition),
        (1, 1, PaginationError::PageSizeChanged),
    ] {
        let mut pager = numbered(TotalSource::Body, policy);
        let request = pending(pager.next_request(scope())?);
        assert_eq!(
            request.accept_echo(PageNumber::new(position)?, size, page(2, 1, Some(4))),
            Err(core(error))
        );
        assert!(pager.next_request(scope()).is_err());
    }
    for (second, error) in [
        (page(2, 9, Some(4)), PaginationError::TraversalChanged),
        (
            page(1, 9, Some(3)).with_snapshot(SnapshotId::new(b"changed")?),
            PaginationError::SnapshotChanged,
        ),
        (page(1, 9, Some(3)), PaginationError::SnapshotChanged),
        (page(0, 9, Some(3)), PaginationError::InvalidEntryCount),
        (page(2, 9, Some(3)), PaginationError::InvalidEntryCount),
    ] {
        let mut pager = numbered(TotalSource::Body, policy);
        let committed = pending(pager.next_request(scope())?)
            .accept(page(2, 10, Some(3)).with_snapshot(SnapshotId::new(b"initial")?))?;
        assert_eq!(
            pending(pager.next_request(scope())?).accept(second),
            Err(core(error))
        );
        assert_eq!(pager.progress(), committed);
        assert!(pager.next_request(scope()).is_err());
    }
    let mut stopped = numbered(TotalSource::Absent, policy);
    drop(pending(stopped.next_request(scope())?));
    assert!(stopped.next_request(scope()).is_err());
    assert!(!stopped.progress().complete);
    Ok(())
}

#[test]
fn empty_numbered_pages_distinguish_remaining_pages_from_missing_final_rows()
-> Result<(), ProgressError> {
    for (total, error) in [
        (3, PaginationError::InvalidEntryCount),
        (4, PaginationError::InvalidEntryCount),
        (5, PaginationError::EmptyPageWithContinuation),
        (6, PaginationError::EmptyPageWithContinuation),
    ] {
        let mut pager = numbered(TotalSource::Body, limits(4, 8, 1000));
        let before = pending(pager.next_request(scope())?).accept(page(2, 10, Some(total)))?;
        let second = pending(pager.next_request(scope())?);
        assert_eq!(second.accept(page(0, 9, Some(total))), Err(core(error)));
        assert_eq!(pager.progress(), before);
        assert!(matches!(
            pager.next_request(scope()),
            Err(ProgressError::Cancelled)
        ));
    }
    Ok(())
}

#[test]
fn every_budget_rejects_transactionally() -> Result<(), ProgressError> {
    for (policy, count, error) in [
        (
            limits(1, 10, 100),
            3,
            core(PaginationError::RequestBudgetExceeded),
        ),
        (
            limits(2, 1, 100),
            2,
            core(PaginationError::ItemBudgetExceeded),
        ),
        (
            limits(2, 2, 100),
            3,
            core(PaginationError::ItemBudgetExceeded),
        ),
        (limits(2, 10, 9), 2, ProgressError::ByteBudget),
        (limits(2, 10, 10), 3, ProgressError::ByteBudget),
    ] {
        let mut pager = numbered(TotalSource::Body, policy);
        assert_eq!(
            pending(pager.next_request(scope())?).accept(page(2, 10, Some(count))),
            Err(error)
        );
        assert_eq!(pager.progress(), PageProgress::default());
    }
    let mut pager = numbered(TotalSource::Body, limits(2, 4, u64::MAX));
    let before = pending(pager.next_request(scope())?).accept(page(2, u64::MAX - 1, Some(3)))?;
    assert_eq!(
        pending(pager.next_request(scope())?).accept(page(1, 2, Some(3))),
        Err(ProgressError::ByteBudget)
    );
    assert_eq!(pager.progress(), before);
    Ok(())
}

#[test]
fn explicit_page_ceiling_and_snapshot_constraints() -> Result<(), ProgressError> {
    let policy = limits(2, 4, 20);
    let at = |first, ceiling| {
        NumberedPager::starting_at_bounded(
            scope(),
            SizeParameter::PageSize,
            PageSize::standard(2)?,
            TotalSource::Absent,
            policy,
            PageNumber::new(first)?,
            ceiling,
        )
    };
    assert_eq!(at(1, 0).err(), Some(ProgressError::PageRange));
    assert_eq!(at(6, 5).err(), Some(ProgressError::PageRange));
    let mut pager = at(u64::from(u32::MAX) - 1, u32::MAX)?;
    let before = pending(pager.next_request(scope())?).accept(page(2, 9, None))?;
    let request = pending(pager.next_request(scope())?);
    assert_eq!(request.page().get(), u64::from(u32::MAX));
    assert_eq!(
        request.accept(page(2, 9, None)),
        Err(ProgressError::PageRange)
    );
    assert_eq!(pager.progress(), before);
    for (mode, observation, error) in [
        (
            SnapshotPolicy::Required,
            page(1, 1, None),
            PaginationError::SnapshotRequired,
        ),
        (
            SnapshotPolicy::Forbidden,
            page(1, 1, None).with_snapshot(SnapshotId::new(b"id")?),
            PaginationError::SnapshotForbidden,
        ),
    ] {
        let mut pages = numbered(TotalSource::Absent, policy.with_snapshot_policy(mode));
        assert_eq!(
            pending(pages.next_request(scope())?).accept(observation),
            Err(core(error))
        );
        assert_eq!(pages.progress(), PageProgress::default());
    }
    Ok(())
}

#[test]
fn exact_progress_for_every_remainder_and_empty_list() -> Result<(), ProgressError> {
    for size in 1..=8_u32 {
        for total in 0..=32_u64 {
            let mut pager = NumberedPager::new(
                scope(),
                SizeParameter::PageSize,
                PageSize::standard(size)?,
                TotalSource::Body,
                limits(32, 32, 32),
            )?;
            let mut items = 0;
            let mut pages = 0;
            while let Some(request) = pager.next_request(scope())? {
                pages += 1;
                assert_eq!(request.page().get(), u64::from(pages));
                let entries = (total - items).min(size.into());
                let accepted =
                    request.accept(page(fixture(usize::try_from(entries)), 1, Some(total)))?;
                items += entries;
                assert_eq!(accepted.pages, pages);
                assert_eq!(accepted.items, items);
                assert_eq!(accepted.body_bytes, u64::from(pages));
                assert_eq!(accepted.complete, items == total);
            }
            assert_eq!(items, total);
            assert_eq!(u64::from(pages), total.div_ceil(size.into()).max(1));
        }
    }
    Ok(())
}

#[test]
fn optional_total_presence_cannot_drift() -> Result<(), ProgressError> {
    for (first, last) in [
        (Some(3), Some(3)),
        (None, None),
        (Some(3), None),
        (None, Some(3)),
    ] {
        let mut pages = numbered(TotalSource::Optional, limits(2, 3, 10));
        let before = pending(pages.next_request(scope())?).accept(page(2, 5, first))?;
        assert_eq!(before.total, first);
        let result = pending(pages.next_request(scope())?).accept(page(1, 5, last));
        if first == last {
            assert!(result?.complete);
        } else {
            assert_eq!(result, Err(core(PaginationError::TraversalChanged)));
            assert_eq!(pages.progress(), before);
        }
    }
    Ok(())
}
