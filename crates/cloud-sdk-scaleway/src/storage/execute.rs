use cloud_sdk::{
    authentication::UnixTime,
    operation::{CostPermit, PermitTimestamp, PreparedRequest},
    transport::{
        AsyncAuthorizedRawHttpExecutor, BlockingAuthorizedRawHttpExecutor, BoundTransport,
        HeaderValue, LocalAuthorizedRawHttpExecutor, MediaType, RequestHeader, RequestHeaders,
        ResponseBuffer, TransportRequest, drive_async_authorized_raw, drive_async_raw,
        drive_local_authorized_raw, drive_local_raw,
    },
};

use super::{Action, Approved, Error, Reply, Result, request::Data, text::reserve};
use crate::signing::{SignedRequest, SigningCredentials, sign};

/// Authentication choice for exactly one dispatch.
#[derive(Clone, Copy)]
pub enum Access<'a> {
    /// Previously scoped credential and caller-provided UTC signing time.
    Signed(&'a SigningCredentials<'a>, UnixTime),
    /// No credentials. Only the CORS preflight action permits this mode.
    Anonymous(UnixTime),
}

impl Access<'_> {
    pub(super) fn now(self) -> PermitTimestamp {
        let (Self::Signed(_, now) | Self::Anonymous(now)) = self;
        PermitTimestamp::from_seconds(now.as_seconds())
    }
}

/// Caller-owned response scratch. Both slices are cleared at entry and drop.
pub struct Scratch<'a> {
    /// Maximum needed length is reported by the prepared request.
    pub body: &'a mut [u8],
    /// Use cloud_sdk::transport::MAX_RESPONSE_HEADER_BYTES for all admitted headers.
    pub headers: &'a mut [u8],
}

impl<'a> Scratch<'a> {
    pub(super) fn open(self, limit: usize) -> ResponseBuffer<'a> {
        ResponseBuffer::new(self.body, limit, self.headers)
    }
}

pub(super) fn xml_media() -> Result<[MediaType<'static>; 2]> {
    Ok([
        MediaType::new("application/xml").map_err(|_| Error::Input)?,
        MediaType::new("text/xml").map_err(|_| Error::Input)?,
    ])
}

struct Dispatch<'a> {
    prepared: PreparedRequest<'a>,
    signed: Option<(SignedRequest<'a>, UnixTime)>,
}

impl<'a> Dispatch<'a> {
    fn bind(
        data: &'a Data<'_>,
        executor: &(impl BoundTransport + ?Sized),
        access: Access<'_>,
        headers: &'a [RequestHeader<'a>],
        errors: &'a [MediaType<'a>],
    ) -> Result<Self> {
        data.client
            .destination
            .verify_transport(executor)
            .map_err(|_| Error::Scope)?;
        let prepared = data.snapshot(headers, errors)?;
        let signed = match (data.action, access) {
            (Action::OptionsObject, Access::Anonymous(_)) => None,
            (Action::OptionsObject, _) | (_, Access::Anonymous(_)) => return Err(Error::Signing),
            (_, Access::Signed(credential, time)) => {
                let signed = sign(prepared, credential, time).map_err(|_| Error::Signing)?;
                Some((signed, time))
            }
        };
        Ok(Self { prepared, signed })
    }

    fn wire<'r>(
        &'r self,
        data: &Data<'_>,
        entries: &'r mut alloc::vec::Vec<RequestHeader<'r>>,
    ) -> Result<(TransportRequest<'r>, Option<HeaderValue<'r>>)> {
        let Some((signed, time)) = &self.signed else {
            return Ok((self.prepared.transport_request(), None));
        };
        let (head, body) = signed
            .open(data.client.endpoint(), *time)
            .map_err(|_| Error::Signing)?;
        let (request, auth) = handoff(head, body, None, entries)?;
        Ok((request, Some(auth)))
    }
}

pub(super) fn handoff<'a>(
    head: crate::signing::WireHead<'a>,
    body: &'a [u8],
    encoded: Option<u64>,
    entries: &'a mut alloc::vec::Vec<RequestHeader<'a>>,
) -> Result<(TransportRequest<'a>, HeaderValue<'a>)> {
    let mut authorization = None;
    let mut length = None;
    for header in head.headers() {
        match header.name() {
            "host" if header.value() == head.endpoint().host() => {}
            "content-length" => {
                length = Some(header.value().parse::<u64>().map_err(|_| Error::Signing)?)
            }
            "authorization" => {
                authorization = Some(HeaderValue::new(header.value()).map_err(|_| Error::Signing)?);
            }
            name => entries
                .push(RequestHeader::sensitive(name, header.value()).map_err(|_| Error::Signing)?),
        }
    }
    let request = TransportRequest::new(head.method(), head.target())
        .with_body(body)
        .with_headers(RequestHeaders::new(entries).map_err(|_| Error::Signing)?);
    if length != encoded {
        return Err(Error::Signing);
    }
    Ok((request, authorization.ok_or(Error::Signing)?))
}

