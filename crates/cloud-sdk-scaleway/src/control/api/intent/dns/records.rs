//! Bound ordered record changes. The advertised write set is narrower than
//! Record.Type: do not infer write support from a wire discriminant.
use super::*;

pub(super) fn writable(kind: &str) -> bool {
    matches!(
        kind,
        "A" | "AAAA"
            | "CNAME"
            | "CAA"
            | "DNAME"
            | "HTTPS"
            | "MX"
            | "NAPTR"
            | "NS"
            | "SRV"
            | "SVCB"
            | "TLSA"
            | "TXT"
    )
}

fn integer(text: &str) -> Result<u16> {
    u16::try_from(crate::wire::scalar::parse_u32(text)?).map_err(|_| ContractError::Value)
}

fn number(field: Option<&str>) -> Result<u16> {
    integer(field.ok_or(ContractError::Missing)?)
}

fn target(value: &str) -> Result<()> {
    if value == "." {
        return Ok(());
    }
    if value.ends_with('.') {
        names::fqdn(value)
    } else {
        names::search(value)
    }
}

// Presentation-level checks only. The service is authoritative for DNS
// semantics; do not generate signatures, execute URI data or resolve names.
pub(super) fn data(kind: &str, value: &str) -> Result<()> {
    bounded(value, 4096)?;
    let mut fields = value.split_ascii_whitespace();
    match kind {
        "A" => names::ipv4(value),
        "AAAA" => names::ipv6(value),
        "CNAME" | "DNAME" | "NS" => target(value),
        "MX" => {
            let first = fields.next().ok_or(ContractError::Missing)?;
            if let Some(host) = fields.next() {
                integer(first)?;
                if fields.next().is_some() {
                    return Err(ContractError::Value);
                }
                target(host)
            } else {
                target(first)
            }
        }
        "SRV" => {
            // Priority can be represented separately.
            if fields.clone().count() == 4 {
                number(fields.next())?;
            }
            number(fields.next())?;
            number(fields.next())?;
            let host = fields.next().ok_or(ContractError::Missing)?;
            if fields.next().is_some() {
                return Err(ContractError::Value);
            }
            target(host)
        }
        "CAA" => {
            let flags = number(fields.next())?;
            let tag = fields.next().ok_or(ContractError::Missing)?;
            if flags > 255
                || !tag.bytes().all(|c| c.is_ascii_alphanumeric())
                || fields.next().is_none()
            {
                return Err(ContractError::Value);
            }
            Ok(())
        }
        "TLSA" => {
            if number(fields.next())? > 3 || number(fields.next())? > 1 {
                return Err(ContractError::Value);
            }
            let matching = number(fields.next())?;
            let hex = fields.next().ok_or(ContractError::Missing)?;
            if matching > 2
                || matching == 1 && hex.len() != 64
                || matching == 2 && hex.len() != 128
                || !hex.len().is_multiple_of(2)
                || !hex.bytes().all(|b| b.is_ascii_hexdigit())
                || fields.next().is_some()
            {
                return Err(ContractError::Value);
            }
            Ok(())
        }
        "NAPTR" => {
            number(fields.next())?;
            number(fields.next())?;
            if fields.count() < 4 {
                return Err(ContractError::Value);
            }
            Ok(())
        }
        "SVCB" | "HTTPS" => {
            number(fields.next())?;
            target(fields.next().ok_or(ContractError::Missing)?)
        }
        _ => Ok(()),
    }
}

fn ttl(value: u64) -> Result<()> {
    if value > 2_147_483_647 {
        return Err(ContractError::Value);
    }
    Ok(())
}

fn identifier<'a>(item: Fields<'a>, zone: &str) -> Result<Option<Fields<'a>>> {
    if item.one(&["id", "id_fields"])? == "id" {
        uuid(item.text("id")?)?;
        return Ok(None);
    }
    let id = item.child("id_fields")?;
    names::relative(id.text("name")?, zone)?;
    let kind = id.text("type")?;
    if !writable(kind) {
        return Err(ContractError::Value);
    }
    if let Some(value) = id.optional("data")? {
        data(kind, value)?;
    }
    if id.has("ttl") {
        ttl(id.number("ttl")?)?;
    }
    Ok(Some(id))
}

fn record(item: Fields<'_>, zone: &str, review: &DnsReview<'_>) -> Result<()> {
    let name = item.text("name")?;
    names::relative(name, zone)?;
    let kind = item.text("type")?;
    if !writable(kind) || kind == "CNAME" && name.is_empty() {
        return Err(ContractError::Value);
    }
    data(kind, item.text("data")?)?;
    ttl(item.number("ttl")?)?;
    if item.has("priority") && item.number("priority")? > 65_535 {
        return Err(ContractError::Value);
    }
    if item.has("id") || item.has("updated_at") {
        return Err(ContractError::Combination);
    }
    if let Some(Part::Text(value)) = item.get("comment") {
        limit(value.len(), 1024)?;
        if value.contains(char::is_control) {
            return Err(ContractError::Value);
        }
    }
    dynamic::input(item, kind, review)
}

