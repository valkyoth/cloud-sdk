use super::*;
use cloud_sdk::operation::{
    CostIntent, OperationImpact, RequestBodySensitivity, RequestIdPolicy, RequestSemantics,
    RetryEligibility,
};

#[test]
fn pinned_inventory_intersection() {
    let mut host = [0; 128];
    let destination = source(Signal::Traces, &mut host).destination();
    let rpc = "/opentelemetry.proto.collector.trace.v1.TraceService/Export";
    assert!(destination.bind(valid(RequestTarget::new(rpc))).is_err());
    let mut matched = Vec::new();
    for row in include_str!("../evidence.tsv").lines() {
        let mut fields = row.split('\t');
        let (Some(key), Some("POST"), Some(id), Some(digest), None) = (
            fields.next(),
            fields.next(),
            fields.next(),
            fields.next(),
            fields.next(),
        ) else {
            unreachable!("incomplete HTTP evidence")
        };
        assert_eq!(digest.len(), 64);
        let (kind, path) = valid(
            valid(key.strip_prefix("cockpit/").ok_or(()))
                .split_once("/POST")
                .ok_or(()),
        );
        let (format, _) = valid(
            BINARY
                .iter()
                .find(|(f, _)| f.operation().path() == path)
                .ok_or(()),
        );
        let op = format.operation();
        assert_eq!(id, op.id().as_str());
        assert_eq!(kind, op.signal().kind().label());
        assert!(!matched.contains(&op));
        matched.push(op);
        for region in [Region::FrPar, Region::NlAms, Region::PlWaw] {
            let mut host = [0; 128];
            let src = valid(Source::custom(
                valid(ProjectId::new(PROJECT)),
                region,
                op.signal(),
                valid(ResourceId::new(ID)),
                &mut host,
            ));
            assert_eq!(
                src.destination().identity().host(),
                format!("{ID}.{kind}.cockpit.{}.scw.cloud", region.as_str())
            );
            let mut audience = [0; 512];
            let headers = valid(request::headers(*format));
            let prepared = valid(request::prepare(src, op, &headers, &mut audience));
            assert_eq!(prepared.transport_request().target().as_str(), path);
            assert_eq!(prepared.operation_id(), Some(op.id()));
            assert_eq!(
                prepared.body_sensitivity(),
                RequestBodySensitivity::Sensitive
            );
            let meta = prepared.metadata();
            assert_eq!(meta.impact(), OperationImpact::Mutation);
            assert_eq!(meta.semantics(), RequestSemantics::NonIdempotent);
            assert_eq!(meta.cost_intent(), CostIntent::MayIncurCost);
            assert_eq!(meta.retry_eligibility(), RetryEligibility::Never);
            assert_eq!(meta.request_id_policy(), RequestIdPolicy::Discard);
        }
    }
    assert_eq!(matched.len(), 7);
}

#[test]
fn reject_cross_tenant_signal_region_host_time_and_limit_before_io() {
    let mut request_host = [0; 128];
    let request = source(Signal::Logs, &mut request_host);
    let fixture = Fixture::new(request, Format::LokiJson(Compression::Identity), LOKI);
    let client = valid(Client::new(request, &fixture));
    let metrics = Format::Otlp(Signal::Metrics, Encoding::Json, Compression::Identity);
    assert_eq!(
        invalid(client.prepare(valid(parse(metrics, METRICS)), limits())),
        Error::Binding
    );
    let tiny = valid(StreamLimits::new(1, 1, 1, 16, 2));
    assert_eq!(
        invalid(client.prepare(valid(parse(fixture.format, LOKI)), tiny)),
        Error::Limit
    );
    for (project, region, signal, id) in [
        (ID, Region::FrPar, Signal::Logs, ID),
        (PROJECT, Region::PlWaw, Signal::Logs, ID),
        (PROJECT, Region::FrPar, Signal::Metrics, ID),
        (PROJECT, Region::FrPar, Signal::Logs, PROJECT),
    ] {
        let mut host = [0; 128];
        let configured = valid(Source::custom(
            valid(ProjectId::new(project)),
            region,
            signal,
            valid(ResourceId::new(id)),
            &mut host,
        ));
        let mut audience = [0; 512];
        let credentials = owner(configured, &mut audience);
        let token = valid(credentials.snapshot(credentials.scope(), clock().0));
        for mode in MODES {
            let err = invalid(mode.run(&fixture, &token));
            assert_eq!(err.phase(), DeliveryPhase::NotSent);
            assert!(matches!(err.error(), Error::Credential(_)));
        }
        if project == PROJECT {
            assert_eq!(invalid(Client::new(configured, &fixture)), Error::Binding);
        }
    }
    let mut audience = [0; 512];
    let mut credentials = owner(request, &mut audience);
    let token = valid(credentials.snapshot(credentials.scope(), clock().0));
    let mut scratch = [0xff; 16];
    let late = || (CredentialTimestamp::from_seconds(100), clock().1);
    let failure = invalid(complete(fixture.call().execute_async(
        &token,
        late,
        &mut scratch,
    )));
    assert!(matches!(failure.error(), Error::Credential(_)));
    let now = late().0;
    let mut replacement = *b"another-fixture";
    valid(credentials.rotate(
        valid(ProductToken::from_mut_bytes(&mut replacement)),
        Some(valid(CredentialLifetime::from_expires_in(now, 60, 2))),
        now,
    ));
    assert!(matches!(
        invalid(Mode::Local.run(&fixture, &token)).error(),
        Error::Credential(_)
    ));
    assert_eq!(fixture.sent.load(Ordering::Relaxed), 0);
    assert_eq!(scratch, [0; 16]);
}

#[cfg(any(feature = "blocking-rustls", feature = "async-rustls"))]
#[test]
fn native_clients_bind_the_source_without_dispatch() {
    use core::time::Duration;
    let timeouts = valid(RequestTimeouts::new(
        Duration::from_secs(30),
        Duration::from_secs(5),
    ));
    for signal in [Signal::Metrics, Signal::Logs, Signal::Traces] {
        let mut host = [0; 128];
        let source = source(signal, &mut host);
        #[cfg(feature = "blocking-rustls")]
        valid(Client::new(
            source,
            &valid(source.blocking_adapter(timeouts)),
        ));
        #[cfg(feature = "async-rustls")]
        valid(Client::new(source, &valid(source.async_adapter(timeouts))));
    }
}
