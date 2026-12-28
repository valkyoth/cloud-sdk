use super::*;
use crate::endpoint::ReturnedUrl;
use api::{HostingUser as User, ResetHostingPasswordResponse as Reset};
use cloud_sdk_sanitization::SecretBuffer;

const MAX_PASSWORD: usize = 1024;

pub(super) fn https(url: &str) -> Result<()> {
    label(url, 4096)?;
    ReturnedUrl::new(url).map_err(|_| ContractError::Value)?;
    Ok(())
}

fn matches_origin(url: &str, origin: &str, session: bool) -> Result<()> {
    https(url)?;
    let path = url.strip_prefix(origin).ok_or(ContractError::Scope)?;
    if !path.is_empty() && (!path.starts_with('/') || path.starts_with("//")) {
        return Err(ContractError::Scope);
    }
    if session && path.len() <= 1 {
        return Err(ContractError::Value);
    }
    Ok(())
}

pub(super) fn approve(plan: &View<'_, api::Hosting>, origin: &str) -> Result<()> {
    https(origin)?;
    if origin
        .strip_prefix("https://")
        .is_none_or(|v| v.contains('/'))
    {
        return Err(ContractError::Value);
    }
    let platform = plan.get(api::Hosting::PLATFORM)?.required()?;
    let panel = platform.get(api::Platform::CONTROL_PANEL)?.required()?;
    panel
        .get(api::PlatformControlPanel::NAME)?
        .required()?
        .inspect(panel_name)??;
    panel
        .get(api::PlatformControlPanel::URLS)?
        .required()?
        .get(api::PlatformControlPanelUrls::DASHBOARD)?
        .required()?
        .inspect(|url| matches_origin(url, origin, false))?
}

pub(super) fn session(v: &HostingReview<'_>, data: &Value) -> Result<()> {
    let Change::Session(origin) = v.change else {
        return Err(ContractError::Intent);
    };
    if let Some(user) = data.get("username")? {
        equal(user, v.user.ok_or(ContractError::Intent)?)?;
    }
    data.required("url")?
        .with_text(|url| matches_origin(url, origin, true))?
}

impl ControlResponse<api::CreateSession> {
    /// Consume the checked session and expose the sensitive link only inside a
    /// callback. Nothing is opened or followed. Never send the control token.
    ///
    /// ```compile_fail
    /// use cloud_sdk_scaleway::control::{ControlResponse,webhosting::v1::hosting::CreateSession};
    /// fn escape(r:ControlResponse<CreateSession>)->Option<&'static str>{
    ///     r.with_hosting_session(|s|s).ok()
    /// }
    /// ```
    pub fn with_hosting_session<T>(self, read: impl FnOnce(&str) -> T) -> Result<T> {
        self.data()?
            .get(api::Session::URL)?
            .required()?
            .inspect(read)
    }
}

fn password(encoded: &str, scratch: &mut [u8]) -> Result<usize> {
    if encoded.len() > 1368 {
        return Err(ContractError::Limit);
    }
    let n = base64_ng::ct::STANDARD
        .decoded_len(encoded.as_bytes())
        .map_err(|_| ContractError::Value)?;
    if n == 0 {
        return Err(ContractError::Missing);
    }
    if n > MAX_PASSWORD || n > scratch.len() {
        return Err(ContractError::Limit);
    }
    let size = base64_ng::ct::STANDARD
        .decode_slice_clear_tail(encoded.as_bytes(), scratch)
        .map_err(|_| ContractError::Value)?;
    let text = core::str::from_utf8(scratch.get(..size).ok_or(ContractError::Limit)?)
        .map_err(|_| ContractError::Value)?;
    label(text, MAX_PASSWORD)?;
    Ok(size)
}

fn inspect<T>(
    encoded: Result<Presence<Observed<'_>>>,
    plain: Result<Presence<Observed<'_>>>,
    scratch: &mut [u8],
    read: impl FnOnce(&[u8]) -> T,
) -> Result<T> {
    let mut buffer = SecretBuffer::new(scratch);
    let plain = plain?;
    if let Presence::Value(encoded) = encoded? {
        let n = encoded.inspect(|v| password(v, buffer.as_mut_slice()))??;
        let bytes = buffer.as_slice().get(..n).ok_or(ContractError::Limit)?;
        if let Presence::Value(legacy) = plain
            && !legacy.inspect(|v| v.is_empty() || v.as_bytes() == bytes)?
        {
            return Err(ContractError::Combination);
        }
        Ok(read(bytes))
    } else {
        plain.required()?.inspect(|v| {
            label(v, MAX_PASSWORD)?;
            Ok(read(v.as_bytes()))
        })?
    }
}

impl View<'_, User> {
    /// Inspect a temporary panel password, preferring the Base64 field. If
    /// already consumed, no login is synthesized. The scratch buffer is wiped
    /// even on error. Any copies made in the callback are caller-owned.
    pub fn with_hosting_password<T>(
        &self,
        scratch: &mut [u8],
        read: impl FnOnce(&[u8]) -> T,
    ) -> Result<T> {
        inspect(
            self.get(User::ONE_TIME_PASSWORD_B64),
            self.get(User::ONE_TIME_PASSWORD),
            scratch,
            read,
        )
    }
}

impl View<'_, Reset> {
    /// Inspect one password reset response. Never log the callback argument.
    ///
    /// ```compile_fail
    /// use cloud_sdk_scaleway::control::{View,webhosting::v1::hosting::ResetHostingPasswordResponse};
    /// fn escape<'a>(v:View<'a,ResetHostingPasswordResponse>,buf:&'a mut[u8])->Option<&'a[u8]>{
    ///     v.with_hosting_password(buf,|s|s).ok()
    /// }
    /// ```
    pub fn with_hosting_password<T>(
        &self,
        scratch: &mut [u8],
        read: impl FnOnce(&[u8]) -> T,
    ) -> Result<T> {
        inspect(
            self.get(Reset::ONE_TIME_PASSWORD_B64),
            self.get(Reset::ONE_TIME_PASSWORD),
            scratch,
            read,
        )
    }
}

pub(super) fn check_password(item: &Value, reset: bool) -> Result<()> {
    let mut scratch = [0; MAX_PASSWORD];
    if reset {
        View::<Reset>::new(item)?.with_hosting_password(&mut scratch, |_| ())
    } else if item
        .get("one_time_password_b64")?
        .is_some_and(|v| v.kind() != Json::Null)
        || item
            .get("one_time_password")?
            .is_some_and(|v| v.kind() != Json::Null)
    {
        View::<User>::new(item)?.with_hosting_password(&mut scratch, |_| ())
    } else {
        Ok(())
    }
}
