use super::{
    Action, Bounds, Error, Logs, Manager, Metrics, Response, Ruler, Rules, Source, Traces, Via,
    Writer, catalog::Body, query::Params, response, types::atom,
};
use cloud_sdk::{
    Method,
    buffer::{encode_snapshot_bounded, measure_snapshot_bounded},
    transport::RequestTarget,
};
use cloud_sdk_sanitization::SecretBuffer;
use core::fmt;

/// A complete caller selection. All paths, media and headers are provider-owned.
#[derive(Clone, Copy)]
pub enum Request<'a> {
    /// Mimir query, discovery or federation.
    Metrics(Via, Metrics<'a>),
    /// Loki finite query or discovery.
    Logs(Via, Logs<'a>),
    /// Tempo GET.
    Traces(Traces<'a>),
    /// Rule evaluation or configuration.
    Rules(Ruler, Rules<'a>),
    /// Alertmanager queries or administrative changes.
    Manager(Manager<'a>),
}

impl<'a> Request<'a> {
    /// Resolve method and route from the typed selection. Reject unmatched
    /// upstream combinations even if the C2 table groups the methods.
    pub fn action(self) -> Result<Action, Error> {
        match self {
            Self::Metrics(via, query) => query.action(via),
            Self::Logs(via, query) => query.action(via),
            Self::Traces(request) => Ok(request.action()),
            Self::Rules(ruler, request) => request.action(ruler),
            Self::Manager(request) => Ok(request.action()),
        }
    }

    fn component(self, name: &str) -> Result<&'a str, Error> {
        let value = match (self, name) {
            (
                Self::Metrics(_, Metrics::Values { label, .. })
                | Self::Logs(_, Logs::Values { label, .. }),
                "{label}",
            ) => label,
            (Self::Traces(Traces::ById { id, .. }), "{trace}") => id,
            (Self::Traces(Traces::Values { tag, .. }), "{tag}") => tag,
            (Self::Manager(Manager::Silence(id) | Manager::ExpireSilence(id)), "{id}") => {
                id.as_str()
            }
            (
                Self::Rules(
                    _,
                    Rules::Namespace(ns)
                    | Rules::DeleteNamespace(ns)
                    | Rules::Group { namespace: ns, .. }
                    | Rules::SetGroup { namespace: ns, .. }
                    | Rules::DeleteGroup { namespace: ns, .. },
                ),
                "{namespace}",
            ) => ns,
            (
                Self::Rules(_, Rules::Group { group, .. } | Rules::DeleteGroup { group, .. }),
                "{group}",
            ) => group,
            _ => return Err(Error::Unsupported),
        };
        if name == "{label}" {
            super::types::label(value)?;
        } else {
            atom(value)?;
        }
        Ok(value)
    }

    fn params(self, out: &mut Params<'_, '_>) -> Result<(), Error> {
        match self {
            Self::Metrics(_, q) => q.emit(out),
            Self::Logs(_, q) => q.emit(out),
            Self::Traces(q) => q.emit(out),
            Self::Rules(..) | Self::Manager(_) => Ok(()),
        }
    }

    fn target(
        (request, action, bounds): (Self, Action, Bounds),
        out: &mut Writer<'_>,
    ) -> Result<(), Error> {
        let route = action.descriptor();
        for part in route.template.split('/').skip(1) {
            out.byte(b'/')?;
            if part.starts_with('{') {
                out.percent_encoded(request.component(part)?)?;
            } else {
                out.string(part)?;
            }
        }
        if route.method == Method::Get {
            request.params(&mut Params::new(out, Via::Get, bounds))?;
        }
        Ok(())
    }

    fn body(
        (request, action, bounds): (Self, Action, Bounds),
        out: &mut Writer<'_>,
    ) -> Result<(), Error> {
        match (action.descriptor().body, request) {
            (Body::None, _) => Ok(()),
            (Body::Form, _) => request.params(&mut Params::new(out, Via::Form, bounds)),
            (Body::Yaml, Self::Rules(ruler, Rules::SetGroup { group, .. })) => {
                group.encode(ruler, out)
            }
            (Body::Yaml | Body::Json, Self::Manager(manager)) => manager.encode(out),
            _ => Err(Error::Unsupported),
        }
    }

    /// Check bounds and destination, then encode the exact target and body into
    /// a single caller buffer. No token, I/O, URL resolution or authority yet.
    pub fn prepare(
        self,
        source: Source<'a>,
        bounds: Bounds,
        storage: &'a mut [u8],
    ) -> Result<Prepared<'a>, Error> {
        bounds.check()?;
        let action = self.action()?;
        if source.kind() != action.descriptor().kind {
            return Err(Error::Scope);
        }
        let snapshot = (self, action, bounds);
        let target = measure_snapshot_bounded(
            snapshot,
            bounds.request_bytes.min(8192),
            Error::Limit,
            Self::target,
        )?;
        let remainder = bounds
            .request_bytes
            .checked_sub(target)
            .ok_or(Error::Limit)?;
        let body = measure_snapshot_bounded(snapshot, remainder, Error::Limit, Self::body)?;
        let len = target.checked_add(body).ok_or(Error::Limit)?;
        if len > storage.len() {
            return Err(Error::Limit);
        }
        let mut storage = SecretBuffer::new(storage);
        let (left, right) = storage
            .as_mut_slice()
            .split_at_mut_checked(target)
            .ok_or(Error::Limit)?;
        encode_snapshot_bounded(snapshot, left, target, Error::Limit, Self::target)?;
        encode_snapshot_bounded(snapshot, right, body, Error::Limit, Self::body)?;
        let prepared = Prepared {
            source,
            request: self,
            bounds,
            action,
            storage,
            target,
            len,
        };
        let mut host = [0; 253];
        source
            .destination(&mut host)?
            .bind(prepared.route()?)
            .map_err(|_| Error::Scope)?;
        Ok(prepared)
    }
}

/// One exact request. No public constructor or replacement body. Treat
/// both the target and the body as sensitive. Drop clears caller storage.
#[must_use]
pub struct Prepared<'a> {
    pub(super) source: Source<'a>,
    pub(super) request: Request<'a>,
    pub(super) bounds: Bounds,
    pub(super) action: Action,
    storage: SecretBuffer<'a>,
    target: usize,
    len: usize,
}

impl Prepared<'_> {
    /// Reviewed action, including the method.
    #[must_use]
    pub const fn action(&self) -> Action {
        self.action
    }

    /// Inspect the exact, sensitive target, e.g. for local consent.
    #[must_use]
    pub fn target(&self) -> &str {
        let bytes = self
            .storage
            .as_slice()
            .get(..self.target)
            .unwrap_or_default();
        core::str::from_utf8(bytes).unwrap_or_default()
    }

    /// Exact body, never an input for other requests.
    #[must_use]
    pub fn body(&self) -> &[u8] {
        self.storage
            .as_slice()
            .get(self.target..self.len)
            .unwrap_or_default()
    }

    /// Exact media type, omitted on requests without a body.
    #[must_use]
    pub const fn content_type(&self) -> Option<&'static str> {
        match self.action.descriptor().body {
            Body::None => None,
            Body::Json => Some("application/json"),
            Body::Form => Some("application/x-www-form-urlencoded"),
            Body::Yaml => Some("application/yaml"),
        }
    }

    pub(super) fn route(&self) -> Result<RequestTarget<'_>, Error> {
        RequestTarget::new(self.target()).map_err(|_| Error::Invalid)
    }

    /// Offline decoding only. Does not attest a response origin or delivery.
    pub fn decode(self, status: u16, media: Option<&str>, body: &[u8]) -> Result<Response, Error> {
        response::decode(&self, status, media, body)
    }
}

impl fmt::Debug for Prepared<'_> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.debug_struct("Prepared")
            .field("action", &self.action)
            .finish_non_exhaustive()
    }
}
