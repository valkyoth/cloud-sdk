use super::*;
use crate::endpoint::ReturnedUrl;
use cloud_sdk_sanitization::SecretBuffer;

const ENTITY: &str = "entity_id";
const SSO: &str = "single_sign_on_url";

pub(super) fn request(s: Subject<'_>, op: &str, review: Option<IamSecurity<'_>>) -> Result<()> {
    let target = |field, id: ResourceId<'_>| confirm(required(s, field)? == id.as_str());
    match (op, review) {
        (
            "GetOrganizationSaml"
            | "GetSamlCertificate"
            | "ListSamlCertificates"
            | "GetOrganizationScim"
            | "GetScimToken"
            | "ListScimTokens",
            None,
        )
        | ("EnableOrganizationSaml", Some(IamSecurity::EnableSaml))
        | ("EnableOrganizationScim", Some(IamSecurity::EnableScim)) => Ok(()),
        ("ParseSamlMetadata", Some(IamSecurity::ParseMetadata(expected))) => metadata(s, expected),
        ("UpdateSaml", Some(IamSecurity::UpdateSaml(id, entity, url))) => {
            target("saml_id", id)?;
            confirm(optional(s, ENTITY)? == entity && optional(s, SSO)? == url)?;
            if let Some(value) = entity {
                entity_id(value)?;
            }
            if let Some(value) = url {
                sign_on(value)?;
            }
            Ok(())
        }
        ("AddSamlCertificate", Some(IamSecurity::AddCertificate(id, kind, content))) => {
            target("saml_id", id)?;
            confirm(required(s, "type")? == kind && required(s, "content")? == content)?;
            purpose(kind)?;
            certificate(content)
        }
        ("DeleteSaml", Some(IamSecurity::DeleteSaml(id))) => target("saml_id", id),
        ("DeleteSamlCertificate", Some(IamSecurity::DeleteCertificate(id))) => {
            target("certificate_id", id)
        }
        ("DeleteScim", Some(IamSecurity::DeleteScim(id)))
        | ("CreateScimToken", Some(IamSecurity::CreateScimToken(id))) => target("scim_id", id),
        ("DeleteScimToken", Some(IamSecurity::DeleteScimToken(id))) => target("token_id", id),
        _ => Err(ContractError::Intent),
    }
}

fn sign_on(url: &str) -> Result<()> {
    label(url, 2_048)?;
    ReturnedUrl::new(url)
        .map(|_| ())
        .map_err(|_| ContractError::Value)
}

fn entity_id(value: &str) -> Result<()> {
    label(value, 1_024)?;
    if value.contains(char::is_whitespace) {
        return Err(ContractError::Value);
    }
    Ok(())
}

fn metadata(s: Subject<'_>, expected: &[u8]) -> Result<()> {
    let file = object(s, s.get("file").ok_or(ContractError::Missing)?)?;
    let name = required(file, "name")?;
    label(name, 255)?;
    if name.starts_with('.')
        || !name.ends_with(".xml")
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        || !matches!(
            required(file, "content_type")?,
            "application/samlmetadata+xml" | "application/xml" | "text/xml"
        )
    {
        return Err(ContractError::Value);
    }
    let Some(Part::Bytes(bytes)) = file.get("content") else {
        return Err(ContractError::Missing);
    };
    if bytes.len() > 262_144 {
        return Err(ContractError::Limit);
    }
    confirm(*bytes == expected)?;
    // Bound a narrow XML envelope. No local entity expansion, retrieval,
    // signature check or derivation of trusted configuration.
    let text = core::str::from_utf8(bytes)
        .map_err(|_| ContractError::Value)?
        .trim();
    let root = if let Some(xml) = text.strip_prefix("<?xml ") {
        let (_, body) = xml.split_once("?>").ok_or(ContractError::Value)?;
        body.trim_start()
    } else {
        text
    };
    if text.contains("<!")
        || root.contains("<?")
        || text.contains("PRIVATE KEY")
        || text
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    {
        return Err(ContractError::Value);
    }
    let (opening, _) = root
        .strip_prefix('<')
        .and_then(|r| r.split_once('>'))
        .ok_or(ContractError::Value)?;
    let tag = opening
        .split_ascii_whitespace()
        .next()
        .ok_or(ContractError::Value)?;
    let local = tag.rsplit(':').next().ok_or(ContractError::Value)?;
    if !matches!(local, "EntityDescriptor" | "EntitiesDescriptor")
        || !opening.contains("urn:oasis:names:tc:SAML:2.0:metadata")
        || !root
            .strip_suffix('>')
            .and_then(|r| r.strip_suffix(tag))
            .is_some_and(|s| s.ends_with("</"))
    {
        return Err(ContractError::Value);
    }
    Ok(())
}

fn purpose(value: &str) -> Result<()> {
    if matches!(value, "signing" | "encryption") {
        Ok(())
    } else {
        Err(ContractError::Value)
    }
}

fn certificate(content: &str) -> Result<()> {
    with_certificate(content, |_| Ok(()))
}

