//! JSON-only handoffs. Never open a local file, fetch a remote resource,
//! sign a transfer, install a certificate or forward control-plane credentials.
use super::*;
use crate::control::domain::v2beta1::api::{ExportRawDNSZone, File};
use cloud_sdk_sanitization::SecretBuffer;

const MAX_FILE: usize = 128 * 1024;
const MAX_ENCODED: usize = MAX_FILE.div_ceil(3) * 4;

pub(super) fn secret(value: &str) -> Result<()> {
    bounded(value, 4096)?;
    if value.trim() != value {
        return Err(ContractError::Value);
    }
    Ok(())
}

// Only allow secret-shaped response fields at their defined locations.
// A nested object with a familiar name is not itself a trusted container.
#[derive(Clone, Copy)]
enum ReplyNode {
    Certificate,
    Certificates,
    Auth,
    Tsig,
    Registration,
    Domains,
    Domain,
    Dnssec,
    Ds,
    Digest,
    PublicKey,
    Contacts,
    ContactItem,
    Contact,
    French,
    Afnic,
    Italy,
    Question,
    Other,
}

impl ReplyNode {
    fn child(self, name: &str) -> Self {
        match (self, name) {
            (Self::Certificates, "certificates") => Self::Certificate,
            (Self::Domains, "domains") => Self::Domain,
            (Self::Domain, "external_domain_registration_status") => Self::Registration,
            (Self::Domain, "dnssec") => Self::Dnssec,
            (Self::Dnssec, "ds_records") => Self::Ds,
            (Self::Ds, "digest") => Self::Digest,
            (Self::Ds | Self::Digest, "public_key") => Self::PublicKey,
            (Self::Contacts, "contacts") => Self::ContactItem,
            (Self::ContactItem, "contact")
            | (Self::Domain, "owner_contact" | "technical_contact" | "administrative_contact") => {
                Self::Contact
            }
            (Self::Contact, "questions") => Self::Question,
            (Self::Contact, "extension_fr") => Self::French,
            (Self::French, "code_auth_afnic_info") => Self::Afnic,
            (Self::Contact, "extension_it") => Self::Italy,
            _ => Self::Other,
        }
    }

    fn visit(self, v: &Value) -> Result<()> {
        match v.kind() {
            Json::Array => {
                for item in v.array()? {
                    self.visit(item)?;
                }
                Ok(())
            }
            Json::Object => entries(v, 1024, |key, value| {
                let allowed = matches!(
                    (self, key),
                    (Self::Certificate, "private_key")
                        | (Self::Auth, "auth_code")
                        | (Self::Tsig | Self::PublicKey, "key")
                        | (Self::Registration, "validation_token")
                        | (Self::Afnic, "code_auth_afnic")
                        | (Self::Italy, "pin")
                        | (Self::Question, "answer")
                );
                if !allowed
                    && [
                        "private_key",
                        "auth_code",
                        "key",
                        "validation_token",
                        "code_auth_afnic",
                        "pin",
                        "answer",
                        "password",
                        "secret_key",
                        "token",
                        "access_token",
                        "tsig_key",
                    ]
                    .iter()
                    .any(|k| key.eq_ignore_ascii_case(k))
                {
                    return Err(ContractError::Value);
                }
                self.child(key).visit(value)
            }),
            _ => Ok(()),
        }
    }
}

pub(super) fn protected(v: &Value, op: &str) -> Result<()> {
    match op {
        "CreateSSLCertificate" | "GetSSLCertificate" => ReplyNode::Certificate,
        "ListSSLCertificates" => ReplyNode::Certificates,
        "GetDomainAuthCode" => ReplyNode::Auth,
        "GetDNSZoneTsigKey" => ReplyNode::Tsig,
        "RegisterExternalDomain" => ReplyNode::Registration,
        "ListDomains" => ReplyNode::Domains,
        "GetDomain"
        | "UpdateDomain"
        | "LockDomainTransfer"
        | "UnlockDomainTransfer"
        | "EnableDomainDNSSEC"
        | "DisableDomainDNSSEC"
        | "EnableDomainAutoRenew"
        | "DisableDomainAutoRenew" => ReplyNode::Domain,
        "ListContacts" => ReplyNode::Contacts,
        "GetContact" | "CreateContact" | "UpdateContact" => ReplyNode::Contact,
        _ => ReplyNode::Other,
    }
    .visit(v)
}

