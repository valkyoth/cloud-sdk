use super::*;

fn failed<R>(result: Result<R, ArchiveFailure>) -> ArchiveFailure {
    result
        .err()
        .unwrap_or_else(|| unreachable!("unexpected transfer success"))
}

#[test]
fn no_network_and_no_source_reads_before_endpoint_and_scratch_checks() {
    let mut host = [0; MAX_ENDPOINT_HOST_BYTES];
    let destination = origin(false, &mut host);
    let mut probe = Probe::new(destination, Method::Put, PUT);
    for mode in 0..3 {
        for endpoint in [
            ok(EndpointIdentity::new(
                EndpointScheme::Https,
                "api.scaleway.com",
                443,
                "/",
            )),
            ok(EndpointIdentity::new(
                EndpointScheme::Https,
                "s3.fr-par.scw.cloud",
                8443,
                "/",
            )),
            ok(EndpointIdentity::new(
                EndpointScheme::Http,
                "s3.fr-par.scw.cloud",
                80,
                "/",
            )),
            ok(EndpointIdentity::new(
                EndpointScheme::Https,
                "s3.fr-par.scw.cloud",
                443,
                "/base",
            )),
        ] {
            probe.endpoint = endpoint;
            let response = upload_url(false, PUT, None);
            let mut source = ok(StreamFixtureSource::new(CHUNKS));
            let call = ok(response.approve_archive_upload(
                review(destination, PUT),
                &mut source,
                HASH,
                cost(),
            ));
            let mut storage = [0xa5; 8];
            let failure = failed(run_upload(mode, call, &probe, &mut storage));
            assert_eq!(failure.phase(), DeliveryPhase::NotSent);
            assert_eq!(*failure.error(), ArchiveError::Binding);
            assert_eq!(storage, [0; 8]);
            assert_eq!(source.observations(), 0);
        }
        let response = upload_url(false, PUT, None);
        let mut source = ok(StreamFixtureSource::new(CHUNKS));
        let call = ok(response.approve_archive_upload(
            review(destination, PUT),
            &mut source,
            HASH,
            cost(),
        ));
        let failure = failed(run_upload(mode, call, &probe, &mut []));
        assert_eq!(*failure.error(), ArchiveError::Limit);
        assert_eq!(source.observations(), 0);
    }
    assert_eq!(probe.calls(), 0);
}

#[test]
fn upload_cannot_succeed_on_partial_response_or_ambiguous_delivery() {
    let mut host = [0; MAX_ENDPOINT_HOST_BYTES];
    let destination = origin(false, &mut host);
    for (reply, phase, reason, status) in [
        (
            Reply::Status(204),
            DeliveryPhase::ResponseStarted,
            ArchiveError::Response,
            Some(204),
        ),
        (
            Reply::Status(307),
            DeliveryPhase::ResponseStarted,
            ArchiveError::Response,
            Some(307),
        ),
        (
            Reply::Status(403),
            DeliveryPhase::ResponseStarted,
            ArchiveError::Response,
            Some(403),
        ),
        (
            Reply::Body,
            DeliveryPhase::ResponseStarted,
            ArchiveError::Response,
            Some(200),
        ),
        (
            Reply::WrongMedia,
            DeliveryPhase::ResponseStarted,
            ArchiveError::Response,
            Some(200),
        ),
        (
            Reply::Uncommitted,
            DeliveryPhase::ResponseStarted,
            ArchiveError::Response,
            None,
        ),
        (
            Reply::NotSent,
            DeliveryPhase::NotSent,
            ArchiveError::Transport,
            None,
        ),
        (
            Reply::UnknownDelivery,
            DeliveryPhase::PossiblySent,
            ArchiveError::Transport,
            None,
        ),
        (
            Reply::OmittedSource,
            DeliveryPhase::PossiblySent,
            ArchiveError::Source,
            None,
        ),
    ] {
        let mut probe = Probe::new(destination, Method::Put, PUT);
        probe.reply = reply;
        for mode in 0..3 {
            let response = upload_url(false, PUT, Some(HEADERS));
            let mut source = ok(StreamFixtureSource::new(CHUNKS));
            let call = ok(response.approve_archive_upload(
                review(destination, PUT),
                &mut source,
                HASH,
                cost(),
            ));
            let mut storage = [0xa5; 5];
            let failure = failed(run_upload(mode, call, &probe, &mut storage));
            assert_eq!(failure.phase(), phase);
            assert_eq!(failure.observed_status().map(StatusCode::get), status);
            assert_eq!(*failure.error(), reason);
            assert_eq!(storage, [0; 5]);
            assert!(!format!("{failure:?}: {failure}").contains("FIXTURE"));
        }
        assert_eq!(probe.calls(), 3);
    }
}

