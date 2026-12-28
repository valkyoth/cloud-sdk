use super::*;

// A single dot-atom mailbox, never an address list, group, display name,
// comment, SMTP path or quoted local part. Display names have their own field.
pub(super) fn mailbox(v: &str) -> Result<&str> {
    let (local, domain) = v.split_once('@').ok_or(ContractError::Value)?;
    if v.len() > 254
        || local.len() > 64
        || local.split('.').any(|atom| {
            atom.is_empty()
                || !atom
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-/=?^_`{|}~".contains(&b))
        })
    {
        return Err(ContractError::Value);
    }
    domains::name(domain)?;
    Ok(domain)
}

fn address<'a>(part: &'a Part<'a>) -> Result<&'a str> {
    let fields = object(part)?;
    let address = required(fields, "email")?;
    mailbox(address)?;
    if let Some(name) = member(fields, "name")
        && !matches!(name, Part::Null)
    {
        line(name.text()?, 256)?;
    }
    Ok(address)
}

pub(super) fn recipients<'a>(s: Subject<'a>, kind: &str) -> Result<&'a [Part<'a>]> {
    if !matches!(kind, "to" | "cc" | "bcc") {
        return Err(ContractError::Value);
    }
    parts(s, kind)
}

pub(super) fn sent_to(s: Subject<'_>, kind: &str, recipient: &str) -> Result<()> {
    for entry in recipients(s, kind)? {
        if address(entry)? == recipient {
            return Ok(());
        }
    }
    Err(ContractError::Scope)
}

pub(super) fn sender(s: Subject<'_>) -> Result<&str> {
    address(s.get("from").ok_or(ContractError::Missing)?)
}

fn audience(s: Subject<'_>, envelope: &Envelope<'_>) -> Result<()> {
    let mut seen: alloc::vec::Vec<&str> = alloc::vec::Vec::new();
    for (kind, approved) in [
        ("to", envelope.to),
        ("cc", envelope.cc),
        ("bcc", envelope.bcc),
    ] {
        let list = recipients(s, kind)?;
        if kind == "to" && list.is_empty() {
            return Err(ContractError::Missing);
        }
        if seen.len().saturating_add(list.len()) > 100 {
            return Err(ContractError::Limit);
        }
        if approved.len() != list.len() {
            return Err(ContractError::Intent);
        }
        seen.try_reserve_exact(list.len())
            .map_err(|_| ContractError::Allocation)?;
        for (entry, expected) in list.iter().zip(approved) {
            let actual = address(entry)?;
            if seen.iter().any(|v| v.eq_ignore_ascii_case(actual)) {
                return Err(ContractError::Duplicate);
            }
            if actual != *expected {
                return Err(ContractError::Intent);
            }
            seen.push(actual);
        }
    }
    Ok(())
}

fn extension(key: &str) -> bool {
    let Some((prefix, rest)) = key.split_at_checked(2) else {
        return false;
    };
    if !prefix.eq_ignore_ascii_case("x-") || rest.is_empty() {
        return false;
    }
    // Do not transport authentication, forwarding or alternate routing fields.
    ![
        "auth",
        "api-key",
        "scw-",
        "amz-",
        "smtp",
        "envelope",
        "forward",
        "original-",
        "sender",
        "recipient",
        "return-path",
        "delivered-to",
        "bcc",
        "cc",
        "to",
    ]
    .iter()
    .any(|p| {
        rest.get(..p.len())
            .is_some_and(|s| s.eq_ignore_ascii_case(p))
    })
}

fn headers(s: Subject<'_>, approved: Option<&str>) -> Result<()> {
    let list = parts(s, "additional_headers")?;
    if list.len() > 32 {
        return Err(ContractError::Limit);
    }
    let mut reply = None;
    for (i, header) in list.iter().enumerate() {
        let fields = object(header)?;
        let key = required(fields, "key")?;
        let value = required(fields, "value")?;
        line(key, 64)?;
        line(value, 996usize.saturating_sub(key.len()))?;
        if !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
            return Err(ContractError::Value);
        }
        for earlier in list.iter().take(i) {
            if required(object(earlier)?, "key")?.eq_ignore_ascii_case(key) {
                return Err(ContractError::Duplicate);
            }
        }
        if key.eq_ignore_ascii_case("reply-to") {
            mailbox(value)?;
            reply = Some(value);
        } else if !extension(key) {
            return Err(ContractError::Value);
        }
    }
    if reply != approved {
        return Err(ContractError::Intent);
    }
    Ok(())
}

pub(super) fn request(s: Subject<'_>) -> Result<()> {
    let EmailReview::Send { domain, envelope } = review(s)? else {
        return Err(ContractError::Intent);
    };
    let current = domains::bind(s, domain)?;
    domains::active(&current)?;
    if !current
        .get(Domain::STATUS)?
        .required()?
        .inspect(|state| state == "checked")?
    {
        return Err(ContractError::Intent);
    }
    let from = sender(s)?;
    let host = mailbox(from)?;
    if !current
        .get(Domain::NAME)?
        .required()?
        .inspect(|name| name.eq_ignore_ascii_case(host))?
    {
        return Err(ContractError::Scope);
    }
    let subject = text(s, "subject")?;
    line(subject, 989)?;
    if from != envelope.from || subject != envelope.subject {
        return Err(ContractError::Intent);
    }
    audience(s, envelope)?;
    let mut content = false;
    for key in ["text", "html"] {
        if let Some(part) = s.get(key) {
            let body = part.text()?;
            if body.contains('\0') {
                return Err(ContractError::Value);
            }
            content |= !body.trim().is_empty();
        }
    }
    if !content {
        return Err(ContractError::Missing);
    }
    match (s.get("send_before"), envelope.deadline) {
        (None, None) => {}
        (Some(input), Some((now, end))) if end > now && Timestamp::parse(input.text()?)? == end => {
        }
        _ => return Err(ContractError::Intent),
    }
    headers(s, envelope.reply_to)?;
    mime::attachments(s)
}
