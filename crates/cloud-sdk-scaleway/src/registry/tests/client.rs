use super::*;
use crate::registry::manifest::ACCEPT;

#[test]
pub(super) fn check_head_fetch_and_publish_exact_bytes_in_all_modes() {
    let path = format!("/v2/team/app/blobs/{SHA}");
    let manifest = valid(Manifest::parse(ManifestType::Oci, MANIFEST.as_bytes()));
    let digest = manifest.content().digest;
    let pinned = format!("/v2/team/app/manifests/{digest}");
    let digest_text = digest.to_string();
    let tag_path = "/v2/team/app/manifests/stable";
    let size = MANIFEST.len().to_string();
    let media = ManifestType::Oci.as_str();
    let with_parameters = format!("{media}; charset=utf-8");
    let accept = [("accept", ACCEPT)];
    let content_type = [("content-type", media)];
    let blob_headers = [("Content-Length", "3"), ("Docker-Content-Digest", SHA)];
    let document = [
        ("Content-Type", with_parameters.as_str()),
        ("Docker-Content-Digest", &digest_text),
        ("Content-Length", &size),
    ];
    let published = [
        ("Location", pinned.as_str()),
        ("Docker-Content-Digest", &digest_text),
    ];
    let steps = [
        Step::new(Method::Get, "/v2/", 200).output(b"{}", &[("Content-Type", "application/json")]),
        Step::new(Method::Head, &path, 200).output(b"", &blob_headers),
        Step::new(Method::Get, &path, 200).output(b"abc", &blob_headers),
        Step::new(Method::Head, tag_path, 200)
            .input(b"", &accept)
            .output(b"", &document),
        Step::new(Method::Get, &pinned, 200)
            .input(b"", &accept)
            .output(MANIFEST.as_bytes(), &document),
        Step::new(Method::Put, tag_path, 201)
            .input(MANIFEST.as_bytes(), &content_type)
            .output(b"", &published),
    ];
    for mode in MODES {
        let adapter = Fixture::new(&steps);
        let client = adapter.client();
        valid(mode.run(valid(client.check())));
        let tag = valid(Reference::tag("stable"));
        let blob = valid(Blob::of(b"abc"));
        let meta = valid(mode.run(valid(client.head_blob(blob.digest))));
        assert_eq!(meta.digest, Some(blob.digest));
        assert_eq!(meta.size, Some(3));
        let content = valid(mode.run(valid(client.get_exact_blob(blob))));
        assert_eq!(content.content(), blob);
        assert_eq!(content.as_bytes(), b"abc");
        let meta = valid(mode.run(valid(client.head_manifest(tag))));
        assert_eq!(meta.kind, Some(ManifestType::Oci));
        assert_eq!(meta.digest, Some(digest));
        let parsed = valid(mode.run(valid(client.get_manifest(digest.into()))));
        assert_eq!(parsed.as_bytes(), MANIFEST.as_bytes());
        let write = valid(client.put_manifest(tag, &parsed));
        assert_eq!(write.operation(), Operation::PutManifest);
        assert_eq!(write.body_len(), MANIFEST.len());
        assert_eq!(write.repository(), repository());
        let result = valid(mode.run(write.confirm_mutation_and_cost(approval())));
        assert_eq!(result, manifest.content());
        adapter.complete();
    }
}

#[test]
fn reject_status_confused_headers_and_bad_content() {
    let path = format!("/v2/team/app/blobs/{SHA}");
    let digest = Digest::of(b"abc");
    for (status, fields, body, expected) in [
        (200, &[][..], b"abd".as_slice(), Error::DigestMismatch),
        (200, &[("Content-Length", "2")], b"abc", Error::Size),
        (200, &[("Content-Encoding", "gzip")], b"abc", Error::Header),
        (
            200,
            &[("Content-Range", "bytes 0-2/3")],
            b"abc",
            Error::Header,
        ),
        (
            200,
            &[("Docker-Content-Digest", "sha256:xyz")],
            b"abc",
            Error::InvalidDigest,
        ),
        (200, &[("Content-Type", "text/html")], b"abc", Error::Policy),
        (
            302,
            &[("Location", "https://other.invalid/private")],
            b"",
            Error::Location,
        ),
        (
            200,
            &[("Link", "</unreviewed>; rel=next")],
            b"abc",
            Error::Location,
        ),
        (
            206,
            &[],
            b"abc",
            Error::Rejected {
                code: None,
                challenge: None,
            },
        ),
        (
            404,
            &[],
            b"not-json",
            Error::Rejected {
                code: None,
                challenge: None,
            },
        ),
    ] {
        let steps = [Step::new(Method::Get, &path, status).output(body, fields)];
        let adapter = Fixture::new(&steps);
        let call = valid(adapter.client().get_blob(digest, 3));
        let error = invalid(call.execute_blocking(Access::anonymous()));
        assert_eq!(*error.error(), expected);
        assert_eq!(error.phase(), DeliveryPhase::ResponseStarted);
        assert_eq!(error.observed_status(), StatusCode::new(status));
        adapter.complete();
    }
}

