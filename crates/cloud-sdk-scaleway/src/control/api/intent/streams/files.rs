use super::*;
use cloud_sdk_sanitization::SecretBuffer;

const CA_LIMIT: usize = 256 * 1024;
const CREDENTIAL_LIMIT: usize = 64 * 1024;

fn name(file: &Value) -> Result<()> {
    if let Some(value) = file.get("name")? {
        value.with_text(|v| {
            label(v, 255)?;
            ResourceName::new(v)
                .map(|_| ())
                .map_err(|_| ContractError::Value)
        })??;
    }
    Ok(())
}

pub(super) fn authority(data: &Value) -> Result<()> {
    name(data)?;
    if let Some(media) = data.get("content_type")? {
        media.with_text(|v| label(v, 256))??;
    }
    data.required("content")?.with_text(|encoded| {
        let n = base64_ng::ct::STANDARD
            .decoded_len(encoded.as_bytes())
            .map_err(|_| ContractError::Value)?;
        if n == 0 {
            return Err(ContractError::Missing);
        }
        if n > CA_LIMIT {
            return Err(ContractError::Limit);
        }
        Ok(())
    })?
}

pub(super) fn credential(file: &Value) -> Result<()> {
    name(file)?;
    file.required("content")?.with_text(|v| {
        if v.len() > CREDENTIAL_LIMIT {
            return Err(ContractError::Limit);
        }
        if v.trim().is_empty()
            || v.chars()
                .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
        {
            return Err(ContractError::Value);
        }
        Ok(())
    })?
}

impl ControlResponse<n::CreateNatsCredentials> {
    /// Consume the one-time response. Compare the namespace and pass the
    /// original protected text directly to a secure store. Not Base64. Never
    /// log it or treat the attached filename as a path. Protect and erase
    /// any copies the callback creates. The generic typed view is also
    /// sensitive; this helper does not invalidate earlier copies.
    ///
    /// ```compile_fail
    /// # use cloud_sdk_scaleway::control::{ControlResponse,mnq::v1beta1::nats::CreateNatsCredentials};
    /// # use cloud_sdk_scaleway::identity::ResourceId;
    /// fn retain(r: ControlResponse<CreateNatsCredentials>, id: ResourceId<'_>) -> Option<&'static str> {
    ///     r.with_nats_credentials(id, |v| v).ok()
    /// }
    /// ```
    pub fn with_nats_credentials<T>(
        self,
        account: ResourceId<'_>,
        read: impl FnOnce(&str) -> T,
    ) -> Result<T> {
        let view = self.data()?;
        if !view
            .get(n::NatsCredentials::NATS_ACCOUNT_ID)?
            .required()?
            .inspect(|v| v == account.as_str())?
        {
            return Err(ContractError::Scope);
        }
        let file = view.get(n::NatsCredentials::CREDENTIALS)?.required()?;
        file.get(n::File::CONTENT)?.required()?.inspect(read)
    }
}

impl ControlResponse<k::GetClusterCertificateAuthority> {
    /// Access the CA file bytes in caller-owned storage, cleared on every
    /// return. Validate the CA against an independent trust decision before
    /// installation. File decoding does not verify X.509 or authorize any URL.
    pub fn with_kafka_ca<T>(&self, scratch: &mut [u8], read: impl FnOnce(&[u8]) -> T) -> Result<T> {
        let mut buffer = SecretBuffer::new(scratch);
        self.data()?
            .get(k::File::CONTENT)?
            .required()?
            .inspect(|value| {
                let count = base64_ng::ct::STANDARD
                    .decode_slice_clear_tail(value.as_bytes(), buffer.as_mut_slice())
                    .map_err(|_| ContractError::Limit)?;
                Ok(read(
                    buffer.as_slice().get(..count).ok_or(ContractError::Limit)?,
                ))
            })?
    }
}
