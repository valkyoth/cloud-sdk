use super::*;
use crate::{
    identity::{BucketName, Region, ResourceId},
    progress::{CursorKind, CursorPager, PageLimits, PageSize, TotalSource},
};
use cloud_sdk::pagination::{CursorDigest, PaginationLimits};

const ID: &str = "22222222-2222-4222-8222-222222222222";
const ONE: &str = "/v1/batches/22222222-2222-4222-8222-222222222222";
const URL: &str = "https://fixture.s3.fr-par.scw.cloud/private-input.jsonl";
const BATCH: &str = r#"{"id":"22222222-2222-4222-8222-222222222222","object":"batch","model":"private-model","endpoint":"/v1/chat/completions",
    "errors":{"object":"list","data":[{"code":"private-code","message":"private-msg","line":2,"param":"private-param"}]},
    "input_file_id":"https://fixture.s3.fr-par.scw.cloud/private-input.jsonl","completion_window":"24h","status":"completed",
    "output_file_id":"https://fixture.s3.fr-par.scw.cloud/private-output.jsonl","error_file_id":"private-errors",
    "created_at":1,"in_progress_at":2,"expires_at":3,"finalizing_at":4,"completed_at":5,
    "failed_at":null,"expired_at":null,"cancelling_at":null,"cancelled_at":null,
    "request_counts":{"completed":1,"failed":1,"total":2},
    "usage":{"type":"tokens","input_tokens":3,"output_tokens":5,"total_tokens":8,
    "input_tokens_details":{"cached_tokens":1},"output_tokens_details":{"reasoning_tokens":2}}}"#;
const LAST: &[u8] =
    br#"{"object":"list","data":[],"first_id":null,"last_id":null,"has_more":false}"#;

pub(super) fn audio() -> Audio<'static> {
    Audio {
        boundary: "fixture",
        filename: "sound.wav",
        file: b"private-file",
        max_file_bytes: 64,
        model: "transcriber",
        language: Some("fr"),
        prompt: Some("private-context"),
        response_format: Some(AudioFormat::Json),
        stream: None,
        temperature: Some(0.5),
    }
}
fn id() -> ResourceId<'static> {
    ok(ResourceId::new(ID))
}
fn batch(host: &mut [u8]) -> CreateBatch<'_> {
    CreateBatch {
        input_file_id: ok(StorageFile::new(
            project(),
            Region::FrPar,
            ok(BucketName::new("fixture")),
            ok(RequestTarget::new("/private-input.jsonl")),
            URL,
            host,
        )),
        endpoint: BatchEndpoint::Chat,
        completion_window: CompletionWindow::Day,
        output_expires_after: Some(Expiration {
            anchor: ExpirationAnchor::CreatedAt,
            seconds: 3600,
        }),
    }
}
fn run(req: Request<'_>, wire: &Wire<'_>) -> Result<Reply, Failure> {
    let mut assignment = [0; 512];
    let credentials = owner(destination(), &mut assignment);
    let mut work = Workspace::default();
    let mut bytes = [0; 8192];
    let prepared = ok(req.prepare(
        project(),
        GenerativePath::DefaultProject,
        LIMITS,
        &mut work,
        &mut bytes,
    ));
    execute(
        ok(prepared.read()),
        wire,
        &snapshot(&credentials, destination()),
        &mut gate(),
        0,
    )
}

