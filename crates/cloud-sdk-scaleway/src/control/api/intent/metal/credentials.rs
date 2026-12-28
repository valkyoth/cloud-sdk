use super::*;
use crate::endpoint::ReturnedUrl;

pub(super) fn bmc(s: Subject<'_>, data: &Value) -> Result<()> {
    equal(data.required("zone")?, zone(s)?.as_str())?;
    let server = required(s, "server_id")?;
    equal(data.required("server_id")?, server)?;
    data.required("url")?.with_text(|url| {
        ReturnedUrl::new(url)
            .map(|_| ())
            .map_err(|_| ContractError::Value)
    })??;
    data.required("login")?.with_text(|v| label(v, 256))??;
    data.required("password")?.with_text(|v| label(v, 4096))??;
    data.required("expires_at")?.with_text(Timestamp::parse)??;
    if let Some(value) = data.get("srn")? {
        value.with_text(|v| {
            let srn = Srn::parse(v).map_err(|_| ContractError::Value)?;
            srn.verify_scope(
                cloud_sdk::service_id!("baremetal"),
                s.destination.locality(),
                Some(("servers", server)),
                "bmc-access",
            )
            .map_err(|_| ContractError::Scope)
        })??;
    }
    Ok(())
}

impl View<'_, bm::BMCAccess> {
    /// Inspect the protected login and password only after comparing the
    /// entire HTTPS URL with a trusted selection and checking expiry at use.
    /// Never derive a destination from this observation. Supply a fresh UTC
    /// reading each time. This does not open a connection or cache a password.
    pub fn with_active_console<R>(
        &self,
        expected_url: &str,
        now: Timestamp,
        read: impl FnOnce(&str, &str) -> R,
    ) -> Result<R> {
        let expires = self
            .get(bm::BMCAccess::EXPIRES_AT)?
            .required()?
            .inspect(Timestamp::parse)??;
        if now >= expires {
            return Err(ContractError::Intent);
        }
        if !self
            .get(bm::BMCAccess::URL)?
            .required()?
            .inspect(|s| s == expected_url)?
        {
            return Err(ContractError::Scope);
        }
        let login = self.get(bm::BMCAccess::LOGIN)?.required()?;
        let password = self.get(bm::BMCAccess::PASSWORD)?.required()?;
        login.inspect(|user| password.inspect(|secret| read(user, secret)))?
    }
}

impl View<'_, bm::Server> {
    /// Inspect a ready rescue environment without exposing its password in
    /// debug output. A pending reboot is not proof of rescue access.
    pub fn with_rescue_login<R>(&self, read: impl FnOnce(&str, &str) -> R) -> Result<R> {
        if !self
            .get(bm::Server::BOOT_TYPE)?
            .required()?
            .inspect(|s| s == "rescue")?
            || !self
                .get(bm::Server::STATUS)?
                .required()?
                .inspect(|s| s == "ready")?
        {
            return Err(ContractError::Intent);
        }
        let rescue = self.get(bm::Server::RESCUE_SERVER)?.required()?;
        let user = rescue.get(bm::ServerRescueServer::USER)?.required()?;
        let password = rescue.get(bm::ServerRescueServer::PASSWORD)?.required()?;
        user.inspect(|user| password.inspect(|secret| read(user, secret)))?
    }
}
