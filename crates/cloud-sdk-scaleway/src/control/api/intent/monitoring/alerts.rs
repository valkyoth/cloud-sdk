use super::*;
use Action::*;
use r::{AlertManager as Manager, DataSource as Source};

mod results;
pub(super) use results::response;

fn email(value: &str) -> Result<()> {
    bound(value.len(), 254)?;
    let (local, domain) = value.split_once('@').ok_or(ContractError::Value)?;
    valid(
        (1..=64).contains(&local.len())
            && !local.starts_with('.')
            && !local.ends_with('.')
            && !local.contains("..")
            && local
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b".-+_".contains(&b))
            && domain.contains('.')
            && domain
                .rsplit('.')
                .next()
                .is_some_and(|t| t.len() >= 2 && t.bytes().all(|b| b.is_ascii_alphabetic()))
            && domain.split('.').all(|part| {
                (1..=63).contains(&part.len())
                    && !part.starts_with('-')
                    && !part.ends_with('-')
                    && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            }),
    )
}

fn manager(s: Subject<'_>, m: &View<'_, Manager>, enabled: bool) -> Result<()> {
    observed(m.get(Manager::PROJECT_ID)?, project(s)?)?;
    observed(m.get(Manager::REGION)?, region(s)?.as_str())?;
    consent(m.get(Manager::ALERT_MANAGER_ENABLED)?.required()? == enabled)
}

fn recipient(s: Subject<'_>, m: &View<'_, Manager>, value: &str) -> Result<()> {
    manager(s, m, true)?;
    email(value)?;
    let mail = object(s, "email")?;
    bind(mail, "to", value)
}

pub(super) fn request(s: Subject<'_>, op: &str, a: Action<'_>) -> Result<()> {
    match (op, a) {
        ("GetAlertManager" | "ListContactPoints" | "GetRulesCount", Inspect) => Ok(()),
        ("EnableAlertManager", EnableManager(m)) => manager(s, m, false),
        ("DisableAlertManager", DisableAndClear(m)) | ("TriggerTestAlert", NotifyAll(m)) => {
            manager(s, m, true)
        }
        ("EnableManagedAlerts" | "DisableManagedAlerts", Managed(m, enable)) => {
            manager(s, m, true)?;
            consent(
                enable == (op == "EnableManagedAlerts")
                    && m.get(Manager::MANAGED_ALERTS_ENABLED)?.required()? != enable,
            )
        }
        ("CreateContactPoint" | "UpdateContactPoint", Contact(m, addr, resolved)) => {
            recipient(s, m, addr)?;
            consent(flag(s, "send_resolved_notifications")? == resolved)
        }
        ("DeleteContactPoint", RemoveContact(m, addr)) => recipient(s, m, addr),
        ("EnableAlertRules" | "DisableAlertRules", Rules(selection)) => {
            let ids = items(s, "rule_ids")?;
            text_array(ids, 256, 36)?;
            match selection {
                super::Rules::All => consent(ids.is_empty()),
                super::Rules::Selected(expected) => consent(
                    !ids.is_empty()
                        && ids.len() == expected.len()
                        && ids
                            .iter()
                            .all(|id| expected.iter().any(|e| Ok(e.as_str()) == id.text())),
                ),
            }
        }
        ("ListAlerts", Alerts(v)) => {
            if s.get("data_source_id").is_some() {
                sources::verified(s, v, Some("data_source_id"))?;
            } else {
                sources::verified(s, v, None)?;
                observed(v.get(Source::ORIGIN)?, "scaleway")?;
                observed(v.get(Source::TYPE_)?, "metrics")?;
            }
            consent(
                v.get(Source::TYPE_)?
                    .required()?
                    .inspect(|k| k == "metrics" || k == "logs")?,
            )?;
            valid(
                text(s, "rule_status")? != Some("unknown_status")
                    && text(s, "state")? != Some("unknown_state"),
            )
        }
        _ => Err(ContractError::Intent),
    }
}
