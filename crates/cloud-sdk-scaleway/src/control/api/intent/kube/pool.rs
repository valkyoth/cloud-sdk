use super::*;

/// Reviewed pool shape, including peak autoscaling and upgrade capacity.
/// Use the intended post-change state when only some fields are patched.
#[derive(Clone, Copy, Default)]
#[must_use]
pub struct KubePool<'a> {
    zone: Option<Zone>,
    node_type: &'a str,
    size: u32,
    scale: Option<(u32, u32)>,
    placement: Option<ResourceId<'a>>,
    security: Option<ResourceId<'a>>,
    network: Option<ResourceId<'a>>,
    private: bool,
    surge: u32,
    unavailable: u32,
    volume: Option<(&'a str, Option<u64>)>,
}

impl<'a> KubePool<'a> {
    /// Confirm offer availability and price for an explicitly placed pool.
    /// The default allows one unavailable node and no extra upgrade nodes.
    pub fn new(zone: Zone, node_type: &'a str, size: u32) -> Self {
        Self {
            zone: Some(zone),
            node_type,
            size,
            unavailable: 1,
            ..Self::default()
        }
    }

    /// Check the full permitted autoscaler range, not just initial size.
    pub const fn autoscaling(mut self, min: u32, max: u32) -> Self {
        self.scale = Some((min, max));
        self
    }

    /// Check the upgrade budget and sufficient spare placement capacity.
    pub const fn rollout(mut self, unavailable: u32, surge: u32) -> Self {
        self.unavailable = unavailable;
        self.surge = surge;
        self
    }

    /// Check placement group ownership, zone and remaining free slots.
    pub const fn placement(mut self, id: ResourceId<'a>) -> Self {
        self.placement = Some(id);
        self
    }

    /// Check the group, outbound connectivity and control-plane reachability.
    pub const fn security_group(mut self, id: ResourceId<'a>) -> Self {
        self.security = Some(id);
        self
    }

    /// Check a pool-specific network in the API server's VPC.
    pub const fn network(mut self, id: ResourceId<'a>) -> Self {
        self.network = Some(id);
        self
    }

    /// Confirm working Public Gateway access before omitting public node IPs.
    pub const fn private_only(mut self) -> Self {
        self.private = true;
        self
    }

    /// Check the storage type, size in bytes and additional cost. Use
    /// `default_volume_type` to approve size without overriding the type.
    pub const fn storage(mut self, kind: &'a str, size: Option<u64>) -> Self {
        self.volume = Some((kind, size));
        self
    }
    fn peak(&self) -> Result<u32> {
        let max = match self.scale {
            Some((min, max)) if min > self.size || self.size > max || max == 0 => {
                return Err(ContractError::Combination);
            }
            Some((_, max)) => max,
            None => self.size,
        };
        if self.surge == 0 && self.unavailable == 0 || self.unavailable > max.max(1) {
            return Err(ContractError::Combination);
        }
        let peak = max.checked_add(self.surge).ok_or(ContractError::Limit)?;
        if peak > 500 || self.placement.is_some() && peak > 20 {
            return Err(ContractError::Limit);
        }
        Ok(peak)
    }

