//! Canonical network ranges for policy inputs, not interface addresses.
use super::{ContractError, Result};
use core::net::IpAddr;

#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
pub(super) struct Network {
    ipv4: bool,
    first: u128,
    last: u128,
}

impl Network {
    pub(super) fn parse(text: &str) -> Result<Self> {
        let (address, bits) = text.split_once('/').ok_or(ContractError::Value)?;
        let prefix = crate::wire::scalar::parse_u32(bits)?;
        let ip = address
            .parse::<IpAddr>()
            .map_err(|_| ContractError::Value)?;
        let (first, width, max) = match ip {
            IpAddr::V4(a) => (u128::from(a.to_bits()), 32, u128::from(u32::MAX)),
            IpAddr::V6(a) => (a.to_bits(), 128, u128::MAX),
        };
        let hosts = max.checked_shr(prefix).unwrap_or(0);
        if prefix > width || first & hosts != 0 {
            return Err(ContractError::Value);
        }
        Ok(Self {
            ipv4: ip.is_ipv4(),
            first,
            last: first | hosts,
        })
    }

    pub(super) fn ipv4(text: &str) -> Result<Self> {
        let range = Self::parse(text)?;
        range.ipv4.then_some(range).ok_or(ContractError::Value)
    }

    pub(super) fn is_any(self) -> bool {
        let max = if self.ipv4 {
            u128::from(u32::MAX)
        } else {
            u128::MAX
        };
        self.first == 0 && self.last == max
    }

    pub(super) fn same_family(self, other: Self) -> bool {
        self.ipv4 == other.ipv4
    }

    pub(super) fn contains(self, other: Self) -> bool {
        self.ipv4 == other.ipv4 && self.first <= other.first && self.last >= other.last
    }
}

/// Validate a distinct ACL and check whether it covers either entire family.
pub(super) fn covers_all(rules: impl ExactSizeIterator<Item = Result<Network>>) -> Result<bool> {
    if rules.len() > 256 {
        return Err(ContractError::Limit);
    }
    let mut ranges = alloc::vec::Vec::new();
    ranges
        .try_reserve_exact(rules.len())
        .map_err(|_| ContractError::Allocation)?;
    for rule in rules {
        ranges.push(rule?);
    }
    ranges.sort_unstable();
    if ranges.windows(2).any(|pair| pair.first() == pair.last()) {
        return Err(ContractError::Duplicate);
    }
    // Track the first uncovered address independently, including /128 at MAX.
    let (mut v4, mut v6) = (0, 0);
    for range in ranges {
        let (next, max) = if range.ipv4 {
            (&mut v4, u128::from(u32::MAX))
        } else {
            (&mut v6, u128::MAX)
        };
        if range.first <= *next && range.last >= *next {
            if range.last == max {
                return Ok(true);
            }
            *next = range.last.saturating_add(1);
        }
    }
    Ok(false)
}
