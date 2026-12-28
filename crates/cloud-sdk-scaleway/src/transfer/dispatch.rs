use super::{
    CockpitAuth, DataError, DataTransfer, TransferFailure, UploadFailure, auth::Family, wire::Proof,
};
use crate::credentials::{BearerToken, CredentialDispatch, ProductToken};
use cloud_sdk::{
    authentication::{CredentialTimestamp, MAX_SCOPE_VALUE_BYTES},
    operation::PreparedRequest,
    transport::{BoundTransport, DeliveryPhase, StatusCode},
};
use cloud_sdk_sanitization::SecretBuffer;
#[cfg(feature = "sigv4")]
use {
    crate::{credentials::AccessKeyPair, signing::StreamingVariant},
    cloud_sdk::authentication::UnixTime,
};

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum Direction {
    Download,
    External,
    PreparedBody,
}

pub(super) enum Admission<'a> {
    Bearer(CredentialDispatch<'a, BearerToken>),
    Product(CredentialDispatch<'a, ProductToken>, CockpitAuth),
    #[cfg(feature = "sigv4")]
    Signed(
        CredentialDispatch<'a, AccessKeyPair>,
        UnixTime,
        Option<(StreamingVariant, usize)>,
    ),
}

impl<'a> DataTransfer<'a> {
    pub(super) fn reserve(
        &self,
        transport: &impl BoundTransport,
        now: CredentialTimestamp,
        direction: Direction,
    ) -> Result<Admission<'a>, DataError> {
        if direction != self.direction {
            return Err(DataError::Stream);
        }
        self.auth.reserve_at(self.bound, transport, now)
    }
}

impl<'a> super::TransferAuth<'a> {
    pub(super) fn reserve_at(
        &self,
        bound: crate::endpoint::BoundTarget<'_>,
        transport: &(impl BoundTransport + ?Sized),
        now: CredentialTimestamp,
    ) -> Result<Admission<'a>, DataError> {
        let destination = bound.destination();
        destination
            .verify_transport(transport)
            .map_err(DataError::Endpoint)?;
        let mut audience = [0; MAX_SCOPE_VALUE_BYTES];
        let scope = destination
            .authentication(&mut audience)
            .map_err(DataError::Endpoint)?
            .credential_scope()
            .map_err(DataError::Credential)?;
        match self.0 {
            Family::RegistryBearer(token) | Family::Generative(token) => {
                token.reserve_dispatch(scope, now).map(Admission::Bearer)
            }
            Family::RegistryBasic(secret) => secret
                .reserve_dispatch(scope, now)
                .map(|guard| Admission::Product(guard, CockpitAuth::Basic)),
            Family::Cockpit(token, mode) => token
                .reserve_dispatch(scope, now)
                .map(|guard| Admission::Product(guard, mode)),
            #[cfg(feature = "sigv4")]
            Family::Signed {
                snapshot,
                utc,
                chunks,
            } => snapshot
                .reserve_dispatch(scope, now)
                .map(|guard| Admission::Signed(guard, utc, chunks)),
        }
        .map_err(DataError::Credential)
    }
}

impl Admission<'_> {
    pub(super) fn prepare<'a>(
        &mut self,
        request: PreparedRequest<'a>,
        now: CredentialTimestamp,
        storage: &'a mut SecretBuffer<'_>,
    ) -> Result<Proof<'a>, DataError> {
        #[cfg(not(feature = "sigv4"))]
        let _ = request;
        let (mode, len) = match self {
            Self::Bearer(guard) => {
                let len = guard
                    .with_material(now, |token| {
                        token.with_token(|bytes| {
                            encode(CockpitAuth::Bearer, bytes, storage.as_mut_slice())
                        })
                    })
                    .map_err(DataError::Credential)??;
                (CockpitAuth::Bearer, len)
            }
            Self::Product(guard, mode) => {
                let len = guard
                    .with_material(now, |token| {
                        token.with_token(|bytes| encode(*mode, bytes, storage.as_mut_slice()))
                    })
                    .map_err(DataError::Credential)??;
                (*mode, len)
            }
            #[cfg(feature = "sigv4")]
            Self::Signed(guard, utc, chunks) => {
                return match *chunks {
                    None => guard
                        .sign(request, now, *utc)
                        .map(|signed| Proof::Signed(signed, *utc)),
                    Some((variant, size)) => guard
                        .sign_stream(request, now, *utc, variant, size)
                        .map(|signed| Proof::Stream(signed, *utc)),
                }
                .map_err(DataError::Signing);
            }
        };
        let bytes = storage.as_slice().get(..len).ok_or(DataError::Encoding)?;
        Proof::token(mode, bytes)
    }

    // Unknown delivery without a classified final response deliberately
    // drops the guard. The neutral guard rejects that generation on drop.
    pub(super) fn finish<R, E>(
        self,
        result: Result<R, UploadFailure<E>>,
    ) -> Result<R, UploadFailure<E>> {
        let rejected = match &result {
            Ok(_) => false,
            Err(error) if error.phase() == DeliveryPhase::NotSent => false,
            Err(error) => match error.observed_status().map(StatusCode::get) {
                Some(401 | 403) => true,
                Some(200..) => false,
                _ => return result,
            },
        };
        macro_rules! classify {
            ($guard:ident) => {
                if rejected {
                    $guard.reject()
                } else {
                    $guard.complete();
                    Ok(())
                }
            };
        }
        let classified = match self {
            Self::Bearer(guard) => classify!(guard),
            Self::Product(guard, _) => classify!(guard),
            #[cfg(feature = "sigv4")]
            Self::Signed(guard, ..) => classify!(guard),
        };
        result.map_err(|error| match classified {
            Ok(()) => error,
            Err(cause) => error.map(|_| TransferFailure::Admission(DataError::Credential(cause))),
        })
    }
}

pub(crate) fn encode(
    mode: CockpitAuth,
    value: &[u8],
    output: &mut [u8],
) -> Result<usize, DataError> {
    let prefix = match mode {
        CockpitAuth::Token => b"".as_slice(),
        CockpitAuth::Basic => b"Basic ",
        CockpitAuth::Bearer => b"Bearer ",
    };
    let (start, rest) = output
        .split_at_mut_checked(prefix.len())
        .ok_or(DataError::Encoding)?;
    start.copy_from_slice(prefix);
    let written = if mode == CockpitAuth::Basic {
        let mut plain = [0; cloud_sdk::transport::MAX_HEADER_VALUE_BYTES];
        let mut plain = SecretBuffer::new(&mut plain);
        let name = b"nologin:";
        let len = name
            .len()
            .checked_add(value.len())
            .ok_or(DataError::Encoding)?;
        let input = plain
            .as_mut_slice()
            .get_mut(..len)
            .ok_or(DataError::Encoding)?;
        let (user, password) = input.split_at_mut(name.len());
        user.copy_from_slice(name);
        password.copy_from_slice(value);
        base64_ng::STANDARD
            .encode_slice(input, rest)
            .map_err(|_| DataError::Encoding)?
    } else {
        rest.get_mut(..value.len())
            .ok_or(DataError::Encoding)?
            .copy_from_slice(value);
        value.len()
    };
    prefix.len().checked_add(written).ok_or(DataError::Encoding)
}
