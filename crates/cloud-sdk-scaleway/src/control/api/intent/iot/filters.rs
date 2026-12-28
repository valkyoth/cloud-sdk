use super::*;

// MQTT filters are data here; the SDK never expands templates or subscribes.
fn mqtt(value: &str) -> Result<()> {
    bound(value.len(), 65_535)?;
    if value.is_empty()
        || value.chars().any(|c| {
            let n = u32::from(c);
            c.is_control()
                || c == '\u{feff}'
                || (0xfdd0..=0xfdef).contains(&n)
                || n & 0xffff >= 0xfffe
        })
    {
        return Err(ContractError::Value);
    }
    Ok(())
}

pub(super) fn literal(value: &str) -> Result<()> {
    mqtt(value)?;
    if value.contains(['+', '#', '{', '}']) {
        return Err(ContractError::Value);
    }
    Ok(())
}

fn template(mut value: &str) -> Result<()> {
    while let Some((head, tail)) = value.split_once("{{") {
        let (key, rest) = tail.split_once("}}").ok_or(ContractError::Value)?;
        if head.contains(['{', '}'])
            || !matches!(
                key.trim(),
                "hub.name" | "hub.id" | "device.name" | "device.id"
            )
        {
            return Err(ContractError::Value);
        }
        value = rest;
    }
    if value.contains(['{', '}']) {
        return Err(ContractError::Value);
    }
    Ok(())
}

pub(super) fn filter(value: &str, templates: bool) -> Result<()> {
    mqtt(value)?;
    let mut segments = value.split('/').peekable();
    while let Some(part) = segments.next() {
        if part == "+" || part == "#" && segments.peek().is_none() {
            continue;
        }
        if part.contains(['#', '+']) {
            return Err(ContractError::Value);
        }
        if part.contains(['{', '}']) {
            if !templates {
                return Err(ContractError::Intent);
            }
            template(part)?;
        }
    }
    Ok(())
}

fn parts<'a>(rule: Filters<'a>) -> (&'static str, &'a [&'a str]) {
    match rule {
        Filters::Accept(list) => ("accept", list),
        Filters::Reject(list) => ("reject", list),
    }
}

fn approve(target: &DevicePolicy<'_>) -> Result<()> {
    for rule in [target.publish, target.subscribe] {
        let (_, list) = parts(rule);
        bound(list.len(), 128)?;
        let mut bytes = 0usize;
        for (i, topic) in list.iter().enumerate() {
            bytes = bytes.saturating_add(topic.len());
            bound(bytes, 262_144)?;
            filter(topic, target.templates)?;
            if list.iter().take(i).any(|p| p == topic) {
                return Err(ContractError::Duplicate);
            }
        }
    }
    Ok(())
}

pub(super) fn permissions(
    s: Subject<'_>,
    before: Option<&View<'_, m::Device>>,
    target: &DevicePolicy<'_>,
) -> Result<()> {
    approve(target)?;
    for (name, field, wanted) in [
        (
            "allow_insecure",
            m::Device::ALLOW_INSECURE,
            target.allow_insecure,
        ),
        (
            "allow_multiple_connections",
            m::Device::ALLOW_MULTIPLE_CONNECTIONS,
            target.multiple,
        ),
    ] {
        let actual = match flag(s, name)? {
            Some(set) => set,
            None => before
                .ok_or(ContractError::Missing)?
                .get(field)?
                .required()?,
        };
        same(actual == wanted)?;
    }
    if s.get("message_filters").is_none() {
        let device = before.ok_or(ContractError::Missing)?;
        return compare(device, target);
    }
    let rules = object(s, "message_filters")?;
    for (key, rule) in [("publish", target.publish), ("subscribe", target.subscribe)] {
        let item = object(rules, key)?;
        let (policy, expected) = parts(rule);
        bind(item, "policy", policy)?;
        let Some(Part::Array(topics)) = item.get("topics") else {
            return Err(ContractError::Missing);
        };
        same(topics.len() == expected.len())?;
        for (v, wanted) in topics.iter().zip(expected) {
            same(v.text()? == *wanted)?;
        }
    }
    Ok(())
}

pub(super) fn compare(device: &View<'_, m::Device>, target: &DevicePolicy<'_>) -> Result<()> {
    let rules = device.get(m::Device::MESSAGE_FILTERS)?.required()?;
    for (field, rule) in [
        (m::DeviceMessageFilters::PUBLISH, target.publish),
        (m::DeviceMessageFilters::SUBSCRIBE, target.subscribe),
    ] {
        let value = rules.get(field)?.required()?;
        let (policy, list) = parts(rule);
        observed(value.get(m::DeviceMessageFiltersRule::POLICY)?, policy)?;
        match value.get(m::DeviceMessageFiltersRule::TOPICS)? {
            Presence::Value(topics) => {
                same(list.len() == topics.len())?;
                for (topic, expected) in topics.iter().zip(list) {
                    same(topic?.inspect(|s| s == *expected)?)?;
                }
            }
            Presence::Null if list.is_empty() => {}
            _ => return Err(ContractError::Missing),
        }
    }
    Ok(())
}

pub(super) fn unchanged(a: &View<'_, m::Device>, b: &View<'_, m::Device>) -> Result<()> {
    let a = a.get(m::Device::MESSAGE_FILTERS)?.required()?;
    let b = b.get(m::Device::MESSAGE_FILTERS)?.required()?;
    fn rule<'a>(
        v: &View<'a, m::DeviceMessageFilters>,
        publish: bool,
    ) -> Result<Presence<View<'a, m::DeviceMessageFiltersRule>>> {
        if publish {
            v.get(m::DeviceMessageFilters::PUBLISH)
        } else {
            v.get(m::DeviceMessageFilters::SUBSCRIBE)
        }
    }
    for publish in [true, false] {
        let old = rule(&a, publish)?.required()?;
        let new = rule(&b, publish)?.required()?;
        old.get(m::DeviceMessageFiltersRule::POLICY)?
            .required()?
            .inspect(|p| observed(new.get(m::DeviceMessageFiltersRule::POLICY)?, p))??;
        match (
            old.get(m::DeviceMessageFiltersRule::TOPICS)?,
            new.get(m::DeviceMessageFiltersRule::TOPICS)?,
        ) {
            (Presence::Null, Presence::Null) => {}
            (Presence::Value(x), Presence::Value(y)) => {
                same(x.len() == y.len())?;
                for (u, v) in x.iter().zip(y.iter()) {
                    u?.inspect(|s| same(v?.inspect(|t| t == s)?))??;
                }
            }
            _ => return Err(ContractError::Scope),
        }
    }
    Ok(())
}

pub(super) fn check(rules: &Value) -> Result<()> {
    for key in ["publish", "subscribe"] {
        let rule = rules.required(key)?;
        if !rule
            .required("policy")?
            .with_text(|v| matches!(v, "accept" | "reject"))?
        {
            return Err(ContractError::Value);
        }
        let topics = rule.required("topics")?;
        if topics.kind() == Kind::Null {
            continue;
        }
        let topics = topics.array()?;
        bound(topics.len(), 128)?;
        let mut bytes = 0usize;
        for (i, item) in topics.iter().enumerate() {
            item.with_text(|topic| {
                bytes = bytes.saturating_add(topic.len());
                bound(bytes, 262_144)?;
                filter(topic, true)?;
                if topics.iter().take(i).any(|p| equal(p, topic).is_ok()) {
                    return Err(ContractError::Duplicate);
                }
                Ok(())
            })??;
        }
    }
    Ok(())
}
