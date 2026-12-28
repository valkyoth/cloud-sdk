use super::{Deadline, Endpoint, Error, Grant, Limits, OPERATION, Observation, window::Window};
use cloud_sdk::{Method, operation::OperationId, transport::HeaderValue};
use core::future::Future;

/// Bound the full opening response head, including status line and delimiters.
pub const MAX_RESPONSE_HEAD_BYTES: usize = 16_384;

/// One in-flight message, including any reassembly. No prefetch during a callback.
pub const MAX_QUEUED_MESSAGES: usize = 1;

/// Independent binding for a connector and its actual verified socket.
/// Return `None` for any untrusted, unverified or nonconforming binding.
pub trait Origin {
    /// Exact configured origin before use, actual authenticated peer after upgrade.
    fn endpoint(&self) -> Option<Endpoint<'_>>;
}

/// A single authenticated opening. The target is sensitive. Do not retain it,
/// the header, or copies beyond this one upgrade. Never log either value.
#[must_use]
pub struct Upgrade<'a, C> {
    pub(super) endpoint: Endpoint<'a>,
    pub(super) target: &'a str,
    pub(super) limits: Limits,
    pub(super) header: HeaderValue<'a>,
    pub(super) clock: &'a C,
    pub(super) window: &'a Window,
    pub(super) handoff: &'a mut Option<Observation>,
    pub(super) generation: u32,
    pub(super) nonce: u64,
}

impl<'a, C: Fn() -> Observation> Upgrade<'a, C> {
    /// Operation-specific authorization, never a generic HTTP dispatch.
    #[must_use]
    pub const fn operation(&self) -> OperationId {
        OPERATION
    }
    /// Only GET is supported. No HTTP body.
    #[must_use]
    pub const fn method(&self) -> Method {
        Method::Get
    }
    /// Explicit permission checked against this source.
    #[must_use]
    pub const fn grant(&self) -> Grant {
        Grant::ReadLogs
    }
    /// Exact WSS origin and typed tenant.
    #[must_use]
    pub const fn endpoint(&self) -> Endpoint<'a> {
        self.endpoint
    }
    /// Sensitive canonical path and query. Preserve byte for byte.
    #[must_use]
    pub const fn target(&self) -> &'a str {
        self.target
    }
    /// Configure bounds before connecting: a peer may send immediately after
    /// the switch. Also enforce [MAX_QUEUED_MESSAGES] and [MAX_RESPONSE_HEAD_BYTES].
    #[must_use]
    pub const fn limits(&self) -> Limits {
        self.limits
    }
    /// Admitted credential generation.
    #[must_use]
    pub const fn generation(&self) -> u32 {
        self.generation
    }
    /// Spent session-local authorization nonce.
    #[must_use]
    pub const fn nonce(&self) -> u64 {
        self.nonce
    }
    /// Hard limits to enforce within the connector, including DNS and TLS.
    #[must_use]
    pub const fn deadline(&self) -> Deadline {
        self.window.deadline
    }

    /// After authenticating TLS and immediately before the single GET, set
    /// exactly one header using a scoped borrow. No fallback or reuse. A
    /// failure here must terminate the opening with no request transmitted.
    ///
    /// ```compile_fail
    /// use cloud_sdk::transport::HeaderValue;
    /// use cloud_sdk_scaleway::cockpit::{Observation, tail::*};
    /// fn leak<'a, C: Fn() -> Observation>(request: Upgrade<'a, C>, actual: Endpoint<'a>)
    ///     -> Result<HeaderValue<'a>, ConnectError>
    /// {
    ///     request.with_authorization(actual, |_, value| value)
    /// }
    /// ```
    pub fn with_authorization<T>(
        self,
        actual: Endpoint<'_>,
        add: impl FnOnce(&'static str, HeaderValue<'_>) -> T,
    ) -> Result<T, ConnectError> {
        if actual != self.endpoint {
            return Err(ConnectError::Origin);
        }
        let now = (self.clock)();
        self.window.check(now, true).map_err(|error| match error {
            Error::Cancelled => ConnectError::Cancelled,
            Error::Limit => ConnectError::Limit,
            _ => ConnectError::Deadline,
        })?;
        *self.handoff = Some(now);
        Ok(add("authorization", self.header))
    }
}

/// Opening failure. Never include response bodies, redirect locations or peer text.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ConnectError {
    /// Proven that no upgrade request bytes were sent.
    NotSent,
    /// Uncertain delivery or loss before the handshake could be verified.
    Uncertain,
    /// Final non-upgrade HTTP status, including 3xx. Never follow it.
    Status(u16),
    /// TLS, authority or source mismatch.
    Origin,
    /// Invalid upgrade proof, extension, protocol, header or response.
    Invalid,
    /// Hard opening bound expired.
    Deadline,
    /// Cancellation observed by adapter.
    Cancelled,
    /// Opening size limit exceeded.
    Limit,
}

/// Successful protocol switch evidence. Return only after a maintained
/// WebSocket implementation has verified the complete upgrade and peer.
pub struct Opened<S> {
    /// Actual status; only 101 is accepted.
    pub status: u16,
    /// Actual size of the checked HTTP response head, not WebSocket traffic.
    pub response_head_bytes: usize,
    /// Fresh single-use connection. Never pooled or shared.
    pub socket: S,
}

