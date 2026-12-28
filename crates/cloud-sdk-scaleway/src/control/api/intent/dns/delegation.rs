//! Delegation and DNSSEC checks cover reviewed wire fields only. No local
//! key generation, signing, digest calculation or chain validation.
use super::*;

pub(super) fn nameservers(fields: Fields<'_>, zone: &str) -> Result<()> {
    let list = fields.list("ns")?;
    nonempty(list.len(), 32)?;
    for (i, item) in list.iter().enumerate() {
        let ns = Fields::object(item)?;
        let name = ns.text("name")?;
        names::domain(name)?;
        for old in prior(list, i)? {
            if Fields::object(old)?.text("name")? == name {
                return Err(ContractError::Duplicate);
            }
        }
        if ns.has("ip") {
            names::ips(ns.list("ip")?)?;
        } else if names::child(name, zone) || name == zone {
            return Err(ContractError::Missing);
        }
    }
    Ok(())
}

pub(super) fn observed_ns(v: &Value, expected: Option<&[Part<'_>]>) -> Result<()> {
    let list = v.required("ns")?.array()?;
    limit(list.len(), 32)?;
    if expected.is_some_and(|items| items.len() != list.len()) {
        return Err(ContractError::Scope);
    }
    for (i, item) in list.iter().enumerate() {
        let name = item.required("name")?;
        checked(name, names::fqdn)?;
        unique(prior(list, i)?, item, "name")?;
        let mut wanted = None;
        if let Some(selected) = expected {
            let mut found = false;
            for entry in selected {
                let target = Fields::object(entry)?;
                if equal(name, target.text("name")?).is_ok() {
                    found = true;
                    wanted = Some(if target.has("ip") {
                        target.list("ip")?
                    } else {
                        &[]
                    });
                }
            }
            if !found {
                return Err(ContractError::Scope);
            }
        }
        let items = item
            .get("ip")?
            .map(Value::array)
            .transpose()?
            .unwrap_or_default();
        names::observed_ips(items, wanted)?;
    }
    Ok(())
}

fn key_tag(value: u64) -> Result<()> {
    u16::try_from(value)
        .map(|_| ())
        .map_err(|_| ContractError::Value)
}

fn key(algorithm: &str, value: &str) -> Result<()> {
    nonempty(value.len(), 8192)?;
    // Check wire sizes only. No verification or derivation of key material.
    let bytes = base64_ng::ct::STANDARD
        .decoded_len(value.as_bytes())
        .map_err(|_| ContractError::Value)?;
    let len = match algorithm {
        "ecdsap256sha256" => 64,
        "ecdsap384sha384" => 96,
        "ed25519" => 32,
        "ed448" => 57,
        _ => bytes,
    };
    if bytes != len || bytes == 0 {
        return Err(ContractError::Value);
    }
    Ok(())
}

fn digest(kind: &str, value: &str, request: bool) -> Result<()> {
    let expected = match kind {
        "sha_256" => 64,
        "sha_384" => 96,
        "sha_1" if !request => 40,
        "gost_r_34_11_94" if !request => 64,
        _ if !request => return label(value),
        _ => return Err(ContractError::Value),
    };
    if value.len() != expected || !value.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err(ContractError::Value);
    }
    Ok(())
}

fn ds(fields: Fields<'_>) -> Result<()> {
    key_tag(fields.number("key_id")?)?;
    // Conservative local admission; the wire enum includes historical values.
    let algorithm = fields.text("algorithm")?;
    if !matches!(
        algorithm,
        "rsasha256" | "rsasha512" | "ecdsap256sha256" | "ecdsap384sha384" | "ed25519" | "ed448"
    ) {
        return Err(ContractError::Value);
    }
    if fields.one(&["digest", "public_key"])? == "public_key" {
        return key(algorithm, fields.child("public_key")?.text("key")?);
    }
    let item = fields.child("digest")?;
    digest(item.text("type")?, item.text("digest")?, true)?;
    if item.has("public_key") {
        key(algorithm, item.child("public_key")?.text("key")?)?;
    }
    Ok(())
}