fn rrset(items: &[Part<'_>], id: Option<Fields<'_>>, zone: &str, r: &DnsReview<'_>) -> Result<()> {
    nonempty(items.len(), 256)?;
    for (i, current) in items.iter().enumerate() {
        let entry = Fields::object(current)?;
        record(entry, zone, r)?;
        if let Some(expected) = id
            && (entry.text("name")? != expected.text("name")?
                || entry.text("type")? != expected.text("type")?)
        {
            return Err(ContractError::Scope);
        }
        for previous in prior(items, i)? {
            let old = Fields::object(previous)?;
            if old.text("name")? != entry.text("name")? {
                continue;
            }
            let kind = entry.text("type")?;
            if kind == "CNAME" || old.text("type")? == "CNAME" {
                return Err(ContractError::Combination);
            }
            if kind == old.text("type")? {
                if old.number("ttl")? != entry.number("ttl")? {
                    return Err(ContractError::Combination);
                }
                if old.text("data")? == entry.text("data")? {
                    return Err(ContractError::Duplicate);
                }
            }
        }
    }
    Ok(())
}

pub(super) fn changes(fields: Fields<'_>, zone: &str, r: &DnsReview<'_>) -> Result<()> {
    if fields.has("serial") {
        fields.number("serial")?;
        consent(r.serial)?;
    }
    let items = fields.list("changes")?;
    nonempty(items.len(), 256)?;
    let mut total = 0usize;
    let mut cleared = false;
    for (i, change) in items.iter().enumerate() {
        let item = Fields::object(change)?;
        let action = item.one(&["add", "set", "delete", "clear"])?;
        let payload = item.child(action)?;
        if action == "clear" {
            consent(r.clear)?;
            // Never silently discard earlier edits in the same patch.
            if i != 0 {
                return Err(ContractError::Combination);
            }
            cleared = true;
            continue;
        }
        let id = if action == "add" {
            None
        } else {
            consent(r.replace)?;
            let id = identifier(payload, zone)?;
            // A server-assigned UUID from before a clear cannot select a
            // record added later in the same request.
            if id.is_none() && cleared {
                return Err(ContractError::Combination);
            }
            id
        };
        if action != "delete" {
            let records = payload.list("records")?;
            total = total
                .checked_add(records.len())
                .ok_or(ContractError::Limit)?;
            limit(total, 1024)?;
            rrset(records, id, zone, r)?;
        }
    }
    Ok(())
}

fn observed(item: &Value, zone: &str, filter: Option<Subject<'_>>) -> Result<()> {
    let owner = item.required("name")?;
    owner.with_text(|name| names::relative(name, zone))??;
    let kind = item.required("type")?;
    checked(kind, label)?;
    kind.with_text(|k| item.required("data")?.with_text(|v| data(k, v))?)??;
    ttl(item.required("ttl")?.unsigned()?)?;
    if let Some(value) = item.get("priority")?
        && value.unsigned()? > 65_535
    {
        return Err(ContractError::Value);
    }
    if let Some(id) = present(item, "id")? {
        checked(id, uuid)?;
    }
    if let Some(comment) = present(item, "comment")? {
        limit(comment.with_text(str::len)?, 1024)?;
    }
    if let Some(s) = filter {
        for key in ["name", "type", "id"] {
            if let Some(wanted) = s.query(key)
                && !(key == "name" && wanted.text()?.is_empty())
            {
                echo(item.required(key)?, wanted)?;
            }
        }
    }
    kind.with_text(|k| dynamic::output(item, k))??;
    Ok(())
}

pub(super) fn list(items: &[Value], zone: &str, filter: Option<Subject<'_>>) -> Result<()> {
    limit(items.len(), 1024)?;
    for (i, item) in items.iter().enumerate() {
        observed(item, zone, filter)?;
        if let Some(id) = present(item, "id")? {
            for old in prior(items, i)? {
                if let Some(previous) = present(old, "id")?
                    && same(previous, id).is_ok()
                {
                    return Err(ContractError::Duplicate);
                }
            }
        }
    }
    Ok(())
}

pub(super) fn diff(items: &[Value], zone: &str) -> Result<()> {
    limit(items.len(), 256)?;
    let mut total = 0usize;
    for item in items {
        let mut count = 0usize;
        for action in ["add", "set", "delete", "clear"] {
            let Some(payload) = present(item, action)? else {
                continue;
            };
            count = count.saturating_add(1);
            if matches!(action, "delete" | "set") {
                match (present(payload, "id")?, present(payload, "id_fields")?) {
                    (Some(id), None) => checked(id, uuid)?,
                    (None, Some(fields)) => {
                        fields
                            .required("name")?
                            .with_text(|v| names::relative(v, zone))??;
                        checked(fields.required("type")?, label)?;
                        if let Some(ttl_value) = present(fields, "ttl")? {
                            ttl(ttl_value.unsigned()?)?;
                        }
                    }
                    _ => return Err(ContractError::Combination),
                }
            }
            if matches!(action, "add" | "set") {
                let records = payload.required("records")?.array()?;
                total = total
                    .checked_add(records.len())
                    .ok_or(ContractError::Limit)?;
                limit(total, 1024)?;
                list(records, zone, None)?;
            }
        }
        if count != 1 {
            return Err(ContractError::Combination);
        }
    }
    Ok(())
}
