use super::*;

mod binding;
mod cancellation;
mod cost;
mod executor;
mod failures;
use crate::{
    cost::tests::approval,
    credentials::{CredentialSnapshot, Credentials, ProductToken},
    identity::{ProjectId, Region, ResourceId},
};
use cancellation::Pause;
use cloud_sdk::{
    Method,
    authentication::{CredentialLifetime, CredentialTimestamp},
    rate_limit::{DelaySeconds, RetryAfter, WallClockTimestamp},
    transport::*,
};
use core::{
    future::Future,
    pin::pin,
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
    task::{Context, Poll, Waker},
};

const PROJECT: &str = "11111111-1111-4111-8111-111111111111";
const ID: &str = "22222222-2222-4222-8222-222222222222";
const JSON_MEDIA: &[(&str, &str)] = &[("content-type", "application/json")];
const PB_MEDIA: &[(&str, &str)] = &[("content-type", "application/x-protobuf")];

fn source(signal: Signal, host: &mut [u8]) -> Source<'_> {
    valid(Source::custom(
        valid(ProjectId::new(PROJECT)),
        Region::FrPar,
        signal,
        valid(ResourceId::new(ID)),
        host,
    ))
}

fn clock() -> (CredentialTimestamp, WallClockTimestamp) {
    (
        CredentialTimestamp::from_seconds(5),
        WallClockTimestamp::new(1_700_000_000),
    )
}

fn limits() -> StreamLimits {
    valid(StreamLimits::new(4096, 9, 512, 4096, 2))
}

fn owner<'a>(source: Source<'a>, audience: &'a mut [u8]) -> Credentials<'a, ProductToken> {
    let scope = valid(source.credential_scope(audience));
    let now = clock().0;
    let lifetime = valid(CredentialLifetime::from_expires_in(now, 60, 2));
    let mut raw = *b"local-fixture";
    let token = valid(ProductToken::from_mut_bytes(&mut raw));
    assert_eq!(raw, [0; 13]);
    valid(Credentials::new(scope, token, Some(lifetime), now))
}

struct Fixture<'a> {
    source: Source<'a>,
    format: Format,
    input: &'a [u8],
    status: u16,
    headers: &'a [(&'a str, &'a str)],
    response: &'a [u8],
    failure: Option<TransportFailure<()>>,
    pause: Option<Pause>,
    paused: AtomicBool,
    skip: bool,
    sent: AtomicUsize,
}

impl<'a> Fixture<'a> {
    fn new(source: Source<'a>, format: Format, input: &'a [u8]) -> Self {
        Self {
            source,
            format,
            input,
            status: 200,
            headers: &[],
            response: &[],
            failure: None,
            pause: None,
            paused: AtomicBool::new(false),
            skip: false,
            sent: AtomicUsize::new(0),
        }
    }

    fn call(&self) -> Submission<'_, Self> {
        self.proposal().confirm_mutation_and_cost(approval())
    }

    fn proposal(&self) -> Proposal<'_, Self> {
        let client = valid(Client::new(self.source, self));
        let proposal = valid(client.prepare(valid(parse(self.format, self.input)), limits()));
        assert_eq!(proposal.source(), self.source);
        assert_eq!(proposal.batch().format(), self.format);
        assert_eq!(proposal.policy().kind(), StreamKind::FiniteUpload);
        proposal
    }

    fn check(&self, transfer: &PreparedTransfer<'_>, raw: RawResponsePolicy<'_>) {
        self.sent.fetch_add(1, Ordering::Relaxed);
        assert_eq!(transfer.expected(), self.source.destination().identity());
        let TransferAuthorization::Named { name, value } = transfer.authorization() else {
            unreachable!()
        };
        assert_eq!(name, "X-Token");
        assert_eq!(value.as_str(), "local-fixture");
        let request = transfer.request();
        assert_eq!(request.method(), Method::Post);
        assert_eq!(request.target().as_str(), self.format.operation().path());
        assert!(request.body().is_empty());
        let field = |key| request.headers().get(key).map(|h| h.value().as_str());
        assert_eq!(field("content-type"), Some(self.format.media_type()));
        assert_eq!(field("accept-encoding"), Some("identity"));
        assert_eq!(field("content-encoding"), self.format.content_encoding());
        assert_eq!(
            field("x-prometheus-remote-write-version"),
            (self.format == Format::RemoteWrite).then_some("0.1.0")
        );
        for key in [
            "content-length",
            "authorization",
            "x-token",
            "x-auth-token",
            "x-scope-orgid",
        ] {
            assert!(field(key).is_none());
        }
        assert_eq!(transfer.policy().sink_mode(), StreamSinkMode::Direct);
        assert!(!raw.admits_header("set-cookie"));
        assert!(raw.admits_header("retry-after"));
    }

    fn respond(
        &self,
        transfer: PreparedTransfer<'_>,
        bytes: &[u8],
        writer: &mut ResponseWriter<'_>,
    ) -> Result<(), TransportFailure<()>> {
        if let Some(error) = self.failure {
            return Err(error);
        }
        if !self.skip {
            assert_eq!(
                transfer.policy().framing(),
                StreamFraming::Declared(valid(u64::try_from(bytes.len())))
            );
            let mut plain = vec![0; self.input.len()];
            let size = match self.format {
                Format::LokiProtobuf | Format::RemoteWrite => {
                    valid(pacn::snappy::decompress_block(bytes, &mut plain))
                }
                _ if self.format.content_encoding() == Some("gzip") => {
                    valid(pacn::gzip::read_gzip(bytes, &mut plain))
                }
                _ => {
                    plain.copy_from_slice(bytes);
                    bytes.len()
                }
            };
            assert_eq!(&plain, self.input);
            assert_eq!(size, self.input.len());
        }
        let mut attempt = valid(writer.begin_attempt());
        for &(name, val) in self.headers {
            valid(valid(attempt.headers_mut()).try_push(
                name,
                val.as_bytes(),
                HeaderSensitivity::Sensitive,
            ));
        }
        valid(
            valid(attempt.body_mut())
                .get_mut(..self.response.len())
                .ok_or(()),
        )
        .copy_from_slice(self.response);
        valid(attempt.commit(
            valid(StatusCode::new(self.status).ok_or(())),
            self.response.len(),
            ResponseMetadata::EMPTY,
        ));
        Ok(())
    }
}

