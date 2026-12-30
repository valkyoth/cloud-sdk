use cloud_sdk::{
    authentication::UnixTime,
    operation::{CostPermit, PermitTimestamp, PreparedRequest},
    transport::{
        AsyncAuthorizedRawHttpExecutor, AsyncExecutionError, BlockingAuthorizedRawHttpExecutor,
        BoundTransport, DeliveryClassified, DeliveryPhase, HeaderValue,
        LocalAuthorizedRawHttpExecutor, MediaType, RequestHeader, RequestHeaders, ResponseBuffer,
        StatusCode, TransportRequest, drive_async_authorized_raw, drive_async_raw,
        drive_local_authorized_raw, drive_local_raw,
    },
};

use super::{Action, Approved, Error, Reply, Result, request::Data, text::reserve};
use crate::{
    credentials::{AccessKeyPair, CredentialDispatch},
    signing::SignedRequest,
    storage::SigningSnapshot,
};

/// Authentication choice for exactly one dispatch.
#[derive(Clone, Copy)]
pub enum Access<'a> {
    /// An independently scoped generation and simultaneous clock observations.
    Signed(SigningSnapshot<'a>),
    /// No credentials. Only the CORS preflight action permits this mode.
    Anonymous(&'a (dyn cloud_sdk::operation::PermitClock + Sync)),
}

impl Access<'_> {
    pub(super) fn now(self) -> PermitTimestamp {
        match self {
            Self::Signed(snapshot) => snapshot.clock.now(),
            Self::Anonymous(clock) => clock.now(),
        }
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
    pub(super) fn open(self, limit: usize) -> Result<ResponseBuffer<'a>> {
        let fits = self.body.len() >= limit
            && self.headers.len() >= cloud_sdk::transport::MAX_RESPONSE_HEADER_BYTES;
        // Even a rejected buffer must be cleared in full.
        let buffer = ResponseBuffer::new(self.body, limit, self.headers);
        if fits { Ok(buffer) } else { Err(Error::Limit) }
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
    signed: Option<SignedRequest<'a>>,
}

// Before handoff, failures are provably local. Take the reservation only at
// the actual send so uncertain delivery invalidates this generation on drop.
struct Local<'a>(Option<CredentialDispatch<'a, AccessKeyPair>>);

impl Drop for Local<'_> {
    fn drop(&mut self) {
        if let Some(lease) = self.0.take() {
            lease.complete();
        }
    }
}

impl<'a> Dispatch<'a> {
    fn bind<'c>(
        data: &'a Data<'_>,
        executor: &(impl BoundTransport + ?Sized),
        access: Access<'c>,
        prepared: PreparedRequest<'a>,
    ) -> Result<(Self, Local<'c>)> {
        data.client
            .destination
            .verify_transport(executor)
            .map_err(|_| Error::Scope)?;
        let mut local = Local(None);
        let signed = match (data.action, access) {
            (Action::OptionsObject, Access::Anonymous(_)) => None,
            (Action::OptionsObject, _) | (_, Access::Anonymous(_)) => return Err(Error::Signing),
            (_, Access::Signed(access)) => {
                let observed = access.clock.credential_time();
                let now = UnixTime::from_seconds(access.clock.now().as_seconds());
                let lease = access
                    .credentials
                    .reserve_dispatch(data.client.credential_scope()?, observed)
                    .map_err(|_| Error::Signing)?;
                let signed = local
                    .0
                    .insert(lease)
                    .sign(prepared, observed, now)
                    .map_err(|_| Error::Signing)?;
                Some(signed)
            }
        };
        Ok((Self { prepared, signed }, local))
    }

    fn wire<'r>(
        &'r self,
        data: &Data<'_>,
        now: PermitTimestamp,
        entries: &'r mut alloc::vec::Vec<RequestHeader<'r>>,
    ) -> Result<(TransportRequest<'r>, Option<HeaderValue<'r>>)> {
        let Some(signed) = &self.signed else {
            return Ok((self.prepared.transport_request(), None));
        };
        let (head, body) = signed
            .open(
                data.client.endpoint(),
                UnixTime::from_seconds(now.as_seconds()),
            )
            .map_err(|_| Error::Signing)?;
        let (request, auth) = handoff(head, body, entries)?;
        Ok((request, Some(auth)))
    }
}

