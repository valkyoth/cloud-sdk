use super::PlanError;
use crate::workflow::{ConfirmedPlan, Review};
use alloc::vec::Vec;
use cloud_sdk::retry::{DigestAlgorithm, FingerprintHasher};
use cloud_sdk_sanitization::sanitize_bytes;
use core::convert::Infallible;
use sha2::{Digest, Sha256};

pub(super) const DIGEST_BYTES: usize = 32;

struct PlanHasher;

impl FingerprintHasher for PlanHasher {
    type Error = Infallible;

    fn algorithm(&self) -> DigestAlgorithm {
        DigestAlgorithm::Sha256
    }

    fn digest(&self, input: &[u8], output: &mut [u8]) -> Result<usize, Infallible> {
        let Some(target) = output.get_mut(..DIGEST_BYTES) else {
            return Ok(0);
        };
        let mut digest = Sha256::digest(input);
        target.copy_from_slice(&digest);
        sanitize_bytes(&mut digest);
        Ok(DIGEST_BYTES)
    }
}

pub(super) fn confirm<'a>(
    review: Review<'a>,
    target_len: usize,
    body_len: usize,
    digest: &'a mut [u8; DIGEST_BYTES],
) -> Result<ConfirmedPlan<'a>, PlanError> {
    // The remaining v1 canonical input is bounded: 1 KiB context, two
    // UUIDs, fixed control origin, SDK-owned headers, identifiers, cost and
    // framing. Core independently measures the entire snapshot before use.
    let size = body_len
        .checked_add(target_len)
        .and_then(|len| len.checked_add(4096))
        .ok_or(PlanError::Limit)?;
    let mut scratch = Vec::new();
    #[cfg(test)]
    let size = crate::allocation::Site::Fingerprint.additional(&scratch, size);
    scratch
        .try_reserve_exact(size)
        .map_err(|_| PlanError::Allocation)?;
    scratch.resize(size, 0);
    // The core clears canonical scratch immediately and owns the digest
    // until the confirmed plan is dropped, including on unwinding.
    review
        .digest(&mut scratch, digest, &PlanHasher)
        .map_err(PlanError::Fingerprint)
}
