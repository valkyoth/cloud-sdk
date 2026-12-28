use super::*;
use model::{AvailableClusterSetting as Descriptor, ClusterSetting as Setting, ClusterVersion};

const MAX: usize = 256;
type Settings<'a> = List<'a, Object<Setting>>;
type Definitions<'a> = List<'a, Object<Descriptor>>;

fn value(text: &str) -> Result<()> {
    // An empty string can be a meaningful setting, unlike a missing value.
    if text.len() > 4096 || text.contains(char::is_control) {
        return Err(ContractError::Value);
    }
    Ok(())
}

pub(super) fn settings(items: &[Value]) -> Result<()> {
    unique(items, Some("name"), MAX)?;
    for item in items {
        item.required("name")?.with_text(token)??;
        item.required("value")?.with_text(value)??;
    }
    Ok(())
}

fn descriptor<'a>(list: &Definitions<'a>, name: &str) -> Result<View<'a, Descriptor>> {
    for item in list.iter() {
        let item = item?;
        if item
            .get(Descriptor::NAME)?
            .required()?
            .inspect(|v| v == name)?
        {
            return Ok(item);
        }
    }
    Err(ContractError::Combination)
}

fn present(settings: &Settings<'_>, name: &str) -> Result<bool> {
    for item in settings.iter() {
        if item?
            .get(Setting::NAME)?
            .required()?
            .inspect(|x| x == name)?
        {
            return Ok(true);
        }
    }
    Ok(false)
}

fn impact(name: &str, evidence: &RedisReview<'_>) -> Result<()> {
    if matches!(
        name,
        "save"
            | "appendonly"
            | "appendfsync"
            | "no-appendfsync-on-rewrite"
            | "stop-writes-on-bgsave-error"
            | "maxmemory"
            | "maxmemory-policy"
    ) || name.starts_with("aof-")
        || name.starts_with("rdb-")
        || name.starts_with("auto-aof-")
    {
        evidence.require(Effect::DataLoss)?;
    }
    Ok(())
}

fn validate(
    evidence: &RedisReview<'_>,
    descriptor: &View<'_, Descriptor>,
    raw: &str,
) -> Result<()> {
    value(raw)?;
    if matches!(
        descriptor.get(Descriptor::DEPRECATED)?,
        Presence::Value(true)
    ) {
        return Err(ContractError::Combination);
    }
    if let Presence::Value(pattern) = descriptor.get(Descriptor::REGEX)?
        && pattern.inspect(|v| !v.is_empty())?
    {
        // Never compile untrusted provider regexes. Require independent review.
        evidence.require(Effect::CheckedConstraints)?;
    }
    descriptor.get(Descriptor::TYPE_)?.required()?.inspect(|kind|{
        match kind {
            "STRING"=>Ok(()),
            "BOOLEAN" if matches!(raw,"yes"|"no"|"true"|"false"|"1"|"0")=>Ok(()),
            "INT"=>{
                let n=scalar::parse_i64(raw)?;
                if matches!(descriptor.get(Descriptor::MIN_VALUE)?,Presence::Value(min) if n<min)
                    || matches!(descriptor.get(Descriptor::MAX_VALUE)?,Presence::Value(max) if n>max) {
                    return Err(ContractError::Limit);
                }
                Ok(())
            },
            _=>Err(ContractError::Value)
        }
    })?
}

fn entry<'a>(item: &'a Part<'a>) -> Result<(&'a str, &'a str)> {
    let fields = object(item)?;
    let name = required(fields, "name")?;
    token(name)?;
    Ok((name, required(fields, "value")?))
}

fn proposed(items: &[Part<'_>], list: &Definitions<'_>, evidence: &RedisReview<'_>) -> Result<()> {
    if items.len() > MAX {
        return Err(ContractError::Limit);
    }
    for (i, item) in items.iter().enumerate() {
        let (name, value) = entry(item)?;
        if items
            .iter()
            .take(i)
            .any(|p| entry(p).is_ok_and(|(key, _)| key == name))
        {
            return Err(ContractError::Duplicate);
        }
        let info = descriptor(list, name)?;
        validate(evidence, &info, value)?;
        impact(name, evidence)?;
    }
    Ok(())
}

fn available<'a>(
    s: Subject<'_>,
    evidence: &RedisReview<'a>,
    version: &str,
) -> Result<Definitions<'a>> {
    catalog::version(s, evidence, version)?
        .get(ClusterVersion::AVAILABLE_SETTINGS)?
        .required()
}

