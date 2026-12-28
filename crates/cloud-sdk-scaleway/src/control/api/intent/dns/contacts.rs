//! Treat all contacts, answers, transfer state and identifiers as protected.
use super::*;

pub(super) fn email(value: &str) -> Result<()> {
    bounded(value, 254)?;
    let (user, host) = value.split_once('@').ok_or(ContractError::Value)?;
    if user.is_empty() || user.len() > 64 || !user.is_ascii() || user.contains(char::is_whitespace)
    {
        return Err(ContractError::Value);
    }
    names::domain(host)
}

fn phone(value: &str) -> Result<()> {
    let (country, number) = value
        .strip_prefix('+')
        .and_then(|v| v.split_once('.'))
        .ok_or(ContractError::Value)?;
    if !(1..=3).contains(&country.len())
        || country.starts_with('0')
        || number.is_empty()
        || country.len().saturating_add(number.len()) > 15
        || !country
            .bytes()
            .chain(number.bytes())
            .all(|b| b.is_ascii_digit())
    {
        return Err(ContractError::Value);
    }
    Ok(())
}

fn country(value: &str) -> Result<()> {
    if value.len() != 2 || !value.bytes().all(|c| c.is_ascii_uppercase()) {
        return Err(ContractError::Value);
    }
    Ok(())
}

fn privacy(fields: Fields<'_>, r: &DnsReview<'_>) -> Result<()> {
    if fields.boolean("whois_opt_in")? == Some(true) {
        consent(r.publish)?;
    }
    if fields.boolean("resale")? == Some(true) {
        consent(r.resale)?;
    }
    Ok(())
}

fn french(parent: Fields<'_>, r: &DnsReview<'_>) -> Result<()> {
    let fields = parent.child("extension_fr")?;
    let mode = fields.text("mode")?;
    match mode {
        "individual" => {
            let person = fields.child("individual_info")?;
            privacy(person, r)?;
            if let Some(flag) = person.boolean("whois_opt_in")?
                && parent
                    .boolean("whois_opt_in")?
                    .is_some_and(|other| other != flag)
            {
                return Err(ContractError::Combination);
            }
        }
        "company_identification_code" => {
            if fields.count() != 1 {
                return Err(ContractError::Combination);
            }
            label(parent.text("company_identification_code")?)?;
        }
        "duns" | "local" => {
            let info = fields.child("duns_info")?;
            label(info.text(if mode == "duns" {
                "duns_id"
            } else {
                "local_id"
            })?)?;
        }
        "association" => {
            let info = fields.child("association_info")?;
            Timestamp::parse(info.text("publication_jo")?)?;
            info.number("publication_jo_page")?;
        }
        "trademark" => label(fields.child("trademark_info")?.text("trademark_inpi")?)?,
        "code_auth_afnic" => handoff::secret(
            fields
                .child("code_auth_afnic_info")?
                .text("code_auth_afnic")?,
        )?,
        _ => return Err(ContractError::Value),
    }
    Ok(())
}

fn extensions(fields: Fields<'_>, r: &DnsReview<'_>) -> Result<()> {
    if fields.has("extension_fr") {
        french(fields, r)?;
    }
    if fields.has("extension_it") {
        let italy = fields.child("extension_it")?;
        if italy.has("tax_code") || italy.has("european_citizenship") {
            return Err(ContractError::Combination);
        }
        handoff::secret(italy.text("pin")?)?;
    }
    if fields.has("extension_eu") {
        country(fields.child("extension_eu")?.text("european_citizenship")?)?;
    }
    if fields.has("extension_nl") {
        let dutch = fields.child("extension_nl")?;
        if dutch.text("legal_form")? == "legal_form_unknown" {
            return Err(ContractError::Value);
        }
        if let Some(number) = dutch.optional("legal_form_registration_number")? {
            label(number)?;
        }
    }
    if fields.has("questions") {
        let items = fields.list("questions")?;
        nonempty(items.len(), 64)?;
        for (i, pair) in items.iter().enumerate() {
            let q = Fields::object(pair)?;
            let question = q.text("question")?;
            bounded(question, 1024)?;
            handoff::secret(q.text("answer")?)?;
            for old in prior(items, i)? {
                if Fields::object(old)?.text("question")? == question {
                    return Err(ContractError::Duplicate);
                }
            }
        }
    }
    Ok(())
}

pub(super) fn input(f: Fields<'_>, r: &DnsReview<'_>, new: bool) -> Result<()> {
    if new {
        let form = f.text("legal_form")?;
        if form == "legal_form_unknown" {
            return Err(ContractError::Value);
        }
        if form == "corporate" {
            label(f.text("company_name")?)?;
        }
        for key in ["firstname", "lastname", "address_line_1", "zip", "city"] {
            label(f.text(key)?)?;
        }
        country(f.text("country")?)?;
        for key in ["email", "phone_number", "whois_opt_in", "resale"] {
            f.need(key)?;
        }
    } else if f.has("country") || f.count() <= usize::from(f.has("contact_id")) {
        return Err(ContractError::Combination);
    }
    privacy(f, r)?;
    for key in ["email", "email_alt"] {
        if let Some(value) = f.optional(key)? {
            email(value)?;
        }
    }
    for key in ["phone_number", "fax_number"] {
        if let Some(value) = f.optional(key)? {
            phone(value)?;
        }
    }
    for key in [
        "address_line_1",
        "address_line_2",
        "city",
        "state",
        "zip",
        "company_name",
        "vat_identification_code",
        "company_identification_code",
    ] {
        if let Some(value) = f.optional(key)? {
            label(value)?;
        }
    }
    if f.optional("lang")? == Some("unknown_language_code") {
        return Err(ContractError::Value);
    }
    extensions(f, r)
}

