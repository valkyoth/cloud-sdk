use super::*;

#[test]
fn malformed_or_conflicting_input_never_prepares() {
    let mut bytes = [0xa5; 8192];
    let mut work = Workspace::default();
    for req in [
        Audio {
            language: Some("EN"),
            ..audio()
        },
        Audio {
            boundary: "bad boundary",
            ..audio()
        },
        Audio {
            filename: "dir/name.wav",
            ..audio()
        },
        Audio {
            filename: "x.mov",
            ..audio()
        },
        Audio {
            stream: Some(true),
            ..audio()
        },
        Audio {
            file: b"\r--fixture",
            ..audio()
        },
        Audio {
            max_file_bytes: 1,
            ..audio()
        },
        Audio {
            temperature: Some(-0.5),
            ..audio()
        },
    ] {
        assert!(
            Request::Audio(&req)
                .prepare(
                    project(),
                    GenerativePath::DefaultProject,
                    LIMITS,
                    &mut work,
                    &mut bytes
                )
                .is_err()
        );
        assert!(bytes.iter().all(|b| *b == 0));
    }
    for (path, url) in [
        ("/wrong.jsonl", URL),
        ("/file.txt", URL),
        ("/private-input.jsonl?x=1", URL),
        (
            "/private-input.jsonl",
            "https://other.s3.fr-par.scw.cloud/private-input.jsonl",
        ),
        (
            "/private-input.jsonl",
            "https://fixture.s3.fr-par.scw.cloud/private-input.jsonl?key=value",
        ),
    ] {
        assert!(
            StorageFile::new(
                project(),
                Region::FrPar,
                ok(BucketName::new("fixture")),
                ok(RequestTarget::new(path)),
                url,
                &mut [0; 253]
            )
            .is_err()
        );
    }
    let mut host = [0; 253];
    let mut req = batch(&mut host);
    assert!(
        Request::CreateBatch(&req)
            .prepare(
                ok(ProjectId::new(ID)),
                GenerativePath::Project,
                LIMITS,
                &mut work,
                &mut bytes
            )
            .is_err()
    );
    for seconds in [3599, 31_536_001] {
        req.output_expires_after = Some(Expiration {
            anchor: ExpirationAnchor::CreatedAt,
            seconds,
        });
        assert!(
            Request::CreateBatch(&req)
                .prepare(
                    project(),
                    GenerativePath::DefaultProject,
                    LIMITS,
                    &mut work,
                    &mut bytes
                )
                .is_err()
        );
    }
    assert!(
        Request::ListBatch(ListBatch {
            after: None,
            limit: Some(101)
        })
        .prepare(
            project(),
            GenerativePath::DefaultProject,
            LIMITS,
            &mut work,
            &mut bytes
        )
        .is_err()
    );
}

#[test]
fn batch_mutations_require_exact_cost_review_and_checked_remote_state() {
    use crate::workflow::WorkflowError;
    let mut host = [0; 253];
    let create = batch(&mut host);
    for (req, approval, wrong) in [
        (
            Request::CreateBatch(&create),
            cost as fn() -> Approval,
            Approval::Mutation,
        ),
        (
            Request::CancelBatch(id()),
            || Approval::BillableDestructive(price()),
            Approval::Destructive,
        ),
        (
            Request::DeleteBatch(id()),
            || Approval::Destructive,
            Approval::BillableDestructive(price()),
        ),
    ] {
        let mut bytes = [0; 8192];
        let mut work = Workspace::default();
        let prepared = ok(req.prepare(
            project(),
            GenerativePath::DefaultProject,
            LIMITS,
            &mut work,
            &mut bytes,
        ));
        if !matches!(req, Request::CreateBatch(_)) {
            ok(prepared.review(|r| {
                assert!(r.body().is_empty() && r.headers().get("content-type").is_none());
            }));
        }
        assert!(prepared.read().is_err());
        for (state, expected) in [
            (RemoteState::Unchecked, WorkflowError::Precondition),
            (RemoteState::Unsatisfied, WorkflowError::Precondition),
            (RemoteState::NoChange, WorkflowError::NoChange),
        ] {
            let decision = Confirmation::new(
                ok(WorkflowScope::from_destination(destination())),
                ok(PermitContext::new(b"fixture-review")),
                ok(PermitValidity::new(at(), PermitTimestamp::from_seconds(20))),
                approval(),
                state,
            );
            assert_eq!(
                prepared
                    .confirm(decision, &mut [0; 8192], &mut [0; 32], &FixtureDigest)
                    .err(),
                Some(Error::Workflow(expected))
            );
        }
        assert_eq!(
            prepared
                .confirm(
                    confirm(destination(), wrong),
                    &mut [0; 8192],
                    &mut [0; 32],
                    &FixtureDigest
                )
                .err(),
            Some(Error::Workflow(WorkflowError::WrongApproval))
        );
    }
}

