use super::*;
use apple_silicon::v1alpha1::api::{Commitment, OS};

pub(super) fn request(s: Subject<'_>, action: &str, review: &AppleReview<'_>) -> Result<()> {
    if matches!(action, "CreateServer" | "BatchCreateServers") {
        return order(s, review);
    }
    let current = review.server.ok_or(ContractError::Intent)?.data()?;
    same(current.get(Server::ID)?.required()?, text(s, "server_id")?)?;
    same(current.get(Server::ZONE)?.required()?, zone(s)?.as_str())?;
    same(current.get(Server::PROJECT_ID)?.required()?, project(s)?)?;
    if let Some(org) = s.account().organization() {
        same(
            current.get(Server::ORGANIZATION_ID)?.required()?,
            org.as_str(),
        )?;
    }
    let ready = current.get(Server::STATUS)?.required()?.inspect(|state| {
        state == "ready"
            || state == "error"
                && matches!(
                    action,
                    "DeleteServer" | "ReinstallServer" | "StartConnectivityDiagnostic"
                )
    })?;
    if !ready || !current.get(Server::DELIVERED)?.required()? {
        return Err(ContractError::Intent);
    }
    if current.get(Server::DELETION_SCHEDULED)?.required()?
        && !matches!(action, "DeleteServer" | "StartConnectivityDiagnostic")
        && !matches!(s.get("schedule_deletion"), Some(Part::Bool(false)))
    {
        return Err(ContractError::Intent);
    }
    if matches!(action, "RebootServer" | "ReinstallServer") {
        // These effects never authorize a change of billing terms. Require
        // the complete baseline before allowing the irreversible action.
        lease::commitment(&current)?;
        current.get(Server::PUBLIC_BANDWIDTH_BPS)?.required()?;
        for field in [Server::CREATED_AT, Server::DELETABLE_AT] {
            current
                .get(field)?
                .required()?
                .inspect(Timestamp::parse)??;
        }
    }
    match action {
        "DeleteServer" => lease::release(s, review, &current),
        "RebootServer" => review.require(Effect::Reboot),
        "ReinstallServer" => {
            review.require(Effect::Erase)?;
            let offer = review.offer.ok_or(ContractError::Intent)?.data()?;
            lease::bind_offer(s, &current, &offer)?;
            catalog::installation(s, review, &offer)?;
            Ok(())
        }
        "StartConnectivityDiagnostic" => Ok(()),
        "UpdateServer" => {
            let lease = review.lease.ok_or(ContractError::Intent)?;
            let now = lease::clock(review, &current)?;
            let due = lease.change(s, &current, now)?;
            if let Some(Part::Bool(schedule)) = s.get("schedule_deletion") {
                if *schedule == current.get(Server::DELETION_SCHEDULED)?.required()? {
                    return Err(ContractError::Combination);
                }
                if now >= due
                    || *schedule
                        && (s.get("commitment_type").is_some()
                            || lease::commitment(&current)? == AppleCommitment::RenewedMonthly)
                {
                    return Err(ContractError::Combination);
                }
                review.require(if *schedule {
                    Effect::ScheduleDeletion
                } else {
                    Effect::CancelDeletion
                })?;
            }
            if let Some(Part::Bool(enabled)) = s.get("enable_vpc") {
                let previous = if *enabled {
                    "vpc_disabled"
                } else {
                    "vpc_enabled"
                };
                same(current.get(Server::VPC_STATUS)?.required()?, previous)?;
                review.require(if *enabled {
                    Effect::EnableVpc
                } else {
                    Effect::DisableVpc
                })?;
            }
            runners::applied(s, review)
        }
        _ => Err(ContractError::Route),
    }
}

fn order(s: Subject<'_>, review: &AppleReview<'_>) -> Result<()> {
    let count = match s.get("requests") {
        Some(Part::Array(entries)) => {
            if entries.is_empty() || entries.len() > 100 {
                return Err(ContractError::Limit);
            }
            for (i, item) in entries.iter().enumerate() {
                let requested = required(object(item)?, "name")?;
                name(requested)?;
                if review.names.get(i).copied() != Some(requested) {
                    return Err(ContractError::Intent);
                }
                if review.names.iter().take(i).any(|s| *s == requested) {
                    return Err(ContractError::Duplicate);
                }
            }
            entries.len()
        }
        None if review.names == [text(s, "name")?] => 1,
        _ => return Err(ContractError::Intent),
    };
    if review.names.len() != count {
        return Err(ContractError::Intent);
    }
    let lease = review.lease.ok_or(ContractError::Intent)?;
    let offer = lease.order(s, count)?;
    catalog::installation(s, review, &offer)?;
    if matches!(s.get("enable_vpc"), Some(Part::Bool(true))) {
        review.require(Effect::EnableVpc)?;
    }
    runners::applied(s, review)
}

