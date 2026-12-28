use super::{Action, Error, MAX_REQUEST_BYTES, MAX_RESPONSE_BYTES, Operation, Prepared};
use crate::{
    endpoint::Destination,
    workflow::{Approval, Confirmation, ConfirmedPlan, RemoteState, WorkflowScope},
};
use cloud_sdk::{
    authentication::{CredentialTimestamp, UnixTime},
    operation::{PermitContext, PermitTimestamp, PermitValidity, PreparedRequest},
    retry::{DigestAlgorithm, FingerprintHasher},
};
use cloud_sdk_sanitization::{SecretBoxBytes, sanitize_bytes};
use sha2::{Digest, Sha256};

/// Caller-authorized bounds for a single transaction. These are local policy,
/// not extra form parameters and not a provider idempotency guarantee.
#[must_use]
pub struct Budget {
    /// Exact C13 acknowledgement. Use BillableDestructive for acknowledgement,
    /// purge and deletion; BillableMutation for other Query POSTs.
    pub approval: Approval,
    /// Independent state observation; destructive operations require Satisfied.
    pub remote: RemoteState,
    /// UTC authorization interval, exclusive of the end.
    pub validity: PermitValidity,
    /// Maximum UTC seconds from issuance to dispatch (0-900).
    pub max_delay_seconds: u16,
    /// Total admitted running time in seconds (1-900), including long polling.
    pub timeout_seconds: u16,
    /// Maximum encoded request bytes.
    pub request_bytes: usize,
    /// Maximum success bytes; errors additionally capped at 64 KiB.
    pub response_bytes: usize,
}

/// Fresh paired clocks and cooperative cancellation signal supplied at each
/// checkpoint. Use the same monotonic time base as the C7 credential owner.
#[derive(Clone, Copy, Debug)]
pub struct Observation {
    /// Current monotonic credential time.
    pub monotonic: CredentialTimestamp,
    /// Current UTC signing and approval time.
    pub utc: UnixTime,
    /// Stop at the next checkpoint. Dropping a future also cancels it.
    pub cancelled: bool,
}

impl Observation {
    pub(super) fn permit(self) -> PermitTimestamp {
        PermitTimestamp::from_seconds(self.utc.as_seconds())
    }
}

impl Budget {
    pub(super) fn context(&self, nonce: u64, generation: u32) -> Result<[u8; 28], Error> {
        let mut bytes = [0; 28];
        cloud_sdk::buffer::encode_snapshot(
            (self, nonce, generation),
            &mut bytes,
            Error::Limit,
            |(limits, nonce, generation), w| {
                w.bytes(b"MNQ1")?;
                w.bytes(&nonce.to_be_bytes())?;
                w.bytes(&generation.to_be_bytes())?;
                w.bytes(&limits.max_delay_seconds.to_be_bytes())?;
                w.bytes(&limits.timeout_seconds.to_be_bytes())?;
                for n in [limits.request_bytes, limits.response_bytes] {
                    w.bytes(&u32::try_from(n).map_err(|_| Error::Limit)?.to_be_bytes())?;
                }
                Ok(())
            },
        )?;
        Ok(bytes)
    }

    pub(super) fn check<T: Operation>(
        &self,
        query: &Prepared<'_, T>,
        capacity: usize,
    ) -> Result<(), Error> {
        if self.request_bytes > MAX_REQUEST_BYTES
            || query.body().len() > self.request_bytes
            || self.response_bytes == 0
            || self.response_bytes > MAX_RESPONSE_BYTES
            || capacity < self.response_bytes
        {
            return Err(Error::Limit);
        }
        let wait = if query.action() == Action::ReceiveMessage {
            // An omitted wait inherits a queue setting which may be 20 seconds.
            query.wait_time_seconds().unwrap_or(20)
        } else {
            0
        };
        if self.timeout_seconds <= u16::from(wait)
            || self.timeout_seconds > 900
            || self.max_delay_seconds > 900
        {
            return Err(Error::Deadline);
        }
        Ok(())
    }