    fn check(&self, s: Subject<'_>, r: &KubeReview<'_>, create: bool) -> Result<u32> {
        let multicloud = cluster::kosmos(cluster::offer(r)?)?;
        let zone = self.zone.ok_or(ContractError::Missing)?;
        let external = self.node_type == "external";
        if !multicloud && zone.region() != region(s)? {
            return Err(ContractError::Scope);
        }
        if multicloud && (r.network.is_some() || self.network.is_some() || self.private)
            || self.network.is_some() && r.network.is_none()
            || self.private && r.network.is_none()
        {
            return Err(ContractError::Combination);
        }
        if external
            && (!multicloud
                || self.scale.is_some()
                || self.placement.is_some()
                || self.security.is_some()
                || self.volume.is_some()
                || yes(s, "autohealing"))
        {
            return Err(ContractError::Combination);
        }
        if create {
            node_type(self.node_type)?;
            if text(s, "node_type")? != Some(self.node_type)
                || text(s, "zone")? != Some(zone.as_str())
                || yes(s, "public_ip_disabled") != self.private
                || text(s, "placement_group_id")? != self.placement.map(ResourceId::as_str)
                || text(s, "private_network_id")? != self.network.map(ResourceId::as_str)
            {
                return Err(ContractError::Scope);
            }
            if text(s, "container_runtime")? == Some("unknown_runtime") {
                return Err(ContractError::Value);
            }
            self.volume(s)?;
        }
        if (create || s.get("security_group_id").is_some())
            && text(s, "security_group_id")? != self.security.map(ResourceId::as_str)
            || (create || s.get("autoscaling").is_some())
                && yes(s, "autoscaling") != self.scale.is_some()
            || number(s, "size")?.is_some_and(|n| n != self.size)
        {
            return Err(ContractError::Scope);
        }
        let min = number(s, "min_size")?;
        let max = number(s, "max_size")?;
        match self.scale {
            Some((lo, hi)) => {
                if create && (min.is_none() || max.is_none()) {
                    return Err(ContractError::Missing);
                }
                if min.is_some_and(|n| n != lo) || max.is_some_and(|n| n != hi) {
                    return Err(ContractError::Scope);
                }
            }
            None if min.is_some() || max.is_some() => return Err(ContractError::Combination),
            None => {}
        }
        if let Some(policy) = s.get("upgrade_policy") {
            let policy = object(s, policy)?;
            let unavailable = number(policy, "max_unavailable")?;
            let surge = number(policy, "max_surge")?;
            if create && (unavailable.is_none() || surge.is_none()) {
                return Err(ContractError::Missing);
            }
            if unavailable.is_some_and(|n| n != self.unavailable)
                || surge.is_some_and(|n| n != self.surge)
            {
                return Err(ContractError::Scope);
            }
        } else if create && (self.unavailable != 1 || self.surge != 0) {
            return Err(ContractError::Missing);
        }
        settings::request(s, r)?;
        self.peak()
    }

    fn volume(&self, s: Subject<'_>) -> Result<()> {
        let kind = text(s, "root_volume_type")?;
        let size = s.get("root_volume_size").map(Part::integer).transpose()?;
        if kind == Some("b_ssd") || size == Some(0) {
            return Err(ContractError::Value);
        }
        if kind.is_some() || size.is_some() || self.volume.is_some() {
            let (approved, bytes) = self.volume.ok_or(ContractError::Intent)?;
            if kind.unwrap_or("default_volume_type") != approved || bytes.map(i128::from) != size {
                return Err(ContractError::Scope);
            }
        }
        Ok(())
    }
}

fn node_type(value: &str) -> Result<()> {
    string(value)?;
    if ["DEV1-S", "PLAY2-PICO", "STARDUST", "STARDUST1-S"]
        .iter()
        .any(|name| name.eq_ignore_ascii_case(value))
    {
        return Err(ContractError::Value);
    }
    Ok(())
}

pub(super) fn request(s: Subject<'_>, op: &str, r: &KubeReview<'_>) -> Result<()> {
    cluster::offer(r)?;
    cluster::release(r)?;
    let mut total = r.reserved;
    let inline = match (op, s.get("pools")) {
        ("CreateCluster", Some(Part::Array(items))) => Some(items.as_slice()),
        ("CreateCluster", None) => Some([].as_slice()),
        (_, None) => None,
        _ => return Err(ContractError::Value),
    };
    if r.pools.len() > 500 {
        return Err(ContractError::Limit);
    }
    if let Some(pools) = inline {
        if pools.len() != r.pools.len() || total != 0 {
            return Err(ContractError::Scope);
        }
    } else if op == "UpgradeCluster" {
        if r.pools.is_empty() || total != 0 {
            return Err(ContractError::Intent);
        }
    } else if r.pools.len() != 1 {
        return Err(ContractError::Intent);
    }
    for (i, shape) in r.pools.iter().enumerate() {
        let item = if let Some(pools) = inline {
            let item = object(s, pools.get(i).ok_or(ContractError::Missing)?)?;
            for prev in pools.iter().take(i) {
                if text(object(s, prev)?, "name")? == text(item, "name")? {
                    return Err(ContractError::Duplicate);
                }
            }
            item
        } else {
            s
        };
        string(shape.node_type)?;
        if matches!(op, "UpgradePool" | "UpgradeCluster") && shape.node_type == "external" {
            return Err(ContractError::Combination);
        }
        total = total
            .checked_add(shape.check(item, r, inline.is_some() || op == "CreatePool")?)
            .ok_or(ContractError::Limit)?;
        if let Some(pg) = shape.placement {
            let mut count = 0u32;
            for x in r
                .pools
                .iter()
                .take(i.saturating_add(1))
                .filter(|x| x.placement == Some(pg))
            {
                if x.zone != shape.zone {
                    return Err(ContractError::Scope);
                }
                count = count.checked_add(x.peak()?).ok_or(ContractError::Limit)?;
            }
            if count > 20 {
                return Err(ContractError::Limit);
            }
        }
    }
    if total > r.capacity {
        return Err(ContractError::Limit);
    }
    Ok(())
}