#[test]
fn manifests_must_match_requested_and_returned_digests_and_media() {
    let digest = Digest::of(b"different");
    let pinned = format!("/v2/team/app/manifests/{digest}");
    let accept = [("accept", ACCEPT)];
    let media = [("Content-Type", ManifestType::Oci.as_str())];
    let wrong = [("Content-Type", ManifestType::OciIndex.as_str())];
    let steps = [
        Step::new(Method::Get, &pinned, 200)
            .input(b"", &accept)
            .output(MANIFEST.as_bytes(), &media),
        Step::new(Method::Get, &pinned, 200)
            .input(b"", &accept)
            .output(MANIFEST.as_bytes(), &wrong),
        Step::new(Method::Get, &pinned, 200)
            .input(b"", &accept)
            .output(MANIFEST.as_bytes(), &[]),
    ];
    let adapter = Fixture::new(&steps);
    let client = adapter.client();
    for error in [Error::DigestMismatch, Error::Media, Error::Policy] {
        let call = valid(client.get_manifest(digest.into()));
        assert_eq!(
            *invalid(call.execute_blocking(Access::anonymous())).error(),
            error
        );
    }
    let manifest = valid(Manifest::parse(ManifestType::Oci, MANIFEST.as_bytes()));
    assert_eq!(
        invalid(client.put_manifest(digest.into(), &manifest)),
        Error::DigestMismatch
    );
    adapter.complete();
}

#[test]
fn no_retry_after_challenge_or_transport_failure() {
    let auth = r#"Bearer realm="https://rg.fr-par.scw.cloud/token",service="rg.fr-par.scw.cloud""#;
    let fields = [("WWW-Authenticate", auth)];
    let body = br#"{"errors":[{"code":"UNAUTHORIZED","message":"hidden-detail"}]}"#;
    let mut fail = Step::new(Method::Get, "/v2/", 200);
    fail.fail = Some(TransportFailure::possibly_sent(()));
    let steps = [
        Step::new(Method::Get, "/v2/", 401).output(body, &fields),
        fail,
    ];
    for mode in MODES {
        let adapter = Fixture::new(&steps);
        let client = adapter.client();
        let http = invalid(mode.run(valid(client.check())));
        assert_eq!(
            *http.error(),
            Error::Rejected {
                code: Some(Code::Unauthorized),
                challenge: Some(Challenge::Bearer)
            }
        );
        assert!(!format!("{http:?}").contains("hidden-detail"));
        let error = invalid(mode.run(valid(client.check())));
        assert_eq!(error.phase(), DeliveryPhase::PossiblySent);
        assert_eq!(*error.error(), Error::Transport);
        adapter.complete();
    }
}

#[test]
fn hostile_challenges_and_cross_region_clients_do_not_route() {
    let fields = [(
        "WWW-Authenticate",
        r#"Bearer realm="https://rg.nl-ams.scw.cloud/login""#,
    )];
    let steps = [Step::new(Method::Get, "/v2/", 401).output(b"", &fields)];
    let adapter = Fixture::new(&steps);
    let wrong = valid(Repository::new(
        valid(ProjectId::new(PROJECT)),
        Region::ItMil,
        NAME,
    ));
    assert_eq!(invalid(Client::new(wrong, &adapter)), Error::Binding);
    let client = adapter.client();
    let call = valid(client.check());
    assert_eq!(
        *invalid(call.execute_blocking(Access::anonymous())).error(),
        Error::Challenge
    );
    assert_eq!(
        invalid(client.get_blob(Digest::of(b""), usize::MAX)),
        Error::Limit
    );
    adapter.complete();
}

#[test]
fn staging_is_erased_on_rejection_and_unpolled_drop() {
    use cloud_sdk_sanitization::SecretBuffer;

    let adapter = Fixture::new(&[]);
    let client = adapter.client();
    let mut scratch = [0; 512];
    let wrong = valid(Repository::new(
        valid(ProjectId::new(OTHER)),
        Region::FrPar,
        NAME,
    ));
    for repo in [repository(), wrong] {
        let scope = valid(repo.destination().authentication(&mut scratch)).scope();
        let mut bytes = [0xff; 8];
        let access = Access::staged(scope, SecretBuffer::new(&mut bytes));
        let failure = invalid(valid(client.check()).execute_blocking(access));
        assert_eq!(failure.phase(), DeliveryPhase::NotSent);
        assert_eq!(*failure.error(), Error::Binding);
        assert_eq!(bytes, [0; 8]);
        bytes.fill(0xff);
        let access = Access::staged(scope, SecretBuffer::new(&mut bytes));
        drop(valid(client.check()).execute_async(access));
        assert_eq!(bytes, [0; 8]);
        bytes.fill(0xff);
        let access = Access::staged(scope, SecretBuffer::new(&mut bytes));
        drop(valid(client.check()).execute_local_async(access));
        assert_eq!(bytes, [0; 8]);
    }
    adapter.complete();
}

struct LocalOnly<'a>(alloc::rc::Rc<Fixture<'a>>);

impl BoundTransport for LocalOnly<'_> {
    fn endpoint_identity(&self) -> Result<EndpointIdentity<'_>, EndpointIdentityError> {
        self.0.endpoint_identity()
    }
}

