use super::{window::Window, *};
use crate::credentials::{CredentialDispatch, CredentialSnapshot, ProductToken};
use cloud_sdk::{
    authentication::MAX_SCOPE_VALUE_BYTES,
    transport::{DeliveryPhase, HeaderValue},
};

pub(super) fn reserve<'a>(
    credential: &'a CredentialSnapshot<'_, ProductToken>,
    source: LogSource<'_>,
    now: Observation,
) -> Result<CredentialDispatch<'a, ProductToken>, Error> {
    let mut host = [0; 253];
    let dest = source.0.destination(&mut host).map_err(|_| Error::Scope)?;
    let mut audience = [0; MAX_SCOPE_VALUE_BYTES];
    let scope = dest
        .authentication(&mut audience)
        .map_err(|_| Error::Scope)?
        .credential_scope()
        .map_err(Error::Credential)?;
    credential
        .reserve_dispatch(scope, now.monotonic)
        .map_err(Error::Credential)
}

pub(super) struct Live<S: Socket>(pub(super) S);
impl<S: Socket> Drop for Live<S> {
    fn drop(&mut self) {
        self.0.abort();
    }
}

pub(super) struct Opening<'a> {
    dispatch: Option<CredentialDispatch<'a, ProductToken>>,
    record: &'a mut Report,
    handoff: Option<Observation>,
}

impl Drop for Opening<'_> {
    fn drop(&mut self) {
        if let Some(dispatch) = self.dispatch.take() {
            if self.handoff.is_none() {
                dispatch.complete();
            } else {
                // Unknown result after authorization: C7 closes just this generation on Drop.
                self.record.phase = DeliveryPhase::PossiblySent;
            }
        }
    }
}

impl<'a> Opening<'a> {
    pub(super) fn new(
        dispatch: CredentialDispatch<'a, ProductToken>,
        record: &'a mut Report,
    ) -> Self {
        Self {
            dispatch: Some(dispatch),
            record,
            handoff: None,
        }
    }

    pub(super) fn request<'b, C: Fn() -> Observation>(
        &'b mut self,
        clock: &'b C,
        window: &'b Window,
        endpoint: Endpoint<'b>,
        prepared: &'b Prepared<'_>,
        storage: &'b mut SecretBuffer<'_>,
    ) -> Result<Upgrade<'b, C>, Error> {
        let now = clock();
        window.check(now, true)?;
        let dispatch = self.dispatch.as_mut().ok_or(Error::Intent)?;
        let len = dispatch
            .with_material(now.monotonic, |material| {
                material.with_token(|bytes| {
                    let prefix = b"Bearer ";
                    let (scheme, rest) = storage
                        .as_mut_slice()
                        .split_at_mut_checked(prefix.len())
                        .ok_or(Error::Limit)?;
                    scheme.copy_from_slice(prefix);
                    rest.get_mut(..bytes.len())
                        .ok_or(Error::Limit)?
                        .copy_from_slice(bytes);
                    prefix.len().checked_add(bytes.len()).ok_or(Error::Limit)
                })
            })
            .map_err(Error::Credential)??;
        let bytes = storage.as_slice().get(..len).ok_or(Error::Limit)?;
        let value = core::str::from_utf8(bytes).map_err(|_| Error::Intent)?;
        let header = HeaderValue::new(value).map_err(|_| Error::Intent)?;
        Ok(Upgrade {
            endpoint,
            target: prepared.target(),
            limits: prepared.limits,
            header,
            clock,
            window,
            handoff: &mut self.handoff,
            generation: self.record.generation,
            nonce: self.record.nonce,
        })
    }

    fn status<T>(&mut self, status: u16) -> Result<T, Error> {
        if self.handoff.is_none() || !(200..=599).contains(&status) {
            return Err(Error::Upgrade);
        }
        self.record.status = Some(status);
        self.record.phase = DeliveryPhase::ResponseStarted;
        let dispatch = self.dispatch.take().ok_or(Error::Intent)?;
        if matches!(status, 401 | 403) {
            dispatch.reject().map_err(Error::Credential)?;
        } else {
            dispatch.complete();
        }
        Err(if status == 429 {
            Error::Throttled
        } else {
            Error::Status(status)
        })
    }

    pub(super) fn finish<S: Socket>(
        mut self,
        response: Result<Opened<S>, ConnectError>,
        endpoint: Endpoint<'_>,
    ) -> Result<Live<S>, Error> {
        let opened = match response {
            Ok(opened) => opened,
            Err(error) => {
                return match error {
                    ConnectError::Status(n) => self.status(n),
                    ConnectError::NotSent => {
                        self.dispatch.take().ok_or(Error::Intent)?.complete();
                        Err(Error::Transport)
                    }
                    ConnectError::Uncertain => Err(Error::Transport),
                    ConnectError::Origin => Err(Error::Scope),
                    ConnectError::Invalid => Err(Error::Upgrade),
                    ConnectError::Deadline => Err(Error::Deadline),
                    ConnectError::Cancelled => Err(Error::Cancelled),
                    ConnectError::Limit => Err(Error::Limit),
                };
            }
        };
        let live = Live(opened.socket);
        if self.handoff.is_none() {
            return Err(Error::Upgrade);
        }
        if live.0.endpoint() != Some(endpoint) {
            return Err(Error::Scope);
        }
        if opened.response_head_bytes == 0 {
            return Err(Error::Upgrade);
        }
        if opened.response_head_bytes > MAX_RESPONSE_HEAD_BYTES {
            return Err(Error::Limit);
        }
        if opened.status != 101 {
            return self.status(opened.status);
        }
        self.record.phase = DeliveryPhase::ResponseStarted;
        self.record.status = Some(101);
        self.dispatch.take().ok_or(Error::Intent)?.complete();
        Ok(live)
    }
}
