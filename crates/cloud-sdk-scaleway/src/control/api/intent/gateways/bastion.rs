use super::*;

fn cidr(value: &str) -> Result<u64> {
    let (net, length) = value.split_once('/').ok_or(ContractError::Value)?;
    let address = net.parse::<Ipv4Addr>().map_err(|_| ContractError::Value)?;
    if length.len() > 2 || !length.bytes().all(|b| b.is_ascii_digit()) {
        return Err(ContractError::Value);
    }
    let prefix = crate::wire::scalar::parse_u32(length)?;
    let shift = 32u32.checked_sub(prefix).ok_or(ContractError::Value)?;
    let size = 1u64.checked_shl(shift).ok_or(ContractError::Value)?;
    if !u64::from(u32::from(address)).is_multiple_of(size) {
        return Err(ContractError::Value);
    }
    Ok(size)
}

const ALL: u64 = 1u64 << 32;

pub(super) fn request(s: Subject<'_>, op: &str, review: GatewayReview<'_>) -> Result<()> {
    let size = if let Some(Part::Array(ranges)) = s.get("ip_ranges") {
        let mut size = 0u64;
        for range in ranges {
            size = size
                .checked_add(cidr(range.text()?)?)
                .ok_or(ContractError::Limit)?;
        }
        size
    } else {
        cidr(text(s, "ip_range")?)?
    };
    if op != "DeleteBastionAllowedIPs" && (!review.expose || size >= ALL && !review.worldwide) {
        return Err(ContractError::Intent);
    }
    Ok(())
}

pub(super) fn validate(items: &[Value]) -> Result<()> {
    if items.len() > 256 {
        return Err(ContractError::Limit);
    }
    for (index, item) in items.iter().enumerate() {
        item.with_text(|v| {
            cidr(v)?;
            if items.iter().take(index).any(|p| equal(p, v).is_ok()) {
                return Err(ContractError::Duplicate);
            }
            Ok(())
        })??;
    }
    Ok(())
}

pub(super) fn response(s: Subject<'_>, data: &Value) -> Result<()> {
    let items = data.required("ip_ranges")?.array()?;
    validate(items)?;
    let expected = match s.get("ip_ranges") {
        Some(Part::Array(inputs)) if inputs.len() == items.len() => inputs.as_slice(),
        None => core::slice::from_ref(s.get("ip_range").ok_or(ContractError::Missing)?),
        _ => return Err(ContractError::Combination),
    };
    if !expected
        .iter()
        .all(|p| items.iter().any(|v| echo(v, p).is_ok()))
    {
        return Err(ContractError::Scope);
    }
    Ok(())
}