impl LocalAsyncRawHttpExecutor for LocalOnly<'_> {
    type Error = TransportFailure<()>;

    async fn execute_local<'t, 'r, 'p, 'w, 'b>(
        &'t self,
        request: TransportRequest<'r>,
        policy: RawResponsePolicy<'p>,
        staging: AsyncResponseStaging<'w, 'b>,
    ) -> Result<ResponseCompletion, Self::Error>
    where
        't: 'w,
        'r: 'w,
        'p: 'w,
        'b: 'w,
    {
        AsyncRawHttpExecutor::execute(&*self.0, request, policy, staging).await
    }
}

impl LocalAuthorizedRawHttpExecutor for LocalOnly<'_> {
    async fn execute_authorized_local<'t, 'r, 'p, 'w, 'b>(
        &'t self,
        _: EndpointIdentity<'r>,
        _: HeaderValue<'r>,
        _: TransportRequest<'r>,
        _: RawResponsePolicy<'p>,
        _: AsyncResponseStaging<'w, 'b>,
    ) -> Result<ResponseCompletion, Self::Error>
    where
        't: 'w,
        'r: 'w,
        'p: 'w,
        'b: 'w,
    {
        unreachable!("no authenticated fixture requests")
    }
}

#[test]
fn non_send_adapter_needs_no_blocking_or_cross_thread_executor() {
    let steps = [Step::new(Method::Get, "/v2/", 200)];
    let local = LocalOnly(alloc::rc::Rc::new(Fixture::new(&steps)));
    let client = valid(Client::new(repository(), &local));
    valid(ready(
        valid(client.check()).execute_local_async(Access::anonymous()),
    ));
    local.0.complete();
}

#[test]
fn prepared_policy_is_exact_and_never_implicitly_replayable() {
    use cloud_sdk::operation::{
        CostIntent, OperationImpact, RequestBodySensitivity, RequestIdPolicy, RetryEligibility,
    };

    fn inspect<R>(call: &Call<'_, '_, Fixture<'_>, R>, op: Operation) {
        let headers = valid(call.plan.headers());
        let mut scratch = [0; 512];
        let req = valid(call.plan.prepare(call.body, &headers, &mut scratch));
        assert_eq!(req.operation_id(), Some(op.id()));
        assert_eq!(
            req.service().service_id(),
            cloud_sdk::service_id!("registry")
        );
        assert_eq!(req.transport_request().method(), op.method());
        assert_eq!(req.response_policy().success_statuses(), &[op.status()]);
        assert_eq!(req.metadata().retry_eligibility(), RetryEligibility::Never);
        assert_eq!(req.metadata().request_id_policy(), RequestIdPolicy::Discard);
        assert_eq!(req.body_sensitivity(), RequestBodySensitivity::Sensitive);
        let (impact, cost) = if op.is_write() {
            (OperationImpact::Mutation, CostIntent::MayIncurCost)
        } else {
            (OperationImpact::ReadOnly, CostIntent::NoKnownCost)
        };
        assert_eq!(req.metadata().impact(), impact);
        assert_eq!(req.metadata().cost_intent(), cost);
        let mut bytes = [0; 512];
        let destination = repository().destination();
        let correct = valid(destination.authentication(&mut bytes)).scope();
        valid(req.authentication_policy().validate(correct));
        let other = valid(Repository::new(
            valid(ProjectId::new(PROJECT)),
            Region::FrPar,
            "other/app",
        ));
        let wrong = valid(other.destination().authentication(&mut bytes)).scope();
        assert!(req.authentication_policy().validate(wrong).is_err());
    }

    let adapter = Fixture::new(&[]);
    let client = adapter.client();
    let blob = valid(Blob::of(b"abc"));
    let tag = valid(Reference::tag("test"));
    let manifest = valid(Manifest::parse(ManifestType::Oci, MANIFEST.as_bytes()));
    let upload = || {
        valid(Upload::start(
            repository(),
            blob,
            &format!("/v2/team/app/blobs/uploads/{ID}"),
            None,
        ))
    };
    inspect(&valid(client.check()), Operation::Check);
    inspect(&valid(client.head_blob(blob.digest)), Operation::HeadBlob);
    inspect(&valid(client.get_exact_blob(blob)), Operation::GetBlob);
    inspect(&valid(client.head_manifest(tag)), Operation::HeadManifest);
    inspect(&valid(client.get_manifest(tag)), Operation::GetManifest);
    inspect(
        &valid(client.start_upload(blob)).confirm_mutation_and_cost(approval()),
        Operation::StartUpload,
    );
    inspect(
        &valid(client.append_chunk(upload(), b"a")).confirm_mutation_and_cost(approval()),
        Operation::AppendChunk,
    );
    inspect(
        &valid(client.finish_upload(upload(), b"abc")).confirm_mutation_and_cost(approval()),
        Operation::FinishUpload,
    );
    inspect(
        &valid(client.put_manifest(tag, &manifest)).confirm_mutation_and_cost(approval()),
        Operation::PutManifest,
    );
    adapter.complete();
}
