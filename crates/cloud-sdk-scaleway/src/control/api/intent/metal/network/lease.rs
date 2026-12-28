use super::*;
use fip::{FlexibleIP as Ip, MACAddress as Mac};

/// A stable flexible IP observation checked against independently supplied
/// identities. Only the caller's inputs are retained. This does not reserve
/// an IP or prevent a concurrent change; refresh it immediately before use.
#[derive(Clone, Copy)]
pub struct MetalLease<'a> {
    account: AccountScope<'a>,
    zone: Zone,
    pub(super) ip: &'a str,
    pub(super) server: Option<&'a str>,
    pub(super) mac: Option<&'a str>,
}

impl View<'_, Ip> {
    /// Compare a fresh GetFlexibleIP or inventory observation with a trusted
    /// selection before changing attachment, MAC membership or ownership.
    /// `None` requires no server or MAC respectively. Unknown, locked, failed
    /// and transitional states never authorize a change.
    pub fn metal_lease<'a>(
        &self,
        account: AccountScope<'a>,
        zone: Zone,
        ip: &'a str,
        server: Option<&'a str>,
        mac: Option<&'a str>,
    ) -> Result<MetalLease<'a>> {
        self.verify(ip, account, zone)?;
        match (self.get(Ip::SERVER_ID)?, server) {
            (Presence::Value(id), Some(expected)) if id.inspect(|v| v == expected)? => {}
            (Presence::Null | Presence::Absent, None) => {}
            _ => return Err(ContractError::Scope),
        }
        let stable = if server.is_some() {
            "attached"
        } else {
            "ready"
        };
        confirm(self.get(Ip::STATUS)?.required()?.inspect(|v| v == stable)?)?;
        match (self.get(Ip::MAC_ADDRESS)?, mac) {
            (Presence::Value(value), Some(address)) => {
                expect(value.get(Mac::MAC_ADDRESS)?, address)?;
                confirm(
                    value
                        .get(Mac::STATUS)?
                        .required()?
                        .inspect(|s| matches!(s, "ready" | "used"))?,
                )?;
                confirm(value.get(Mac::MAC_TYPE)?.required()?.inspect(known_type)?)?;
            }
            (Presence::Absent | Presence::Null, None) => {}
            _ => return Err(ContractError::Scope),
        }
        Ok(MetalLease {
            account,
            zone,
            ip,
            server,
            mac,
        })
    }
    fn verify(&self, ip: &str, account: AccountScope<'_>, zone: Zone) -> Result<()> {
        let project = account.project().ok_or(ContractError::Scope)?;
        expect(self.get(Ip::PROJECT_ID)?, project.as_str())?;
        if let Some(org) = account.organization() {
            expect(self.get(Ip::ORGANIZATION_ID)?, org.as_str())?;
        }
        expect(self.get(Ip::ZONE)?, zone.as_str())?;
        expect(self.get(Ip::ID)?, ip)
    }
}

impl View<'_, fip::DetachFlexibleIPsResponse> {
    /// Compare the selected source leases with a detach reply. The wire
    /// request has no source server. Supply the detached subset only (one
    /// lease for a split). A match does not prove that the detach completed.
    pub fn check_metal_detach(&self, selected: &[MetalLease<'_>]) -> Result<()> {
        let rows = self
            .get(fip::DetachFlexibleIPsResponse::FLEXIBLE_IPS)?
            .required()?;
        if rows.len() != selected.len() || selected.is_empty() || selected.len() > MAX_IPS {
            return Err(ContractError::Scope);
        }
        for item in rows.iter() {
            let item = item?;
            let lease = item
                .get(Ip::ID)?
                .required()?
                .inspect(|id| selected.iter().find(|lease| lease.ip == id))?
                .ok_or(ContractError::Scope)?;
            item.verify(lease.ip, lease.account, lease.zone)?;
            let source = lease.server.ok_or(ContractError::Scope)?;
            if let Presence::Value(id) = item.get(Ip::SERVER_ID)? {
                expect(Presence::Value(id), source)?;
            }
            if let Presence::Value(value) = item.get(Ip::MAC_ADDRESS)? {
                expect(
                    value.get(Mac::MAC_ADDRESS)?,
                    lease.mac.ok_or(ContractError::Scope)?,
                )?;
            }
        }
        Ok(())
    }
}

fn expect(value: Presence<Observed<'_>>, expected: &str) -> Result<()> {
    if !value.required()?.inspect(|actual| actual == expected)? {
        return Err(ContractError::Scope);
    }
    Ok(())
}

pub(super) fn known_type(value: &str) -> bool {
    matches!(value, "kvm" | "xen" | "vmware")
}

impl MetalLease<'_> {
    pub(super) fn check(&self, s: Subject<'_>, expected: &str) -> Result<()> {
        if self.account != s.account() || self.zone != zone(s)? || self.ip != expected {
            return Err(ContractError::Scope);
        }
        Ok(())
    }
}

pub(super) fn group<'a>(
    s: Subject<'_>,
    leases: &'a [MetalLease<'a>],
) -> Result<&'a MetalLease<'a>> {
    let first = leases.first().ok_or(ContractError::Missing)?;
    if leases.len() > MAX_IPS {
        return Err(ContractError::Limit);
    }
    confirm(leases.len() == 1 || first.mac.is_some())?;
    for (index, lease) in leases.iter().enumerate() {
        lease.check(s, lease.ip)?;
        if lease.server != first.server || lease.mac != first.mac {
            return Err(ContractError::Scope);
        }
        if leases.iter().take(index).any(|p| p.ip == lease.ip) {
            return Err(ContractError::Duplicate);
        }
    }
    Ok(first)
}