pub(super) fn response(s: Subject<'_>, spec: &Spec, action: &str, data: &Value) -> Result<()> {
    match action {
        "StartConnectivityDiagnostic" => data.required("diagnostic_id")?.with_text(id)?,
        "GetConnectivityDiagnostic" => diagnostic(s, data),
        "ListServers" => {
            let list = data.required("servers")?.array()?;
            unique(list, Some("id"), 100)?;
            for item in list {
                server(s, item)?;
            }
            Ok(())
        }
        "GetServer" => {
            equal(data.required("id")?, text(s, "server_id")?)?;
            server(s, data)
        }
        "CreateServer" | "BatchCreateServers" => {
            let review = review::checked(s, spec, s.intent)?;
            let lease = review.lease.ok_or(ContractError::Intent)?;
            let items = if action == "CreateServer" {
                core::slice::from_ref(data)
            } else {
                data.required("servers")?.array()?
            };
            if items.len() != review.names.len() {
                return Err(ContractError::Combination);
            }
            unique(items, Some("id"), 100)?;
            unique(items, Some("name"), 100)?;
            for item in items {
                server(s, item)?;
                equal(item.required("type")?, text(s, "type")?)?;
                if !item
                    .required("name")?
                    .with_text(|n| review.names.contains(&n))?
                {
                    return Err(ContractError::Scope);
                }
                lease.verify(item, None)?;
                configuration(s, None, item)?;
                catalog::check_install(s, item, review, &lease.offer.data()?)?;
                runners::verify_applied(s, item)?;
            }
            Ok(())
        }
        "UpdateServer" | "RebootServer" | "ReinstallServer" => {
            let review = review::checked(s, spec, s.intent)?;
            let old = review.server.ok_or(ContractError::Intent)?.data()?;
            equal(data.required("id")?, text(s, "server_id")?)?;
            server(s, data)?;
            old.get(Server::TYPE_)?
                .required()?
                .inspect(|kind| equal(data.required("type")?, kind))??;
            let created = old
                .get(Server::CREATED_AT)?
                .required()?
                .inspect(Timestamp::parse)??;
            if timestamp(data, "created_at")? != Some(created) {
                return Err(ContractError::Scope);
            }
            configuration(s, Some(&old), data)?;
            if action == "UpdateServer" {
                review
                    .lease
                    .ok_or(ContractError::Intent)?
                    .verify(data, review.now)?;
                runners::verify_applied(s, data)?;
            } else {
                unchanged_terms(&old, data)?;
            }
            if action == "ReinstallServer" {
                let offer = review.offer.ok_or(ContractError::Intent)?.data()?;
                catalog::check_install(s, data, review, &offer)?;
            } else if let Presence::Value(os) = old.get(Server::OS)? {
                os.get(OS::ID)?
                    .required()?
                    .inspect(|value| equal(data.required("os")?.required("id")?, value))??;
            }
            Ok(())
        }
        _ => Err(ContractError::Route),
    }
}

fn configuration(s: Subject<'_>, old: Option<&View<'_, Server>>, data: &Value) -> Result<()> {
    let scheduled = match s.get("schedule_deletion") {
        Some(Part::Bool(expected)) => *expected,
        _ => false, // creation or a change to an unscheduled server
    };
    match data.get("deletion_scheduled")? {
        Some(value) if value.boolean()? != scheduled => return Err(ContractError::Scope),
        None if old.is_some() => return Err(ContractError::Missing),
        _ => {}
    }
    if let Some(old) = old {
        if let Some(expected) = s.get("name") {
            echo(data.required("name")?, expected)?;
        } else {
            old.get(Server::NAME)?
                .required()?
                .inspect(|name| equal(data.required("name")?, name))??;
        }
        if let Presence::Value(updated) = old.get(Server::UPDATED_AT)?
            && let Some(result) = timestamp(data, "updated_at")?
            && result < updated.inspect(Timestamp::parse)??
        {
            return Err(ContractError::Scope);
        }
    }
    if let Some(Part::Bool(enabled)) = s.get("enable_vpc") {
        let expected = if *enabled {
            "vpc_enabled"
        } else {
            "vpc_disabled"
        };
        let matches = data
            .required("vpc_status")?
            .with_text(|x| x == expected || x == "vpc_updating")?;
        if !matches {
            return Err(ContractError::Scope);
        }
    } else if let Some(old) = old
        && let Presence::Value(previous) = old.get(Server::VPC_STATUS)?
        && let Some(actual) = data.get("vpc_status")?
    {
        previous.inspect(|prior| {
            if matches!(prior, "vpc_enabled" | "vpc_disabled") {
                return equal(actual, prior);
            }
            Ok(())
        })??;
    }
    Ok(())
}

