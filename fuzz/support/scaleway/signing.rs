//! Public SigV4 interface only. Fixed provider test labels, fake time, no transport.
use cloud_sdk::{
    Method,
    authentication::{MAX_SCOPE_VALUE_BYTES, UnixTime},
    operation::{
        ContentTypePolicy, CostIntent, OperationImpact, OperationMetadata, PreparedRequest,
        ProviderService, RequestBodySensitivity, RequestIdPolicy, RequestSemantics,
        ResponseBodyPolicy, ResponsePolicy, RetryEligibility,
    },
    operation_id,
    transport::{
        BlockingStreamSource, EndpointIdentity, MediaType, RawResponsePolicy, RequestHeader,
        RequestHeaders, RequestTarget, ResponseMediaPolicy, StatusCode, StreamRead,
        TransportRequest,
    },
};
use cloud_sdk_scaleway::{
    endpoint::{AuthenticationBinding, Destination, S3Address},
    identity::{BucketName, ProjectId, Region},
    signing::{self, SigningCredentials, StreamingVariant, WireHead},
};

const NOW: UnixTime = UnixTime::from_seconds(1_369_353_600);
const HOST: &str = "examplebucket.s3.fr-par.scw.cloud";
const SHARE: &str = "/key?versionId=%2Fv%2B1&response-content-type=text%2Fplain";
const TOPIC: &[u8] = b"Action=Publish&Message=hello&Version=2010-03-31";

fn vector(name: &str) -> &'static str {
    include_str!("../../../crates/cloud-sdk-scaleway/src/signing/tests/vectors.txt")
        .lines()
        .filter_map(|line| line.split_once(' '))
        .find_map(|(label, value)| (label == name).then_some(value))
        .expect("pinned C9 vector")
}

fn prepare<'a>(
    site: Destination<'a>,
    binding: AuthenticationBinding<'a>,
    request: TransportRequest<'a>,
) -> PreparedRequest<'a> {
    let metadata = OperationMetadata::new(
        OperationImpact::Mutation,
        RequestSemantics::NonIdempotent,
        RetryEligibility::Never,
        CostIntent::NoKnownCost,
        RequestIdPolicy::Discard,
    )
    .expect("fixed operation");
    const TYPES: &[MediaType<'static>] = &[MediaType::JSON];
    let response = ResponsePolicy::new(
        &[StatusCode::OK],
        ContentTypePolicy::Required(TYPES),
        ResponseBodyPolicy::Required,
        64,
    )
    .expect("policy");
    let raw = RawResponsePolicy::new(
        64,
        128,
        ResponseMediaPolicy::Required(TYPES),
        ResponseMediaPolicy::Required(TYPES),
        &[],
        0,
    )
    .expect("wire policy");
    let provider = ProviderService::new(
        cloud_sdk_scaleway::SCALEWAY_PROVIDER_ID,
        site.service(),
        site.policy(),
    );
    PreparedRequest::new(
        request,
        provider,
        metadata,
        response,
        binding.policy(),
        raw,
        RequestBodySensitivity::Sensitive,
    )
    .expect("fixture policy")
    .with_operation_id(operation_id!("signing_fixture"))
}

fn field<'a>(head: &WireHead<'a>, name: &str) -> &'a str {
    let mut matching = head
        .headers()
        .iter()
        .filter(|h| h.name().eq_ignore_ascii_case(name));
    let value = matching.next().expect("required header").value();
    assert!(matching.next().is_none());
    value
}

fn chunks(
    req: PreparedRequest<'_>,
    keys: &SigningCredentials<'_>,
    ep: EndpointIdentity<'_>,
    variant: StreamingVariant,
    width: usize,
) -> Vec<u8> {
    let mut signed = signing::sign_stream(req, keys, NOW, variant, 8192).expect("small PUT");
    let n = usize::try_from(signed.encoded_len()).expect("bounded");
    assert!(n <= req.transport_request().body().len() + 1024);
    let mut bytes = Vec::with_capacity(n);
    {
        let (head, mut stream) = signed.open(ep, NOW).expect("first open");
        assert_eq!(field(&head, "content-length"), n.to_string());
        let mut buf = vec![0; width];
        for _ in 0..=n {
            let read = stream.read_chunk(&mut buf).expect("in-memory encoder");
            let StreamRead::Chunk(k) = read else {
                assert_eq!(read, StreamRead::End);
                break;
            };
            assert!((1..=width).contains(&k) && k <= n - bytes.len());
            bytes.extend_from_slice(&buf[..k]);
        }
        assert_eq!(bytes.len(), n);
        assert_eq!(stream.read_chunk(&mut buf), Ok(StreamRead::End));
    }
    assert!(signed.open(ep, NOW).is_err());
    bytes
}

