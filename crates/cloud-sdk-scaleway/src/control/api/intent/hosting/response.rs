use super::*;
use crate::workflow::TaskState;
use api::Hosting as H;
use cloud_sdk::async_resource::AsyncResourceStatus as State;
use core::net::{Ipv4Addr, Ipv6Addr};

pub(super) fn check(s: Subject<'_>, op: &str, v: &HostingReview<'_>, data: &Value) -> Result<()> {
    match op {
        offers::ListOffers::ID => {
            let rows = data.required("offers")?.array()?;
            unique(rows, "id", 100)?;
            for item in rows {
                catalog::offer(s, item)?;
            }
        }
        api::ListHostings::ID => {
            let rows = data.required("hostings")?.array()?;
            unique(rows, "id", 100)?;
            for item in rows {
                hosting(s, v, item, true)?;
            }
        }
        api::GetHosting::ID
        | api::CreateHosting::ID
        | api::UpdateHosting::ID
        | api::DeleteHosting::ID
        | api::DeleteHostingDomains::ID
        | api::ResetHosting::ID
        | api::UpdateHostingFreeDomain::ID => hosting(s, v, data, false)?,
        api::AddCustomDomain::ID | api::RemoveCustomDomain::ID | api::MigrateControlPanel::ID => {
            hosting(s, v, data, true)?
        }
        api::GetResourceSummary::ID => {
            for field in [
                "databases_count",
                "mail_accounts_count",
                "ftp_accounts_count",
                "websites_count",
            ] {
                data.required(field)?.unsigned()?;
            }
        }
        api::CreateSession::ID => panel::session(v, data)?,
        api::ResetHostingPassword::ID => {
            if let Some(user) = data.get("username")? {
                equal(user, v.user.ok_or(ContractError::Intent)?)?;
            }
            panel::check_password(data, true)?;
        }
        _ => return Err(ContractError::Route),
    }
    Ok(())
}

fn identity(s: Subject<'_>, data: &Value) -> Result<()> {
    context(s, data)?;
    let id = data.required("id")?;
    id.with_text(uuid)??;
    if let Some(expected) = s.path("hosting_id") {
        echo(id, expected)?;
    }
    data.required("project_id")?.with_text(uuid)??;
    equal(data.required("region")?, region(s)?.as_str())?;
    if let Some(srn) = data.get("srn")? {
        srn.with_text(|name| {
            let srn = Srn::parse(name).map_err(|_| ContractError::Value)?;
            srn.verify_scope(
                cloud_sdk::service_id!("webhosting"),
                s.destination.locality(),
                None,
                "hostings",
            )
            .map_err(|_| ContractError::Scope)?;
            equal(id, srn.resource_id())
        })??;
    }
    times(data, "created_at", "updated_at")?;
    Ok(())
}

fn domains(s: Subject<'_>, v: &HostingReview<'_>, data: &Value, ready: bool) -> Result<()> {
    let old = data
        .get("domain")?
        .filter(|x| !x.with_text(str::is_empty).unwrap_or(false));
    if let Some(name) = old {
        name.with_text(plans::free_domain)??;
    }
    let mut custom = None;
    let mut free = None;
    if let Some(info) = data.get("domain_info")? {
        if let Some(sub) = info
            .get("subdomain")?
            .filter(|x| !x.with_text(str::is_empty).unwrap_or(false))
        {
            sub.with_text(plans::free_domain)??;
            free = Some(sub);
        }
        if let Some(object) = info.get("custom_domain")? {
            let name = object.required("domain")?;
            name.with_text(domain)??;
            custom = Some(name);
            if let Some(automatic) = object.get("auto_config_domain_dns")? {
                let mode = dns_observation(automatic)?;
                if let Change::Order(order) = v.change
                    && order.dns != mode
                {
                    return Err(ContractError::Scope);
                }
            }
        }
    }
    if let Some(old) = old
        && (custom.is_some() || free.is_some())
        && !old.with_text(|d| {
            custom.is_some_and(|x| equal(x, d).is_ok()) || free.is_some_and(|x| equal(x, d).is_ok())
        })?
    {
        return Err(ContractError::Scope);
    }
    if let Some(filter) = s.query("domain")
        && ![old, custom, free]
            .into_iter()
            .flatten()
            .any(|d| echo(d, filter).is_ok())
    {
        return Err(ContractError::Scope);
    }
    if let Some(prefix) = s.get("subdomain")
        && (ready || free.is_some())
    {
        let prefix = prefix.text()?;
        if !free
            .ok_or(ContractError::Missing)?
            .with_text(|v| v.split('.').next() == Some(prefix))?
        {
            return Err(ContractError::Scope);
        }
    }
    match v.change {
        Change::Order(order) => {
            if let Some(expected) = order.domain {
                if ready || custom.is_some() {
                    equal(custom.or(old).ok_or(ContractError::Missing)?, expected)?;
                }
            } else if custom.is_some() {
                return Err(ContractError::Scope);
            }
        }
        Change::Attach(name) if ready => equal(custom.ok_or(ContractError::Missing)?, name)?,
        Change::Detach(_) if ready && custom.is_some() => return Err(ContractError::Scope),
        Change::FreeDomain(name) if ready => equal(free.ok_or(ContractError::Missing)?, name)?,
        _ => {}
    }
    Ok(())
}