impl BoundTransport for Fixture<'_> {
    fn endpoint_identity(&self) -> Result<EndpointIdentity<'_>, EndpointIdentityError> {
        Ok(self.source.destination().identity())
    }
}

fn complete(future: impl Future<Output = Result<Receipt, Failure>>) -> Result<Receipt, Failure> {
    let mut future = pin!(future);
    let mut ctx = Context::from_waker(Waker::noop());
    for _ in 0..1024 {
        if let Poll::Ready(value) = future.as_mut().poll(&mut ctx) {
            return value;
        }
    }
    unreachable!("future failed to complete")
}

#[derive(Clone, Copy)]
enum Mode {
    Blocking,
    Send,
    Local,
}
const MODES: [Mode; 3] = [Mode::Blocking, Mode::Send, Mode::Local];

impl Mode {
    fn run(
        self,
        fixture: &Fixture<'_>,
        token: &CredentialSnapshot<'_, ProductToken>,
    ) -> Result<Receipt, Failure> {
        fn check_send<T: Send>(f: T) -> T {
            f
        }
        let mut scratch = [0xff; 9];
        let call = fixture.call();
        let result = match self {
            Self::Blocking => call.execute_blocking(token, clock, &mut scratch),
            Self::Send => complete(check_send(call.execute_async(token, clock, &mut scratch))),
            Self::Local => complete(call.execute_local_async(token, clock, &mut scratch)),
        };
        assert_eq!(scratch, [0; 9]);
        result
    }
}

#[test]
fn every_http_representation_on_all_three_drivers() {
    let mut seen = Vec::new();
    for &(format, input) in BINARY.iter().chain(JSON) {
        let compressed = match format {
            Format::Otlp(s, e, _) => Some(Format::Otlp(s, e, Compression::Gzip)),
            Format::LokiJson(_) => Some(Format::LokiJson(Compression::Gzip)),
            Format::Zipkin(e, _) => Some(Format::Zipkin(e, Compression::Gzip)),
            _ => None,
        };
        for profile in core::iter::once(format).chain(compressed) {
            let mut assigned = [0; 128];
            let mut host = [0; 128];
            let mut audience = [0; 512];
            let signal = profile.operation().signal();
            let credentials = owner(source(signal, &mut assigned), &mut audience);
            let snapshot = valid(credentials.snapshot(credentials.scope(), clock().0));
            let mut fixture = Fixture::new(source(signal, &mut host), profile, input);
            let expected = match profile {
                Format::Otlp(_, encoding, _) => {
                    if encoding == Encoding::Json {
                        fixture.headers = JSON_MEDIA;
                        fixture.response = b"{}";
                    } else {
                        fixture.headers = PB_MEDIA;
                    }
                    Acceptance::Complete
                }
                Format::RemoteWrite => Acceptance::Acknowledged,
                Format::LokiProtobuf | Format::LokiJson(_) => {
                    fixture.status = 204;
                    Acceptance::Acknowledged
                }
                _ => {
                    fixture.status = 202;
                    Acceptance::Acknowledged
                }
            };
            for mode in MODES {
                let receipt = valid(mode.run(&fixture, &snapshot));
                assert_eq!(receipt.acceptance, expected);
                assert_eq!(receipt.operation, format.operation());
                assert_eq!(receipt.status.get(), fixture.status);
            }
            assert_eq!(fixture.sent.load(Ordering::Relaxed), 3);
            assert!(!seen.contains(&profile));
            seen.push(profile);
        }
    }
    assert_eq!(seen.len(), 21);
    for line in include_str!("evidence.tsv").lines() {
        let mut fields = line.split('\t');
        let (Some(key), Some("POST"), Some(id)) = (fields.next(), fields.next(), fields.next())
        else {
            unreachable!("missing operation data")
        };
        let start = seen.len();
        seen.retain(|p| {
            let op = p.operation();
            if op.id().as_str() == id {
                assert_eq!(
                    key,
                    format!("cockpit/{}/POST{}", op.signal().kind().label(), op.path())
                );
                false
            } else {
                true
            }
        });
        assert!(seen.len() < start);
    }
    assert!(seen.is_empty());
}
