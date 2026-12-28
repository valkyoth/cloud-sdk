use super::*;

/// Placement is immutable. Use a single zone for a single broker.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum KafkaPlacement {
    /// Select an explicit availability zone within the chosen region.
    Single(Zone),
    /// Spread groups of three across availability zones.
    Multi,
}

/// Desired effective cluster shape. Review against regional catalogs and
/// current network membership before creating or modifying a cluster.
#[derive(Clone, Copy)]
pub struct KafkaPlan<'a> {
    /// Exact supported release.
    pub version: &'a str,
    /// Available broker offer.
    pub node_type: &'a str,
    /// Broker count, fixed at creation.
    pub brokers: u32,
    /// Intended availability.
    pub placement: KafkaPlacement,
    /// Supported disk class, `sbs_5k` or `sbs_15k`.
    pub volume_type: &'a str,
    /// Effective capacity per broker, not the cluster total.
    pub bytes_per_broker: u64,
    /// Observed minimum, maximum and increment in bytes for this offer.
    pub volume_bounds: (u64, u64, u64),
    /// Reviewed spending limit expressed in total provisioned bytes.
    pub storage_budget: u64,
    /// Verified private networks in the project and region, in request order.
    pub networks: &'a [ResourceId<'a>],
}

impl KafkaPlan<'_> {
    /// Compute provisioned bytes before preparation. This is not a price
    /// quote or an estimate of usable payload capacity after replication.
    pub fn total_bytes(&self) -> Result<u64> {
        version(self.version)?;
        name(self.node_type)?;
        topology(self.brokers, self.placement, Region::FrPar)?;
        storage_kind(self.volume_type)?;
        let (min, max, step) = self.volume_bounds;
        bounds(min, max, step)?;
        if !(min..=max).contains(&self.bytes_per_broker)
            || !self
                .bytes_per_broker
                .saturating_sub(min)
                .is_multiple_of(step)
        {
            return Err(ContractError::Value);
        }
        let total = self
            .bytes_per_broker
            .checked_mul(u64::from(self.brokers))
            .ok_or(ContractError::Limit)?;
        if total > self.storage_budget {
            return Err(ContractError::Limit);
        }
        Ok(total)
    }

    /// Match fresh checked catalog entries to this plan. Unknown or absent
    /// stock, disabled offers and releases past end of life cannot confirm it.
    /// The caller still checks price, quota, beta eligibility and compatibility.
    pub fn check_catalog(
        &self,
        node: &View<'_, k::NodeType>,
        release: &View<'_, k::Version>,
        now: Timestamp,
    ) -> Result<()> {
        self.total_bytes()?;
        if !node
            .get(k::NodeType::NAME)?
            .required()?
            .inspect(|v| v == self.node_type)?
            || !release
                .get(k::Version::VERSION)?
                .required()?
                .inspect(|v| v == self.version)?
        {
            return Err(ContractError::Scope);
        }
        if node.get(k::NodeType::DISABLED)?.required()?
            || !node
                .get(k::NodeType::STOCK_STATUS)?
                .required()?
                .inspect(|v| matches!(v, "available" | "low_stock"))?
        {
            return Err(ContractError::Intent);
        }
        if let Presence::Value(end) = release.get(k::Version::END_OF_LIFE_AT)?
            && end.inspect(Timestamp::parse)?? <= now
        {
            return Err(ContractError::Intent);
        }
        for item in node
            .get(k::NodeType::AVAILABLE_VOLUME_TYPES)?
            .required()?
            .iter()
        {
            let item = item?;
            if item
                .get(k::NodeTypeVolumeType::TYPE_)?
                .required()?
                .inspect(|t| t == self.volume_type)?
                && self.volume_bounds
                    == (
                        item.get(k::NodeTypeVolumeType::MIN_SIZE_BYTES)?
                            .required()?,
                        item.get(k::NodeTypeVolumeType::MAX_SIZE_BYTES)?
                            .required()?,
                        item.get(k::NodeTypeVolumeType::CHUNK_SIZE_BYTES)?
                            .required()?,
                    )
            {
                return Ok(());
            }
        }
        Err(ContractError::Scope)
    }
}

/// A reviewed upper bound on one file-backed NATS stream's retained data.
/// No native stream is created, modified or queried.
#[derive(Clone, Copy)]
pub struct NatsReservation {
    /// Maximum unreplicated bytes.
    pub retained_bytes: u64,
    /// Number of stored copies, including the original.
    pub replicas: u32,
}

/// Planned storage for a new NATS account, including all retained copies.
#[derive(Clone, Copy)]
pub struct NatsStorage<'a> {
    /// Full expected stream inventory. Use an empty slice only for no storage.
    pub reservations: &'a [NatsReservation],
    /// Local hard cap including replication, in bytes.
    pub budget: u64,
}

impl NatsStorage<'_> {
    /// Count all replicas against the documented 300 MB account ceiling
    /// and a separate local budget. Not an enforcement mechanism on NATS.
    pub fn total_bytes(&self) -> Result<u64> {
        if self.reservations.len() > 1024 {
            return Err(ContractError::Limit);
        }
        let mut total = 0u64;
        for stream in self.reservations {
            if stream.replicas == 0 || stream.retained_bytes == 0 {
                return Err(ContractError::Value);
            }
            total = stream
                .retained_bytes
                .checked_mul(u64::from(stream.replicas))
                .and_then(|bytes| total.checked_add(bytes))
                .ok_or(ContractError::Limit)?;
            if total > self.budget.min(300_000_000) {
                return Err(ContractError::Limit);
            }
        }
        Ok(total)
    }
}

pub(super) fn version(value: &str) -> Result<(u32, u32, u32)> {
    let mut parts = value.split('.');
    let mut next = || {
        let v = parts.next().ok_or(ContractError::Value)?;
        if v.len() > 10
            || v.len() > 1 && v.starts_with('0')
            || !v.bytes().all(|b| b.is_ascii_digit())
        {
            return Err(ContractError::Value);
        }
        v.parse::<u32>().map_err(|_| ContractError::Value)
    };
    let release = (next()?, next()?, next()?);
    if parts.next().is_some() || release.0 == 0 {
        return Err(ContractError::Value);
    }
    Ok(release)
}

pub(super) fn name(text: &str) -> Result<()> {
    label(text, 255)?;
    if !text
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    {
        return Err(ContractError::Value);
    }
    Ok(())
}

pub(super) fn storage_kind(value: &str) -> Result<()> {
    match value {
        "sbs_5k" | "sbs_15k" => Ok(()),
        _ => Err(ContractError::Value),
    }
}

pub(super) fn bounds(min: u64, max: u64, step: u64) -> Result<()> {
    if min == 0 || max < min || step == 0 || step > max {
        return Err(ContractError::Value);
    }
    Ok(())
}

pub(super) fn topology(nodes: u32, placement: KafkaPlacement, region: Region) -> Result<()> {
    if !(1..=30).contains(&nodes) {
        return Err(ContractError::Limit);
    }
    if nodes != 1 && !nodes.is_multiple_of(3) {
        return Err(ContractError::Value);
    }
    match placement {
        KafkaPlacement::Single(zone) if zone.region() != region => Err(ContractError::Scope),
        KafkaPlacement::Multi if nodes == 1 => Err(ContractError::Combination),
        _ => Ok(()),
    }
}
