use super::*;
use d::{Endpoint as E, EndpointPrivateNetworkDetails as Net, EndpointService as S};

fn spec(s: Subject<'_>, e: Exposure<'_>) -> Result<()> {
    match e {
        Exposure::Public => consent(s.get("public").is_some()),
        Exposure::Private(id) => {
            same(id.as_str() != project(s)?)?;
            bind(
                object(s, "private_network")?,
                "private_network_id",
                id.as_str(),
            )
        }
    }
}

pub(super) fn specs(s: Subject<'_>, approved: &[Exposure<'_>]) -> Result<()> {
    let offered = items(s, "endpoints")?;
    bound(offered.len(), 16)?;
    consent(offered.len() == approved.len())?;
    for (i, (v, e)) in offered.iter().zip(approved).enumerate() {
        valid(!approved.iter().take(i).any(|x| x == e))?;
        spec(nested(s, v)?, *e)?;
    }
    Ok(())
}

pub(super) fn matches(e: &View<'_, E>, scope: Exposure<'_>) -> Result<bool> {
    match (scope, e.get(E::PRIVATE_NETWORK)?) {
        (Exposure::Private(id), Presence::Value(net)) => net
            .get(Net::PRIVATE_NETWORK_ID)?
            .required()?
            .inspect(|x| x == id.as_str()),
        (Exposure::Public, _) => Ok(matches!(e.get(E::PUBLIC)?, Presence::Value(_))),
        _ => Ok(false),
    }
}

pub(super) fn add(s: Subject<'_>, old: &View<'_, D>, e: Exposure<'_>) -> Result<()> {
    spec(object(s, "endpoint_spec")?, e)?;
    let prior = old.get(D::ENDPOINTS)?.required()?;
    bound(prior.len(), 15)?;
    for v in prior.iter() {
        consent(!matches(&v?, e)?)?;
    }
    Ok(())
}

pub(super) fn remove(
    s: Subject<'_>,
    old: &View<'_, D>,
    id: ResourceId<'_>,
    last: bool,
) -> Result<()> {
    bind(s, "endpoint_id", id.as_str())?;
    let prior = old.get(D::ENDPOINTS)?.required()?;
    consent((prior.len() == 1) == last)?;
    for v in prior.iter() {
        if v?.get(E::ID)?.required()?.inspect(|x| x == id.as_str())? {
            return Ok(());
        }
    }
    Err(ContractError::Scope)
}

pub(super) fn check(s: Subject<'_>, v: &Value, approved: Option<&[Exposure<'_>]>) -> Result<()> {
    regional(s, v)?;
    identity(s, v, "endpoint_id")?;
    srn(s, v, "endpoints", v.required("id")?, None)?;
    if let Some(network) = optional(v, "private_network")? {
        scope(s, network)?;
        let id = network.required("private_network_id")?;
        id.with_text(uuid)??;
        let project_id = project(s)?;
        same(!id.with_text(|x| x == project_id)?)?;
        if let Some(choices) = approved {
            same(
                choices
                    .iter()
                    .any(|e| matches!(e,Exposure::Private(x) if equal(id,x.as_str()).is_ok())),
            )?;
        }
    } else {
        scope(s, v.required("public")?)?;
        same(approved.is_none_or(|x| x.contains(&Exposure::Public)))?;
    }
    each(v, "services", "name", 16, |svc| {
        scope(s, svc)?;
        check_text(svc, "name", 128)?;
        let port = get_num(svc, "port")?;
        svc.required("url")?.with_text(|x| {
            let (_, actual, _) = urls::https(x)?;
            same(u64::from(actual) == port)
        })?
    })
}

/// Expected DataViz service from independent configuration. This never
/// grants authority to connect, resolve a name, send a password or trust a CA.
#[derive(Clone, Copy)]
pub struct Service<'a> {
    /// Expected owner.
    pub account: AccountScope<'a>,
    /// Deployment in Paris.
    pub deployment: ResourceId<'a>,
    /// Specific endpoint.
    pub endpoint: ResourceId<'a>,
    /// Approved public or private access.
    pub exposure: Exposure<'a>,
    /// Service within the endpoint.
    pub name: &'a str,
    /// Expected TLS port.
    pub port: u16,
    /// Independent exact HTTPS URL.
    pub url: &'a str,
}

impl View<'_, D> {
    /// Compare a ready DataViz deployment and its advertised service with
    /// independently configured identities. Use only the independent address.
    pub fn check_dataviz_service(&self, expected: Service<'_>) -> Result<()> {
        let tenant = expected.account.project().ok_or(ContractError::Scope)?;
        observed(self.get(D::PROJECT_ID)?, tenant.as_str())?;
        if let Some(org) = expected.account.organization() {
            observed(self.get(D::ORGANIZATION_ID)?, org.as_str())?;
        }
        observed(self.get(D::REGION)?, Region::FrPar.as_str())?;
        observed(self.get(D::ID)?, expected.deployment.as_str())?;
        observed(self.get(D::STATUS)?, "ready")?;
        for entry in self.get(D::ENDPOINTS)?.required()?.iter() {
            let e = entry?;
            if !e
                .get(E::ID)?
                .required()?
                .inspect(|x| x == expected.endpoint.as_str())?
            {
                continue;
            }
            same(matches(&e, expected.exposure)?)?;
            for svc in e.get(E::SERVICES)?.required()?.iter() {
                let svc = svc?;
                if !svc
                    .get(S::NAME)?
                    .required()?
                    .inspect(|x| x == expected.name)?
                {
                    continue;
                }
                same(svc.get(S::PORT)?.required()? == u32::from(expected.port))?;
                return observed(svc.get(S::URL)?, expected.url);
            }
        }
        Err(ContractError::Scope)
    }
}
