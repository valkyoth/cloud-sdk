use super::*;
use acl::Network;
use model::ACLRule;

type Rules<'a> = List<'a, Object<ACLRule>>;
const MAX: usize = 256;

fn spec(part: &Part<'_>) -> Result<Network> {
    let fields = object(part)?;
    if let Some(description) = field(fields, "description") {
        let value = description.text()?;
        if value.len() > 1024 || value.contains(char::is_control) {
            return Err(ContractError::Value);
        }
    }
    Network::ipv4(required(fields, "ip_cidr")?)
}

fn proposed(s: Subject<'_>) -> Result<&[Part<'_>]> {
    let items = array(s.get("acl_rules").ok_or(ContractError::Missing)?)?;
    if items.len() > MAX {
        return Err(ContractError::Limit);
    }
    for (n, item) in items.iter().enumerate() {
        let next = spec(item)?;
        if items.iter().take(n).any(|p| spec(p) == Ok(next)) {
            return Err(ContractError::Duplicate);
        }
    }
    Ok(items)
}

pub(super) fn order(s: Subject<'_>, evidence: &RedisReview<'_>, public: bool) -> Result<()> {
    let rules = s
        .get("acl_rules")
        .map(array)
        .transpose()?
        .unwrap_or_default();
    if public && rules.is_empty() || acl::covers_all(rules.iter().map(spec))? {
        evidence.require(Effect::WidenAcl)?;
    }
    Ok(())
}

fn existing(rule: &View<'_, ACLRule>) -> Result<Network> {
    rule.get(ACLRule::IP_CIDR)?
        .required()?
        .inspect(Network::ipv4)?
}

// Exposing a private cluster can activate dormant ACLs without an ACL request.
pub(super) fn exposure(old: &View<'_, Cluster>, evidence: &RedisReview<'_>) -> Result<()> {
    if !old.get(Cluster::TLS_ENABLED)?.required()? {
        evidence.require(Effect::AllowPlaintext)?;
    }
    let Presence::Value(list) = old.get(Cluster::ACL_RULES)? else {
        return evidence.require(Effect::WidenAcl);
    };
    if list.is_empty() || acl::covers_all(list.iter().map(|rule| existing(&rule?)))? {
        return evidence.require(Effect::WidenAcl);
    }
    Ok(())
}

fn matches_id(rule: &View<'_, ACLRule>, id: &str) -> Result<bool> {
    rule.get(ACLRule::ID)?.required()?.inspect(|s| s == id)
}

fn find<'a>(rules: &Rules<'a>, id: &str) -> Result<View<'a, ACLRule>> {
    for rule in rules.iter() {
        let rule = rule?;
        if matches_id(&rule, id)? {
            return Ok(rule);
        }
    }
    Err(ContractError::Scope)
}

pub(super) fn request(
    s: Subject<'_>,
    op: &str,
    evidence: &RedisReview<'_>,
    current: &View<'_, Cluster>,
) -> Result<()> {
    let prior = current.get(Cluster::ACL_RULES)?.required()?;
    if matches!(op, "GetAclRule" | "DeleteAclRule") {
        find(&prior, text(s, "acl_id")?)?;
        if op == "DeleteAclRule" && prior.len() == 1 {
            evidence.require(Effect::WidenAcl)?;
        }
        return Ok(());
    }
    let rules = proposed(s)?;
    if op == "AddAclRules" {
        if rules.is_empty() {
            return Err(ContractError::Missing);
        }
        if prior.len().saturating_add(rules.len()) > MAX {
            return Err(ContractError::Limit);
        }
    } else {
        evidence.require(Effect::ReplaceAcls)?;
        if rules.is_empty() {
            evidence.require(Effect::WidenAcl)?;
        }
    }
    for entry in rules {
        let network = spec(entry)?;
        // Conservative when coverage is a union of several older networks.
        let mut covered = false;
        for old in prior.iter() {
            let allowed = existing(&old?)?;
            if op == "AddAclRules" && network == allowed {
                return Err(ContractError::Duplicate);
            }
            covered |= allowed.contains(network);
        }
        if !covered {
            evidence.require(Effect::WidenAcl)?;
        }
    }
    Ok(())
}

