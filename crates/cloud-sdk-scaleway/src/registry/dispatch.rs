use alloc::vec::Vec;
use core::fmt;

use cloud_sdk::{
    authentication::{AuthenticationScope, AuthenticationScopePolicy, MAX_SCOPE_VALUE_BYTES},
    operation::PreparedRequest,
    transport::{
        AsyncAuthorizedRawHttpExecutor, AsyncExecutionError, BlockingAuthorizedRawHttpExecutor,
        BoundTransport, DeliveryClassified, HeaderValue, LocalAuthorizedRawHttpExecutor,
        MAX_RESPONSE_HEADER_BYTES, RequestHeader, ResponseBuffer, drive_async_authorized_raw,
        drive_async_raw, drive_local_authorized_raw, drive_local_raw,
    },
};
use cloud_sdk_sanitization::SecretBuffer;

use super::{Call, Error, Failure, response};

/// One explicit access choice. No credentials are loaded, minted or refreshed.
pub struct Access<'a>(Option<(AuthenticationScope<'a>, SecretBuffer<'a>)>);

impl<'a> Access<'a> {
    /// Dispatch without an Authorization field, including for public pulls.
    #[must_use]
    pub const fn anonymous() -> Self {
        Self(None)
    }

    /// Take an already encoded registry login from a trusted credential
    /// adapter for this attempt only. The adapter owns expiry, rotation, scope
    /// at ingestion and the original secret. Never derive the supplied scope
    /// from a received URL, challenge or pending request. The staging buffer
    /// is wiped on drop, including cancellation before the first poll.
    #[must_use]
    pub const fn staged(scope: AuthenticationScope<'a>, field: SecretBuffer<'a>) -> Self {
        Self(Some((scope, field)))
    }

    pub(super) fn resolve(
        &self,
        policy: AuthenticationScopePolicy<'_>,
    ) -> Result<Option<HeaderValue<'_>>, Error> {
        let Some((scope, field)) = &self.0 else {
            return Ok(None);
        };
        policy.validate(*scope).map_err(|_| Error::Binding)?;
        let value = core::str::from_utf8(field.as_slice()).map_err(|_| Error::Binding)?;
        let header = HeaderValue::new(value).map_err(|_| Error::Binding)?;
        if let Some(basic) = value.strip_prefix("Basic ") {
            let mut storage = [0; cloud_sdk::transport::MAX_HEADER_VALUE_BYTES];
            let mut decoded = SecretBuffer::new(&mut storage);
            let n = base64_ng::STANDARD
                .decode_slice(basic.as_bytes(), decoded.as_mut_slice())
                .map_err(|_| Error::Binding)?;
            let password = decoded
                .as_slice()
                .get(..n)
                .and_then(|bytes| bytes.strip_prefix(b"nologin:"))
                .ok_or(Error::Binding)?;
            if password.is_empty() || !password.iter().all(u8::is_ascii_graphic) {
                return Err(Error::Binding);
            }
            return Ok(Some(header));
        }
        let token = value.strip_prefix("Bearer ").ok_or(Error::Binding)?;
        let unpadded = token.trim_end_matches('=');
        if unpadded.is_empty()
            || !unpadded
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-._~+/".contains(&b))
        {
            return Err(Error::Binding);
        }
        Ok(Some(header))
    }
}

impl fmt::Debug for Access<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Access([redacted])")
    }
}

fn failed<E: DeliveryClassified>(error: E) -> Failure {
    if let Some(status) = error.observed_status() {
        return Failure::response_started_with_status(status, Error::Transport);
    }
    use cloud_sdk::transport::DeliveryPhase;
    match error.delivery_phase() {
        DeliveryPhase::NotSent => Failure::not_sent(Error::Transport),
        DeliveryPhase::PossiblySent => Failure::possibly_sent(Error::Transport),
        DeliveryPhase::ResponseStarted => Failure::response_started(Error::Transport),
    }
}

fn async_failed<E: DeliveryClassified>(error: AsyncExecutionError<E>) -> Failure {
    match error {
        AsyncExecutionError::Transport(error) => failed(error),
        AsyncExecutionError::Response(_) => Failure::possibly_sent(Error::Transport),
    }
}

pub(super) struct Buffers {
    body: Vec<u8>,
    headers: Vec<u8>,
}

impl Buffers {
    pub fn new(prepared: PreparedRequest<'_>) -> Result<Self, Failure> {
        fn allocate(size: usize) -> Result<Vec<u8>, Failure> {
            let mut bytes = Vec::new();
            bytes
                .try_reserve_exact(size)
                .map_err(|_| Failure::not_sent(Error::Limit))?;
            bytes.resize(size, 0);
            Ok(bytes)
        }
        Ok(Self {
            body: allocate(prepared.raw_response_policy().max_body_bytes())?,
            headers: allocate(MAX_RESPONSE_HEADER_BYTES)?,
        })
    }

    pub fn response(&mut self) -> ResponseBuffer<'_> {
        let capacity = self.body.len();
        ResponseBuffer::new(&mut self.body, capacity, &mut self.headers)
    }
}