pub(super) fn dns_observation(obj: &Value) -> Result<HostingDns> {
    let flag = |name| -> Result<bool> {
        Ok(obj
            .get(name)?
            .map(Value::boolean)
            .transpose()?
            .unwrap_or(false))
    };
    plans::dns_flags(
        flag("nameservers")?,
        flag("web_records")?,
        flag("mail_records")?,
        flag("all_records")?,
        flag("none")?,
    )
}

fn addresses(item: &Value) -> Result<()> {
    for (key, v4) in [("ipv4", true), ("ipv6", false)] {
        if let Some(ip) = item.get(key)?
            && !ip.with_text(|v| {
                v.is_empty()
                    || if v4 {
                        v.parse::<Ipv4Addr>().is_ok()
                    } else {
                        v.parse::<Ipv6Addr>().is_ok()
                    }
            })?
        {
            return Err(ContractError::Value);
        }
    }
    Ok(())
}

fn hosting(s: Subject<'_>, v: &HostingReview<'_>, data: &Value, summary: bool) -> Result<()> {
    identity(s, data)?;
    let status = data.required("status")?;
    status.with_text(identifier)??;
    if let Some(filters) = array(s, "statuses", 16)?
        && !filters.iter().any(|f| echo(status, f).is_ok())
    {
        return Err(ContractError::Scope);
    }
    let ready = status.with_text(|name| name == "ready")?;
    domains(s, v, data, ready)?;
    if summary {
        if data.get("user")?.is_some() {
            return Err(ContractError::Value);
        }
        if let Change::Migrate(offer) = v.change
            && ready
        {
            offer
                .catalog
                .get(offers::Offer::NAME)?
                .required()?
                .inspect(|name| equal(data.required("offer_name")?, name))??;
        }
        return Ok(());
    }

    addresses(data)?;
    let target = match v.change {
        Change::Order(order) => Some(order.offer),
        Change::Update(edit) => edit.offer,
        _ => None,
    };
    if let Some(offer) = data.get("offer")? {
        catalog::offer(s, offer)?;
        if let Some(target) = target {
            if ready || matches!(v.change, Change::Order(_)) {
                equal(offer.required("id")?, target.id)?;
            }
            if ready {
                provisioned_options(offer, target)?;
            }
        }
    } else if ready && target.is_some() {
        return Err(ContractError::Missing);
    }
    if let Some(platform) = data.get("platform")? {
        addresses(platform)?;
        if let Some(host) = platform.get("hostname")? {
            host.with_text(domain)??;
        }
        if let Some(panel) = platform.get("control_panel")? {
            let name = panel.required("name")?;
            name.with_text(identifier)??;
            if let Some(expected) = target
                && ready
            {
                equal(name, expected.panel)?;
            }
            if let Some(urls) = panel.get("urls")? {
                for key in ["dashboard", "webmail"] {
                    if let Some(url) = urls.get(key)? {
                        url.with_text(panel::https)??;
                    }
                }
            }
        }
    }
    if let Some(user) = data.get("user")? {
        let username = user.required("username")?;
        username.with_text(identifier)??;
        if let Some(expected) = v.user {
            equal(username, expected)?;
        }
        if let Some(email_addr) = user.get("contact_email")? {
            email_addr.with_text(email)??;
            if let Some(expected) = s.get("email")
                && ready
            {
                echo(email_addr, expected)?;
            }
        } else if ready && s.get("email").is_some() {
            return Err(ContractError::Missing);
        }
        panel::check_password(user, false)?;
    } else if ready && s.get("email").is_some() {
        return Err(ContractError::Missing);
    }
    if let Some(term) = data.get("commitment")? {
        times(term, "start_at", "end_at")?;
        let agreement = term.required("offer_commitment")?;
        catalog::check_term(agreement)?;
        if let Some(expected) = s.get("offer_commitment_id") {
            echo(agreement.required("id")?, expected)?;
            catalog::receipt(agreement, target.ok_or(ContractError::Intent)?)?;
        } else if matches!(v.change, Change::Order(_)) {
            return Err(ContractError::Scope);
        }
        if let Change::Update(edit) = v.change
            && let Some((id, decision)) = edit.terminate
        {
            equal(agreement.required("id")?, id)?;
            if ready && term.required("delete_hosting_at_end")?.boolean()? != decision {
                return Err(ContractError::Scope);
            }
        }
    } else if ready
        && (s.get("offer_commitment_id").is_some()
            || s.get("delete_hosting_after_commitment").is_some())
    {
        return Err(ContractError::Missing);
    }
    if ready
        && let Some(protected) = flag(s, "protected")?
        && data.required("protected")?.boolean()? != protected
    {
        return Err(ContractError::Scope);
    }
    let values = data
        .get("tags")?
        .map(Value::array)
        .transpose()?
        .unwrap_or_default();
    if values.len() > 128 {
        return Err(ContractError::Limit);
    }
    for (i, t) in values.iter().enumerate() {
        t.with_text(tag)??;
        if t.with_text(|name| values.iter().take(i).any(|e| equal(e, name).is_ok()))? {
            return Err(ContractError::Duplicate);
        }
    }
    if ready
        && let Some(expected) = array(s, "tags", 128)?
        && (expected.len() != values.len()
            || !expected
                .iter()
                .all(|p| values.iter().any(|v| echo(v, p).is_ok())))
    {
        return Err(ContractError::Scope);
    }
    Ok(())
}

