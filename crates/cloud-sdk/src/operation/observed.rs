//! Opt-in observation of committed provider errors during checked execution.

use core::future::Future;

use cloud_sdk_sanitization::sanitize_bytes;

use super::{CheckedResponseGuard, PreparedExecutionError, PreparedRequest};
use crate::Method;
use crate::authentication::{
    AsyncAuthenticatedTransport, BlockingAuthenticatedTransport, LocalAsyncAuthenticatedTransport,
};
use crate::transport::{
    BoundTransport, RawResponsePolicy, ResponseBuffer, ResponseMediaPolicy, TransportResponse,
};

impl<'request> PreparedRequest<'request> {
    /// Executes one permitted direct read, lending a committed 4xx/5xx to
    /// `observe` only after raw policy and request-ID checks. Capture an owned
    /// decoder result in the callback. A provider error **always** returns
    /// [`PreparedExecutionError::UnexpectedStatus`], even if observed.
    ///
    /// No callback for a transport failure, an invalid error response, a
    /// redirect, an informational response or any 2xx. Retain `content-type`
    /// in the raw policy if the decoder requires media evidence.
    ///
    /// The callback cannot return a borrow of the failed response:
    ///
    /// ```compile_fail,E0521
    /// use cloud_sdk::authentication::BlockingAuthenticatedTransport;
    /// use cloud_sdk::operation::PreparedRequest;
    /// use cloud_sdk::transport::BoundTransport;
    /// fn leak<'a, T: BlockingAuthenticatedTransport + BoundTransport>(
    ///     request: PreparedRequest<'_>, transport: &T,
    ///     body: &'a mut [u8], headers: &'a mut [u8],
    /// ) -> Option<&'a [u8]> {
    ///     let mut escaped = None;
    ///     let _ = request.execute_blocking_observed(transport, body, headers, |view| {
    ///         escaped = Some(view.body());
    ///     });
    ///     escaped
    /// }
    /// ```
    pub fn execute_blocking_observed<'buffer, T>(
        self,
        transport: &T,
        body: &'buffer mut [u8],
        headers: &'buffer mut [u8],
        observe: impl for<'r> FnOnce(TransportResponse<'r, 'buffer>),
    ) -> Result<CheckedResponseGuard<'buffer>, PreparedExecutionError<T::Error>>
    where
        T: BlockingAuthenticatedTransport + BoundTransport,
    {
        let response = self.send_blocking(transport, body, headers)?;
        self.validate_observed_response(response, observe)
    }

    /// Send-async equivalent of [`Self::execute_blocking_observed`]. The
    /// synchronous observer runs only after successful transport completion.
    pub fn execute_async_observed<'t, 'buffer, T>(
        &'t self,
        transport: &'t T,
        body: &'buffer mut [u8],
        headers: &'buffer mut [u8],
        observe: impl for<'r> FnOnce(TransportResponse<'r, 'buffer>) + Send + 't,
    ) -> impl Future<
        Output = Result<CheckedResponseGuard<'buffer>, PreparedExecutionError<T::Error>>,
    > + Send
    + 't
    where
        T: AsyncAuthenticatedTransport + BoundTransport + Sync,
        'request: 't,
        'buffer: 't,
    {
        sanitize_bytes(body);
        sanitize_bytes(headers);
        async move {
            let response = self.send_async(transport, body, headers).await?;
            self.validate_observed_response(response, observe)
        }
    }

    /// Local-async equivalent of [`Self::execute_blocking_observed`]. Neither
    /// the transport nor its observer needs to cross a thread boundary.
    pub fn execute_local_async_observed<'t, 'buffer, T>(
        &'t self,
        transport: &'t T,
        body: &'buffer mut [u8],
        headers: &'buffer mut [u8],
        observe: impl for<'r> FnOnce(TransportResponse<'r, 'buffer>) + 't,
    ) -> impl Future<Output = Result<CheckedResponseGuard<'buffer>, PreparedExecutionError<T::Error>>> + 't
    where
        T: LocalAsyncAuthenticatedTransport + BoundTransport,
        'request: 't,
        'buffer: 't,
    {
        sanitize_bytes(body);
        sanitize_bytes(headers);
        async move {
            let response = self.send_local_async(transport, body, headers).await?;
            self.validate_observed_response(response, observe)
        }
    }

    pub(super) fn validate_observed_response<'buffer, E>(
        &self,
        mut response: ResponseBuffer<'buffer>,
        observe: impl for<'r> FnOnce(TransportResponse<'r, 'buffer>),
    ) -> Result<CheckedResponseGuard<'buffer>, PreparedExecutionError<E>> {
        let status = response
            .response()
            .map_err(PreparedExecutionError::ResponseWriter)?
            .status();
        if !status.is_error() {
            return self.validate_executed_response(response);
        }
        // A missing or malformed piece of evidence must not turn a committed
        // failure into either a successful dispatch or a different delivery phase.
        if self.apply_response_metadata_policy(&mut response).is_ok() {
            let view = response
                .response()
                .map_err(PreparedExecutionError::ResponseWriter)?;
            if admits_error(
                self.transport_request().method(),
                &self.raw_response_policy(),
                view,
            ) {
                observe(view);
            }
        }
        Err(PreparedExecutionError::UnexpectedStatus(status))
    }
}

// ResponseBuffer admits the larger of the two status-class limits. Enforce
// the narrower error contract again before lending any provider evidence.
fn admits_error(
    method: Method,
    policy: &RawResponsePolicy<'_>,
    view: TransportResponse<'_, '_>,
) -> bool {
    if view.body().len() > policy.body_limit(view.status())
        || method == Method::Head && !view.body().is_empty()
        || view
            .headers()
            .iter()
            .any(|header| !policy.admits_header(header.name()))
    {
        return false;
    }
    let Ok(actual) = view.content_type() else {
        return false;
    };
    match (policy.media_policy(view.status()), actual) {
        (ResponseMediaPolicy::Forbidden, None) => view.body().is_empty(),
        (ResponseMediaPolicy::Optional(_), None) => true,
        (
            ResponseMediaPolicy::Optional(types) | ResponseMediaPolicy::Required(types),
            Some(actual),
        ) => types.iter().any(|expected| actual.matches(*expected)),
        (ResponseMediaPolicy::Forbidden, Some(_)) | (ResponseMediaPolicy::Required(_), None) => {
            false
        }
    }
}

#[cfg(test)]
mod tests;
