use super::{Case, Intent, Locality, Method, PROJECT, ok, project, ready, send};
use crate::control::{
    ControlResponse,
    archives::*,
    functions::v1beta1::api::{GetFunctionDownloadURL, GetFunctionUploadURL},
    serverless::{Change, Track},
};
use crate::{
    endpoint::{Destination, S3Address},
    identity::{BucketName, ProjectId, Region, ResourceId},
};
use alloc::{format, string::String};
use cloud_sdk::{
    operation::{CurrencyCode, PermitTimestamp, PermitValidity, PlanCost},
    transport::*,
};
use cloud_sdk_testkit::{StreamFixtureSink, StreamFixtureSource};

mod executor;
mod failures;
mod guards;
mod lifecycle;
use executor::{Probe, Reply};

const FUNCTION: &str = "44444444-4444-4444-8444-444444444444";
const OTHER: &str = "55555555-5555-4555-8555-555555555555";
const BUCKET: &str = "function-builds";
const PUT: &str = concat!(
    "/function-builds/uploads/function-44444444-4444-4444-8444-444444444444.zip?",
    "X-Amz-Algorithm=AWS4-HMAC-SHA256&X-Amz-Credential=FIXTURE%2F20260101%2Ffr-par%2Fs3%2Faws4_request",
    "&X-Amz-Date=20260101T000000Z&X-Amz-Expires=3600&X-Amz-SignedHeaders=content-length%3Bcontent-type%3Bhost",
    "&X-Amz-Signature=0000000000000000000000000000000000000000000000000000000000000001"
);
const GET: &str = concat!(
    "/downloads/source.zip?X-Amz-Algorithm=AWS4-HMAC-SHA256",
    "&X-Amz-Credential=FIXTURE%2F20260101%2Ffr-par%2Fs3%2Faws4_request",
    "&X-Amz-Date=20260101T000000Z&X-Amz-Expires=3600&X-Amz-SignedHeaders=host",
    "&X-Amz-Signature=0000000000000000000000000000000000000000000000000000000000000002"
);
const HEADERS: &str = r#"{"Content-Type":["application/octet-stream"],"content-length":["7"]}"#;
const BYTES: &[u8] = b"PK\x03\x04\xff\0\x9a";
const CHUNKS: &[&[u8]] = &[b"PK", b"\x03\x04\xff", b"\0\x9a"];
// Independent SHA-256 of the opaque seven-byte fixture.
const HASH: [u8; 32] = [
    12, 192, 213, 150, 58, 216, 6, 155, 219, 140, 62, 153, 60, 54, 153, 203, 78, 237, 83, 90, 153,
    250, 68, 1, 15, 67, 8, 217, 41, 46, 172, 157,
];
const START: u64 = 1_767_225_600;
const NOW: fn() -> PermitTimestamp = || PermitTimestamp::from_seconds(START + 7);

fn validity(from: u64, until: u64) -> PermitValidity {
    ok(PermitValidity::new(
        PermitTimestamp::from_seconds(from),
        PermitTimestamp::from_seconds(until),
    ))
}

fn cost() -> ArchiveCost {
    ArchiveCost::Billable(ok(PlanCost::new(ok(CurrencyCode::new("EUR")), 4, 1, 2)))
}

fn limits() -> StreamLimits {
    ok(StreamLimits::new(7, 5, 16, 48, 2))
}

fn id(value: &str) -> ResourceId<'_> {
    ok(ResourceId::new(value))
}

fn address(virtual_host: bool) -> S3Address<'static> {
    let bucket = ok(BucketName::new(BUCKET));
    if virtual_host {
        S3Address::VirtualHosted(bucket)
    } else {
        S3Address::Path(bucket)
    }
}

fn origin(virtual_host: bool, scratch: &mut [u8]) -> Destination<'_> {
    ok(Destination::s3(
        ok(ProjectId::new(PROJECT)),
        Region::FrPar,
        address(virtual_host),
        scratch,
    ))
}

fn review<'a>(destination: Destination<'a>, expected: &str) -> ArchiveReview<'a> {
    ok(ArchiveReview::new(
        destination,
        id(FUNCTION),
        ok(RequestTarget::new(expected)),
        7,
        validity(START + 5, START + 10),
        limits(),
    ))
}

fn case<'a>(change: &'a Change<'a>) -> Case<'a> {
    Case {
        account: project(),
        locality: Locality::Regional(Region::FrPar),
        intent: Intent::default().sensitive().serverless(
            ok(ProjectId::new(PROJECT)),
            Region::FrPar,
            Track::FunctionsBeta1,
            change,
        ),
    }
}