fn rule(value: &Value) -> Result<()> {
    value.required("id")?;
    value.required("ip_cidr")?.with_text(Network::ipv4)??;
    if let Some(desc) = optional(value, "description")? {
        desc.with_text(|v| {
            if v.contains(char::is_control) || v.len() > 1024 {
                return Err(ContractError::Value);
            }
            Ok(())
        })??;
    }
    Ok(())
}

pub(super) fn rules(items: &[Value]) -> Result<()> {
    unique(items, Some("id"), MAX)?;
    unique(items, Some("ip_cidr"), MAX)?;
    for item in items {
        rule(item)?;
    }
    Ok(())
}

fn retained(prior: &Rules<'_>, items: &[Value], except: Option<&str>) -> Result<()> {
    for old in prior.iter() {
        let old = old?;
        if let Some(key) = except
            && matches_id(&old, key)?
        {
            continue;
        }
        let id = old.get(ACLRule::ID)?.required()?;
        let entry = items
            .iter()
            .find(|item| {
                item.required("id")
                    .is_ok_and(|value| unchanged(id, value).is_ok())
            })
            .ok_or(ContractError::Scope)?;
        unchanged(
            old.get(ACLRule::IP_CIDR)?.required()?,
            entry.required("ip_cidr")?,
        )?;
    }
    Ok(())
}

pub(super) fn preserved(data: &Value, old: &View<'_, Cluster>) -> Result<()> {
    if let Presence::Value(previous) = old.get(Cluster::ACL_RULES)? {
        let items = data.required("acl_rules")?.array()?;
        if items.len() != previous.len() {
            return Err(ContractError::Scope);
        }
        retained(&previous, items, None)?;
    }
    Ok(())
}

fn returned(s: Subject<'_>, items: &[Value], prior: Option<&Rules<'_>>) -> Result<()> {
    let requested = proposed(s)?;
    let count = prior.map_or(0, List::len).saturating_add(requested.len());
    if count != items.len() {
        return Err(ContractError::Combination);
    }
    if let Some(old) = prior {
        retained(old, items, None)?;
    }
    for entry in requested {
        let fields = object(entry)?;
        let cidr = required(fields, "ip_cidr")?;
        let item = items
            .iter()
            .find(|v| v.required("ip_cidr").is_ok_and(|v| equal(v, cidr).is_ok()))
            .ok_or(ContractError::Scope)?;
        if let Some(description) = field(fields, "description") {
            echo(item.required("description")?, description)?;
        }
    }
    Ok(())
}

pub(super) fn ordered(s: Subject<'_>, data: &Value) -> Result<()> {
    if s.get("acl_rules").is_some() {
        returned(s, data.required("acl_rules")?.array()?, None)?;
    }
    Ok(())
}

pub(super) fn response(
    s: Subject<'_>,
    op: &str,
    data: &Value,
    evidence: &RedisReview<'_>,
) -> Result<()> {
    let prior = evidence.current()?.get(Cluster::ACL_RULES)?.required()?;
    if op == "GetAclRule" {
        let id = text(s, "acl_id")?;
        rule(data)?;
        equal(data.required("id")?, id)?;
        let old = find(&prior, id)?;
        return unchanged(
            old.get(ACLRule::IP_CIDR)?.required()?,
            data.required("ip_cidr")?,
        );
    }
    let items = data.required("acl_rules")?.array()?;
    rules(items)?;
    if op == "AddAclRules" {
        if usize::try_from(data.required("total_count")?.unsigned()?) != Ok(items.len()) {
            return Err(ContractError::Combination);
        }
        return returned(s, items, Some(&prior));
    }
    returned(s, items, None)
}

pub(super) fn removed(s: Subject<'_>, data: &Value, old: &View<'_, Cluster>) -> Result<()> {
    let prior = old.get(Cluster::ACL_RULES)?.required()?;
    let items = data.required("acl_rules")?.array()?;
    if items.len().saturating_add(1) != prior.len() {
        return Err(ContractError::Combination);
    }
    retained(&prior, items, Some(text(s, "acl_id")?))
}