pub(super) fn response(s: Subject<'_>, op: &str, item: &Value) -> Result<()> {
    let r = review(s)?;
    let external = item.required("node_type")?.with_text(|v| v == "external")?;
    let zone = if external && item.get("zone")?.is_none() {
        None
    } else {
        Some(
            item.required("zone")?
                .with_text(Zone::parse)?
                .map_err(|_| ContractError::Value)?,
        )
    };
    item.required("node_type")?.with_text(string)??;
    item.required("version")?.with_text(cluster::version)??;
    let size = item.required("size")?.unsigned()?;
    let scaled = item.required("autoscaling")?.boolean()?;
    let maximum = if scaled {
        let min = item.required("min_size")?.unsigned()?;
        let max = item.required("max_size")?.unsigned()?;
        if external || min > size || size > max || max == 0 {
            return Err(ContractError::Combination);
        }
        max
    } else {
        size
    };
    let policy = optional(item, "upgrade_policy")?;
    let (unavailable, surge) = if let Some(policy) = policy {
        let unavailable = policy.required("max_unavailable")?.unsigned()?;
        let surge = policy.required("max_surge")?.unsigned()?;
        if (unavailable == 0 && surge == 0) || unavailable > maximum.max(1) {
            return Err(ContractError::Combination);
        }
        (unavailable, surge)
    } else {
        if s.get("upgrade_policy").is_some() {
            return Err(ContractError::Missing);
        }
        (1, 0)
    };
    let peak = maximum.checked_add(surge).ok_or(ContractError::Limit)?;
    if peak > 500 || optional(item, "placement_group_id")?.is_some() && peak > 20 {
        return Err(ContractError::Limit);
    }
    let multicloud = r.offer.map(cluster::kosmos).transpose()?.unwrap_or(false);
    if !multicloud && (external || zone.map(Zone::region) != Some(region(s)?)) {
        return Err(ContractError::Scope);
    }
    if external && item.get("autohealing")?.map(Value::boolean).transpose()? == Some(true) {
        return Err(ContractError::Combination);
    }
    if matches!(op, "CreatePool" | "UpdatePool" | "UpgradePool") {
        let [shape] = r.pools else {
            return Err(ContractError::Intent);
        };
        equal(item.required("node_type")?, shape.node_type)?;
        if unavailable != u64::from(shape.unavailable) || surge != u64::from(shape.surge) {
            return Err(ContractError::Scope);
        }
        if zone != shape.zone || scaled != shape.scale.is_some() || size != u64::from(shape.size) {
            return Err(ContractError::Scope);
        }
        if let Some((lo, hi)) = shape.scale
            && (maximum != u64::from(hi) || item.required("min_size")?.unsigned()? != u64::from(lo))
        {
            return Err(ContractError::Scope);
        }
    }
    for key in [
        "placement_group_id",
        "container_runtime",
        "autohealing",
        "root_volume_type",
        "root_volume_size",
        "public_ip_disabled",
        "security_group_id",
        "private_network_id",
        "status",
    ] {
        selected(s, key, item, key)?;
    }
    settings::response(s, item)?;
    if op == "UpgradePool" {
        return result::upgrade(s, item, "upgrading");
    }
    if op == "CreatePool" {
        equal(item.required("version")?, cluster::release(r)?)?;
    }
    Ok(())
}
