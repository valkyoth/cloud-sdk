//! No credential copies, certificate issuance, webhook calls or DNS lookups.
use super::*;

pub(super) fn subscriber(f: Fields<'_>) -> Result<()> {
    match (f.get("email_config"), f.get("webhook_config")) {
        (Some(email), None) => syntax::email(Fields::object(email)?.text("email")?),
        (None, Some(webhook)) => {
            let uri = Fields::object(webhook)?.text("uri")?;
            syntax::webhook(uri)?;
            let host = uri
                .strip_prefix("https://")
                .and_then(|v| v.split(['/', '?', ':']).next())
                .ok_or(ContractError::Value)?;
            syntax::dns(host)?;
            if !host.contains('.')
                || host.parse::<IpAddr>().is_ok()
                || host
                    .rsplit('.')
                    .next()
                    .is_some_and(|s| s.eq_ignore_ascii_case("localhost"))
            {
                return Err(ContractError::Value);
            }
            Ok(())
        }
        _ => Err(ContractError::Combination),
    }
}

pub(super) fn certificate(f: Fields<'_>) -> Result<()> {
    match (f.get("letsencrypt"), f.get("custom_certificate")) {
        (Some(automatic), None) => {
            let config = Fields::object(automatic)?;
            let common = config.text("common_name")?;
            syntax::domain(common)?;
            if config.get("subject_alternative_name").is_some() {
                let names = config.list("subject_alternative_name")?;
                for (i, name) in names.iter().enumerate() {
                    let domain = name.text()?;
                    syntax::domain(domain)?;
                    if common.eq_ignore_ascii_case(domain)
                        || prior(names, i)?
                            .iter()
                            .any(|old| old.text().is_ok_and(|v| v.eq_ignore_ascii_case(domain)))
                    {
                        return Err(ContractError::Duplicate);
                    }
                }
            }
            Ok(())
        }
        (None, Some(custom)) => pem(Fields::object(custom)?.text("certificate_chain")?),
        _ => Err(ContractError::Combination),
    }
}

// Validate only the transport envelope of a caller-verified chain. Never
// decode or retain the private key. Require quartet-aligned base64 lines.
fn pem(chain: &str) -> Result<()> {
    limit(chain.len(), 262_144)?;
    let mut lines = chain.lines();
    let mut key = false;
    let mut certificates = 0usize;
    while let Some(header) = lines.next() {
        let footer = match header {
            "" => continue,
            "-----BEGIN CERTIFICATE-----" => {
                certificates = certificates.checked_add(1).ok_or(ContractError::Limit)?;
                limit(certificates, 16)?;
                "-----END CERTIFICATE-----"
            }
            _ if key => return Err(ContractError::Duplicate),
            _ => {
                key = true;
                match header {
                    "-----BEGIN PRIVATE KEY-----" => "-----END PRIVATE KEY-----",
                    "-----BEGIN RSA PRIVATE KEY-----" => "-----END RSA PRIVATE KEY-----",
                    "-----BEGIN EC PRIVATE KEY-----" => "-----END EC PRIVATE KEY-----",
                    _ => return Err(ContractError::Value),
                }
            }
        };
        let mut content = false;
        let mut padded = false;
        loop {
            let line = lines.next().ok_or(ContractError::Missing)?;
            if line == footer && content {
                break;
            }
            limit(line.len(), 128)?;
            if line.is_empty() || padded || !base64_ng::ct::STANDARD.validate(line.as_bytes()) {
                return Err(ContractError::Value);
            }
            content = true;
            padded = line.ends_with('=');
        }
    }
    if key && certificates != 0 {
        Ok(())
    } else {
        Err(ContractError::Missing)
    }
}