// Keep the signed storage alive across the transport await. Every mode
// shares the same preflight, handoff construction and post-commit validation.
macro_rules! dispatch {
    ($this:ident, $executor:ident, $access:ident, $scratch:ident,
        |$expected:ident, $auth:ident, $wire:ident, $policy:ident, $writer:ident| $send:expr) => {{
        let operation = &$this.0;
        let mut response = $scratch;
        let entries = operation.data.entries()?;
        let errors = xml_media()?;
        let dispatch = Dispatch::bind(&operation.data, $executor, $access, &entries, &errors)?;
        let mut outgoing = reserve(cloud_sdk::transport::MAX_REQUEST_HEADERS)?;
        let ($wire, $auth) = dispatch.wire(&operation.data, &mut outgoing)?;
        let $policy = dispatch.prepared.raw_response_policy();
        let $expected = operation.storage().endpoint();
        let $writer = response.writer();
        if $writer.body_capacity() < operation.response_capacity() {
            return Err(Error::Limit);
        }
        let mut digest = [0; 32];
        let fingerprint = $this.fingerprint(dispatch.prepared, &mut digest, b"s3:buffered")?;
        let now = $access.now();
        let mut permit = CostPermit::new(fingerprint.subject(), now).map_err(|_| Error::Consent)?;
        let attempt = permit.begin(now).map_err(|_| Error::Consent)?;
        let result = $send
            .map_err(|_| Error::DeliveryUnknown)
            .and_then(|()| operation.finish($policy, &response));
        if result.is_ok() {
            attempt.complete_applied();
        } else {
            attempt.complete(cloud_sdk::transport::DeliveryPhase::PossiblySent);
        }
        result
    }};
}

impl<T> Approved<'_, T> {
    /// Sign, send once and decode on a blocking executor.
    pub fn execute_blocking(
        self,
        executor: &(impl BlockingAuthorizedRawHttpExecutor + ?Sized),
        access: Access<'_>,
        scratch: Scratch<'_>,
    ) -> Result<Reply<T>> {
        let scratch = scratch.open(self.0.response_capacity());
        dispatch!(
            self,
            executor,
            access,
            scratch,
            |expected, auth, wire, policy, writer| match auth {
                Some(value) => executor.execute_authorized(expected, value, wire, policy, writer),
                None => executor.execute(wire, policy, writer),
            }
        )
    }

    /// Send-async dispatch. Cancellation after handoff leaves delivery uncertain.
    pub fn execute_async(
        self,
        executor: &(impl AsyncAuthorizedRawHttpExecutor + Sync + ?Sized),
        access: Access<'_>,
        scratch: Scratch<'_>,
    ) -> impl core::future::Future<Output = Result<Reply<T>>> + Send
    where
        T: Send + Sync,
    {
        let scratch = scratch.open(self.0.response_capacity());
        async move {
            dispatch!(
                self,
                executor,
                access,
                scratch,
                |expected, auth, wire, policy, writer| match auth {
                    Some(value) =>
                        drive_async_authorized_raw(executor, expected, value, wire, policy, writer)
                            .await,
                    None => drive_async_raw(executor, wire, policy, writer).await,
                }
            )
        }
    }

    /// Local-async equivalent, without a Send requirement on the executor.
    pub fn execute_local_async(
        self,
        executor: &(impl LocalAuthorizedRawHttpExecutor + ?Sized),
        access: Access<'_>,
        scratch: Scratch<'_>,
    ) -> impl core::future::Future<Output = Result<Reply<T>>> {
        let scratch = scratch.open(self.0.response_capacity());
        async move {
            dispatch!(
                self,
                executor,
                access,
                scratch,
                |expected, auth, wire, policy, writer| match auth {
                    Some(value) =>
                        drive_local_authorized_raw(executor, expected, value, wire, policy, writer)
                            .await,
                    None => drive_local_raw(executor, wire, policy, writer).await,
                }
            )
        }
    }
}
