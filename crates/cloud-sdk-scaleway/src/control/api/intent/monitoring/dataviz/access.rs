use super::*;
use cloud_sdk_sanitization::SecretBuffer;

pub(super) fn username(name: &str) -> Result<()> {
    label(name, 128)?;
    valid(ResourceName::new(name).is_ok())
}

pub(super) fn password(raw: &str) -> Result<()> {
    label(raw, 4096)?;
    valid(raw.len() >= 12)
}

// Admit a single framed public certificate. This does not verify X.509.
pub(super) fn pem(raw: &str) -> Result<()> {
    bound(raw.len(), 65_536)?;
    let mut lines = raw.lines();
    valid(lines.next() == Some("-----BEGIN CERTIFICATE-----"))?;
    valid(lines.next_back() == Some("-----END CERTIFICATE-----"))?;
    let mut data = false;
    let mut last = false;
    for line in lines {
        valid(
            !last
                && !line.is_empty()
                && line.len() <= 128
                && base64_ng::ct::STANDARD.validate(line.as_bytes()),
        )?;
        last = line.ends_with('=');
        data = true;
    }
    valid(data)
}

fn child(s: Subject<'_>, v: &Value, kind: &str, key: &str) -> Result<()> {
    regional(s, v)?;
    let id = required(s, "deployment_id")?;
    equal(v.required("deployment_id")?, id)?;
    if let Some(name) = text(s, "name")?
        && s.query("name").is_some()
    {
        same(
            v.required(if kind == "users" { "username" } else { "name" })?
                .with_text(|x| x.contains(name))?,
        )?;
    }
    srn(s, v, kind, v.required(key)?, Some(("deployments", id)))
}

pub(super) fn user(s: Subject<'_>, v: &Value) -> Result<()> {
    child(s, v, "users", "username")?;
    v.required("username")?.with_text(username)??;
    echo_input(s, v, "username")
}

pub(super) fn certificate(s: Subject<'_>, v: &Value) -> Result<()> {
    child(s, v, "certificates", "id")?;
    identity(s, v, "certificate_id")?;
    check_text(v, "name", 255)?;
    v.required("content")?.with_text(pem)??;
    if s.get("content").is_some() {
        echo_input(s, v, "content")?;
        echo_input(s, v, "name")?;
    }
    Ok(())
}

pub(super) fn authority(s: Subject<'_>, v: &Value) -> Result<()> {
    if let Some(id) = v.get("deployment_id")? {
        equal(id, required(s, "deployment_id")?)?;
    }
    valid(
        v.required("name")?
            .with_text(|f| f.len() <= 255 && !f.starts_with('.') && ResourceName::new(f).is_ok())?,
    )?;
    valid(v.required("content_type")?.with_text(|x| {
        matches!(
            x,
            "application/octet-stream"
                | "application/x-pem-file"
                | "application/x-x509-ca-cert"
                | "application/pkix-cert"
                | "text/plain"
        )
    })?)?;
    let len = v
        .required("content")?
        .with_text(|encoded| base64_ng::ct::STANDARD.decoded_len(encoded.as_bytes()))?
        .map_err(|_| ContractError::Value)?;
    valid(len > 0)?;
    bound(len, 262_144)
}

impl ControlResponse<d::DownloadDeploymentCertificateAuthority> {
    /// Inspect untrusted CA bytes in temporary storage, wiped on every exit.
    /// Independently verify the trust anchor and deployment before using it.
    pub fn with_dataviz_ca<T>(
        &self,
        scratch: &mut [u8],
        read: impl FnOnce(&[u8]) -> T,
    ) -> Result<T> {
        let mut guarded = SecretBuffer::new(scratch);
        self.data()?
            .get(d::ScwFile::CONTENT)?
            .required()?
            .inspect(|encoded| {
                let n = base64_ng::ct::STANDARD
                    .decode_slice_clear_tail(encoded.as_bytes(), guarded.as_mut_slice())
                    .map_err(|_| ContractError::Limit)?;
                Ok(read(
                    guarded.as_slice().get(..n).ok_or(ContractError::Limit)?,
                ))
            })?
    }
}
