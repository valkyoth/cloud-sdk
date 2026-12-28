//! Exercise the provider handoff with the product's actual prepared metadata.
//! The direct paths additionally support >64 MiB pulls and checked error headers.

use super::stream::Sink;
use super::*;
use crate::{
    credentials::{BearerToken, Credentials, ProductToken},
    transfer::{DataError, DataTransfer, TransferAuth},
};
use cloud_sdk::authentication::{CredentialLifetime, CredentialTimestamp};

#[test]
fn generation_bound_patch_and_verified_download() {
    let path = format!("/v2/team/app/blobs/uploads/{ID}");
    let fields = [
        ("Content-Type", "application/octet-stream"),
        ("Content-Range", "0-1"),
    ];
    let response = [("Location", path.as_str()), ("Range", "0-1")];
    let steps = [Step::new(Method::Patch, &path, 202)
        .input(b"ab", &fields)
        .output(&[], &response)];
    let repo = repository();
    let blob = valid(Blob::of(b"abc"));
    let limits = valid(StreamLimits::new(8, 8, 8, 32, 1));
    let now = CredentialTimestamp::from_seconds(1);
    let lifetime = valid(CredentialLifetime::from_expires_in(now, 60, 2));
    let mut assignment = [0; 512];
    let assigned =
        valid(valid(repo.destination().authentication(&mut assignment)).credential_scope());
    let mut raw = *b"fixture";
    let bearer = valid(BearerToken::from_mut_bytes(&mut raw));
    assert_eq!(raw, [0; 7]);
    raw = *b"fixture";
    let password = valid(ProductToken::from_mut_bytes(&mut raw));
    assert_eq!(raw, [0; 7]);
    let pushes = valid(Credentials::new(assigned, password, None, now));
    let pulls = valid(Credentials::new(assigned, bearer, Some(lifetime), now));
    let push = valid(pushes.snapshot(assigned, now));
    let pull = valid(pulls.snapshot(assigned, now));

    for mode in MODES {
        let adapter = Fixture::new(&steps);
        let upload = valid(Upload::start(repo, blob, &path, None));
        let mut patch = valid(adapter.client().append_chunk(upload, b"ab"))
            .confirm_mutation_and_cost(approval());
        let cost = patch.approval.take();
        let fields = valid(patch.plan.headers());
        let mut audience = [0; 512];
        let request = valid(patch.plan.prepare(patch.body, &fields, &mut audience));
        let bound = valid(
            repo.destination()
                .bind(request.transport_request().target()),
        );
        let policy = valid(StreamPolicy::new(
            StreamKind::FiniteUpload,
            StreamFraming::Declared(2),
            StreamSinkMode::Direct,
            limits,
        ));
        let call = valid(DataTransfer::new(
            bound,
            request,
            policy,
            TransferAuth::registry_basic(&push),
        ));
        let mut buffers = valid(dispatch::Buffers::new(request));
        let response = buffers.response();
        let mut scratch = [0xff; 8];
        valid(patch.authorize_cost(cost, request));
        let checked = valid(match mode {
            Mode::Blocking => call.upload_body_blocking(&adapter, now, &mut scratch, response),
            Mode::Send => send(call.upload_body_async(&adapter, now, &mut scratch, response)),
            Mode::Local => ready(call.upload_body_local(&adapter, now, &mut scratch, response)),
        });
        assert_eq!(checked.status(), StatusCode::ACCEPTED);
        checked.with_borrowed(|response| {
            assert_eq!(
                response.headers().get("range").map(|h| h.value()),
                Some(b"0-1".as_slice())
            );
            assert_eq!(
                response.headers().get("location").map(|h| h.value()),
                Some(path.as_bytes())
            );
        });
        assert_eq!(scratch, [0; 8]);
        drop(checked);

        let download = valid(Download::new(repo, blob, limits));
        let get = valid(adapter.client().get_blob(blob.digest, 8));
        let fields = valid(get.plan.headers());
        let mut audience = [0; 512];
        let request = valid(get.plan.prepare(&[], &fields, &mut audience));
        let bound = valid(
            repo.destination()
                .bind(request.transport_request().target()),
        );
        let call = valid(DataTransfer::new(
            bound,
            request,
            download.policy(),
            TransferAuth::registry_bearer(&pull),
        ));
        let mut sink = Sink::default();
        let mut outcome = StreamOutcome::new();
        valid(match mode {
            Mode::Blocking => call.download_blocking(
                &adapter,
                now,
                &mut download.sink(&mut sink),
                &mut scratch,
                &mut outcome,
            ),
            Mode::Send => send(call.download_async(
                &adapter,
                now,
                &mut download.sink(&mut sink),
                &mut scratch,
                &mut outcome,
            )),
            Mode::Local => ready(call.download_local(
                &adapter,
                now,
                &mut download.local_sink(&mut sink),
                &mut scratch,
                &mut outcome,
            )),
        });
        assert!(sink.committed);
        assert_eq!(sink.accepted, 3);
        assert_eq!(scratch, [0; 8]);
        adapter.complete();

        // A larger raw budget cannot be inferred merely from a stream policy.
        let larger = valid(StreamLimits::new(9, 8, 8, 32, 1));
        let policy = valid(Download::new(repo, blob, larger)).policy();
        assert_eq!(
            invalid(DataTransfer::new(
                bound,
                request,
                policy,
                TransferAuth::registry_bearer(&pull)
            )),
            DataError::Stream
        );
    }
}
