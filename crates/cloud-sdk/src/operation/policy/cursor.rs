use core::fmt;

use super::{CheckedResponse, CheckedResponseGuard};

impl<'body> CheckedResponse<'body> {
    /// Returns the transport-admitted response headers.
    #[must_use]
    pub const fn headers(&self) -> &crate::transport::ResponseHeaders<'body> {
        self.headers
    }
}

impl fmt::Debug for CheckedResponse<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CheckedResponse")
            .field("status", &self.status())
            .field("body_len", &self.body().len())
            .field("body", &"[redacted]")
            .field("content_type", &self.content_type())
            .field("rate_limit", &self.rate_limit())
            .field("request_id", &"[redacted]")
            .finish()
    }
}

impl CheckedResponseGuard<'_> {
    /// Inspects the operation's retained response headers without handing
    /// out the response owner. Request IDs have already been separated under
    /// the request-ID policy. For a joint body and header view, use
    /// [`Self::with_borrowed`] and [`CheckedResponse::headers`].
    ///
    /// ```compile_fail
    /// use cloud_sdk::operation::CheckedResponseGuard;
    /// fn leak<'a>(guard: &'a CheckedResponseGuard<'_>) -> Option<&'a [u8]> {
    ///     guard.with_headers(|headers| headers.get("link").map(|h| h.value()))
    /// }
    /// ```
    pub fn with_headers<R>(
        &self,
        inspect: impl for<'a> FnOnce(&'a crate::transport::ResponseHeaders<'a>) -> R,
    ) -> R {
        inspect(self.response_headers())
    }

    pub(crate) const fn response_headers(&self) -> &crate::transport::ResponseHeaders<'_> {
        self.writer.headers()
    }
}