#[test]
fn create_audio_transcription() {
    let req = audio();
    let wire = Wire::new(
        Method::Post,
        "/v1/audio/transcriptions",
        br#"{"text":"private-text","usage":{"type":"duration","seconds":0.5}}"#,
    );
    exercise(
        Request::Audio(&req),
        &wire,
        Risk::BillableMutation,
        |reply| {
            let Reply::Audio(result) = reply else {
                unreachable!()
            };
            assert!(
                matches!(result.text,TranscriptText::Text(t) if t.inspect(|s|s=="private-text"))
            );
            assert_eq!(result.usage.and_then(|u| u.seconds), Some(0.5));
        },
    );
    let mut work = Workspace::default();
    let mut bytes = [0; 8192];
    let prepared = ok(Request::Audio(&req).prepare(
        project(),
        GenerativePath::Project,
        LIMITS,
        &mut work,
        &mut bytes,
    ));
    ok(prepared.review(|r| {
        assert_eq!(
            r.target().as_str(),
            alloc::format!("/{PROJECT}/v1/audio/transcriptions")
        );
        assert_eq!(
            r.headers().get("content-type").map(|v| v.value().as_str()),
            Some("multipart/form-data; boundary=fixture")
        );
        let form = ok(core::str::from_utf8(r.body()));
        for part in [
            "filename=\"sound.wav\"",
            "audio/wav",
            "private-file",
            "transcriber",
            "fr",
            "private-context",
            "json",
            "0.5",
        ] {
            assert!(form.contains(part));
        }
        assert!(form.ends_with("--fixture--\r\n"));
    }));
    exercise(
        Request::Audio(&req),
        &Wire::new(Method::Post, "/v1/audio/transcriptions", br#"{"text":123}"#),
        Risk::BillableMutation,
        |r| {
            assert!(matches!(
                r,
                Reply::Audio(Transcription {
                    text: TranscriptText::Integer(123),
                    ..
                })
            ));
        },
    );
}

#[test]
fn create_batch_keeps_job_id_when_exhausted_quota_exceeds_wait_budget() {
    let mut host = [0; 253];
    let req = batch(&mut host);
    let mut wire = Wire::new(Method::Post, "/v1/batches", BATCH.as_bytes());
    wire.headers = &[
        ("x-ratelimit-limit-tokens", b"40"),
        ("x-ratelimit-remaining-tokens", b"0"),
        ("x-ratelimit-reset-tokens", b"11s"),
    ];
    for mode in 0..3 {
        let mut rate = gate();
        let reply = ok(checked_billable(
            Request::CreateBatch(&req),
            &wire,
            &mut rate,
            mode,
        ));
        let Reply::Batch(job) = reply else {
            unreachable!()
        };
        assert!(job.id.inspect(|id| id == ID));
        assert_eq!(
            rate.check(ok(rate_scope(project())), Time.monotonic()),
            Err(crate::progress::ProgressError::ScheduleBudget)
        );
    }
    assert_eq!(wire.count(), 3);
}

#[test]
fn create_batch() {
    let mut host = [0; 253];
    let req = batch(&mut host);
    let wire = Wire::new(Method::Post, "/v1/batches", BATCH.as_bytes());
    exercise(
        Request::CreateBatch(&req),
        &wire,
        Risk::BillableMutation,
        |r| {
            let Reply::Batch(b) = r else { unreachable!() };
            ok(req.input_file_id.verify(&b.input_file_id));
            assert!(
                b.output_file_id
                    .is_some_and(|x| req.input_file_id.verify(&x).is_err())
            );
            assert_eq!(
                req.input_file_id.target().target().as_str(),
                "/private-input.jsonl"
            );
        },
    );
    let mut work = Workspace::default();
    let mut bytes = [0; 8192];
    let prepared = ok(Request::CreateBatch(&req).prepare(
        project(),
        GenerativePath::Project,
        LIMITS,
        &mut work,
        &mut bytes,
    ));
    ok(prepared.review(|r| {
        assert_eq!(r.target().as_str(), alloc::format!("/{PROJECT}/v1/batches"));
        assert!(
            ok(core::str::from_utf8(r.body()))
                .contains(r#""output_expires_after":{"anchor":"created_at","seconds":"3600"}"#)
        );
    }));
}

#[test]
fn get_batch() {
    exercise(
        Request::GetBatch(id()),
        &Wire::new(Method::Get, ONE, BATCH.as_bytes()),
        Risk::Read,
        |r| {
            let Reply::Batch(b) = r else { unreachable!() };
            assert!(matches!(b.status, BatchStatus::Completed));
            assert!(!b.all_rows_completed());
            assert_eq!(b.request_counts.map(|c| c.failed), Some(1));
            assert_eq!(
                b.usage
                    .and_then(|u| u.output_tokens_details)
                    .and_then(|d| d.reasoning_tokens),
                Some(2)
            );
            assert_eq!(b.errors.map(|e| e.data.len()), Some(1));
        },
    );
}

#[test]
fn cancel_batch() {
    let bytes = BATCH.replace(r#""status":"completed""#, r#""status":"cancelling""#);
    exercise(
        Request::CancelBatch(id()),
        &Wire::new(
            Method::Post,
            &alloc::format!("{ONE}/cancel"),
            bytes.as_bytes(),
        ),
        Risk::BillableDestructive,
        |r| {
            assert!(matches!(
                r,
                Reply::Batch(Batch {
                    status: BatchStatus::Cancelling,
                    ..
                })
            ))
        },
    );
}
#[test]
fn delete_batch() {
    exercise(
        Request::DeleteBatch(id()),
        &Wire::new(Method::Delete, ONE, BATCH.as_bytes()),
        Risk::Destructive,
        |r| assert!(matches!(r, Reply::Batch(_))),
    );
}

fn first_page() -> alloc::string::String {
    alloc::format!(
        r#"{{"object":"list","data":[{BATCH}],"first_id":"{ID}","last_id":"{ID}","has_more":true}}"#
    )
}
#[test]
fn list_batch() {
    let bytes = first_page();
    let wire = Wire::new(Method::Get, "/v1/batches?limit=2", bytes.as_bytes());
    let req = Request::ListBatch(ListBatch {
        after: None,
        limit: Some(2),
    });
    exercise(req, &wire, Risk::Read, |r| {
        let Reply::Batches(page) = r else {
            unreachable!()
        };
        assert_eq!(page.list().data.len(), 1);
        assert!(page.list().has_more);
    });
    let scope = ok(batch_scope(project(), GenerativePath::DefaultProject));
    let limits = ok(PageLimits::new(ok(PaginationLimits::new(4, 8, 36)), 8192));
    let (mut current, mut history) = ([1; 36], [1; 320]);
    {
        let mut pages = ok(CursorPager::new(
            scope,
            CursorKind::After,
            ok(PageSize::standard(2)),
            TotalSource::Absent,
            limits,
            &mut current,
            &mut history,
        ));
        for first in [true, false] {
            let Some(cursor) = ok(pages.next_request(scope)) else {
                unreachable!()
            };
            let mut id = [0; 36];
            let req = ok(ListBatch::from_cursor(&cursor, &mut id));
            assert_eq!(req.after.map(ResourceId::as_str), (!first).then_some(ID));
            let path = alloc::format!("/v1/batches?after={ID}&limit=2");
            let last = Wire::new(Method::Get, &path, LAST);
            let Reply::Batches(page) = ok(run(
                Request::ListBatch(req),
                if first { &wire } else { &last },
            )) else {
                unreachable!()
            };
            let progress = ok(page.accept(cursor, limits, |s| {
                assert!(first);
                assert_eq!(s, ID.as_bytes());
                CursorDigest::new([1; 32])
            }));
            assert_eq!(progress.complete, !first);
        }
        assert!(ok(pages.next_request(scope)).is_none());
    }
    assert!(current.iter().chain(&history).all(|b| *b == 0));
}

mod rejection;

#[test]
fn results_are_independently_admitted_never_selected_by_remote_data() {
    let Reply::Batch(b) = ok(run(
        Request::GetBatch(id()),
        &Wire::new(Method::Get, ONE, BATCH.as_bytes()),
    )) else {
        unreachable!()
    };
    let Some(remote) = b.output_file_id.as_ref() else {
        unreachable!()
    };
    let mut host = [0; 253];
    let input = batch(&mut host).input_file_id;
    assert!(input.verify_result(input, &b.input_file_id).is_err());
    for project_id in [PROJECT, ID] {
        let mut other = [0; 253];
        let expected = ok(StorageFile::new(
            ok(ProjectId::new(project_id)),
            Region::FrPar,
            ok(BucketName::new("fixture")),
            ok(RequestTarget::new("/private-output.jsonl")),
            "https://fixture.s3.fr-par.scw.cloud/private-output.jsonl",
            &mut other,
        ));
        assert_eq!(
            input.verify_result(expected, remote).is_ok(),
            project_id == PROJECT
        );
    }
}

#[test]
fn all_batch_exchanges() {
    crate::witness::verify(include_str!("batch.tsv"), || {
        cancel_batch();
        create_audio_transcription();
        create_batch();
        delete_batch();
        get_batch();
        list_batch();
    });
}
