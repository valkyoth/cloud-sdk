use super::{Error, PATH, SecretBuffer, Source};
use crate::{endpoint::CockpitKind, identity::ProjectId};
use cloud_sdk::{
    buffer::{SnapshotEncoder, encode_snapshot_bounded, measure_snapshot_bounded},
    transport::RequestTarget,
};
use core::fmt;

/// A Cockpit log source, never a metrics, traces or manager ID.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LogSource<'a>(pub(super) Source<'a>, ProjectId<'a>);

impl<'a> LogSource<'a> {
    /// Require a logs source belonging to the independently selected project.
    pub fn new(value: Source<'a>, project: ProjectId<'a>) -> Result<Self, Error> {
        let mut host = [0; 253];
        let dest = value.destination(&mut host).map_err(|_| Error::Scope)?;
        if value.kind() != CockpitKind::Logs || dest.account().project() != Some(project) {
            return Err(Error::Scope);
        }
        Ok(Self(value, project))
    }
}

impl LogSource<'_> {
    /// Derive the sole permitted WSS authority, including the project binding.
    pub fn endpoint<'a>(self, storage: &'a mut [u8]) -> Result<Endpoint<'a>, Error>
    where
        Self: 'a,
    {
        let dest = self.0.destination(storage).map_err(|_| Error::Scope)?;
        Ok(Endpoint {
            host: dest.identity().host(),
            source: self,
        })
    }
}

/// WSS only. This is not a neutral HTTP transport identity.
#[derive(Clone, Copy, Eq, PartialEq)]
pub struct Endpoint<'a> {
    host: &'a str,
    source: LogSource<'a>,
}

impl<'a> Endpoint<'a> {
    /// Verify independently observed connection settings against a trusted source.
    /// No URL parsing, hostname normalization, path prefix or user-supplied port.
    pub fn verify(
        source: LogSource<'a>,
        scheme: &str,
        host: &'a str,
        port: u16,
        base_path: &str,
    ) -> Result<Self, Error> {
        let mut storage = [0; 253];
        let dest = source
            .0
            .destination(&mut storage)
            .map_err(|_| Error::Scope)?;
        if scheme != "wss" || dest.identity().host() != host || port != 443 || base_path != "/" {
            return Err(Error::Scope);
        }
        Ok(Self { host, source })
    }

    /// Exact host for TLS validation, SNI and the authority. Always port 443.
    #[must_use]
    pub const fn host(self) -> &'a str {
        self.host
    }

    /// Expected scheme, never ws or a fallback to HTTP.
    #[must_use]
    pub const fn scheme(self) -> &'static str {
        "wss"
    }

    /// Expected effective port.
    #[must_use]
    pub const fn port(self) -> u16 {
        443
    }

    /// Project attested by the connector. Never emit a tenant override header.
    #[must_use]
    pub const fn tenant(self) -> ProjectId<'a> {
        self.source.1
    }

    /// Exact independently selected source, including region and project.
    #[must_use]
    pub const fn source(self) -> LogSource<'a> {
        self.source
    }
}

impl fmt::Debug for Endpoint<'_> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str("Endpoint(wss, [redacted])")
    }
}

/// Local ceilings. All are positive. Exhaustion is reported, not truncation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Limits {
    /// Maximum complete text message and required scratch capacity (up to 1 MiB).
    pub message_bytes: usize,
    /// Total inbound WebSocket bytes, including framing and controls (up to 8 MiB).
    pub wire_bytes: usize,
    /// Total inbound frames including continuations and controls (up to 8192).
    pub frames: usize,
    /// Total delivered lines plus reported drops (up to 5000).
    pub entries: usize,
    /// Maximum age of the start timestamp at handoff, up to 30 days plus one hour.
    pub lookback_seconds: u32,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            message_bytes: 524_288,
            wire_bytes: 4_194_304,
            frames: 1024,
            entries: 1000,
            lookback_seconds: 3600,
        }
    }
}

