use super::*;
use crate::control::k8s::v1::api::{File, GetClusterKubeConfig, GetUserData};
use cloud_sdk_sanitization::SecretBuffer;

pub(super) const LIMIT: usize = 1024 * 1024;

pub(super) fn key(value: &str) -> Result<()> {
    ResourceName::new(value)
        .map(|_| ())
        .map_err(|_| ContractError::Value)
}

pub(super) fn response(kubeconfig: bool, data: &Value) -> Result<()> {
    // Metadata is never used as a path or a content negotiation instruction.
    for field in ["name", "content_type"] {
        if let Some(value) = data.get(field)? {
            value.with_text(|v| bounded(v, 1024))??;
        }
    }
    data.required("content")?.with_text(|encoded| {
        let n = base64_ng::ct::STANDARD
            .decoded_len(encoded.as_bytes())
            .map_err(|_| ContractError::Value)?;
        if n > LIMIT {
            return Err(ContractError::Limit);
        }
        if kubeconfig && n == 0 {
            return Err(ContractError::Missing);
        }
        Ok(())
    })?
}

fn inspect<T>(
    view: Result<View<'_, File>>,
    scratch: &mut [u8],
    read: impl FnOnce(&[u8]) -> Result<T>,
) -> Result<T> {
    let mut buffer = SecretBuffer::new(scratch);
    let encoded = view?.get(File::CONTENT)?.required()?;
    encoded.inspect(|value| {
        let n = base64_ng::ct::STANDARD
            .decode_slice_clear_tail(value.as_bytes(), buffer.as_mut_slice())
            .map_err(|_| ContractError::Limit)?;
        read(buffer.as_slice().get(..n).ok_or(ContractError::Limit)?)
    })?
}

impl ControlResponse<GetClusterKubeConfig> {
    /// Decode protected kubeconfig into caller storage, cleared on every return.
    /// The callback cannot return a borrow of the decoded contents. A redacted
    /// request is not proof of harmless content. Never log the file, execute
    /// embedded commands or trust returned server addresses automatically.
    ///
    /// ```compile_fail
    /// # use cloud_sdk_scaleway::control::{ControlResponse,k8s::v1::api::GetClusterKubeConfig};
    /// fn retain<'a>(r: &ControlResponse<GetClusterKubeConfig>, buf: &'a mut [u8]) -> Option<&'a str> {
    ///     r.with_kubeconfig(buf, |text| text).ok()
    /// }
    /// ```
    pub fn with_kubeconfig<T>(
        &self,
        scratch: &mut [u8],
        read: impl FnOnce(&str) -> T,
    ) -> Result<T> {
        inspect(self.data(), scratch, |bytes| {
            let text = core::str::from_utf8(bytes).map_err(|_| ContractError::Value)?;
            if text.trim().is_empty() || text.contains('\0') {
                return Err(ContractError::Value);
            }
            Ok(read(text))
        })
    }
}

impl ControlResponse<GetUserData> {
    /// Examine one pool user-data file as bytes. The entire scratch buffer
    /// is cleared after the callback, including on decode or capacity errors.
    pub fn with_pool_user_data<T>(
        &self,
        scratch: &mut [u8],
        read: impl FnOnce(&[u8]) -> T,
    ) -> Result<T> {
        inspect(self.data(), scratch, |bytes| Ok(read(bytes)))
    }
}
