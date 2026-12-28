use super::*;

// Envelope checks only. The caller verifies chains, key correspondence,
// SAN/CN and issuer authorization. Never construct or retain a private key.
fn pem(value: &str, private: bool) -> Result<()> {
    bound(value.len(), 65_536)?;
    let bad = ContractError::Value;
    let mut lines = value.lines();
    let end = match (private, lines.next()) {
        (false, Some("-----BEGIN CERTIFICATE-----")) => "-----END CERTIFICATE-----",
        (true, Some("-----BEGIN PRIVATE KEY-----")) => "-----END PRIVATE KEY-----",
        (true, Some("-----BEGIN EC PRIVATE KEY-----")) => "-----END EC PRIVATE KEY-----",
        (true, Some("-----BEGIN RSA PRIVATE KEY-----")) => "-----END RSA PRIVATE KEY-----",
        _ => return Err(bad),
    };
    let mut padded = false;
    let mut content = false;
    while let Some(line) = lines.next() {
        if line == end && content && lines.next().is_none() {
            return Ok(());
        }
        if line.is_empty()
            || padded
            || line.len() > 128
            || !base64_ng::ct::STANDARD.validate(line.as_bytes())
        {
            return Err(bad);
        }
        content = true;
        padded = line.ends_with('=');
    }
    Err(bad)
}

pub(super) fn certificate(v: &str) -> Result<()> {
    pem(v, false)
}

pub(super) fn public(v: &Value) -> Result<()> {
    v.with_text(certificate)?
}

pub(super) fn authority(ca: &str, challenge: &str) -> Result<()> {
    certificate(ca)?;
    certificate(challenge)?;
    if ca.lines().eq(challenge.lines()) {
        return Err(ContractError::Combination);
    }
    Ok(())
}

pub(super) fn issued(item: &Value) -> Result<()> {
    output::visit(item, |k, v| match k {
        "crt" => public(v),
        "key" => v.with_text(|s| pem(s, true))?,
        _ => Err(ContractError::Value),
    })?;
    item.required("crt")?;
    item.required("key")?;
    Ok(())
}

fn inspect<T>(
    device: View<'_, m::Device>,
    cert: View<'_, m::Certificate>,
    hub: ResourceId<'_>,
    read: impl FnOnce(&str, &str, &str) -> T,
) -> Result<T> {
    observed(device.get(m::Device::HUB_ID)?, hub.as_str())?;
    let id = device.get(m::Device::ID)?.required()?;
    let public = cert.get(m::Certificate::CRT)?.required()?;
    let private = cert.get(m::Certificate::KEY)?.required()?;
    id.inspect(|id| public.inspect(|crt| private.inspect(|key| read(id, crt, key))))??
}

impl ControlResponse<m::CreateDevice> {
    /// Consume the protected response and store the device ID, certificate
    /// and one-time private key together. Inspect only in a trusted callback;
    /// clear any copies, including those from the generic response view.
    ///
    /// ```compile_fail
    /// # use cloud_sdk_scaleway::{control::{ControlResponse,iot::v1::api::CreateDevice},identity::ResourceId};
    /// fn leak(r: ControlResponse<CreateDevice>, hub: ResourceId<'_>) -> Option<&'static str> {
    ///     r.with_device_identity(hub, |_,_,key| key).ok()
    /// }
    /// ```
    pub fn with_device_identity<T>(
        self,
        hub: ResourceId<'_>,
        read: impl FnOnce(&str, &str, &str) -> T,
    ) -> Result<T> {
        let v = self.data()?;
        inspect(
            v.get(m::CreateDeviceResponse::DEVICE)?.required()?,
            v.get(m::CreateDeviceResponse::CERTIFICATE)?.required()?,
            hub,
            read,
        )
    }
}

impl ControlResponse<m::RenewDeviceCertificate> {
    /// Consume the replacement ID, certificate and private key together.
    /// Verify client cutover separately. Erase any callback-owned copies.
    pub fn with_device_identity<T>(
        self,
        hub: ResourceId<'_>,
        device: ResourceId<'_>,
        read: impl FnOnce(&str, &str, &str) -> T,
    ) -> Result<T> {
        let v = self.data()?;
        let current = v
            .get(m::RenewDeviceCertificateResponse::DEVICE)?
            .required()?;
        observed(current.get(m::Device::ID)?, device.as_str())?;
        inspect(
            current,
            v.get(m::RenewDeviceCertificateResponse::CERTIFICATE)?
                .required()?,
            hub,
            read,
        )
    }
}

impl ControlResponse<m::CreateNetwork> {
    /// Consume the one-time secret in a private store, keyed by network ID.
    /// This does not authorize publication or expose a trusted endpoint.
    pub fn with_network_secret<T>(
        self,
        hub: ResourceId<'_>,
        read: impl FnOnce(&str, &str) -> T,
    ) -> Result<T> {
        let v = self.data()?;
        let network = v.get(m::CreateNetworkResponse::NETWORK)?.required()?;
        observed(network.get(m::Network::HUB_ID)?, hub.as_str())?;
        let id = network.get(m::Network::ID)?.required()?;
        let secret = v.get(m::CreateNetworkResponse::SECRET)?.required()?;
        id.inspect(|id| secret.inspect(|value| read(id, value)))?
    }
}
