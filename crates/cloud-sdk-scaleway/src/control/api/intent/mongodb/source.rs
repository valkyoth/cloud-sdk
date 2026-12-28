use super::*;
use review::Source;

#[derive(Clone, Copy)]
pub(super) struct Parent<'a> {
    pub id: Observed<'a>,
    pub name: Observed<'a>,
    pub version: Observed<'a>,
    pub node_type: Observed<'a>,
    pub nodes: u32,
    pub volume: Observed<'a>,
    pub size: u64,
    status: Observed<'a>,
}

impl Parent<'_> {
    pub fn ready(self) -> Result<()> {
        consent(self.status.inspect(|status| status == "ready")?)
    }
}

pub(super) fn parent<'a>(s: Subject<'_>, t: Track, r: &MongoDbReview<'a>) -> Result<Parent<'a>> {
    let project = s.account().project().ok_or(ContractError::Scope)?;
    let Locality::Regional(region) = s.destination.locality() else {
        return Err(ContractError::Route);
    };
    // These are two distinct generated View types, not interchangeable
    // scalar maps. Keep the matching fields together across tracks.
    macro_rules! read {
        ($m:ident, $v:expr, $nodes:ident, $size:ident) => {{
            let instance = $v;
            observed(
                instance.get($m::Instance::PROJECT_ID)?.required()?,
                project.as_str(),
            )?;
            observed(
                instance.get($m::Instance::REGION)?.required()?,
                region.as_str(),
            )?;
            let volume = instance.get($m::Instance::VOLUME)?.required()?;
            Ok(Parent {
                id: instance.get($m::Instance::ID)?.required()?,
                name: instance.get($m::Instance::NAME)?.required()?,
                status: instance.get($m::Instance::STATUS)?.required()?,
                version: instance.get($m::Instance::VERSION)?.required()?,
                node_type: instance.get($m::Instance::NODE_TYPE)?.required()?,
                nodes: instance.get($m::Instance::$nodes)?.required()?,
                volume: volume.get($m::Volume::TYPE_)?.required()?,
                size: volume.get($m::Volume::$size)?.required()?,
            })
        }};
    }
    match (t, r.source.ok_or(ContractError::Intent)?) {
        (Track::Stable, Source::Stable(response)) => {
            let v = response.data()?;
            if let (Some(org), Presence::Value(id)) = (
                s.account().organization(),
                v.get(v1::Instance::ORGANIZATION_ID)?,
            ) {
                observed(id, org.as_str())?;
            }
            read!(v1, v, NODE_AMOUNT, SIZE_BYTES)
        }
        (Track::Alpha, Source::Alpha(response)) => {
            read!(alpha, response.data()?, NODE_NUMBER, SIZE)
        }
        _ => Err(ContractError::Scope),
    }
}

pub(super) fn endpoints(
    r: &MongoDbReview<'_>,
    mut inspect: impl FnMut(Observed<'_>, Option<Observed<'_>>) -> Result<()>,
) -> Result<usize> {
    macro_rules! endpoints {
        ($m:ident, $v:expr) => {{
            let list = $v.data()?.get($m::Instance::ENDPOINTS)?.required()?;
            for ep in list.iter() {
                let value = ep?;
                let network = match value.get($m::Endpoint::PRIVATE_NETWORK)? {
                    Presence::Value(details) => Some(
                        details
                            .get($m::EndpointPrivateNetworkDetails::PRIVATE_NETWORK_ID)?
                            .required()?,
                    ),
                    Presence::Absent | Presence::Null => None,
                };
                inspect(value.get($m::Endpoint::ID)?.required()?, network)?;
            }
            Ok(list.len())
        }};
    }
    match r.source.ok_or(ContractError::Intent)? {
        Source::Stable(v) => endpoints!(v1, v),
        Source::Alpha(v) => endpoints!(alpha, v),
    }
}

pub(super) fn disconnect(s: Subject<'_>, r: &MongoDbReview<'_>, last: bool) -> Result<()> {
    let target = field(s, "endpoint_id")?.text()?;
    let mut found = false;
    let count = endpoints(r, |id, _| {
        found |= id.inspect(|v| v == target)?;
        Ok(())
    })?;
    scoped(found)?;
    consent(last == (count == 1))
}

pub(super) fn advertised(r: &MongoDbReview<'_>, target: &str) -> Result<()> {
    let Some(Source::Stable(instance)) = r.source else {
        return Err(ContractError::Scope);
    };
    let versions = instance
        .data()?
        .get(v1::Instance::UPGRADABLE_VERSIONS)?
        .required()?;
    for version in versions.iter() {
        if version?.inspect(|v| v == target)? {
            return Ok(());
        }
    }
    Err(ContractError::Intent)
}
