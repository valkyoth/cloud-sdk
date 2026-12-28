//! Only compare an independently bound expectation. Never dispatch or redirect.
use super::*;
use crate::control::rdb::v1::api::{
    DatabaseBackup, EncryptionAtRest, File, GetInstanceCertificate, Instance, InstanceLog,
};
use crate::endpoint::{Audience, BoundTarget, ReturnedUrl};
use cloud_sdk_sanitization::SecretBuffer;

impl ControlResponse<GetInstanceCertificate> {
    /// Decode the checked JSON File content, not a raw response or a URL.
    /// The caller's scratch is cleared on all exits. This checks no trust
    /// chain; never install a CA based solely on a successful decode.
    ///
    /// ```compile_fail
    /// # use cloud_sdk_scaleway::control::{ControlResponse, rdb::v1::api::GetInstanceCertificate};
    /// fn retain(reply: &ControlResponse<GetInstanceCertificate>) -> Option<&[u8]> {
    ///     reply.with_rdb_certificate(&mut [0; 4096], |bytes| bytes).ok()
    /// }
    /// ```
    pub fn with_rdb_certificate<T>(
        &self,
        scratch: &mut [u8],
        inspect: impl FnOnce(&[u8]) -> T,
    ) -> Result<T> {
        let mut scratch = SecretBuffer::new(scratch);
        let encoded = self.data()?.get(File::CONTENT)?.required()?;
        let size = encoded
            .inspect(|s| base64_ng::STANDARD.decode_slice(s.as_bytes(), scratch.as_mut_slice()))?
            .map_err(|_| ContractError::Limit)?;
        let bytes = scratch.as_slice().get(..size).ok_or(ContractError::Limit)?;
        let marker = b"PRIVATE KEY-----";
        if bytes.windows(marker.len()).any(|s| s == marker) {
            return Err(ContractError::Value);
        }
        Ok(inspect(bytes))
    }
}

impl View<'_, Instance> {
    /// Require encryption at rest under exactly this independently known KMS key.
    /// A missing key or unknown state never attests to customer-managed encryption.
    pub fn verify_rdb_key(&self, key: ResourceId<'_>) -> Result<()> {
        let encryption = self.get(Instance::ENCRYPTION)?.required()?;
        if !encryption.get(EncryptionAtRest::ENABLED)?.required()?
            || !encryption
                .get(EncryptionAtRest::KMS_KEY_ID)?
                .required()?
                .inspect(|id| id == key.as_str())?
        {
            return Err(ContractError::Scope);
        }
        Ok(())
    }
}

impl View<'_, InstanceLog> {
    /// Check a ready log archive against an independent ID, trusted current
    /// time and exact S3 target. No credentials, retrieval or URL rewriting.
    pub fn verify_rdb_log(
        &self,
        id: ResourceId<'_>,
        now: Timestamp,
        target: BoundTarget<'_>,
    ) -> Result<()> {
        verify(
            self.get(InstanceLog::ID)?.required()?,
            self.get(InstanceLog::STATUS)?.required()?,
            self.get(InstanceLog::DOWNLOAD_URL)?.required()?,
            self.get(InstanceLog::EXPIRES_AT)?.required()?,
            id,
            now,
            target,
        )
    }
}

impl View<'_, DatabaseBackup> {
    /// Check a ready exported backup and its URL against the independently
    /// known ID, time and exact S3 target. Never follow or re-sign the link.
    pub fn verify_rdb_backup(
        &self,
        id: ResourceId<'_>,
        now: Timestamp,
        target: BoundTarget<'_>,
    ) -> Result<()> {
        if let Presence::Value(expires) = self.get(DatabaseBackup::EXPIRES_AT)? {
            unexpired(expires, now)?;
        }
        verify(
            self.get(DatabaseBackup::ID)?.required()?,
            self.get(DatabaseBackup::STATUS)?.required()?,
            self.get(DatabaseBackup::DOWNLOAD_URL)?.required()?,
            self.get(DatabaseBackup::DOWNLOAD_URL_EXPIRES_AT)?
                .required()?,
            id,
            now,
            target,
        )
    }
}

fn unexpired(expires: Observed<'_>, now: Timestamp) -> Result<()> {
    if expires.inspect(Timestamp::parse)?? <= now {
        return Err(ContractError::Value);
    }
    Ok(())
}

fn verify(
    id: Observed<'_>,
    status: Observed<'_>,
    url: Observed<'_>,
    expires: Observed<'_>,
    expected: ResourceId<'_>,
    now: Timestamp,
    target: BoundTarget<'_>,
) -> Result<()> {
    if !id.inspect(|id| id == expected.as_str())?
        || !status.inspect(|state| state == "ready")?
        || target.destination().audience() != Audience::S3
    {
        return Err(ContractError::Scope);
    }
    unexpired(expires, now)?;
    url.inspect(|s| ReturnedUrl::new(s)?.verify_target(target))?
        .map_err(|_| ContractError::Scope)
}