#[test]
fn upload_requires_an_exact_digest_and_end_marker() {
    let mut host = [0; MAX_ENDPOINT_HOST_BYTES];
    let destination = origin(false, &mut host);
    let probe = Probe::new(destination, Method::Put, PUT);
    for mode in 0..3 {
        for (mut source, reason) in [
            (
                ok(StreamFixtureSource::new(&[b"abc"])),
                ArchiveError::Source,
            ),
            (
                ok(StreamFixtureSource::new(&[b"abc", b"defgh"])),
                ArchiveError::Source,
            ),
            (
                ok(StreamFixtureSource::new(&[b"abc", b"defg"])),
                ArchiveError::Digest,
            ),
            (
                ok(StreamFixtureSource::new(&[
                    b"PK",
                    b"\x03\x04\xff",
                    b"\0\x9a",
                    b"more",
                ])),
                ArchiveError::Source,
            ),
            (
                ok(ok(StreamFixtureSource::new(CHUNKS)).with_fault_at_observation(4)),
                ArchiveError::Source,
            ),
        ] {
            let response = upload_url(false, PUT, None);
            let call = ok(response.approve_archive_upload(
                review(destination, PUT),
                &mut source,
                HASH,
                cost(),
            ));
            let mut storage = [0xa5; 5];
            let error = failed(run_upload(mode, call, &probe, &mut storage));
            assert_eq!(error.phase(), DeliveryPhase::PossiblySent);
            assert_eq!(*error.error(), reason);
            assert_eq!(storage, [0; 5]);
        }
    }
    assert_eq!(probe.calls(), 15);
}

#[test]
fn download_aborts_before_publishing_wrong_length_digest_or_status() {
    let mut host = [0; MAX_ENDPOINT_HOST_BYTES];
    let destination = origin(true, &mut host);
    for (reply, bad_hash, fault, reason, partial) in [
        (
            Reply::Status(206),
            false,
            false,
            ArchiveError::Transport,
            StreamPartialState::Clean,
        ),
        (
            Reply::Status(302),
            false,
            false,
            ArchiveError::Transport,
            StreamPartialState::Clean,
        ),
        (
            Reply::OmittedSink,
            false,
            false,
            ArchiveError::Response,
            StreamPartialState::Clean,
        ),
        (
            Reply::Short,
            false,
            false,
            ArchiveError::Response,
            StreamPartialState::RollbackRequired,
        ),
        (
            Reply::Long,
            false,
            false,
            ArchiveError::Response,
            StreamPartialState::RollbackRequired,
        ),
        (
            Reply::Complete,
            true,
            false,
            ArchiveError::Digest,
            StreamPartialState::RollbackRequired,
        ),
        (
            Reply::Complete,
            false,
            true,
            ArchiveError::Sink,
            StreamPartialState::RollbackRequired,
        ),
    ] {
        let mut probe = Probe::new(destination, Method::Get, GET);
        probe.reply = reply;
        for mode in 0..3 {
            let hash = if bad_hash { [0; 32] } else { HASH };
            let response = download_url(true, GET, None);
            let call =
                ok(response.approve_archive_download(review(destination, GET), Some(hash), cost()));
            let mut output = [0; 7];
            let mut sink = ok(StreamFixtureSink::new(&mut output, 1));
            if fault {
                sink = ok(sink.with_fault_at_write(3));
            }
            let mut storage = [0xa5; 5];
            let mut outcome = StreamOutcome::new();
            let failure = failed(run_download(
                mode,
                call,
                &probe,
                &mut sink,
                &mut storage,
                &mut outcome,
            ));
            assert_eq!(failure.phase(), DeliveryPhase::ResponseStarted);
            if let Reply::Status(code) = reply {
                assert_eq!(failure.observed_status().map(StatusCode::get), Some(code));
            }
            assert_eq!(*failure.error(), reason);
            assert!(!sink.is_committed());
            assert_eq!(sink.aborted_with(), Some(partial));
            assert!(sink.bytes().is_empty());
            assert_eq!(storage, [0; 5]);
            assert_eq!(output, [0; 7]);
        }
        assert_eq!(probe.calls(), 3);
    }
}
