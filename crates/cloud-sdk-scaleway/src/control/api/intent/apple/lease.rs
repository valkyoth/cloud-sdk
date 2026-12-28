use super::*;
use apple_silicon::v1alpha1::api::{Commitment, ServerType, ServerTypeNetwork as Network};
use cloud_sdk::operation::{CurrencyCode, PlanCost};

/// The wire commitment is independent of the minimum allocation period.
#[derive(Clone, Copy, Eq, PartialEq)]
#[non_exhaustive]
pub enum AppleCommitment {
    /// The documented default, duration_24h.
    Day,
    /// Explicit approval of a recurring monthly commitment and its renewal.
    RenewedMonthly,
    /// No renewal. The "none" change cancels an existing renewing commitment.
    /// This does not waive charges or allow early release.
    NoRenewal,
}

impl AppleCommitment {
    /// Exact spelling used in the create body and the nested update value.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Day => "duration_24h",
            Self::RenewedMonthly => "renewed_monthly",
            Self::NoRenewal => "none",
        }
    }

    fn from_observation(kind: &str, cancelled: bool) -> Result<Self> {
        match (kind, cancelled) {
            ("duration_24h", false) => Ok(Self::Day),
            ("renewed_monthly", false) => Ok(Self::RenewedMonthly),
            ("none", _) | ("renewed_monthly", true) => Ok(Self::NoRenewal),
            _ => Err(ContractError::Combination),
        }
    }
}

/// Independent charges per server for the whole approved interval and
/// a total ceiling for all machines. No price is inferred from a SKU.
#[derive(Clone, Copy)]
pub struct ApplePrice {
    currency: CurrencyCode,
    scale: u8,
    hardware: u128,
    bandwidth: u128,
    ceiling: u128,
}

impl ApplePrice {
    /// Use integer units of the same currency and decimal scale. For a renewal
    /// arrangement quote the entire billing period, not an hourly rate.
    #[must_use]
    pub const fn new(
        currency: CurrencyCode,
        scale: u8,
        hardware: u128,
        bandwidth: u128,
        ceiling: u128,
    ) -> Self {
        Self {
            currency,
            scale,
            hardware,
            bandwidth,
            ceiling,
        }
    }
}

/// An immutable price, quantity, term and bandwidth decision for a checked
/// hardware offer. This does not limit subsequent provider-side billing.
#[derive(Clone, Copy)]
#[must_use]
pub struct AppleLease<'a> {
    pub(super) offer: &'a ControlResponse<GetServerType>,
    commitment: AppleCommitment,
    bandwidth: u64,
    default: u64,
    count: usize,
    duration: Duration,
    cost: PlanCost,
}

impl<'a> AppleLease<'a> {
    /// Bind the independently reviewed maximum duration for the initial
    /// allocation, and the per-period price for any explicitly selected renewal.
    /// The SDK does not assume a fixed number of days in a billing month.
    pub fn new(
        offer: &'a ControlResponse<GetServerType>,
        commitment: AppleCommitment,
        duration: Duration,
        bandwidth: u64,
        count: u32,
        price: ApplePrice,
    ) -> Result<Self> {
        let typ = offer.data()?;
        if duration < minimum(&typ)? || !(1..=100).contains(&count) {
            return Err(ContractError::Limit);
        }
        let network = typ.get(ServerType::NETWORK)?.required()?;
        let default = network.get(Network::DEFAULT_PUBLIC_BANDWIDTH)?.required()?;
        if bandwidth < default || price.hardware == 0 {
            return Err(ContractError::Value);
        }
        if bandwidth != default {
            if price.bandwidth == 0 {
                return Err(ContractError::Intent);
            }
            let supported = network.get(Network::SUPPORTED_BANDWIDTH)?.required()?;
            if !supported.iter().any(|entry| entry == Ok(bandwidth)) {
                return Err(ContractError::Combination);
            }
        }
        let total = price
            .hardware
            .checked_add(price.bandwidth)
            .and_then(|n| n.checked_mul(u128::from(count)))
            .ok_or(ContractError::Limit)?;
        let cost = PlanCost::new(price.currency, price.scale, total, price.ceiling)
            .map_err(|_| ContractError::Limit)?;
        Ok(Self {
            offer,
            commitment,
            bandwidth,
            default,
            duration,
            cost,
            count: usize::try_from(count).map_err(|_| ContractError::Limit)?,
        })
    }

    /// The exact cost that the separate billable decision must carry.
    #[must_use]
    pub const fn cost(self) -> PlanCost {
        self.cost
    }