fn with_certificate(content: &str, check: impl FnOnce(&[u8]) -> Result<()>) -> Result<()> {
    if content.len() > 32_768 {
        return Err(ContractError::Limit);
    }
    let text = content.trim_ascii();
    let encoded = if let Some(rest) = text.strip_prefix("-----BEGIN CERTIFICATE-----") {
        rest.strip_suffix("-----END CERTIFICATE-----")
            .ok_or(ContractError::Value)?
    } else {
        text
    };
    let mut scratch = alloc::vec::Vec::new();
    scratch
        .try_reserve_exact(encoded.len())
        .map_err(|_| ContractError::Allocation)?;
    scratch.extend(encoded.bytes().filter(|b| !b.is_ascii_whitespace()));
    let mut protected = SecretBuffer::new(&mut scratch);
    let der = base64_ng::STANDARD
        .decode_in_place(protected.as_mut_slice())
        .map_err(|_| ContractError::Value)?;
    if der.len() > 16_384 {
        return Err(ContractError::Limit);
    }
    // Only check the outer definite-length SEQUENCE and nested SEQUENCE
    // framing. This neither parses nor verifies an X.509 certificate.
    let framed = match &*der {
        [0x30, n @ 64..=127, body @ ..] if usize::from(*n) == body.len() => body,
        [0x30, 0x81, n @ 128..=255, body @ ..] if usize::from(*n) == body.len() => body,
        [0x30, 0x82, hi @ 1..=255, lo, body @ ..]
            if usize::from(u16::from_be_bytes([*hi, *lo])) == body.len() =>
        {
            body
        }
        _ => return Err(ContractError::Value),
    };
    if framed.first() != Some(&0x30) {
        return Err(ContractError::Value);
    }
    check(der)
}

pub(super) fn response(s: Subject<'_>, op: &str, data: &Value) -> Result<()> {
    match op {
        "ParseSamlMetadata" => {
            data.required(ENTITY)?.with_text(entity_id)??;
            data.required(SSO)?.with_text(sign_on)??;
            let certificates = data.required("signing_certificates")?.array()?;
            if certificates.is_empty() || certificates.len() > 32 {
                return Err(ContractError::Limit);
            }
            unique_values(certificates, None, certificate)
        }
        "GetOrganizationSaml" | "EnableOrganizationSaml" | "UpdateSaml" => {
            checked_id(data, "id")?;
            if op == "UpdateSaml" {
                target(s, "saml_id", data, "id")?;
                for field in [ENTITY, SSO] {
                    if let Some(expected) = s.get(field) {
                        echo(data.required(field)?, expected)?;
                    }
                }
            }
            if let Some(url) = data.get(SSO)? {
                url.with_text(|v| if v.is_empty() { Ok(()) } else { sign_on(v) })??;
            }
            if let Some(provider) = present(data, "service_provider")?
                && let Some(url) = provider.get("assertion_consumer_service_url")?
            {
                url.with_text(sign_on)??;
            }
            Ok(())
        }
        "GetSamlCertificate" => {
            target(s, "certificate_id", data, "id")?;
            cert_result(data)
        }
        "AddSamlCertificate" => {
            checked_id(data, "id")?;
            target(s, "type", data, "type")?;
            let reviewed = required(s, "content")?;
            data.required("content")?.with_text(|text| {
                with_certificate(text, |seen| {
                    with_certificate(reviewed, |expected| exact(seen == expected))
                })
            })?
        }
        "ListSamlCertificates" => {
            for item in rows(data, "certificates", "id", id)? {
                cert_result(item)?;
            }
            Ok(())
        }
        "GetOrganizationScim" | "EnableOrganizationScim" => scim_identity(s, data, "scim"),
        "GetScimToken" => {
            target(s, "scim_token_id", data, "id")?;
            token(s, data)
        }
        "CreateScimToken" => {
            let metadata = data.required("token")?;
            target(s, "scim_id", metadata, "scim_id")?;
            token(s, metadata)?;
            one_time(data.required("bearer_token")?)
        }
        "ListScimTokens" => {
            for item in rows(data, "scim_tokens", "id", id)? {
                target(s, "scim_id", item, "scim_id")?;
                token(s, item)?;
            }
            Ok(())
        }
        _ => Err(ContractError::Route),
    }
}

fn cert_result(item: &Value) -> Result<()> {
    item.required("type")?.with_text(purpose)??;
    if let Some(content) = item.get("content")? {
        content.with_text(certificate)??;
    }
    Ok(())
}

fn scim_identity(s: Subject<'_>, item: &Value, kind: &str) -> Result<()> {
    let observed = item.required("id")?;
    observed.with_text(id)??;
    if let Some(value) = item.get("srn")? {
        value.with_text(|name| {
            let srn = crate::identity::Srn::parse(name).map_err(|_| ContractError::Value)?;
            srn.verify_scope(
                s.destination.service(),
                s.destination.locality(),
                None,
                kind,
            )
            .map_err(|_| ContractError::Scope)?;
            equal(observed, srn.resource_id())
        })??;
    }
    Ok(())
}

fn token(s: Subject<'_>, item: &Value) -> Result<()> {
    scim_identity(s, item, "scim-tokens")?;
    checked_id(item, "scim_id")?;
    credential_times(item)?;
    if present(item, "bearer_token")?.is_some() {
        return Err(ContractError::Combination);
    }
    Ok(())
}