fn provisioned_options(offer: &Value, spec: &HostingOffer<'_>) -> Result<()> {
    for opt in spec.options {
        let mut matched = false;
        for row in offer.required("options")?.array()? {
            if equal(row.required("id")?, opt.id).is_ok() {
                matched = row.required("current_value")?.signed()? == i64::from(opt.quantity);
            }
        }
        if !matched {
            return Err(ContractError::Scope);
        }
    }
    Ok(())
}

impl View<'_, H> {
    /// Observe provisioning, not DNS validation or deletion completion.
    /// Use a bounded waiter and verify final resources independently.
    pub fn hosting_state(&self) -> Result<TaskState> {
        let state = self.get(H::STATUS)?.required()?.inspect(|s| match s {
            "delivering" | "migrating" | "updating" | "payment_pending" => {
                TaskState::Known(State::Running)
            }
            "payment_failed" | "error" => TaskState::Known(State::Failed),
            "ready" => TaskState::Known(State::Succeeded),
            _ => TaskState::Unknown,
        })?;
        if state == TaskState::Known(State::Succeeded)
            && (!matches!(self.get(H::USER)?, Presence::Value(_))
                || !matches!(self.get(H::OFFER)?, Presence::Value(_))
                || !matches!(self.get(H::PROVIDER)?,Presence::Value(p) if p.inspect(|v|matches!(v,"elements"|"dedibox"))?))
        {
            return Ok(TaskState::Unknown);
        }
        Ok(state)
    }
}
