//! DNS-zone ownership, default delegation and the versioned edit surface.
use super::*;

fn filter(s: Subject<'_>, key: &str) -> Result<()> {
    if let Some(value) = s.query(key)
        && !value.text()?.is_empty()
    {
        names::domain(value.text()?)?;
    }
    Ok(())
}

fn dates(s: Subject<'_>, start: &str, stop: &str) -> Result<()> {
    if let (Some(a), Some(b)) = (s.query(start), s.query(stop))
        && Timestamp::parse(a.text()?)? >= Timestamp::parse(b.text()?)?
    {
        return Err(ContractError::Combination);
    }
    Ok(())
}

fn change<'a>(
    s: Subject<'a>,
    spec: &Spec,
    c: DnsChange,
    default_ns: bool,
) -> Result<&'a DnsReview<'a>> {
    let r = review::require(s, spec, c)?;
    r.zone(path(s, "dns_zone")?, default_ns)?;
    Ok(r)
}

pub(super) fn request(s: Subject<'_>, spec: &Spec, op: &str) -> Result<()> {
    let f = Fields(s.fields);
    match op {
        "ListDNSZones" => {
            filtered(s)?;
            filter(s, "domain")?;
            filter(s, "dns_zone")?;
            if let Some(items) = s.query("dns_zones") {
                distinct(Fields::array(items)?, 100, names::domain)?;
            }
            dates(s, "created_after", "created_before")?;
            dates(s, "updated_after", "updated_before")?;
        }
        "ListDNSZoneNameservers" | "ListDNSZoneVersions" => (),
        "ListDNSZoneRecords" => {
            change(s, spec, DnsChange::Inspect, true)?;
            let zone = path(s, "dns_zone")?;
            if let Some(name) = s.query("name") {
                names::relative(name.text()?, zone)?;
            }
            if let Some(id) = s.query("id") {
                uuid(id.text()?)?;
            }
            if let Some(kind) = s.query("type")
                && kind.text()? == "unknown"
            {
                return Err(ContractError::Value);
            }
        }
        "GetDNSZoneVersionDiff" | "ListDNSZoneVersionRecords" | "RestoreDNSZoneVersion" => {
            let c = if op == "RestoreDNSZoneVersion" {
                DnsChange::Restore
            } else {
                DnsChange::Inspect
            };
            review::require(s, spec, c)?.version(path(s, "dns_zone_version_id")?)?;
        }
        "GetDNSZoneTsigKey" | "GetSSLCertificate" => {
            change(s, spec, DnsChange::ReadSecret, false)?;
        }
        "ListSSLCertificates" => {
            review::require(s, spec, DnsChange::ReadSecret)?;
            filtered(s)?;
            filter(s, "dns_zone")?;
        }
        "ExportRawDNSZone" => {
            change(s, spec, DnsChange::Export, true)?;
            if let Some(format) = s.query("format")
                && format.text()? != "bind"
            {
                return Err(ContractError::Value);
            }
        }
        "ImportProviderDNSZone" | "ImportRawDNSZone" => {
            handoff::import(s, spec, path(s, "dns_zone")?, op == "ImportProviderDNSZone")?
        }
        "CreateDNSZone" => {
            review::require(s, spec, DnsChange::CreateZone)?;
            names::zone(f.text("domain")?, f.text("subdomain")?)?;
        }
        "CloneDNSZone" => {
            let to = f.text("dest_dns_zone")?;
            names::domain(to)?;
            if to == path(s, "dns_zone")? {
                return Err(ContractError::Combination);
            }
            let c = if f.boolean("overwrite")? == Some(true) {
                DnsChange::Overwrite
            } else {
                DnsChange::Clone
            };
            change(s, spec, c, false)?;
        }
        "UpdateDNSZone" => {
            change(s, spec, DnsChange::Rename, false)?;
            names::domain(f.text("new_dns_zone")?)?;
        }
        "RefreshDNSZone" => {
            let recreate = f.boolean("recreate_dns_zone")? == Some(true)
                || f.boolean("recreate_sub_dns_zone")? == Some(true);
            change(
                s,
                spec,
                if recreate {
                    DnsChange::Recreate
                } else {
                    DnsChange::Refresh
                },
                false,
            )?;
        }
        "ClearDNSZoneRecords" => {
            change(s, spec, DnsChange::Clear, true)?;
        }
        "UpdateDNSZoneRecords" => {
            let r = review::require(s, spec, DnsChange::Edit)?;
            let target = path(s, "dns_zone")?;
            if f.boolean("disallow_new_zone_creation")? == Some(false) {
                let DnsEvidence::Parent { zone } = r.evidence else {
                    return Err(ContractError::Intent);
                };
                consent(r.create)?;
                names::domain(zone)?;
                if !names::child(target, zone) {
                    return Err(ContractError::Scope);
                }
            } else {
                r.zone(target, true)?;
            }
            records::changes(f, target, r)?;
        }
        "UpdateDNSZoneNameservers" => {
            consent(change(s, spec, DnsChange::Delegate, false)?.change_ds)?;
            delegation::nameservers(f, path(s, "dns_zone")?)?;
        }
        "CreateSSLCertificate" => {
            let zone = f.text("dns_zone")?;
            names::domain(zone)?;
            review::require(s, spec, DnsChange::Issue)?.zone(zone, false)?;
            if f.has("alternative_dns_zones") {
                let list = f.list("alternative_dns_zones")?;
                if !list.is_empty() {
                    distinct(list, 100, names::certificate)?;
                }
                if list.iter().any(|name| name.text() == Ok(zone)) {
                    return Err(ContractError::Duplicate);
                }
            }
        }
        "DeleteDNSZone" => {
            change(s, spec, DnsChange::DeleteZone, false)?;
        }
        "DeleteDNSZoneTsigKey" => {
            change(s, spec, DnsChange::DeleteTsig, false)?;
        }
        "DeleteSSLCertificate" => {
            change(s, spec, DnsChange::DeleteCertificate, false)?;
        }
        _ => return Err(ContractError::Route),
    }
    Ok(())
}

