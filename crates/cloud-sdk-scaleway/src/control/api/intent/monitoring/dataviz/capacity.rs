use super::*;
use d::{NodeType as N, NodeTypeVolumeType as Storage, Version as V};

pub(super) fn nodes(n: u32) -> Result<()> {
    valid((1..=256).contains(&n))
}

pub(super) fn version(s: Subject<'_>, v: &Value) -> Result<()> {
    regional(s, v)?;
    check_text(v, "version", 128)?;
    echo_input(s, v, "version")?;
    v.required("disabled")?.boolean()?;
    v.required("beta")?.boolean()?;
    srn(s, v, "versions", v.required("version")?, None)
}

pub(super) fn class(t: &str) -> Result<()> {
    valid(matches!(t, "sbs_5k" | "sbs_15k"))
}

pub(super) fn node(s: Subject<'_>, v: &Value) -> Result<()> {
    regional(s, v)?;
    check_text(v, "name", 128)?;
    srn(s, v, "node-types", v.required("name")?, None)?;
    v.required("beta")?.boolean()?;
    v.required("disabled")?.boolean()?;
    valid(get_num(v, "vcpus")? > 0 && get_num(v, "memory_bytes")? > 0)?;
    check_text(v, "stock_status", 64)?;
    each(v, "available_volume_types", "type", 16, |vol| {
        vol.required("type")?.with_text(class)??;
        let low = get_num(vol, "min_size_bytes")?;
        valid(
            low > 0
                && low <= get_num(vol, "max_size_bytes")?
                && get_num(vol, "chunk_size_bytes")? > 0,
        )
    })
}

fn volume(offer: &View<'_, N>, t: &str, bytes: u64) -> Result<()> {
    class(t)?;
    let choices = offer.get(N::AVAILABLE_VOLUME_TYPES)?.required()?;
    for choice in choices.iter() {
        let choice = choice?;
        if choice
            .get(Storage::TYPE_)?
            .required()?
            .inspect(|x| x == t)?
        {
            let low = choice.get(Storage::MIN_SIZE_BYTES)?.required()?;
            let high = choice.get(Storage::MAX_SIZE_BYTES)?.required()?;
            let chunk = choice.get(Storage::CHUNK_SIZE_BYTES)?.required()?;
            return valid((low..=high).contains(&bytes) && bytes.checked_rem(chunk) == Some(0));
        }
    }
    Err(ContractError::Scope)
}

pub(super) fn grow(s: Subject<'_>, v: &View<'_, D>, bytes: u64, offer: &View<'_, N>) -> Result<()> {
    same(number(s, "volume_size_bytes")? == Some(bytes))?;
    observed(offer.get(N::REGION)?, region(s)?.as_str())?;
    v.get(D::NODE_TYPE)?
        .required()?
        .inspect(|name| observed(offer.get(N::NAME)?, name))??;
    consent(!offer.get(N::DISABLED)?.required()?)?;
    let old = v.get(D::VOLUME)?.required()?;
    consent(bytes > old.get(d::Volume::SIZE_BYTES)?.required()?)?;
    old.get(d::Volume::TYPE_)?
        .required()?
        .inspect(|t| volume(offer, t, bytes))?
}

pub(super) fn create(s: Subject<'_>, p: &DeploymentPlan<'_>) -> Result<()> {
    bind(s, "name", p.name)?;
    selection(items(s, "tags")?, p.tags)?;
    nodes(p.count)?;
    same(number(s, "node_count")? == Some(u64::from(p.count)))?;
    let (offer, v) = (p.node, p.version);
    observed(offer.get(N::REGION)?, region(s)?.as_str())?;
    observed(v.get(V::REGION)?, region(s)?.as_str())?;
    observed(offer.get(N::NAME)?, required(s, "node_type")?)?;
    observed(v.get(V::VERSION)?, required(s, "version")?)?;
    consent(!offer.get(N::DISABLED)?.required()? && !v.get(V::DISABLED)?.required()?)?;
    consent(
        offer
            .get(N::STOCK_STATUS)?
            .required()?
            .inspect(|k| matches!(k, "low_stock" | "available"))?,
    )?;
    consent(p.beta == (offer.get(N::BETA)?.required()? || v.get(V::BETA)?.required()?))?;
    if let Presence::Value(t) = v.get(V::END_OF_LIFE)? {
        consent(t.inspect(Timestamp::parse)?? > p.now)?;
    }
    same(p.volume.is_some() == s.get("volume").is_some())?;
    if let Some((t, bytes)) = p.volume {
        let desired = object(s, "volume")?;
        bind(desired, "type", t)?;
        same(number(desired, "size_bytes")? == Some(bytes))?;
        volume(offer, t, bytes)?;
    }
    consent(text(s, "user_name")? == p.user && p.user.is_some() == s.get("password").is_some())?;
    if let Some(user) = p.user {
        access::username(user)?;
        access::password(required(s, "password")?)?;
    }
    endpoints::specs(s, p.endpoints)
}