fn unchanged_terms(old: &View<'_, Server>, data: &Value) -> Result<()> {
    let kind = old.get(Server::COMMITMENT)?.required()?;
    let actual = data.required("commitment")?;
    kind.get(Commitment::TYPE_)?
        .required()?
        .inspect(|v| equal(actual.required("type")?, v))??;
    if kind.get(Commitment::CANCELLED)?.required()? != actual.required("cancelled")?.boolean()?
        || old.get(Server::PUBLIC_BANDWIDTH_BPS)?.required()?
            != validation::unsigned(data.required("public_bandwidth_bps")?)?
        || Some(
            old.get(Server::DELETABLE_AT)?
                .required()?
                .inspect(Timestamp::parse)??,
        ) != timestamp(data, "deletable_at")?
    {
        return Err(ContractError::Scope);
    }
    Ok(())
}

fn server(s: Subject<'_>, v: &Value) -> Result<()> {
    zonal(s, v, "servers")?;
    let owner = v.required("project_id")?;
    if let Some(project) = s.account().project() {
        equal(owner, project.as_str())?;
    }
    if let Some(org) = s.account().organization() {
        equal(v.required("organization_id")?, org.as_str())?;
    }
    v.required("type")?.with_text(sku)??;
    v.required("name")?.with_text(name)??;
    v.required("status")?.with_text(name)??;
    chronology(v)?;
    if let (Some(a), Some(b)) = (timestamp(v, "created_at")?, timestamp(v, "deletable_at")?)
        && b < lease::after(a, Duration::new(86_400, 0)?)?
    {
        return Err(ContractError::Combination);
    }
    if let Some(os) = v.get("os")? {
        catalog::image(s, os, false)?;
    }
    if let Some(bps) = v.get("public_bandwidth_bps")?
        && validation::unsigned(bps)? == 0
    {
        return Err(ContractError::Value);
    }
    if let Some(list) = v.get("applied_runner_configuration_ids")? {
        let entries = list.array()?;
        unique(entries, None, 128)?;
        for entry in entries {
            entry.with_text(id)??;
        }
    }
    if let Some(config) = v.get("runner_configuration")? {
        runners::legacy(config)?;
    }
    access(v)
}

// Treat the provider's sensitive VNC string as data only. Check the address
// in place, never retain credentials or turn the text into an endpoint.
fn access(v: &Value) -> Result<()> {
    let ip = v
        .get("ip")?
        .map(|value| value.with_text(|text| text.parse::<Ipv4Addr>()))
        .transpose()?
        .transpose()
        .map_err(|_| ContractError::Value)?;
    if ip.is_some_and(|a| a.is_unspecified() || a.is_multicast() || a.is_broadcast()) {
        return Err(ContractError::Value);
    }
    let port = v.get("vnc_port")?.map(validation::unsigned).transpose()?;
    if port.is_some_and(|n| !(1..=65535).contains(&n)) {
        return Err(ContractError::Value);
    }
    if let Some(username) = v.get("ssh_username")? {
        username.with_text(sku)??;
    }
    if let Some(password) = v.get("sudo_password")? {
        password.with_text(runners::protected)??;
    }
    if let Some(url) = v.get("vnc_url")? {
        url.with_text(|raw| {
            runners::protected(raw)?;
            let authority = raw.strip_prefix("vnc://").ok_or(ContractError::Value)?;
            if authority.contains(['/', '\\', '?', '#']) || authority.contains(char::is_whitespace)
            {
                return Err(ContractError::Value);
            }
            let host = match authority.split_once('@') {
                Some(("", _)) => return Err(ContractError::Value),
                Some((_, host)) => host,
                None => authority,
            };
            let (address, endpoint) = match host.split_once(':') {
                Some((host, digits)) => {
                    let p = crate::wire::scalar::parse_u32(digits)?;
                    if !(1..=65535).contains(&p) {
                        return Err(ContractError::Value);
                    }
                    (host, Some(u64::from(p)))
                }
                None => (host, None),
            };
            if Some(
                address
                    .parse::<Ipv4Addr>()
                    .map_err(|_| ContractError::Value)?,
            ) != ip
                || port.zip(endpoint).is_some_and(|(a, b)| a != b)
            {
                return Err(ContractError::Scope);
            }
            Ok(())
        })??;
    }
    Ok(())
}

fn diagnostic(s: Subject<'_>, v: &Value) -> Result<()> {
    zonal(s, v, "connectivity-diagnostics")?;
    equal(v.required("id")?, text(s, "diagnostic_id")?)?;
    let complete = v.required("status")?.with_text(|x| x == "completed")?;
    if let Some(flag) = v.get("is_healthy")?
        && flag.boolean()?
        && !complete
    {
        return Err(ContractError::Combination);
    }
    if let Some(actions) = v.get("supported_actions")? {
        let list = actions.array()?;
        unique(list, None, 128)?;
        for item in list {
            item.with_text(name)??;
        }
    }
    Ok(())
}
