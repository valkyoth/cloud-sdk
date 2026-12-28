use super::*;

pub(super) fn verified<'a>(
    s: Subject<'_>,
    source: &'a ControlResponse<GetDomain>,
) -> Result<View<'a, Domain>> {
    let v = source.data()?;
    verify_account(
        s.account(),
        v.get(Domain::ORGANIZATION_ID)?.required()?,
        v.get(Domain::PROJECT_ID)?.required()?,
    )?;
    matches_id(v.get(Domain::ID)?.required()?, text(s, "domain_id")?)?;
    Ok(v)
}

pub(super) fn request(s: Subject<'_>, spec: &Spec, change: Change<'_>) -> Result<()> {
    match (spec.key, change) {
        (CreateDomain::ID, Change::RegisterDomain(expected)) => {
            let name = text(s, "name")?;
            domain(name)?;
            consent(name == expected)
        }
        (GetDomainRecords::ID, Change::DomainRecords(source)) => {
            verified(s, source)?;
            Ok(())
        }
        (ValidateDomainRecords::ID, Change::ValidateDomain { domain, records }) => {
            let view = verified(s, domain)?;
            consent(
                view.get(Domain::STATUS)?
                    .required()?
                    .inspect(|s| matches!(s, "waiting_validation" | "validation_failed"))?,
            )?;
            let proof = records
                .data()?
                .get(GetDomainRecordsResponse::DOMAIN_VALIDATION)?
                .required()?;
            matches_id(
                proof.get(DomainRecord::DOMAIN_ID)?.required()?,
                text(s, "domain_id")?,
            )?;
            consent(
                proof
                    .get(DomainRecord::STATUS)?
                    .required()?
                    .inspect(|state| state != "validating")?,
            )?;
            let name = view.get(Domain::NAME)?.required()?;
            owner_name(name, proof.get(DomainRecord::DNS_NAME)?.required()?)
        }
        (DeleteDomain::ID, Change::DeleteDomain(source)) => {
            let view = verified(s, source)?;
            consent(view.get(Domain::STATUS)?.required()?.inspect(|state| {
                matches!(state, "waiting_validation" | "validation_failed" | "ready")
            })?)?;
            consent(view.get(Domain::MAILBOX_TOTAL_COUNT)?.required()? == 0)
        }
        _ => Err(ContractError::Intent),
    }
}

fn locator(key: &str, url: &str) -> Result<()> {
    // Metadata only. Never return an authority for the control transport.
    plain(url, 2048)?;
    if url.is_empty() {
        return Ok(());
    }
    valid(!url.chars().any(char::is_whitespace) && !url.contains(['@', '\\', '?', '#', '%']))?;
    let rest = match url.split_once("://") {
        Some((scheme, rest)) => {
            valid(matches!(
                (key, scheme),
                ("webmail_url", "https")
                    | ("imap_url", "imap" | "imaps")
                    | ("pop3_url", "pop3" | "pop3s")
                    | ("smtp_url", "smtp" | "smtps")
            ))?;
            rest
        }
        None => url,
    };
    let host = rest.split('/').next().ok_or(ContractError::Value)?;
    let name = match host.split_once(':') {
        Some((name, port)) => {
            valid(
                port.bytes().all(|b| b.is_ascii_digit())
                    && port.parse::<u16>().is_ok_and(|v| v > 0),
            )?;
            name
        }
        None => host,
    };
    domain(name)
}