fn check_srn(item: &Value, kind: &str, matches: impl FnOnce(&str) -> bool) -> Result<()> {
    if let Some(value) = item.get("srn")? {
        value.with_text(|text| {
            let srn = crate::identity::Srn::parse(text).map_err(|_| ContractError::Value)?;
            if srn.resource_type() != kind
                || srn.product() != "domain"
                || !matches(srn.resource_id())
            {
                return Err(ContractError::Scope);
            }
            Ok::<(), ContractError>(())
        })??;
    }
    Ok(())
}

pub(super) fn srn(item: &Value, kind: &str, id: &Value) -> Result<()> {
    id.with_text(|wanted| check_srn(item, kind, |actual| actual == wanted))?
}

// The documented zone-list example has only domain + subdomain. Match
// their composed identity without allocating a name or trusting a missing
// dns_zone as a wildcard.
#[derive(Clone, Copy)]
pub(super) struct Identity<'a> {
    domain: &'a str,
    sub: &'a str,
}

impl Identity<'_> {
    fn bytes(self) -> impl DoubleEndedIterator<Item = u8> {
        self.sub
            .bytes()
            .chain((!self.sub.is_empty()).then_some(b'.'))
            .chain(self.domain.bytes())
    }
    fn matches(self, name: &str) -> bool {
        self.bytes().eq(name.bytes())
    }
    fn within(self, parent: &str) -> bool {
        let mut bytes = self.bytes().rev();
        parent.bytes().rev().all(|b| bytes.next() == Some(b))
            && matches!(bytes.next(), None | Some(b'.'))
    }
}