#[test]
fn wrong_ids_impossible_counts_and_unsafe_continuations_fail_closed() {
    for body in [
        BATCH.replace(ID, PROJECT),
        BATCH.replace(ID, "other"),
        BATCH.replace("\"total\":2", "\"total\":1"),
        BATCH.replace("\"total_tokens\":8", "\"total_tokens\":7"),
    ] {
        assert!(
            run(
                Request::GetBatch(id()),
                &Wire::new(Method::Get, ONE, body.as_bytes())
            )
            .is_err()
        );
    }
    let bytes = BATCH
        .replace("\"completed\"", "\"private-unknown\"")
        .replace("\"private-unknown\":1", "\"completed\":1");
    let Reply::Batch(b) = ok(run(
        Request::GetBatch(id()),
        &Wire::new(Method::Get, ONE, bytes.as_bytes()),
    )) else {
        unreachable!()
    };
    assert!(matches!(b.status, BatchStatus::Unknown(_)));
    assert!(!b.all_rows_completed());
    let request = Request::ListBatch(ListBatch::default());
    for body in [
        first_page().replace(
            &alloc::format!("\"last_id\":\"{ID}\""),
            "\"last_id\":\"https://invalid\"",
        ),
        first_page().replace(BATCH, &alloc::format!("{BATCH},{BATCH}")),
        first_page().replace(BATCH, ""),
    ] {
        assert!(
            run(
                request,
                &Wire::new(Method::Get, "/v1/batches", body.as_bytes())
            )
            .is_err()
        );
    }
    for name in crate::progress::PageObservation::HEADER_NAMES {
        let headers = [(*name, b"1".as_slice())];
        let mut wire = Wire::new(Method::Get, "/v1/batches", LAST);
        wire.headers = &headers;
        assert!(run(request, &wire).is_err());
    }
}

#[test]
fn uncertain_creation_consumes_the_permit() {
    let mut host = [0; 253];
    policy::cancelled(
        Request::CreateBatch(&batch(&mut host)),
        "/v1/batches",
        BATCH.as_bytes(),
    );
}

#[test]
fn checked_http_cannot_hide_a_mismatched_submission_or_bad_transcription() {
    let mut host = [0; 253];
    let create = batch(&mut host);
    let transcription = audio();
    let mut assignment = [0; 512];
    let credentials = owner(destination(), &mut assignment);
    let held = snapshot(&credentials, destination());
    for (req, path, bytes) in [
        (
            Request::CreateBatch(&create),
            "/v1/batches",
            BATCH.replace("private-input", "private-other"),
        ),
        (
            Request::CreateBatch(&create),
            "/v1/batches",
            BATCH.replace("/v1/chat/completions", "/v1/responses"),
        ),
        (
            Request::Audio(&transcription),
            "/v1/audio/transcriptions",
            alloc::string::String::from(
                r#"{"text":"private-text","usage":{"type":"duration","seconds":-1}}"#,
            ),
        ),
        (
            Request::Audio(&transcription),
            "/v1/audio/transcriptions",
            alloc::string::String::from(r#"{"text":true}"#),
        ),
    ] {
        let mut work = Workspace::default();
        let mut body = [0; 8192];
        let prepared = ok(req.prepare(
            project(),
            GenerativePath::DefaultProject,
            LIMITS,
            &mut work,
            &mut body,
        ));
        let mut digest = [0; 32];
        let mut plan = ok(prepared.confirm(
            confirm(destination(), cost()),
            &mut [0; 16384],
            &mut digest,
            &FixtureDigest,
        ));
        let mut permit = ok(plan.authorize(at()));
        let wire = Wire::new(Method::Post, path, bytes.as_bytes());
        let Err(failure) = execute(ok(permit.begin(at())), &wire, &held, &mut gate(), 0) else {
            unreachable!()
        };
        assert_eq!(failure.observed_status(), Some(StatusCode::OK));
        assert_eq!(permit.delivery(), Delivery::Checked);
        assert!(permit.begin(at()).is_err());
        assert_eq!(wire.count(), 1);
    }
}

#[test]
fn a_page_cannot_advance_another_scope_or_size() {
    let req = Request::ListBatch(ListBatch {
        after: None,
        limit: Some(2),
    });
    let Reply::Batches(page) = ok(run(
        req,
        &Wire::new(Method::Get, "/v1/batches?limit=2", LAST),
    )) else {
        unreachable!()
    };
    let limits = ok(PageLimits::new(ok(PaginationLimits::new(4, 8, 36)), 8192));
    for (mode, size) in [
        (GenerativePath::DefaultProject, 3),
        (GenerativePath::Project, 2),
    ] {
        let scope = ok(batch_scope(project(), mode));
        let (mut current, mut history) = ([1; 36], [1; 320]);
        let mut pages = ok(CursorPager::new(
            scope,
            CursorKind::After,
            ok(PageSize::standard(size)),
            TotalSource::Absent,
            limits,
            &mut current,
            &mut history,
        ));
        let Some(cursor) = ok(pages.next_request(scope)) else {
            unreachable!()
        };
        assert!(page.accept(cursor, limits, |_| unreachable!()).is_err());
    }
}