pub(super) fn response(s: Subject<'_>, spec: &Spec, v: &Value) -> Result<()> {
    identity(s, v, "domain_id")?;
    audit(v)?;
    let name = read(v, "name")?;
    name.inspect(domain)??;
    status(
        s,
        v,
        &[
            "creating",
            "waiting_validation",
            "validating",
            "validation_failed",
            "provisioning",
            "ready",
            "deleting",
        ],
    )?;
    match spec.key {
        CreateDomain::ID => {
            matches_id(name, text(s, "name")?)?;
            valid(
                read(v, "status")?
                    .inspect(|state| !matches!(state, "deleting" | "validation_failed"))?,
            )?;
        }
        DeleteDomain::ID => {
            let Change::DeleteDomain(source) = bound(s, spec)? else {
                return Err(ContractError::Intent);
            };
            scope(same(name, source.data()?.get(Domain::NAME)?.required()?)?)?;
            valid(validation::unsigned(v.required("mailbox_total_count")?)? == 0)?;
            equal(v.required("status")?, "deleting")?;
        }
        GetDomain::ID | ListDomains::ID => {}
        _ => return Err(ContractError::Route),
    }
    for key in ["webmail_url", "imap_url", "pop3_url", "smtp_url"] {
        if let Some(url) = v.get(key)? {
            url.with_text(|name| locator(key, name))??;
        }
    }
    Ok(())
}

fn owner_name(zone: Observed<'_>, name: Observed<'_>) -> Result<()> {
    zone.inspect(|zone| {
        name.inspect(|name| {
            plain(name, 254)?;
            if name == "@" {
                return Ok(());
            }
            let bare = name.strip_suffix('.').unwrap_or(name);
            limit(bare.len(), 253)?;
            valid(bare.split('.').all(|part| {
                !part.is_empty()
                    && part.len() <= 63
                    && !part.starts_with('-')
                    && !part.ends_with('-')
                    && part
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
            }))?;
            // A single relative owner or relative service selector remains
            // inside the reviewed zone. Absolute names need a label boundary.
            if !name.ends_with('.')
                && (!bare.contains('.') || bare.ends_with("._tcp") || bare.ends_with("._domainkey"))
            {
                return limit(bare.len().saturating_add(1).saturating_add(zone.len()), 253);
            }
            if bare.eq_ignore_ascii_case(zone) {
                return Ok(());
            }
            let split = bare
                .len()
                .checked_sub(zone.len())
                .ok_or(ContractError::Scope)?;
            let (prefix, end) = bare.split_at_checked(split).ok_or(ContractError::Scope)?;
            scope(prefix.ends_with('.') && end.eq_ignore_ascii_case(zone))
        })
    })??
}

pub(super) fn records(s: Subject<'_>, spec: &Spec, data: &Value) -> Result<()> {
    let Change::DomainRecords(source) = bound(s, spec)? else {
        return Err(ContractError::Intent);
    };
    let zone = verified(s, source)?.get(Domain::NAME)?.required()?;
    let mut ids = [None; 12];
    let mut count = 0usize;
    output::visit(data, |key, record| {
        let id = identifier(record, "id")?;
        for prior in ids.iter().flatten() {
            if same(id, *prior)? {
                return Err(ContractError::Duplicate);
            }
        }
        *ids.get_mut(count).ok_or(ContractError::Limit)? = Some(id);
        count = count.checked_add(1).ok_or(ContractError::Limit)?;
        matches_id(identifier(record, "domain_id")?, text(s, "domain_id")?)?;
        audit(record)?;
        status(s, record, &["validating", "valid", "invalid", "not_found"])?;
        valid(
            read(record, "level")?
                .inspect(|level| matches!(level, "required" | "recommended" | "optional"))?,
        )?;
        valid(read(record, "dns_type")?.inspect(|kind| {
            matches!(
                kind,
                "cname_dns_type" | "mx_dns_type" | "srv_dns_type" | "txt_dns_type"
            )
        })?)?;
        if key == "domain_validation" {
            valid(read(record, "level")?.inspect(|l| l == "required")?)?;
            valid(read(record, "dns_type")?.inspect(|t| t == "txt_dns_type")?)?;
        }
        owner_name(zone, read(record, "dns_name")?)?;
        read(record, "dns_value")?.inspect(|v| {
            plain(v, 4096)?;
            valid(!v.trim().is_empty())
        })??;
        if let Some(error) = record.get("error")?.filter(|v| v.kind() != Json::Null) {
            error.with_text(|msg| {
                plain(msg, 1024)?;
                valid(msg.is_empty() || !read(record, "status")?.inspect(|s| s == "valid")?)
            })??;
        }
        Ok(())
    })?;
    if count == 0 {
        return Err(ContractError::Missing);
    }
    Ok(())
}
