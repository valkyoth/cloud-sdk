use super::*;
use cloud_sdk_sanitization::SecretBuffer;

pub(super) const SOURCES: [&str; 4] = [
    "scaleway_s3",
    "scaleway_lb",
    "scaleway_serverless_container",
    "scaleway_serverless_function",
];

pub(super) fn bucket(value: &str) -> Result<()> {
    BucketName::new(value)
        .map(|_| ())
        .map_err(|_| ContractError::Value)
}

pub(super) fn filters(s: Subject<'_>) -> Result<()> {
    let name = optional(s, "bucket_name")?;
    let location = optional(s, "bucket_region")?;
    if s.get("lb_id").is_some() && (name.is_some() || location.is_some()) {
        return Err(ContractError::Combination);
    }
    name.map(bucket).transpose()?;
    location.map(region).transpose()?;
    Ok(())
}

pub(super) fn bind(s: Subject<'_>, source: EdgeOrigin<'_>) -> Result<()> {
    let mut supplied = SOURCES.into_iter().filter(|k| s.get(k).is_some());
    let name = supplied.next().ok_or(ContractError::Missing)?;
    if supplied.next().is_some() {
        return Err(ContractError::Combination);
    }
    let item = nested(s, name)?;
    match (name, source) {
        ("scaleway_s3", EdgeOrigin::Bucket(bucket, location, website)) => confirm(
            required(item, "bucket_name")? == bucket.as_str()
                && required(item, "bucket_region")? == location.as_str()
                && flag(item, "is_website")?.unwrap_or(false) == website,
        ),
        ("scaleway_lb", EdgeOrigin::Balancers(review, http)) => {
            let lbs = items(item, "lbs")?;
            if lbs.is_empty() || lbs.len() > 32 {
                return Err(ContractError::Limit);
            }
            let mode = optional(item, "health_check_mode")?.unwrap_or("tcp");
            confirm(lbs.len() == review.len() && mode == if http { "http" } else { "tcp" })?;
            for (i, (part, lb)) in lbs.iter().zip(review).enumerate() {
                if lb.network.is_some() {
                    return Err(ContractError::Combination);
                }
                balancer(object(item, part)?, *lb)?;
                if review
                    .iter()
                    .take(i)
                    .any(|other| other.id == lb.id && other.frontend == lb.frontend)
                {
                    return Err(ContractError::Duplicate);
                }
            }
            Ok(())
        }
        ("scaleway_serverless_container", EdgeOrigin::Container(location, id)) => {
            target(item, "container_id", id)?;
            confirm(required(item, "region")? == location.as_str())
        }
        ("scaleway_serverless_function", EdgeOrigin::Function(location, id)) => {
            target(item, "function_id", id)?;
            confirm(required(item, "region")? == location.as_str())
        }
        _ => Err(ContractError::Intent),
    }
}

fn balancer(s: Subject<'_>, lb: EdgeBalancer<'_>) -> Result<()> {
    let host = optional(s, "domain_name")?;
    host.map(domain).transpose()?;
    target(s, "id", lb.id)?;
    target(s, "frontend_id", lb.frontend)?;
    confirm(
        required(s, "zone")? == lb.zone.as_str()
            && host == lb.domain
            && optional(s, "private_network_id")? == lb.network.map(ResourceId::as_str)
            && flag(s, "is_ssl")?.unwrap_or(false) == lb.tls
            && flag(s, "has_websocket")?.unwrap_or(false) == lb.websocket,
    )
}

pub(super) fn check(s: Subject<'_>, op: &str, change: EdgeChange<'_>) -> Result<()> {
    if let Some(host) = optional(s, "fqdn")? {
        domain(host)?;
    }
    match (op, change) {
        ("CheckDomain", EdgeChange::CheckDomain(host, cname)) => {
            domain(required(s, "cname")?)?;
            if host == cname {
                return Err(ContractError::Combination);
            }
            confirm(required(s, "fqdn")? == host && required(s, "cname")? == cname)
        }
        ("CheckLBOrigin", EdgeChange::CheckBalancer(lb)) => balancer(nested(s, "lb")?, lb),
        ("CheckPEMChain", EdgeChange::CheckSecret(host, id, location)) => {
            confirm(required(s, "fqdn")? == host && s.get("raw").is_none())?;
            let secret = nested(s, "secret")?;
            target(secret, "secret_id", id)?;
            confirm(required(secret, "secret_region")? == location.as_str())
        }
        ("CheckPEMChain", EdgeChange::CheckInlinePem(host)) => {
            confirm(required(s, "fqdn")? == host && s.get("secret").is_none())?;
            chain(required(s, "raw")?)
        }
        _ => Err(ContractError::Intent),
    }
}

// Only certificate blocks, never private material, URLs, loose base64 or other PEM labels.
// Check framing and encoding, leaving trust and hostname verification to the service.
fn chain(mut input: &str) -> Result<()> {
    const BEGIN: &str = "-----BEGIN CERTIFICATE-----";
    const END: &str = "-----END CERTIFICATE-----";
    if input.len() > 65_536 {
        return Err(ContractError::Limit);
    }
    for _ in 0..8 {
        let (body, next) = input
            .strip_prefix(BEGIN)
            .and_then(|v| v.split_once(END))
            .ok_or(ContractError::Value)?;
        if !(body.starts_with('\n') || body.starts_with("\r\n")) || !body.ends_with('\n') {
            return Err(ContractError::Value);
        }
        let mut scratch = alloc::vec::Vec::new();
        scratch
            .try_reserve_exact(body.len())
            .map_err(|_| ContractError::Allocation)?;
        scratch.extend(body.bytes().filter(|b| !matches!(b, b'\r' | b'\n')));
        let mut protected = SecretBuffer::new(&mut scratch);
        let der = base64_ng::STANDARD
            .decode_in_place(protected.as_mut_slice())
            .map_err(|_| ContractError::Value)?;
        if der.len() > 16_384 {
            return Err(ContractError::Limit);
        }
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
        if next.is_empty() {
            return Ok(());
        }
        input = next
            .strip_prefix("\r\n")
            .or_else(|| next.strip_prefix('\n'))
            .ok_or(ContractError::Value)?;
        if input.is_empty() {
            return Ok(());
        }
    }
    Err(ContractError::Limit)
}
