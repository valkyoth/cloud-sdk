use super::{Error, Format, Operation, Signal, Source};
use crate::SCALEWAY_PROVIDER_ID;
use alloc::vec::Vec;
use cloud_sdk::{
    Method,
    operation::{
        ContentTypePolicy, CostIntent, OperationImpact, OperationMetadata, PreparedRequest,
        ProviderService, RequestBodySensitivity, RequestIdPolicy, RequestSemantics,
        ResponseBodyPolicy, ResponsePolicy, RetryEligibility,
    },
    transport::{
        HeaderName, MediaType, RawResponsePolicy, RequestHeader, RequestHeaders, RequestTarget,
        ResponseMediaPolicy, StatusCode, TransportRequest,
    },
};

pub(super) const RESPONSE_BYTES: usize = 16 * 1024;
const fn media(text: &'static str) -> MediaType<'static> {
    match MediaType::new(text) {
        Ok(value) => value,
        Err(_) => unreachable!(),
    }
}

const MEDIA: &[MediaType<'static>] = &[
    MediaType::JSON,
    media("application/x-protobuf"),
    MediaType::TEXT_PLAIN,
    media("application/octet-stream"),
];

pub(super) fn headers(format: Format) -> Result<Vec<RequestHeader<'static>>, Error> {
    let mut fields = Vec::new();
    fields.try_reserve_exact(4).map_err(|_| Error::Limit)?;
    let mut add = |name, value| -> Result<(), Error> {
        fields.push(RequestHeader::new(name, value).map_err(|_| Error::Policy)?);
        Ok(())
    };
    add("content-type", format.media_type())?;
    add("accept-encoding", "identity")?;
    if let Some(coding) = format.content_encoding() {
        add("content-encoding", coding)?;
    }
    if format == Format::RemoteWrite {
        add("x-prometheus-remote-write-version", "0.1.0")?;
    }
    Ok(fields)
}

pub(super) fn statuses(op: Operation) -> &'static [StatusCode] {
    match op {
        Operation::RemoteWrite => &[StatusCode::OK, StatusCode::ACCEPTED, StatusCode::NO_CONTENT],
        Operation::Otlp(Signal::Metrics | Signal::Traces) => &[StatusCode::OK],
        Operation::LokiPush => &[StatusCode::NO_CONTENT],
        Operation::Otlp(Signal::Logs) => &[StatusCode::OK, StatusCode::NO_CONTENT],
        Operation::Jaeger | Operation::Zipkin => &[StatusCode::ACCEPTED],
    }
}

pub(super) fn metadata() -> Result<OperationMetadata, Error> {
    OperationMetadata::new(
        OperationImpact::Mutation,
        RequestSemantics::NonIdempotent,
        RetryEligibility::Never,
        CostIntent::MayIncurCost,
        RequestIdPolicy::Discard,
    )
    .map_err(|_| Error::Policy)
}

pub(super) fn prepare<'a>(
    source: Source<'a>,
    op: Operation,
    fields: &'a [RequestHeader<'a>],
    audience: &'a mut [u8],
) -> Result<PreparedRequest<'a>, Error> {
    if op.signal() != source.signal() {
        return Err(Error::Binding);
    }
    let destination = source.destination();
    let service = ProviderService::new(
        SCALEWAY_PROVIDER_ID,
        destination.service(),
        destination.policy(),
    );
    let policy = destination
        .authentication(audience)
        .map_err(|_| Error::Binding)?
        .policy();
    let bound = destination
        .bind(RequestTarget::new(op.path()).map_err(|_| Error::Policy)?)
        .map_err(|_| Error::Binding)?;
    let wire = TransportRequest::new(Method::Post, bound.target())
        .with_headers(RequestHeaders::new(fields).map_err(|_| Error::Policy)?);
    let response = ResponsePolicy::new(
        statuses(op),
        ContentTypePolicy::Optional(MEDIA),
        ResponseBodyPolicy::Optional,
        RESPONSE_BYTES,
    )
    .map_err(|_| Error::Policy)?;
    let header = |key| HeaderName::new(key).map_err(|_| Error::Policy);
    let raw = RawResponsePolicy::new(
        RESPONSE_BYTES,
        RESPONSE_BYTES,
        ResponseMediaPolicy::Optional(MEDIA),
        ResponseMediaPolicy::Optional(MEDIA),
        &[
            header("content-type")?,
            header("content-length")?,
            header("content-encoding")?,
            header("retry-after")?,
            header("location")?,
            header("content-range")?,
        ],
        2,
    )
    .map_err(|_| Error::Policy)?;
    PreparedRequest::new(
        wire,
        service,
        metadata()?,
        response,
        policy,
        raw,
        RequestBodySensitivity::Sensitive,
    )
    .map(|r| r.with_operation_id(op.id()))
    .map_err(|_| Error::Policy)
}
