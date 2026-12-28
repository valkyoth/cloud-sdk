//! A network definition, a packet match and an allocated address have different
//! host-bit semantics. Keep the submitted address intact; never rewrite the wire.
use super::*;
use core::net::IpAddr;

pub(super) fn ip(text: &str) -> Result<IpAddr> {
    let addr: IpAddr = text.parse().map_err(|_| ContractError::Value)?;
    // A mapped address has ambiguous family semantics across clients.
    if matches!(addr, IpAddr::V6(v) if v.to_ipv4_mapped().is_some()) {
        return Err(ContractError::Value);
    }
    Ok(addr)
}

fn bits(addr: IpAddr) -> u128 {
    match addr {
        IpAddr::V4(v) => u128::from(v.to_bits()),
        IpAddr::V6(v) => v.to_bits(),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Cidr {
    pub ip: IpAddr,
    host: u128,
}

impl Cidr {
    pub fn parse(text: &str) -> Result<Self> {
        let (addr, suffix) = text.split_once('/').ok_or(ContractError::Value)?;
        let ip = ip(addr)?;
        if suffix.len() > 3
            || (suffix.len() > 1 && suffix.starts_with('0'))
            || !suffix.bytes().all(|b| b.is_ascii_digit())
        {
            return Err(ContractError::Value);
        }
        let prefix: u32 = suffix.parse().map_err(|_| ContractError::Value)?;
        let width: u32 = if ip.is_ipv4() { 32 } else { 128 };
        let n = width.checked_sub(prefix).ok_or(ContractError::Value)?;
        let host = !u128::MAX.checked_shl(n).unwrap_or_default();
        Ok(Self { ip, host })
    }

    pub fn network(text: &str) -> Result<Self> {
        let cidr = Self::parse(text)?;
        if bits(cidr.ip) & cidr.host != 0 {
            return Err(ContractError::Value);
        }
        Ok(cidr)
    }

    pub fn matches(self, addr: IpAddr) -> bool {
        self.ip.is_ipv6() == addr.is_ipv6() && (bits(self.ip) ^ bits(addr)) & !self.host == 0
    }

    pub fn contains(self, other: Self) -> bool {
        self.host >= other.host && self.matches(other.ip)
    }

    pub fn overlaps(self, other: Self) -> bool {
        self.contains(other) || other.contains(self)
    }
}

pub(super) fn mac(text: &str) -> Result<[u8; 6]> {
    if text.len() != 17 {
        return Err(ContractError::Value);
    }
    let mut result = [0; 6];
    let mut fields = text.split(':');
    for byte in &mut result {
        let part = fields.next().ok_or(ContractError::Value)?;
        if part.len() != 2 || !part.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(ContractError::Value);
        }
        *byte = u8::from_str_radix(part, 16).map_err(|_| ContractError::Value)?;
    }
    if fields.next().is_some()
        || result == [0; 6]
        || matches!(result, [first, ..] if first & 1 != 0)
    {
        return Err(ContractError::Value);
    }
    Ok(result)
}

pub(super) fn hostname(name: &str) -> Result<()> {
    let domain = name.strip_suffix('.').unwrap_or(name);
    if domain.len() > 253
        || domain.split('.').any(|label| {
            label.is_empty()
                || label.len() > 63
                || label.starts_with('-')
                || label.ends_with('-')
                || !label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
    {
        return Err(ContractError::Value);
    }
    Ok(())
}