/// Mandatory cleanup on every exit. The underlying socket's own Drop must
/// also terminate partial handshakes or reads abandoned inside the adapter.
pub trait Socket: Origin {
    /// Synchronously stop, scrub pending buffers and release the connection.
    /// Must be nonblocking, infallible and must not reconnect or drain.
    fn abort(&mut self);
}

/// Remaining admission for one read. Apply before allocating or buffering.
/// At most one message in flight; no read-ahead or lossy queue.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Allowance {
    /// Hard absolute deadline, shared across every operation on this connection.
    pub deadline: Deadline,
    /// Remaining inbound bytes including frame headers and control traffic.
    pub wire_bytes: usize,
    /// Remaining physical frames including controls and continuations.
    pub frames: usize,
}

/// One completely checked WebSocket result. The SDK never parses wire framing.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Incoming {
    /// One reassembled text message in the prefix of the supplied buffer.
    Text(usize),
    /// One or more handled control frames without a complete message.
    Control,
    /// Verified normal peer close. EOF or abnormal close must be an error.
    Closed,
    /// Received binary data, never interpreted as JSON.
    Binary,
}

/// Exact, non-overlapping accounting since the previous read.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Packet {
    /// Logical application outcome.
    pub incoming: Incoming,
    /// Actual inbound WebSocket bytes, including framing and control payloads.
    pub wire_bytes: usize,
    /// Actual inbound physical frames.
    pub frames: usize,
}

/// Socket failures must not contain log messages or close reasons.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReadError {
    /// EOF, abnormal close or underlying transport failure.
    Transport,
    /// Invalid framing, message encoding or protocol.
    Protocol,
    /// Bounds would be exceeded. Do not truncate.
    Limit,
    /// Overflow, skipped message or any local loss.
    Loss,
    /// Hard read bound expired.
    Deadline,
    /// Cooperative cancellation.
    Cancelled,
}

impl From<ReadError> for Error {
    fn from(value: ReadError) -> Self {
        match value {
            ReadError::Transport => Self::Transport,
            ReadError::Protocol => Self::Protocol,
            ReadError::Limit => Self::Limit,
            ReadError::Loss => Self::Loss,
            ReadError::Deadline => Self::Deadline,
            ReadError::Cancelled => Self::Cancelled,
        }
    }
}

/// Trusted TLS and WebSocket implementation. Authenticate the exact WSS origin,
/// verify the handshake including the accept proof, reject extensions and
/// subprotocols, never redirect, retry, cache auth, use ambient cookies or pool.
/// Cap the entire response head at 16 KiB. Enforce [Deadline] independently.
pub trait BlockingConnector: Origin {
    /// Owned per-attempt socket.
    type Socket: BlockingSocket;
    /// Perform one authenticated upgrade or return its classified failure.
    fn connect(
        &self,
        request: Upgrade<'_, impl Fn() -> Observation>,
    ) -> Result<Opened<Self::Socket>, ConnectError>;
}

/// Send-capable equivalent of [BlockingConnector] with the same trust contract.
/// The future must be cancellation safe and wake at the hard deadline.
pub trait AsyncConnector: Origin + Sync {
    /// Owned per-attempt socket.
    type Socket: AsyncSocket + Send;
    /// Perform one authenticated upgrade or return its classified failure.
    fn connect_async(
        &self,
        request: Upgrade<'_, impl Fn() -> Observation + Sync>,
    ) -> impl Future<Output = Result<Opened<Self::Socket>, ConnectError>> + Send;
}

/// Local-future equivalent of [BlockingConnector], also cancellation safe.
pub trait LocalConnector: Origin {
    /// Owned per-attempt socket.
    type Socket: LocalSocket;
    /// Perform one authenticated upgrade or return its classified failure.
    fn connect_local_async(
        &self,
        request: Upgrade<'_, impl Fn() -> Observation>,
    ) -> impl Future<Output = Result<Opened<Self::Socket>, ConnectError>>;
}

/// Enforce [Allowance] and the supplied message capacity before reads and
/// reassembly. Never decompress, skip messages, silently truncate or read ahead.
pub trait BlockingSocket: Socket {
    /// Read one result. Enforce the absolute timeout inside the blocking call.
    fn read(&mut self, budget: Allowance, output: &mut [u8]) -> Result<Packet, ReadError>;
}

/// Send equivalent of [BlockingSocket]. Wake on the absolute deadline.
pub trait AsyncSocket: Socket {
    /// One cancellation-safe read with exact accounting.
    fn read_async(
        &mut self,
        budget: Allowance,
        output: &mut [u8],
    ) -> impl Future<Output = Result<Packet, ReadError>> + Send;
}

/// Local equivalent of [BlockingSocket]. Wake on the absolute deadline.
pub trait LocalSocket: Socket {
    /// One cancellation-safe read with exact accounting.
    fn read_local_async(
        &mut self,
        budget: Allowance,
        output: &mut [u8],
    ) -> impl Future<Output = Result<Packet, ReadError>>;
}