    pub(super) fn order(self, s: Subject<'_>, count: usize) -> Result<View<'a, ServerType>> {
        let offer = self.offer.data()?;
        same(offer.get(ServerType::ZONE)?.required()?, zone(s)?.as_str())?;
        same(offer.get(ServerType::NAME)?.required()?, text(s, "type")?)?;
        if !offer
            .get(ServerType::STOCK)?
            .required()?
            .inspect(|v| matches!(v, "high_stock" | "low_stock"))?
        {
            return Err(ContractError::Intent);
        }
        let commitment = s
            .get("commitment_type")
            .map(Part::text)
            .transpose()?
            .unwrap_or("duration_24h");
        if self.count != count
            || self.commitment.as_str() != commitment
            || self.bandwidth != requested_bandwidth(s, self.default)?
        {
            return Err(ContractError::Intent);
        }
        Ok(offer)
    }

    pub(super) fn change(
        self,
        s: Subject<'_>,
        server: &View<'_, Server>,
        now: Timestamp,
    ) -> Result<Timestamp> {
        bind_offer(s, server, &self.offer.data()?)?;
        let due = server
            .get(Server::DELETABLE_AT)?
            .required()?
            .inspect(Timestamp::parse)??;
        if due > after(now, self.duration)? {
            return Err(ContractError::Limit);
        }
        let current = commitment(server)?;
        let expected = match s.get("commitment_type") {
            Some(part) => {
                let value = required(object(part)?, "commitment_type")?;
                if value == "none" && current != AppleCommitment::RenewedMonthly
                    || value == "duration_24h" && current == AppleCommitment::RenewedMonthly
                {
                    return Err(ContractError::Combination);
                }
                value
            }
            None => current.as_str(),
        };
        let existing = server.get(Server::PUBLIC_BANDWIDTH_BPS)?.required()?;
        if self.count != 1
            || self.commitment.as_str() != expected
            || self.bandwidth != requested_bandwidth(s, existing)?
        {
            return Err(ContractError::Intent);
        }
        Ok(due)
    }

    pub(super) fn verify(self, data: &Value, updated: Option<Timestamp>) -> Result<()> {
        let v = data.required("commitment")?;
        let cancelled = v.required("cancelled")?.boolean()?;
        let actual = v
            .required("type")?
            .with_text(|kind| AppleCommitment::from_observation(kind, cancelled))??;
        if actual != self.commitment
            || validation::unsigned(data.required("public_bandwidth_bps")?)? != self.bandwidth
        {
            return Err(ContractError::Scope);
        }
        let created = timestamp(data, "created_at")?.ok_or(ContractError::Missing)?;
        let due = timestamp(data, "deletable_at")?.ok_or(ContractError::Missing)?;
        if due < after(created, minimum(&self.offer.data()?)?)?
            || due > after(updated.unwrap_or(created), self.duration)?
        {
            return Err(ContractError::Limit);
        }
        Ok(())
    }
}

fn requested_bandwidth(s: Subject<'_>, prior: u64) -> Result<u64> {
    match s.get("public_bandwidth_bps") {
        None => Ok(prior),
        Some(Part::Unsigned(n)) if *n > 0 => Ok(*n),
        _ => Err(ContractError::Value),
    }
}

pub(super) fn bind_offer(
    s: Subject<'_>,
    server: &View<'_, Server>,
    offer: &View<'_, ServerType>,
) -> Result<()> {
    same(offer.get(ServerType::ZONE)?.required()?, zone(s)?.as_str())?;
    same_observed(
        offer.get(ServerType::NAME)?.required()?,
        server.get(Server::TYPE_)?.required()?,
    )
}

pub(super) fn commitment(server: &View<'_, Server>) -> Result<AppleCommitment> {
    let v = server.get(Server::COMMITMENT)?.required()?;
    let cancelled = v.get(Commitment::CANCELLED)?.required()?;
    v.get(Commitment::TYPE_)?
        .required()?
        .inspect(|kind| AppleCommitment::from_observation(kind, cancelled))?
}

pub(super) fn minimum(offer: &View<'_, ServerType>) -> Result<Duration> {
    let reported = offer
        .get(ServerType::MINIMUM_LEASE_DURATION)?
        .required()?
        .inspect(Duration::parse)??;
    Ok(reported.max(Duration::new(86_400, 0)?))
}

pub(super) fn after(start: Timestamp, duration: Duration) -> Result<Timestamp> {
    let nanos = u32::try_from(duration.nanos())
        .map_err(|_| ContractError::Value)?
        .checked_add(start.nanos())
        .ok_or(ContractError::Limit)?;
    let seconds = start
        .seconds()
        .checked_add(duration.seconds())
        .and_then(|n| n.checked_add(i64::from(nanos / 1_000_000_000)))
        .ok_or(ContractError::Limit)?;
    Ok(Timestamp::new(seconds, nanos % 1_000_000_000)?)
}

pub(super) fn clock(review: &AppleReview<'_>, server: &View<'_, Server>) -> Result<Timestamp> {
    let now = review.now.ok_or(ContractError::Intent)?;
    if now
        < server
            .get(Server::CREATED_AT)?
            .required()?
            .inspect(Timestamp::parse)??
        || now
            < server
                .get(Server::UPDATED_AT)?
                .required()?
                .inspect(Timestamp::parse)??
    {
        return Err(ContractError::Intent);
    }
    Ok(now)
}

pub(super) fn release(
    s: Subject<'_>,
    review: &AppleReview<'_>,
    server: &View<'_, Server>,
) -> Result<()> {
    review.require(Effect::Release)?;
    let offer = review.offer.ok_or(ContractError::Intent)?.data()?;
    bind_offer(s, server, &offer)?;
    let now = clock(review, server)?;
    let created = server
        .get(Server::CREATED_AT)?
        .required()?
        .inspect(Timestamp::parse)??;
    let due = server
        .get(Server::DELETABLE_AT)?
        .required()?
        .inspect(Timestamp::parse)??;
    if commitment(server)? == AppleCommitment::RenewedMonthly
        || now < after(created, minimum(&offer)?)?
        || now < due
    {
        return Err(ContractError::Intent);
    }
    Ok(())
}
