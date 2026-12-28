use super::*;
use cloud_sdk_sanitization::SecretBuffer;

const MAX_CA_BASE64: usize = 256 * 1024;

/// Temporarily borrow an owned UTF-8 password input, clearing the caller's
/// buffer on return or error. Prepare and execute the borrowing record inside
/// the callback. For async calls, keep a caller-owned `SecretBuffer` alive
/// until the future completes or is dropped. Never log the wire inspection.
///
/// ```compile_fail
/// use cloud_sdk_scaleway::control::rabbitmq::with_password;
/// fn escape(input: &mut [u8]) -> Option<&str> {
///     with_password(input, |password| password).ok()
/// }
/// ```
pub fn with_password<T>(input: &mut [u8], apply: impl FnOnce(&str) -> T) -> Result<T> {
    let protected = SecretBuffer::new(input);
    if protected.as_slice().len() > 256 {
        return Err(ContractError::Limit);
    }
    let value = core::str::from_utf8(protected.as_slice()).map_err(|_| ContractError::Value)?;
    password(value)?;
    Ok(apply(value))
}

pub(super) fn password(value: &str) -> Result<()> {
    // Local minimum for an administrative credential, not an engine policy.
    label(value, 256)?;
    if value.chars().count() < 12 {
        return Err(ContractError::Value);
    }
    Ok(())
}

pub(super) fn user(s: Subject<'_>, item: &Value) -> Result<()> {
    let id = required(s, "deployment_id")?;
    provenance(s, item, "users", "username", Some(id))?;
    equal(item.required("deployment_id")?, id)?;
    let user = item.required("username")?;
    user.with_text(username)??;
    if let Some(expected) = s.get("username") {
        echo(user, expected)?;
    }
    if let Some(Part::Text(expected)) = s.query("name")
        && !user.with_text(|v| v.contains(expected))?
    {
        return Err(ContractError::Scope);
    }
    Ok(())
}

// None of the response contracts returns broker credentials. Check even
// unknown extensions once, within the protected decoder's depth bound.
pub(super) fn unexpected_secrets(item: &Value) -> Result<()> {
    match item.kind() {
        Json::Object => output::visit(item, |key, value| {
            if matches!(
                key,
                "password"
                    | "user_password"
                    | "access_token"
                    | "private_key"
                    | "password_hash"
                    | "credentials"
            ) {
                return Err(ContractError::Value);
            }
            unexpected_secrets(value)
        }),
        Json::Array => {
            for value in item.array()? {
                unexpected_secrets(value)?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

pub(super) fn certificate(s: Subject<'_>, file: &Value) -> Result<()> {
    if let Some(id) = file.get("deployment_id")? {
        equal(id, required(s, "deployment_id")?)?;
    }
    if let Some(region) = file.get("region")? {
        equal(region, Region::FrPar.as_str())?;
    }
    if let Some(name) = file.get("name")? {
        name.with_text(|v| {
            label(v, 255)?;
            if v.starts_with('.')
                || !v
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
            {
                return Err(ContractError::Value);
            }
            Ok(())
        })??;
    }
    if let Some(mime) = file.get("content_type")?
        && !mime.with_text(|v| {
            matches!(
                v,
                "application/octet-stream"
                    | "application/x-pem-file"
                    | "application/x-x509-ca-cert"
                    | "application/pkix-cert"
                    | "text/plain"
            )
        })?
    {
        return Err(ContractError::Value);
    }
    // C14 has already validated the canonical Base64 in scaleway.std.File.
    file.required("content")?
        .with_text(|v| label(v, MAX_CA_BASE64))??;
    Ok(())
}

impl View<'_, mq::File> {
    /// Decode the untrusted CA file in caller storage, wiped on every exit.
    /// No path is written and no trust is installed. Validate the bytes
    /// and independently verify the trust anchor in the external TLS client.
    ///
    /// ```compile_fail
    /// use cloud_sdk_scaleway::control::{View,messageq::v1alpha1::api::File};
    /// fn escape<'a>(ca: View<'a, File>, out: &'a mut [u8]) -> Option<&'a [u8]> {
    ///     ca.with_rabbitmq_ca(out, |bytes| bytes).ok()
    /// }
    /// ```
    pub fn with_rabbitmq_ca<T>(
        &self,
        scratch: &mut [u8],
        read: impl FnOnce(&[u8]) -> T,
    ) -> Result<T> {
        let mut protected = SecretBuffer::new(scratch);
        self.get(mq::File::CONTENT)?
            .required()?
            .inspect(|encoded| {
                let n = base64_ng::STANDARD
                    .decode_slice(encoded.as_bytes(), protected.as_mut_slice())
                    .map_err(|_| ContractError::Limit)?;
                let bytes = protected.as_slice().get(..n).ok_or(ContractError::Limit)?;
                Ok(read(bytes))
            })?
    }
}