fn reply(virtual_host: bool, target: &str, headers: Option<&str>) -> String {
    let host = if virtual_host {
        "function-builds.s3.fr-par.scw.cloud"
    } else {
        "s3.fr-par.scw.cloud"
    };
    let escaped = target.replace('&', r"\u0026");
    let extra = headers.map_or_else(String::new, |h| format!(r#","headers":{h}"#));
    format!(r#"{{"url":"https://{host}{escaped}"{extra}}}"#)
}

fn upload_url(
    virtual_host: bool,
    target: &str,
    headers: Option<&str>,
) -> ControlResponse<GetFunctionUploadURL> {
    case(&Change::Upload(id(FUNCTION), 7, address(virtual_host))).exchange(
        ok(GetFunctionUploadURL::request(FUNCTION, 7)),
        Method::Get,
        "/functions/v1beta1/regions/fr-par/functions/44444444-4444-4444-8444-444444444444/upload-url?content_length=7",
        None, &reply(virtual_host, target, headers),
    )
}

fn download_url(
    virtual_host: bool,
    target: &str,
    headers: Option<&str>,
) -> ControlResponse<GetFunctionDownloadURL> {
    case(&Change::Download(id(FUNCTION), address(virtual_host))).exchange(
        ok(GetFunctionDownloadURL::request(FUNCTION)),
        Method::Get,
        "/functions/v1beta1/regions/fr-par/functions/44444444-4444-4444-8444-444444444444/download-url",
        None, &reply(virtual_host, target, headers),
    )
}

fn run_upload<S: AsyncStreamSource + BlockingStreamSource + Send>(
    mode: u8,
    call: ArchiveUpload<'_, '_, S>,
    probe: &Probe<'_>,
    scratch: &mut [u8],
) -> Result<(), ArchiveFailure> {
    match mode {
        0 => call.execute_blocking(probe, &NOW, scratch),
        1 => send(call.execute_async(probe, &NOW, scratch)),
        _ => ready(call.execute_local_async(probe, &NOW, scratch)),
    }
}

fn run_download<D: AsyncStreamSink + BlockingStreamSink + Send>(
    mode: u8,
    call: ArchiveDownload<'_>,
    probe: &Probe<'_>,
    sink: &mut D,
    scratch: &mut [u8],
    outcome: &mut StreamOutcome,
) -> Result<StreamCompletion, ArchiveFailure> {
    match mode {
        0 => call.execute_blocking(probe, &NOW, sink, scratch, outcome),
        1 => send(call.execute_async(probe, &NOW, sink, scratch, outcome)),
        _ => ready(call.execute_local_async(probe, &NOW, sink, scratch, outcome)),
    }
}

#[test]
fn signed_put_with_or_without_explicit_fields_both_bucket_styles() {
    for hosted in [false, true] {
        let mut host = [0; MAX_ENDPOINT_HOST_BYTES];
        let destination = origin(hosted, &mut host);
        let target = if hosted {
            ok(PUT.strip_prefix("/function-builds").ok_or(()))
        } else {
            PUT
        };
        let probe = Probe::new(destination, Method::Put, target);
        for mode in 0..3 {
            let response = upload_url(hosted, target, (!hosted).then_some(HEADERS));
            let approved = review(destination, target);
            assert_eq!(format!("{approved:?}"), "ArchiveReview([redacted])");
            let replay = StreamReplayability::Replayable(ok(StreamSourceId::new(b"version")));
            let mut source = ok(StreamFixtureSource::with_replayability(CHUNKS, replay));
            let call = ok(response.approve_archive_upload(approved, &mut source, HASH, cost()));
            assert!(call.cost() == cost());
            let mut scratch = [0xa5; 5];
            ok(run_upload(mode, call, &probe, &mut scratch));
            assert_eq!(scratch, [0; 5]);
            assert_eq!(source.observations(), 4);
        }
        assert_eq!(probe.calls(), 3);
    }
}

#[test]
fn signed_get_both_bucket_styles_checked_short_writes() {
    for hosted in [false, true] {
        let mut host = [0; MAX_ENDPOINT_HOST_BYTES];
        let destination = origin(hosted, &mut host);
        let path = format!("/function-builds{GET}");
        let target = if hosted { GET } else { &path };
        let probe = Probe::new(destination, Method::Get, target);
        for mode in 0..3 {
            let response = download_url(hosted, target, hosted.then_some("{}"));
            let approved = review(destination, target);
            let call = ok(response.approve_archive_download(
                approved,
                hosted.then_some(HASH),
                ArchiveCost::VerifiedFree,
            ));
            assert!(call.cost() == ArchiveCost::VerifiedFree);
            let mut output = [0xa5; 7];
            let mut sink = ok(StreamFixtureSink::new(&mut output, 1));
            let mut scratch = [0xa5; 5];
            let mut outcome = StreamOutcome::new();
            let completion = ok(run_download(
                mode,
                call,
                &probe,
                &mut sink,
                &mut scratch,
                &mut outcome,
            ));
            assert_eq!(completion.progress().bytes(), 7);
            assert_eq!(outcome.state(), StreamState::Complete);
            assert!(sink.is_committed());
            assert!(sink.aborted_with().is_none());
            assert_eq!(sink.writes(), 7);
            assert_eq!(sink.bytes(), BYTES);
            assert_eq!(scratch, [0; 5]);
        }
        assert_eq!(probe.calls(), 3);
    }
}

#[cfg(any(feature = "blocking-rustls", feature = "async-rustls"))]
#[test]
fn build_raw_adapters_from_trusted_origins_without_sending() {
    use crate::control::RequestTimeouts;
    use core::time::Duration;
    let timeouts = ok(RequestTimeouts::new(
        Duration::from_secs(30),
        Duration::from_secs(3),
    ));
    for region in [Region::FrPar, Region::NlAms, Region::PlWaw] {
        for hosted in [false, true] {
            let mut host = [0; MAX_ENDPOINT_HOST_BYTES];
            let destination = ok(Destination::s3(
                ok(ProjectId::new(PROJECT)),
                region,
                address(hosted),
                &mut host,
            ));
            let target = if hosted { GET } else { PUT }.replace("fr-par", region.as_str());
            let request = review(destination, &target);
            #[cfg(feature = "blocking-rustls")]
            ok(destination.verify_transport(&ok(request.blocking_adapter(timeouts))));
            #[cfg(feature = "async-rustls")]
            ok(destination.verify_transport(&ok(request.async_adapter(timeouts))));
        }
    }
}