fn parts<R>(item: &Value, check: impl FnOnce(Identity<'_>) -> Result<R>) -> Result<R> {
    item.required("domain")?.with_text(|domain| {
        item.required("subdomain")?
            .with_text(|sub| check(Identity { domain, sub }))?
    })?
}

pub(super) fn zone(
    s: Subject<'_>,
    item: &Value,
    previous: &[Value],
    check: impl FnOnce(Identity<'_>) -> Result<()>,
) -> Result<()> {
    ownership(s, item, false)?;
    checked(item.required("status")?, label)?;
    for key in ["ns", "ns_default", "ns_master"] {
        if let Some(list) = item.get(key)? {
            let list = list.array()?;
            limit(list.len(), 32)?;
            for value in list {
                checked(value, names::fqdn)?;
            }
        }
    }
    parts(item, |id| {
        names::zone(id.domain, id.sub)?;
        if let Some(full) = item.get("dns_zone")?
            && !full.with_text(|name| id.matches(name))?
        {
            return Err(ContractError::Scope);
        }
        check_srn(item, "dns-zones", |name| id.matches(name))?;
        for old in previous {
            if parts(old, |prior| Ok(prior.bytes().eq(id.bytes())))? {
                return Err(ContractError::Duplicate);
            }
        }
        check(id)
    })
}

fn zone_list(s: Subject<'_>, op: &str, v: &Value) -> Result<()> {
    let list = v.required("dns_zones")?.array()?;
    limit(list.len(), 256)?;
    for (i, item) in list.iter().enumerate() {
        zone(s, item, prior(list, i)?, |id| {
            if op == "RefreshDNSZone" {
                if !id.within(path(s, "dns_zone")?) {
                    return Err(ContractError::Scope);
                }
                return Ok(());
            }
            if let Some(filter) = s.query("domain")
                && !filter.text()?.is_empty()
                && filter.text()? != id.domain
            {
                return Err(ContractError::Scope);
            }
            if let Some(filter) = s.query("dns_zone")
                && !filter.text()?.is_empty()
                && !id.matches(filter.text()?)
            {
                return Err(ContractError::Scope);
            }
            if let Some(Part::Array(filter)) = s.query("dns_zones")
                && !filter
                    .iter()
                    .any(|n| n.text().is_ok_and(|name| id.matches(name)))
            {
                return Err(ContractError::Scope);
            }
            if let Some(updated) = when(item, "updated_at")? {
                for (key, after) in [("updated_after", true), ("updated_before", false)] {
                    if let Some(filter) = s.query(key) {
                        let stamp = Timestamp::parse(filter.text()?)?;
                        if after && updated <= stamp || !after && updated >= stamp {
                            return Err(ContractError::Scope);
                        }
                    }
                }
            }
            Ok(())
        })?;
    }
    Ok(())
}

fn certificate(s: Subject<'_>, v: &Value) -> Result<()> {
    let zone = v.required("dns_zone")?;
    checked(zone, names::domain)?;
    srn(v, "ssl-certificate", zone)?;
    let expected = s.get("dns_zone").ok_or(ContractError::Missing)?;
    if !expected.text()?.is_empty() {
        echo(zone, expected)?;
    }
    let status = v.required("status")?;
    checked(status, label)?;
    let issued = status.with_text(|value| value == "success")?;
    for field in ["private_key", "certificate_chain"] {
        if let Some(value) = v.get(field)? {
            let len = value.with_text(str::len)?;
            limit(len, 128 * 1024)?;
            if issued && len == 0 {
                return Err(ContractError::Missing);
            }
        } else if issued {
            return Err(ContractError::Missing);
        }
    }
    if let (Some(a), Some(b)) = (when(v, "created_at")?, when(v, "expired_at")?)
        && a >= b
    {
        return Err(ContractError::Value);
    }
    let names = v
        .get("alternative_dns_zones")?
        .map(Value::array)
        .transpose()?
        .unwrap_or_default();
    limit(names.len(), 100)?;
    for name in names {
        checked(name, names::certificate)?;
    }
    if let Some(Part::Array(wanted)) = s.get("alternative_dns_zones")
        && (names.len() != wanted.len()
            || wanted
                .iter()
                .any(|w| !names.iter().any(|n| echo(n, w).is_ok())))
    {
        return Err(ContractError::Scope);
    }
    Ok(())
}

pub(super) fn response(s: Subject<'_>, op: &str, v: &Value) -> Result<()> {
    match op {
        "CreateDNSZone" | "CloneDNSZone" | "UpdateDNSZone" => zone(s, v, &[], |id| {
            let fields = Fields(s.fields);
            if op == "CreateDNSZone" {
                for key in ["domain", "subdomain"] {
                    echo(v.required(key)?, fields.need(key)?)?;
                }
                Ok(())
            } else {
                let target = if op == "CloneDNSZone" {
                    "dest_dns_zone"
                } else {
                    "new_dns_zone"
                };
                if !id.matches(fields.text(target)?) {
                    return Err(ContractError::Scope);
                }
                Ok(())
            }
        }),
        "RefreshDNSZone" | "ListDNSZones" => zone_list(s, op, v),
        "ListDNSZoneNameservers" => delegation::observed_ns(v, None),
        "UpdateDNSZoneNameservers" => {
            delegation::observed_ns(v, Some(Fields(s.fields).list("ns")?))
        }
        "CreateSSLCertificate" | "GetSSLCertificate" => certificate(s, v),
        "ListSSLCertificates" => {
            let items = v.required("certificates")?.array()?;
            for (i, item) in items.iter().enumerate() {
                certificate(s, item)?;
                unique(prior(items, i)?, item, "dns_zone")?;
            }
            Ok(())
        }
        "GetDNSZoneTsigKey" => handoff::tsig(v),
        "ExportRawDNSZone" => handoff::exported(v),
        "ListDNSZoneVersions" => {
            let versions = v.required("versions")?.array()?;
            if v.required("total_count")?.unsigned()? > 100 {
                return Err(ContractError::Limit);
            }
            for (i, item) in versions.iter().enumerate() {
                checked(item.required("id")?, uuid)?;
                unique(prior(versions, i)?, item, "id")?;
            }
            Ok(())
        }
        "GetDNSZoneVersionDiff" | "ListDNSZoneVersionRecords" => {
            let zone = review::current(s)?.version(path(s, "dns_zone_version_id")?)?;
            if op == "GetDNSZoneVersionDiff" {
                records::diff(v.required("changes")?.array()?, zone)
            } else {
                records::list(v.required("records")?.array()?, zone, None)
            }
        }
        "ImportProviderDNSZone"
        | "ImportRawDNSZone"
        | "ListDNSZoneRecords"
        | "UpdateDNSZoneRecords" => {
            let zone = path(s, "dns_zone")?;
            if let Some(name) = v.get("dns_zone")? {
                equal(name, zone)?;
            }
            records::list(
                v.required("records")?.array()?,
                zone,
                (op == "ListDNSZoneRecords").then_some(s),
            )
        }
        "ClearDNSZoneRecords"
        | "DeleteDNSZone"
        | "DeleteSSLCertificate"
        | "RestoreDNSZoneVersion" => {
            if let Some(name) = v.get("dns_zone")? {
                let expected = if op == "RestoreDNSZoneVersion" {
                    review::current(s)?.version(path(s, "dns_zone_version_id")?)?
                } else {
                    path(s, "dns_zone")?
                };
                equal(name, expected)?;
            }
            Ok(())
        }
        _ => Err(ContractError::Route),
    }
}