    pub(super) fn start(
        &self,
        now: Observation,
        expires: Option<CredentialTimestamp>,
    ) -> Result<Window, Error> {
        let delay = now
            .utc
            .as_seconds()
            .checked_sub(self.validity.issued_at().as_seconds())
            .ok_or(Error::Deadline)?;
        if now.cancelled {
            return Err(Error::Cancelled);
        }
        let duration = u64::from(self.timeout_seconds);
        let monotonic_end = now
            .monotonic
            .as_seconds()
            .checked_add(duration)
            .ok_or(Error::Deadline)?;
        let utc_end = now
            .utc
            .as_seconds()
            .checked_add(duration)
            .ok_or(Error::Deadline)?;
        if delay > u64::from(self.max_delay_seconds)
            || utc_end > self.validity.expires_at().as_seconds()
            || expires.is_some_and(|t| monotonic_end > t.as_seconds())
        {
            return Err(Error::Deadline);
        }
        Ok(Window {
            latest_start: self
                .validity
                .issued_at()
                .as_seconds()
                .saturating_add(u64::from(self.max_delay_seconds)),
            last: now,
            monotonic_end,
            utc_end,
        })
    }

    pub(super) fn confirm<'a>(
        self,
        action: Action,
        prepared: PreparedRequest<'a>,
        destination: Destination<'a>,
        context: &'a [u8; 28],
        digest: &'a mut [u8; 32],
    ) -> Result<ConfirmedPlan<'a>, Error> {
        let confirmation = Confirmation::new(
            WorkflowScope::from_destination(destination).map_err(Error::Workflow)?,
            PermitContext::new(context).map_err(|_| Error::Nonce)?,
            self.validity,
            self.approval,
            self.remote,
        );
        let review = action
            .policy(destination)?
            .bind(prepared)
            .map_err(Error::Workflow)?
            .confirm(confirmation)
            .map_err(Error::Workflow)?;
        let bytes = prepared
            .transport_request()
            .body()
            .len()
            .checked_add(32 * 1024)
            .ok_or(Error::Limit)?;
        let mut scratch = SecretBoxBytes::try_zeroed(bytes, MAX_REQUEST_BYTES + 32 * 1024)
            .map_err(|_| Error::Allocation)?;
        scratch
            .with_secret_mut(|buf| review.digest(buf, digest, &PlanSha256))
            .map_err(|_| Error::Intent)
    }
}

pub(super) struct Window {
    latest_start: u64,
    last: Observation,
    monotonic_end: u64,
    utc_end: u64,
}

impl Window {
    pub(super) fn check(&mut self, now: Observation) -> Result<(), Error> {
        if now.cancelled {
            return Err(Error::Cancelled);
        }
        if now.monotonic.as_seconds() < self.last.monotonic.as_seconds()
            || now.utc.as_seconds() < self.last.utc.as_seconds()
            || now.monotonic.as_seconds() >= self.monotonic_end
            || now.utc.as_seconds() >= self.utc_end
        {
            return Err(Error::Deadline);
        }
        self.last = now;
        Ok(())
    }

    pub(super) fn before_send(&mut self, now: Observation) -> Result<(), Error> {
        self.check(now)?;
        if now.utc.as_seconds() > self.latest_start {
            return Err(Error::Deadline);
        }
        Ok(())
    }
}

struct PlanSha256;

impl FingerprintHasher for PlanSha256 {
    type Error = Error;

    fn algorithm(&self) -> DigestAlgorithm {
        DigestAlgorithm::Sha256
    }

    fn digest(&self, input: &[u8], output: &mut [u8]) -> Result<usize, Error> {
        let target = output.get_mut(..32).ok_or(Error::Limit)?;
        let mut digest = Sha256::digest(input);
        target.copy_from_slice(&digest);
        sanitize_bytes(&mut digest);
        Ok(32)
    }
}