fn sign_data(site: Destination<'_>, method: Method, data: &[u8]) {
    let mut scratch = [0; MAX_SCOPE_VALUE_BYTES];
    let binding = site.authentication(&mut scratch).expect("binding");
    let keys = SigningCredentials::new(binding.scope(), "TESTACCESS", b"fixture-only", None)
        .expect("inert label");
    let path = if method == Method::Post {
        "/"
    } else {
        "/fixture"
    };
    let fields =
        [RequestHeader::new("Content-Type", "application/x-www-form-urlencoded").expect("form")];
    let mut request =
        TransportRequest::new(method, RequestTarget::new(path).expect("fixed target"))
            .with_body(data);
    if method == Method::Post {
        request = request.with_headers(RequestHeaders::new(&fields).expect("form header"));
    }
    let req = prepare(site, binding, request);
    let signed = signing::sign(req, &keys, NOW).expect("fixed request");
    let ep = site.identity();
    let (head, body) = signed.open(ep, NOW).expect("bound");
    assert!(body == data);
    assert_eq!(head.target().as_str(), path);
    assert_eq!(field(&head, "host"), ep.host());
    assert_eq!(field(&head, "x-amz-date"), "20130524T000000Z");
    assert!(field(&head, "authorization").starts_with("AWS4-HMAC-SHA256 "));
    assert!(signed.open(ep, signed.expires_at()).is_err());
    if method == Method::Put {
        let variant = if data.len().is_multiple_of(2) {
            StreamingVariant::Signed
        } else {
            StreamingVariant::SignedSha256Trailer
        };
        assert!(chunks(req, &keys, ep, variant, 37) == chunks(req, &keys, ep, variant, 1024));
        // A dropped partial stream cannot be reopened, including at a frame boundary.
        let mut partial = signing::sign_stream(req, &keys, NOW, variant, 8192).expect("stream");
        assert!(partial.open(ep, partial.expires_at()).is_err());
        {
            let (_, mut body) = partial.open(ep, NOW).expect("first open");
            let mut first = [0; 64];
            let n = data.len() % 64 + 1;
            assert!(
                matches!(body.read_chunk(&mut first[..n]),Ok(StreamRead::Chunk(k)) if k>0 && k<=n)
            );
        }
        assert!(partial.open(ep, NOW).is_err());
    } else {
        assert_eq!(
            field(&head, "content-type"),
            "application/x-www-form-urlencoded"
        );
        assert!(
            !head
                .headers()
                .iter()
                .any(|h| h.name().eq_ignore_ascii_case("x-amz-content-sha256"))
        );
        if data == TOPIC {
            let expected = format!(
                "AWS4-HMAC-SHA256 Credential=TESTACCESS/20130524/nl-ams/sns/aws4_request, SignedHeaders=content-type;host;x-amz-date, Signature={}",
                vector("topic")
            );
            assert!(field(&head, "authorization") == expected);
        }
        assert!(signing::presign(req, &keys, NOW, 60).is_err());
    }
}

pub fn exercise(data: &[u8]) -> bool {
    let id = ProjectId::new("11111111-1111-4111-8111-111111111111").expect("fixture");
    let mut host = [0; 256];
    let site = Destination::s3(
        id,
        Region::FrPar,
        S3Address::VirtualHosted(BucketName::new("examplebucket").expect("bucket")),
        &mut host,
    )
    .expect("S3");
    let queue = Destination::sqs(id, Region::FrPar).expect("SQS");
    let topic = Destination::sns(id, Region::NlAms).expect("SNS");
    sign_data(site, Method::Put, data);
    sign_data(
        if data != TOPIC && data.len().is_multiple_of(2) {
            queue
        } else {
            topic
        },
        Method::Post,
        data,
    );
    if data == TOPIC {
        return true;
    }
    let Ok(path) = core::str::from_utf8(data) else {
        return false;
    };
    let Ok(target) = RequestTarget::new(path) else {
        return false;
    };
    let mut scratch = [0; MAX_SCOPE_VALUE_BYTES];
    let binding = site.authentication(&mut scratch).expect("binding");
    let keys = SigningCredentials::new(binding.scope(), "TESTACCESS", b"fixture-only", None)
        .expect("inert label");
    let range = [RequestHeader::new("Range", "bytes=0-9").expect("range")];
    let request = TransportRequest::new(Method::Get, target)
        .with_headers(RequestHeaders::new(&range).expect("headers"));
    let req = prepare(site, binding, request);
    let Ok(signed) = signing::presign(req, &keys, NOW, 60) else {
        return false;
    };
    assert_eq!(format!("{signed:?}"), "SignedRequest([redacted])");
    assert!(signed.open(queue.identity(), NOW).is_err());
    let (head, body) = signed.open(site.identity(), NOW).expect("presigned read");
    assert!(body.is_empty());
    assert_eq!(head.method(), Method::Get);
    let actual = head.target().as_str();
    assert!(actual.starts_with(path) && actual.contains("&X-Amz-Expires=60&"));
    let same = signed.with_presigned_url(NOW, |u| u == format!("https://{HOST}{actual}"));
    assert_eq!(same, Ok(true));
    if path == SHARE {
        let expected = format!(
            "{SHARE}&X-Amz-Algorithm=AWS4-HMAC-SHA256&X-Amz-Credential=TESTACCESS%2F20130524%2Ffr-par%2Fs3%2Faws4_request&X-Amz-Date=20130524T000000Z&X-Amz-Expires=60&X-Amz-SignedHeaders=host%3Brange&X-Amz-Signature={}",
            vector("share")
        );
        assert!(actual == expected);
    }
    true
}