fn file(text: &str, zone: Option<&str>) -> Result<()> {
    nonempty(text.len(), MAX_FILE)?;
    let mut records = false;
    for (i, line) in text.lines().enumerate() {
        if i >= 4096 {
            return Err(ContractError::Limit);
        }
        limit(line.len(), 4096)?;
        if line.chars().any(|c| c.is_control() && c != '\t') {
            return Err(ContractError::Value);
        }
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with(';') {
            continue;
        }
        let mut words = trimmed.split_ascii_whitespace();
        let first = words.next().ok_or(ContractError::Missing)?;
        if first.eq_ignore_ascii_case("$ORIGIN") {
            let origin = words.next().ok_or(ContractError::Missing)?;
            names::fqdn(origin)?;
            if zone.is_some_and(|expected| origin.strip_suffix('.') != Some(expected)) {
                return Err(ContractError::Scope);
            }
        } else if first.eq_ignore_ascii_case("$TTL") {
            let value = words.next().ok_or(ContractError::Missing)?;
            if value.len() > 32
                || !value.starts_with(|c: char| c.is_ascii_digit())
                || !value.bytes().all(|c| {
                    c.is_ascii_digit()
                        || matches!(c.to_ascii_lowercase(), b'w' | b'd' | b'h' | b'm' | b's')
                })
            {
                return Err(ContractError::Value);
            }
        } else if first.starts_with('$') {
            // No includes, expansion or unknown loader directives.
            return Err(ContractError::Value);
        } else {
            records = true;
            continue;
        }
        if words.next().is_some_and(|v| !v.starts_with(';')) {
            return Err(ContractError::Value);
        }
    }
    if !records {
        return Err(ContractError::Missing);
    }
    Ok(())
}

fn tsig_name(name: &str) -> Result<()> {
    bounded(name, 254)?;
    if !name
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
        || name.contains("..")
        || name.starts_with('.')
    {
        return Err(ContractError::Value);
    }
    Ok(())
}

pub(super) fn tsig(v: &Value) -> Result<()> {
    checked(v.required("name")?, tsig_name)?;
    checked(v.required("key")?, secret)?;
    checked(v.required("algorithm")?, tsig_name)
}

pub(super) fn import(s: Subject<'_>, spec: &Spec, zone: &str, provider: bool) -> Result<()> {
    let fields = Fields(s.fields);
    if provider {
        review::require(s, spec, DnsChange::ProviderImport)?.zone(zone, true)?;
        return secret(fields.child("online_v1")?.text("token")?);
    }
    if fields.has("content") || fields.has("format") {
        return Err(ContractError::Combination);
    }
    let source = fields.one(&["bind_source", "axfr_source"])?;
    if source == "bind_source" {
        review::require(s, spec, DnsChange::Import)?.zone(zone, true)?;
        return file(fields.child(source)?.text("content")?, Some(zone));
    }
    let approved = review::require(s, spec, DnsChange::Axfr)?;
    approved.zone(zone, true)?;
    let axfr = fields.child(source)?;
    let server = axfr.text("name_server")?;
    names::fqdn(server).or_else(|_| names::glue(server))?;
    if !axfr.has("tsig_key") {
        return consent(approved.no_tsig);
    }
    consent(!approved.no_tsig)?;
    let key = axfr.child("tsig_key")?;
    tsig_name(key.text("name")?)?;
    tsig_name(key.text("algorithm")?)?;
    secret(key.text("key")?)
}

pub(super) fn exported(v: &Value) -> Result<()> {
    if !v.required("name")?.with_text(|name| {
        label(name).is_ok() && !matches!(name, "." | "..") && !name.contains(['/', '\\', ':'])
    })? {
        return Err(ContractError::Value);
    }
    if !v.required("content_type")?.with_text(|mime| {
        matches!(
            mime,
            "text/plain"
                | "text/plain; charset=utf-8"
                | "text/dns"
                | "application/dns"
                | "application/octet-stream"
        )
    })? {
        return Err(ContractError::Value);
    }
    v.required("content")?.with_text(|encoded| {
        nonempty(encoded.len(), MAX_ENCODED)?;
        let decoded = base64_ng::ct::STANDARD
            .decoded_len(encoded.as_bytes())
            .map_err(|_| ContractError::Value)?;
        nonempty(decoded, MAX_FILE)
    })?
}

impl ControlResponse<ExportRawDNSZone> {
    /// Decode the bounded JSON File and lend its UTF-8 zone text to a
    /// callback. Clears all supplied scratch on success, error or unwind.
    /// No records are resolved, imported or treated as delegation authority.
    ///
    /// ```compile_fail
    /// # use cloud_sdk_scaleway::control::{ControlResponse, domain::v2beta1::api::ExportRawDNSZone};
    /// fn retain(reply:&ControlResponse<ExportRawDNSZone>)->Option<&str>{
    ///     reply.with_dns_zone_file(&mut [0;4096],|s|s).ok()
    /// }
    /// ```
    pub fn with_dns_zone_file<T>(
        &self,
        scratch: &mut [u8],
        inspect: impl FnOnce(&str) -> T,
    ) -> Result<T> {
        let mut scratch = SecretBuffer::new(scratch);
        let encoded = self.data()?.get(File::CONTENT)?.required()?;
        let size = encoded
            .inspect(|s| base64_ng::STANDARD.decode_slice(s.as_bytes(), scratch.as_mut_slice()))?
            .map_err(|_| ContractError::Limit)?;
        let bytes = scratch.as_slice().get(..size).ok_or(ContractError::Limit)?;
        let text = core::str::from_utf8(bytes).map_err(|_| ContractError::Value)?;
        file(text, None)?;
        Ok(inspect(text))
    }
}