pub(super) fn dnssec(s: Subject<'_>, spec: &Spec, enable: bool) -> Result<()> {
    let change = if enable {
        DnsChange::EnableDnssec
    } else {
        DnsChange::DisableDnssec
    };
    let r = review::require(s, spec, change)?;
    let DnsEvidence::Domain {
        domain,
        external,
        scaleway_ns,
        dnssec_supported,
        dnssec_enabled,
        ..
    } = r.evidence
    else {
        return Err(ContractError::Intent);
    };
    if domain != path(s, "domain")? {
        return Err(ContractError::Scope);
    }
    consent(enable != dnssec_enabled && (!enable || dnssec_supported))?;
    consent(!external || scaleway_ns)?;
    if external || !scaleway_ns || !enable {
        consent(r.change_ds)?;
    }
    if !enable {
        return Ok(());
    }
    let fields = Fields(s.fields);
    if fields.has("ds_record") == scaleway_ns {
        return Err(ContractError::Combination);
    }
    if !scaleway_ns {
        ds(fields.child("ds_record")?)?;
    }
    Ok(())
}

fn observed_ds(item: &Value) -> Result<()> {
    key_tag(item.required("key_id")?.unsigned()?)?;
    let algorithm = item.required("algorithm")?;
    checked(algorithm, label)?;
    let check_key =
        |value: &Value| algorithm.with_text(|name| value.with_text(|text| key(name, text))?)?;
    match (present(item, "digest")?, present(item, "public_key")?) {
        (Some(fields), None) => {
            fields.required("type")?.with_text(|kind| {
                fields
                    .required("digest")?
                    .with_text(|v| digest(kind, v, false))?
            })??;
            if let Some(public) = fields.get("public_key")? {
                check_key(public.required("key")?)?;
            }
        }
        (None, Some(fields)) => check_key(fields.required("key")?)?,
        _ => return Err(ContractError::Combination),
    }
    Ok(())
}

fn same_ds(item: &Value, wanted: Fields<'_>) -> Result<()> {
    for field in ["key_id", "algorithm"] {
        echo(item.required(field)?, wanted.need(field)?)?;
    }
    if wanted.has("digest") {
        let digest = item.required("digest")?;
        let expected = wanted.child("digest")?;
        echo(digest.required("type")?, expected.need("type")?)?;
        let text = expected.text("digest")?;
        if !digest
            .required("digest")?
            .with_text(|v| v.eq_ignore_ascii_case(text))?
        {
            return Err(ContractError::Scope);
        }
        if expected.has("public_key") {
            echo(
                digest.required("public_key")?.required("key")?,
                expected.child("public_key")?.need("key")?,
            )?;
        }
    } else {
        // A digest may carry its original DNSKEY. Do not equate an
        // unidentified server-computed digest with the requested key.
        let source = present(item, "digest")?.unwrap_or(item);
        echo(
            source.required("public_key")?.required("key")?,
            wanted.child("public_key")?.need("key")?,
        )?;
    }
    Ok(())
}

pub(super) fn observed(s: Subject<'_>, op: &str, v: &Value) -> Result<()> {
    let enable = op == "EnableDomainDNSSEC";
    let disable = op == "DisableDomainDNSSEC";
    let Some(value) = v.get("dnssec")? else {
        return if enable || disable {
            Err(ContractError::Missing)
        } else {
            Ok(())
        };
    };
    let status = value.required("status")?;
    checked(status, label)?;
    let list = value
        .get("ds_records")?
        .map(Value::array)
        .transpose()?
        .unwrap_or_default();
    limit(list.len(), 32)?;
    for item in list {
        observed_ds(item)?;
    }
    if enable {
        if !status.with_text(|v| matches!(v, "enabled" | "enabling"))? {
            return Err(ContractError::Scope);
        }
        if list.is_empty() && status.with_text(|v| v == "enabled")? {
            return Err(ContractError::Missing);
        }
        let fields = Fields(s.fields);
        if fields.has("ds_record") && !list.is_empty() {
            let wanted = fields.child("ds_record")?;
            if !list.iter().any(|item| same_ds(item, wanted).is_ok()) {
                return Err(ContractError::Scope);
            }
        }
    }
    if disable && !status.with_text(|v| v == "disabling" || v == "disabled" && list.is_empty())? {
        return Err(ContractError::Scope);
    }
    Ok(())
}
