use cloud_sdk::{
    operation::{
        AttemptBudget, PermitContext, PermitValidity, PlanChange, PlanConfirmation, PlanCost,
        PlanFingerprintDigest, PlanFingerprintScope, PreparedRequest, ReplayPolicy,
        build_plan_digest,
    },
    retry::{DigestAlgorithm, FingerprintHasher},
};
use core::fmt::Write;
use sha2::{Digest, Sha256};

use super::{Approved, Bytes, Error, Result};

/// Caller-confirmed price observation, ceiling and UTC interval for one attempt.
/// The SDK neither infers a zero price nor estimates remote charges.
#[derive(Clone, Copy, Debug)]
pub struct Budget {
    /// Independently checked positive cost and ceiling in the same currency.
    pub cost: PlanCost,
    /// Issued-at and exclusive expiry, in Unix seconds.
    pub validity: PermitValidity,
}

struct PlanSha256;

impl FingerprintHasher for PlanSha256 {
    type Error = Error;

    fn algorithm(&self) -> DigestAlgorithm {
        DigestAlgorithm::Sha256
    }

    fn digest(&self, input: &[u8], output: &mut [u8]) -> Result<usize> {
        let mut digest = Sha256::digest(input);
        let target = output.get_mut(..32).ok_or(Error::Limit)?;
        target.copy_from_slice(&digest);
        cloud_sdk_sanitization::sanitize_bytes(&mut digest);
        Ok(32)
    }
}

impl<T> Approved<'_, T> {
    pub(super) fn context(&self, profile: &str) -> Result<super::Text> {
        let mut binding = super::text::Build::new(1024);
        write!(
            binding,
            "s3:{}:{:?}:{:?}:",
            self.0.action().contract_sha256(),
            self.0.data.intent,
            self.2
        )?;
        binding.write_str(profile)?;
        Ok(binding.0)
    }

    pub(super) fn fingerprint<'a, 'out>(
        &'a self,
        prepared: PreparedRequest<'a>,
        digest: &'out mut [u8; 32],
        context: &'a super::Text,
    ) -> Result<PlanFingerprintDigest<'out, 'a, 'a>> {
        let client = self.0.storage();
        let confirmation = PlanConfirmation::new(
            prepared,
            client.endpoint(),
            PlanFingerprintScope::Absent,
            PlanFingerprintScope::Value(client.project().as_str().as_bytes()),
            PermitContext::new(context.as_str().as_bytes()).map_err(|_| Error::Consent)?,
            self.1.validity,
            ReplayPolicy::SingleAttempt,
            AttemptBudget::new(1).map_err(|_| Error::Consent)?,
            PlanChange::ChangesState,
            Some(self.1.cost),
            None,
        );
        // Bounded framing, target, request headers and metadata, plus the
        // exact buffered body, or its domain-separated stream digest.
        let len = prepared
            .transport_request()
            .body()
            .len()
            .checked_add(32 * 1024)
            .ok_or(Error::Limit)?;
        if len > 16 * 1024 * 1024 {
            return Err(Error::Limit);
        }
        let mut scratch = Bytes::zeroed(len)?;
        build_plan_digest(confirmation, &mut scratch.0, digest, &PlanSha256)
            .map_err(|_| Error::Consent)
    }
}