impl Limits {
    fn check(self) -> Result<(), Error> {
        if !(1..=1_048_576).contains(&self.message_bytes)
            || !(self.message_bytes..=8_388_608).contains(&self.wire_bytes)
            || !(1..=8192).contains(&self.frames)
            || !(1..=5000).contains(&self.entries)
            || !(1..=2_595_600).contains(&self.lookback_seconds)
        {
            return Err(Error::Limit);
        }
        Ok(())
    }
}

/// The complete Loki tail query. Treat the expression and encoded URL as private.
#[derive(Clone, Copy)]
pub struct Query<'a> {
    /// Unencoded LogQL, 1..=4096 bytes. No local execution or syntax interpretation.
    pub query: &'a str,
    /// Catch-up delay in seconds (0..=5).
    pub delay_for: u8,
    /// Requested maximum lines. Also enforced locally over this connection.
    pub limit: u16,
    /// Explicit nonnegative Unix nanoseconds; best-effort, not a cursor.
    pub start: u64,
}

impl Query<'_> {
    fn encode(q: Self, w: &mut SnapshotEncoder<'_, Error>) -> Result<(), Error> {
        w.string(PATH)?;
        w.string("?query=")?;
        w.percent_encoded(q.query)?;
        w.string("&delay_for=")?;
        w.u64(u64::from(q.delay_for))?;
        w.string("&limit=")?;
        w.u64(u64::from(q.limit))?;
        w.string("&start=")?;
        w.u64(q.start)
    }

    /// Freeze one canonical origin-form GET target. The buffer clears on failure
    /// or when the prepared request, permit or future drops.
    pub fn prepare<'a>(
        self,
        source: LogSource<'a>,
        limits: Limits,
        storage: &'a mut [u8],
    ) -> Result<Prepared<'a>, Error> {
        let mut storage = SecretBuffer::new(storage);
        limits.check()?;
        if self.limit == 0 || usize::from(self.limit) > limits.entries || self.query.len() > 4096 {
            return Err(Error::Limit);
        }
        super::super::types::input(self.query, 4096).map_err(|_| Error::Input)?;
        if self.delay_for > 5 || i64::try_from(self.start).is_err() {
            return Err(Error::Input);
        }
        let len = measure_snapshot_bounded(self, 8192, Error::Limit, Self::encode)?;
        let buf = storage.as_mut_slice().get_mut(..len).ok_or(Error::Limit)?;
        encode_snapshot_bounded(self, buf, len, Error::Limit, Self::encode)?;
        let prepared = Prepared {
            source,
            limits,
            storage,
            len,
            start: self.start,
            limit: self.limit,
        };
        let mut host = [0; 253];
        let dest = source.0.destination(&mut host).map_err(|_| Error::Scope)?;
        dest.bind(RequestTarget::new(prepared.target()).map_err(|_| Error::Input)?)
            .map_err(|_| Error::Scope)?;
        Ok(prepared)
    }
}

/// Immutable target plus all local delivery limits. Cannot be cloned or retargeted.
#[must_use]
pub struct Prepared<'a> {
    pub(super) source: LogSource<'a>,
    pub(super) limits: Limits,
    pub(super) start: u64,
    pub(super) limit: u16,
    storage: SecretBuffer<'a>,
    len: usize,
}

impl<'a> Prepared<'a> {
    /// Inspect the sensitive, exact target before approving.
    #[must_use]
    pub fn target(&self) -> &str {
        self.storage
            .as_slice()
            .get(..self.len)
            .and_then(|b| core::str::from_utf8(b).ok())
            .unwrap_or_default()
    }

    /// Selected log source.
    #[must_use]
    pub const fn source(&self) -> LogSource<'a> {
        self.source
    }

    /// Fixed local limits for this target.
    #[must_use]
    pub const fn limits(&self) -> Limits {
        self.limits
    }
}
