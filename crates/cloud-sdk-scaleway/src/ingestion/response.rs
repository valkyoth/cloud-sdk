use super::{
    Batch, Encoding, Error, Failure, Format, Operation, Rejection, Signal, Source, json, proto,
    request::{RESPONSE_BYTES, statuses},
};
use crate::{
    progress::{RateHeaders, RateMetadata},
    wire::json::decode,
};
use cloud_sdk::{
    operation::{CheckedResponse, PreparedRequest},
    rate_limit::{RetryAfter, WallClockTimestamp},
    transport::{ResponseBuffer, StatusCode},
};

/// A server's acknowledgment, not proof of durable storage or deduplication.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Acceptance {
    /// Empty backend acknowledgment without per-item information.
    Acknowledged,
    /// OTLP success with no reported rejections.
    Complete,
    /// OTLP warning. The potentially sensitive message is discarded.
    Warning,
    /// OTLP reported rejected records. Never replay the original batch.
    Partial {
        /// Rejected spans, data points or log records. May equal the entire batch.
        rejected: usize,
    },
}

/// Receipt for one transfer. Inspect acceptance even for HTTP 200.
#[must_use]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Receipt {
    /// Operation selected by the submitted format.
    pub operation: Operation,
    /// Final HTTP status validated against that operation.
    pub status: StatusCode,
    /// Number of submitted records, not the number stored.
    pub submitted: usize,
    /// Interpretation of this backend's acknowledgment.
    pub acceptance: Acceptance,
}

fn rejection(status: StatusCode, retry_after: Option<RetryAfter>) -> Error {
    let reason = match status.get() {
        260 => Rejection::Blocked,
        300..=399 => Rejection::Redirect,
        400 | 422 => Rejection::Invalid,
        401 => Rejection::Unauthenticated,
        403 => Rejection::Forbidden,
        404 => Rejection::NotFound,
        413 => Rejection::TooLarge,
        415 => Rejection::Unsupported,
        429 => Rejection::Quota,
        408 | 500..=599 => Rejection::Unavailable,
        _ => Rejection::Other,
    };
    Error::Rejected {
        reason,
        retry_after,
    }
}

pub(super) fn transport<E>(failure: cloud_sdk::transport::TransportFailure<E>) -> Failure {
    let status = failure.observed_status();
    failure.map(|_| match status {
        Some(s) if s.is_error() || (260..400).contains(&s.get()) => rejection(s, None),
        _ => Error::Transport,
    })
}

pub(super) fn admit(
    source: Source<'_>,
    batch: &Batch,
    prepared: PreparedRequest<'_>,
    mut buffer: ResponseBuffer<'_>,
    wall: WallClockTimestamp,
    complete: bool,
) -> Result<Receipt, Failure> {
    let status = buffer
        .with_response(|r| r.status())
        .map_err(|_| Failure::possibly_sent(Error::Transport))?;
    let failed = |e| Failure::response_started_with_status(status, e);
    let operation = batch.format().operation();
    prepared
        .apply_response_metadata_policy(&mut buffer)
        .map_err(|_| failed(Error::Acknowledgment))?;
    if status.get() == 260 || !status.is_success() {
        let delay = buffer
            .with_response(|r| {
                RateMetadata::from_headers(
                    source.rate_scope(),
                    RateHeaders::RetryAfterOnly,
                    r.headers(),
                    wall,
                )
                .ok()
                .and_then(|rate| rate.retry_after())
            })
            .map_err(|_| failed(Error::Transport))?;
        return Err(failed(rejection(status, delay)));
    }
    if !complete || !statuses(operation).contains(&status) {
        return Err(failed(Error::Acknowledgment));
    }
    let checked = prepared
        .validate_response(buffer)
        .map_err(|_| failed(Error::Acknowledgment))?;
    let acceptance = checked
        .decode_owned(|r| acknowledge(batch, r))
        .map_err(|_| failed(Error::Acknowledgment))?;
    Ok(Receipt {
        operation,
        status,
        submitted: batch.items(),
        acceptance,
    })
}