pub(super) const ROLES: [(&str, &str); 3] = [
    ("owner_contact", "owner_contact_id"),
    ("administrative_contact", "administrative_contact_id"),
    ("technical_contact", "technical_contact_id"),
];

pub(super) fn roles(f: Fields<'_>, r: &DnsReview<'_>) -> Result<usize> {
    let mut count = 0usize;
    for (contact, id) in ROLES {
        if let Some(value) = f.optional(id)? {
            uuid(value)?;
            count = count.saturating_add(1);
        }
        if f.has(contact) {
            input(f.child(contact)?, r, true)?;
            count = count.saturating_add(1);
        }
    }
    if f.has("owner_contact_update") {
        consent(r.update_owner)?;
        let update = f.child("owner_contact_update")?;
        uuid(update.text("contact_id")?)?;
        input(update, r, false)?;
        count = count.saturating_add(1);
    }
    Ok(count)
}

pub(super) fn compatibility(f: Fields<'_>, r: &DnsReview<'_>) -> Result<()> {
    if !f.has("domains") && !f.has("tlds") {
        return Err(ContractError::Missing);
    }
    if f.has("domains") {
        distinct(f.list("domains")?, 100, names::domain)?;
    }
    if f.has("tlds") {
        distinct(f.list("tlds")?, 100, names::tld)?;
    }
    if roles(f, r)? == 0 {
        return Err(ContractError::Missing);
    }
    Ok(())
}

pub(super) fn observed(s: Subject<'_>, v: &Value) -> Result<()> {
    ownership(s, v, true)?;
    let id = v.required("id")?;
    checked(id, uuid)?;
    zones::srn(v, "contacts", id)?;
    if let Some(contact) = s.path("contact_id") {
        echo(id, contact)?;
    }
    if let Some(value) = v.get("questions")? {
        let items = value.array()?;
        limit(items.len(), 64)?;
        for q in items {
            for key in ["question", "answer"] {
                if let Some(field) = q.get(key)? {
                    limit(field.with_text(str::len)?, 4096)?;
                }
            }
        }
    }
    for key in ["email", "status", "legal_form", "email_status"] {
        if let Some(expected) = s.query(key) {
            echo(v.required(key)?, expected)?;
        }
    }
    Ok(())
}

pub(super) fn assigned(v: &Value, f: Fields<'_>) -> Result<()> {
    for key in [
        "email",
        "legal_form",
        "firstname",
        "lastname",
        "country",
        "company_name",
        "phone_number",
    ] {
        if let Some(expected) = f.get(key) {
            echo(v.required(key)?, expected)?;
        }
    }
    for key in ["resale", "whois_opt_in"] {
        if let Some(flag) = f.boolean(key)?
            && v.required(key)?.boolean()? != flag
        {
            return Err(ContractError::Scope);
        }
    }
    Ok(())
}

pub(super) fn list(s: Subject<'_>, items: &[Value]) -> Result<()> {
    for (i, item) in items.iter().enumerate() {
        let contact = item.required("contact")?;
        observed(s, contact)?;
        for old in prior(items, i)? {
            if same(
                old.required("contact")?.required("id")?,
                contact.required("id")?,
            )
            .is_ok()
            {
                return Err(ContractError::Duplicate);
            }
        }
        let count = validation::unsigned(item.required("domains_count")?)?;
        let mut seen = 0_u64;
        let mut found = false;
        if let Some(roles) = item.get("roles")? {
            entries(roles, 512, |key, value| {
                names::domain(key)?;
                seen = seen.saturating_add(1);
                if s.query("domain").is_none_or(|d| d.text() == Ok(key)) {
                    if let Some(filter) = s.query("role") {
                        let field = match filter.text()? {
                            "owner" => "is_owner",
                            "administrative" => "is_administrative",
                            "technical" => "is_technical",
                            _ => return Err(ContractError::Value),
                        };
                        found |= value.required(field)?.boolean()?;
                    } else {
                        found = true;
                    }
                }
                Ok(())
            })?;
        }
        if seen > count || !found && (s.query("domain").is_some() || s.query("role").is_some()) {
            return Err(ContractError::Scope);
        }
        if let Some(states) = item.get("compatibility_states")? {
            entries(states, 100, |key, state| {
                names::domain(key)?;
                if let Some(Part::Array(selected)) = s.query("compatibility_domains")
                    && !selected.iter().any(|d| d.text() == Ok(key))
                {
                    return Err(ContractError::Scope);
                }
                checked(state, label)
            })?;
        }
    }
    Ok(())
}

pub(super) fn checked_roles(v: &Value) -> Result<()> {
    let compatible = v.required("compatible")?.boolean()?;
    for key in [
        "owner_check_result",
        "administrative_check_result",
        "technical_check_result",
    ] {
        if let Some(value) = v.get(key)? {
            let accepted = value.required("compatible")?.boolean()?;
            if compatible && !accepted {
                return Err(ContractError::Combination);
            }
            if accepted && let Some(state) = value.get("state")? {
                equal(state, "compatible")?;
            }
            if let Some(findings) = value.get("findings")? {
                let items = findings.array()?;
                limit(items.len(), 256)?;
                for item in items {
                    checked(item.required("state")?, label)?;
                    if let Some(tld) = item.get("tld")? {
                        checked(tld, names::tld)?;
                    }
                }
            }
        }
    }
    Ok(())
}