fn handoff<'a>(
    head: crate::signing::WireHead<'a>,
    body: &'a [u8],
    entries: &'a mut alloc::vec::Vec<RequestHeader<'a>>,
) -> Result<(TransportRequest<'a>, HeaderValue<'a>)> {
    let mut authorization = None;
    for header in head.headers() {
        match header.name() {
            "host" if header.value() == head.endpoint().host() => {}
            "host" | "content-length" => return Err(Error::Signing),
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
    Ok((request, authorization.ok_or(Error::Signing)?))
}

fn failed(error: impl DeliveryClassified) -> (DeliveryPhase, Option<StatusCode>) {
    (error.delivery_phase(), error.observed_status())
}

fn async_failed(
    error: AsyncExecutionError<impl DeliveryClassified>,
) -> (DeliveryPhase, Option<StatusCode>) {
    match error {
        AsyncExecutionError::Transport(error) => failed(error),
        AsyncExecutionError::Response(_) => (DeliveryPhase::PossiblySent, None),
    }
}

fn settle(
    lease: CredentialDispatch<'_, AccessKeyPair>,
    phase: DeliveryPhase,
    status: Option<StatusCode>,
) -> Result<()> {
    match (phase, status.map(StatusCode::get)) {
        (_, Some(401 | 403)) => lease.reject().map_err(|_| Error::Signing)?,
        (DeliveryPhase::NotSent, _) | (_, Some(200..)) => lease.complete(),
        // Dropping an unclassified lease rejects the generation.
        _ => return Err(Error::DeliveryUnknown),
    }
    Ok(())
}

// Keep the signed storage alive across the transport await. Every mode
// shares the same preflight, handoff construction and post-commit validation.
macro_rules! dispatch {
    ($this:ident, $executor:ident, $access:ident, $scratch:ident,
        |$expected:ident, $auth:ident, $wire:ident, $policy:ident, $writer:ident| $send:expr) => {{
        let operation = &$this.0;
        let mut response = $scratch?;
        let entries = operation.data.entries()?;
        let errors = xml_media()?;
        let prepared = operation.data.snapshot(&entries, &errors)?;
        let mut outgoing = reserve(cloud_sdk::transport::MAX_REQUEST_HEADERS)?;
        let $policy = prepared.raw_response_policy();
        let $expected = operation.storage().endpoint();
        let $writer = response.writer();
        let mut digest = [0; 32];
        let context = $this.context("buffered")?;
        let fingerprint = $this.fingerprint(prepared, &mut digest, &context)?;
        let now = $access.now();
        let mut permit = CostPermit::new(fingerprint.subject(), now).map_err(|_| Error::Consent)?;
        let (dispatch, mut local) = Dispatch::bind(&operation.data, $executor, $access, prepared)?;
        let send_time = $access.now();
        let ($wire, $auth) = dispatch.wire(&operation.data, send_time, &mut outgoing)?;
        let attempt = permit.begin(send_time).map_err(|_| Error::Consent)?;
        let lease = local.0.take();
        if let Err((phase, status)) = $send {
            attempt.complete(phase);
            if let Some(lease) = lease {
                settle(lease, phase, status)?;
            }
            return Err(Error::transport(phase, status));
        }
        if let Some(lease) = lease {
            let status = response.with_response(|r| r.status()).ok();
            settle(lease, DeliveryPhase::ResponseStarted, status)?;
        }
        let result = operation.finish($policy, &response);
        if result.is_ok() {
            attempt.complete_applied();
        } else {
            attempt.complete(DeliveryPhase::PossiblySent);
        }
        result
    }};
}

impl<T> Approved<'_, T> {
    /// Sign, send once and decode on a blocking executor.
    pub fn execute_blocking(
        self,
        executor: &(impl BlockingAuthorizedRawHttpExecutor<Error: DeliveryClassified> + ?Sized),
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
            .map_err(failed)
        )
    }

    /// Send-async dispatch. Cancellation after handoff leaves delivery uncertain.
    pub fn execute_async(
        self,
        executor: &(impl AsyncAuthorizedRawHttpExecutor<Error: DeliveryClassified> + Sync + ?Sized),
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
                .map_err(async_failed)
            )
        }
    }

    /// Local-async equivalent, without a Send requirement on the executor.
    pub fn execute_local_async(
        self,
        executor: &(impl LocalAuthorizedRawHttpExecutor<Error: DeliveryClassified> + ?Sized),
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
                .map_err(async_failed)
            )
        }
    }
}