fn acknowledge(batch: &Batch, response: CheckedResponse<'_>) -> Result<Acceptance, Error> {
    let body = response.body();
    let headers = response.headers();
    let status = response.status();
    if headers.get("location").is_some()
        || headers.get("content-range").is_some()
        || headers
            .get("content-encoding")
            .is_some_and(|h| !h.value().eq_ignore_ascii_case(b"identity"))
    {
        return Err(Error::Acknowledgment);
    }
    if let Some(size) = headers.get("content-length") {
        let s = core::str::from_utf8(size.value()).map_err(|_| Error::Acknowledgment)?;
        if status == StatusCode::NO_CONTENT
            || !s.bytes().all(|b| b.is_ascii_digit())
            || s.parse::<usize>() != Ok(body.len())
        {
            return Err(Error::Acknowledgment);
        }
    }
    // PRW 1.x reserves response bodies for future use. Ignore their content
    // after the normal media, size and framing checks.
    if batch.format() == Format::RemoteWrite && status != StatusCode::NO_CONTENT {
        return Ok(Acceptance::Acknowledged);
    }
    let Format::Otlp(signal, encoding, _) = batch.format() else {
        return empty(body);
    };
    let media = response
        .content_type()
        .map(|ct| ct.as_content_type().essence());
    if let Some(media) = media
        && !media.eq_ignore_ascii_case(batch.format().media_type())
    {
        return Err(Error::Acknowledgment);
    }
    // Loki v3.5 returns 204. Mimir 2.16 can return an empty 200 without
    // serializing an ExportResponse even for JSON.
    if status == StatusCode::NO_CONTENT
        || (signal == Signal::Metrics && body.is_empty() && media.is_none())
    {
        return empty(body);
    }
    if media.is_none() {
        return Err(Error::Acknowledgment);
    }
    let (n, warning) = match encoding {
        Encoding::Json => json_ack(signal, body)?,
        Encoding::Protobuf => protobuf_ack(body)?,
    };
    let rejected = usize::try_from(n).map_err(|_| Error::Acknowledgment)?;
    if rejected > batch.items() {
        return Err(Error::Acknowledgment);
    }
    Ok(match (rejected, warning) {
        (0, false) => Acceptance::Complete,
        (0, true) => Acceptance::Warning,
        _ => Acceptance::Partial { rejected },
    })
}

fn empty(body: &[u8]) -> Result<Acceptance, Error> {
    body.is_empty()
        .then_some(Acceptance::Acknowledged)
        .ok_or(Error::Acknowledgment)
}

fn json_ack(signal: Signal, input: &[u8]) -> Result<(u64, bool), Error> {
    let root = decode(input, RESPONSE_BYTES)?;
    json::keys(&root, &["partialSuccess"])?;
    let Some(partial) = root.get("partialSuccess")? else {
        return Ok((0, false));
    };
    let field = match signal {
        Signal::Metrics => "rejectedDataPoints",
        Signal::Logs => "rejectedLogRecords",
        Signal::Traces => "rejectedSpans",
    };
    json::keys(partial, &[field, "errorMessage"])?;
    let rejected = partial
        .get(field)?
        .map(json::unsigned)
        .transpose()?
        .unwrap_or(0);
    let warning = partial
        .get("errorMessage")?
        .map(|v| v.with_text(|s| !s.is_empty()))
        .transpose()?
        .unwrap_or(false);
    Ok((rejected, warning))
}

fn protobuf_ack(input: &[u8]) -> Result<(u64, bool), Error> {
    let (mut n, mut message) = (0, false);
    proto::fields(input, &[], |tag, v| {
        if tag != 1 {
            return Err(Error::Acknowledgment);
        }
        proto::fields(v.bytes()?, &[], |key, f| {
            match key {
                1 => n = f.int()?,
                2 => message = !f.text()?.is_empty(),
                _ => return Err(Error::Acknowledgment),
            }
            Ok(())
        })
    })?;
    Ok((n, message))
}