impl<T: BoundTransport + ?Sized, R> Call<'_, '_, T, R> {
    pub(super) fn prepare<'r>(
        &'r self,
        headers: &'r [RequestHeader<'r>],
        scratch: &'r mut [u8],
        access: &'r Access<'_>,
    ) -> Result<(PreparedRequest<'r>, Option<HeaderValue<'r>>), Failure> {
        self.plan
            .repo
            .destination()
            .verify_transport(self.transport)
            .map_err(|_| Failure::not_sent(Error::Binding))?;
        let prepared = self
            .plan
            .prepare(self.body, headers, scratch)
            .map_err(Failure::not_sent)?;
        let authorization = access
            .resolve(prepared.authentication_policy())
            .map_err(Failure::not_sent)?;
        Ok((prepared, authorization))
    }

    pub(super) fn finish(
        self,
        facts: response::Facts,
        checked: cloud_sdk::operation::CheckedResponseGuard<'_>,
    ) -> Result<R, Failure> {
        let status = checked.status();
        checked
            .decode_owned(|response| (self.decode)(self.plan, facts, response.body()))
            .map_err(|error| Failure::response_started_with_status(status, error))
    }

    /// Execute exactly once on a blocking adapter. No retry or challenge follow-up.
    pub fn execute_blocking(mut self, access: Access<'_>) -> Result<R, Failure>
    where
        T: BlockingAuthorizedRawHttpExecutor,
        T::Error: DeliveryClassified,
    {
        let mut scratch = [0; MAX_SCOPE_VALUE_BYTES];
        let approval = self.approval.take();
        let headers = self.plan.headers().map_err(Failure::not_sent)?;
        let (prepared, auth) = self.prepare(&headers, &mut scratch, &access)?;
        let mut buffers = Buffers::new(prepared)?;
        let mut response = buffers.response();
        let request = prepared.transport_request();
        let policy = prepared.raw_response_policy();
        self.authorize_cost(approval, prepared)?;
        match auth {
            Some(value) => self.transport.execute_authorized(
                self.plan.repo.destination().identity(),
                value,
                request,
                policy,
                response.writer(),
            ),
            None => self.transport.execute(request, policy, response.writer()),
        }
        .map_err(failed)?;
        let (facts, checked) = response::admit(&self.plan, prepared, response)?;
        self.finish(facts, checked)
    }

    /// Execute once on a Send-async adapter. Dropping a pending future may
    /// leave a remote mutation; local response storage is cleared on cancellation.
    #[allow(
        clippy::manual_async_fn,
        reason = "make Send explicit across borrowed result lifetimes"
    )]
    pub fn execute_async(
        mut self,
        access: Access<'_>,
    ) -> impl core::future::Future<Output = Result<R, Failure>> + Send
    where
        T: AsyncAuthorizedRawHttpExecutor + Sync,
        T::Error: DeliveryClassified,
        R: Send,
    {
        async move {
            let mut scratch = [0; MAX_SCOPE_VALUE_BYTES];
            let approval = self.approval.take();
            let headers = self.plan.headers().map_err(Failure::not_sent)?;
            let (prepared, auth) = self.prepare(&headers, &mut scratch, &access)?;
            let mut buffers = Buffers::new(prepared)?;
            let mut response = buffers.response();
            let request = prepared.transport_request();
            let policy = prepared.raw_response_policy();
            self.authorize_cost(approval, prepared)?;
            match auth {
                Some(value) => {
                    drive_async_authorized_raw(
                        self.transport,
                        self.plan.repo.destination().identity(),
                        value,
                        request,
                        policy,
                        response.writer(),
                    )
                    .await
                }
                None => drive_async_raw(self.transport, request, policy, response.writer()).await,
            }
            .map_err(async_failed)?;
            let (facts, checked) = response::admit(&self.plan, prepared, response)?;
            self.finish(facts, checked)
        }
    }

    /// Execute once on a local async adapter. Dropping a pending future may
    /// leave a remote mutation; local response storage is cleared on cancellation.
    pub async fn execute_local_async(mut self, access: Access<'_>) -> Result<R, Failure>
    where
        T: LocalAuthorizedRawHttpExecutor,
        T::Error: DeliveryClassified,
    {
        let mut scratch = [0; MAX_SCOPE_VALUE_BYTES];
        let approval = self.approval.take();
        let headers = self.plan.headers().map_err(Failure::not_sent)?;
        let (prepared, auth) = self.prepare(&headers, &mut scratch, &access)?;
        let mut buffers = Buffers::new(prepared)?;
        let mut response = buffers.response();
        let request = prepared.transport_request();
        let policy = prepared.raw_response_policy();
        self.authorize_cost(approval, prepared)?;
        match auth {
            Some(value) => {
                drive_local_authorized_raw(
                    self.transport,
                    self.plan.repo.destination().identity(),
                    value,
                    request,
                    policy,
                    response.writer(),
                )
                .await
            }
            None => drive_local_raw(self.transport, request, policy, response.writer()).await,
        }
        .map_err(async_failed)?;
        let (facts, checked) = response::admit(&self.plan, prepared, response)?;
        self.finish(facts, checked)
    }
}