pub(super) fn order(s: Subject<'_>, evidence: &RedisReview<'_>) -> Result<()> {
    if let Some(part) = s.get("cluster_settings") {
        let list = available(s, evidence, text(s, "version")?)?;
        proposed(array(part)?, &list, evidence)?;
    }
    Ok(())
}

pub(super) fn request(
    s: Subject<'_>,
    op: &str,
    evidence: &RedisReview<'_>,
    old: &View<'_, Cluster>,
) -> Result<()> {
    let list = old
        .get(Cluster::VERSION)?
        .required()?
        .inspect(|v| available(s, evidence, v))??;
    let prior = old.get(Cluster::CLUSTER_SETTINGS)?.required()?;
    if op == "DeleteClusterSetting" {
        let name = text(s, "setting_name")?;
        if !present(&prior, name)? {
            return Err(ContractError::Scope);
        }
        descriptor(&list, name)?;
        return impact(name, evidence);
    }
    let items = array(s.get("settings").ok_or(ContractError::Missing)?)?;
    proposed(items, &list, evidence)?;
    if op == "AddClusterSettings" {
        if items.is_empty() {
            return Err(ContractError::Missing);
        }
        if items.len().saturating_add(prior.len()) > MAX {
            return Err(ContractError::Limit);
        }
        for part in items {
            if present(&prior, entry(part)?.0)? {
                return Err(ContractError::Duplicate);
            }
        }
    } else {
        evidence.require(Effect::ReplaceSettings)?;
        for item in prior.iter() {
            item?
                .get(Setting::NAME)?
                .required()?
                .inspect(|key| -> Result<()> {
                    // An initialization-only setting must not be silently removed.
                    descriptor(&list, key)?;
                    if !items
                        .iter()
                        .any(|part| entry(part).is_ok_and(|(k, _)| k == key))
                    {
                        impact(key, evidence)?;
                    }
                    Ok(())
                })??;
        }
    }
    Ok(())
}

fn retained(items: &[Value], prior: &Settings<'_>, except: Option<&str>) -> Result<()> {
    for old in prior.iter() {
        let old = old?;
        let key = old.get(Setting::NAME)?.required()?;
        if key.inspect(|name| Some(name) == except)? {
            continue;
        }
        let result = items
            .iter()
            .find(|item| {
                item.required("name")
                    .is_ok_and(|v| unchanged(key, v).is_ok())
            })
            .ok_or(ContractError::Scope)?;
        unchanged(
            old.get(Setting::VALUE)?.required()?,
            result.required("value")?,
        )?;
    }
    Ok(())
}

fn applied(request: &[Part<'_>], items: &[Value]) -> Result<()> {
    for part in request {
        let (name, value) = entry(part)?;
        let result = items
            .iter()
            .find(|v| v.required("name").is_ok_and(|v| equal(v, name).is_ok()))
            .ok_or(ContractError::Scope)?;
        equal(result.required("value")?, value)?;
    }
    Ok(())
}

pub(super) fn ordered(s: Subject<'_>, data: &Value) -> Result<()> {
    if let Some(part) = s.get("cluster_settings") {
        applied(array(part)?, data.required("cluster_settings")?.array()?)?;
    }
    Ok(())
}

pub(super) fn response(
    s: Subject<'_>,
    op: &str,
    data: &Value,
    evidence: &RedisReview<'_>,
) -> Result<()> {
    let items = data.required("settings")?.array()?;
    settings(items)?;
    let expected = array(s.get("settings").ok_or(ContractError::Missing)?)?;
    let count = if op == "AddClusterSettings" {
        let old = evidence
            .current()?
            .get(Cluster::CLUSTER_SETTINGS)?
            .required()?;
        retained(items, &old, None)?;
        old.len()
    } else {
        0
    };
    if count.saturating_add(expected.len()) != items.len() {
        return Err(ContractError::Combination);
    }
    applied(expected, items)
}

pub(super) fn removed(s: Subject<'_>, data: &Value, old: &View<'_, Cluster>) -> Result<()> {
    let prior = old.get(Cluster::CLUSTER_SETTINGS)?.required()?;
    let items = data.required("cluster_settings")?.array()?;
    if items.len().saturating_add(1) != prior.len() {
        return Err(ContractError::Combination);
    }
    retained(items, &prior, Some(text(s, "setting_name")?))
}
