use super::*;
use crate::endpoint::ReturnedUrl;
use api::{Endpoint, EndpointPrivateNetworkDetails as Private};

const MAX_ENDPOINTS: usize = 32;

fn exposure<'a>(spec: &'a Part<'a>) -> Result<Exposure<'a>> {
    let details = object(spec)?;
    let private_network = match (
        field(details, "public_network"),
        field(details, "private_network"),
    ) {
        (Some(public), None) => {
            object(public)?;
            None
        }
        (None, Some(private)) => {
            let id = required(object(private)?, "private_network_id")?.text()?;
            Some(ResourceId::new(id).map_err(|_| ContractError::Value)?)
        }
        _ => return Err(ContractError::Combination),
    };
    let disable_auth = field(details, "disable_auth")
        .map(boolean)
        .transpose()?
        .unwrap_or(false);
    Ok(Exposure {
        private_network,
        disable_auth,
    })
}

pub(super) fn initial(s: Subject<'_>, expected: &[Exposure<'_>]) -> Result<()> {
    let specs = array(required(s.fields, "endpoints")?)?;
    valid(!specs.is_empty())?;
    bound(specs.len(), MAX_ENDPOINTS)?;
    consent(specs.len() == expected.len())?;
    for (i, (spec, approved)) in specs.iter().zip(expected).enumerate() {
        consent(exposure(spec)? == *approved)?;
        if expected
            .iter()
            .take(i)
            .any(|p| p.private_network == approved.private_network)
        {
            return Err(ContractError::Duplicate);
        }
    }
    Ok(())
}

struct Address<'a> {
    id: Observed<'a>,
    network: Option<Observed<'a>>,
    url: Option<Observed<'a>>,
    disabled: bool,
}

fn same_value(a: Observed<'_>, b: Observed<'_>) -> Result<bool> {
    a.inspect(|x| b.inspect(|y| x == y))?
}

fn equivalent(a: Option<Observed<'_>>, b: Option<Observed<'_>>) -> Result<bool> {
    match (a, b) {
        (None, None) => Ok(true),
        (Some(x), Some(y)) => same_value(x, y),
        _ => Ok(false),
    }
}

fn approved(network: Option<Observed<'_>>, planned: Option<ResourceId<'_>>) -> Result<bool> {
    match (network, planned) {
        (None, None) => Ok(true),
        (Some(id), Some(want)) => id.inspect(|x| x == want.as_str()),
        _ => Ok(false),
    }
}

impl<'a> Address<'a> {
    fn read(value: View<'a, Endpoint>) -> Result<Self> {
        let private = value.get(Endpoint::PRIVATE_NETWORK)?;
        let public = value.get(Endpoint::PUBLIC_NETWORK)?;
        let network = match (public, private) {
            (Presence::Value(_), Presence::Null | Presence::Absent) => None,
            (Presence::Null | Presence::Absent, Presence::Value(x)) => {
                Some(x.get(Private::PRIVATE_NETWORK_ID)?.required()?)
            }
            _ => return Err(ContractError::Combination),
        };
        let url = match value.get(Endpoint::URL)? {
            Presence::Value(v) if v.inspect(|x| !x.is_empty())? => Some(v),
            _ => None,
        };
        Ok(Self {
            id: value.get(Endpoint::ID)?.required()?,
            disabled: value.get(Endpoint::DISABLE_AUTH)?.required()?,
            network,
            url,
        })
    }

    fn validate(&self, ready: bool) -> Result<()> {
        if let Some(url) = self.url {
            url.inspect(|v| {
                bound(v.len(), 2048)?;
                valid(!v.contains(['?', '#', '%', '\\']) && ReturnedUrl::new(v).is_ok())?;
                valid(!v.split('/').any(|part| matches!(part, "." | "..")))
            })??;
        } else if ready {
            return Err(ContractError::Missing);
        }
        Ok(())
    }

    fn unchanged(&self, prior: &Self) -> Result<()> {
        exact(same_value(self.id, prior.id)?)?;
        exact(equivalent(self.network, prior.network)?)?;
        exact(equivalent(self.url, prior.url)?)
    }
}

type Endpoints<'a> = List<'a, Object<Endpoint>>;

fn find<'a>(items: &Endpoints<'a>, id: ResourceId<'_>) -> Result<Address<'a>> {
    for item in items.iter() {
        let address = Address::read(item?)?;
        if address.id.inspect(|v| v == id.as_str())? {
            return Ok(address);
        }
    }
    Err(ContractError::Scope)
}

pub(super) fn validate(data: &Value, ready: bool, removed: bool) -> Result<()> {
    let endpoints = data.required("endpoints")?.array()?;
    unique(endpoints, Some("id"), MAX_ENDPOINTS)?;
    valid(removed || !endpoints.is_empty())?;
    for (i, endpoint) in endpoints.iter().enumerate() {
        let current = Address::read(View::new(endpoint)?)?;
        current.validate(ready)?;
        for other in endpoints.iter().take(i) {
            let prior = Address::read(View::new(other)?)?;
            if equivalent(current.network, prior.network)?
                || current.url.is_some() && equivalent(current.url, prior.url)?
            {
                return Err(ContractError::Duplicate);
            }
        }
    }
    Ok(())
}

pub(super) fn created(data: &Value, approved_list: &[Exposure<'_>]) -> Result<()> {
    let actual = data.required("endpoints")?.array()?;
    exact(actual.len() == approved_list.len())?;
    for endpoint in actual {
        let address = Address::read(View::new(endpoint)?)?;
        let mut matched = false;
        for choice in approved_list {
            if approved(address.network, choice.private_network)? {
                exact(address.disabled == choice.disable_auth)?;
                matched = true;
            }
        }
        exact(matched)?;
    }
    Ok(())
}

pub(super) fn preserved(
    current: &View<'_, Deployment>,
    data: &Value,
    removing: bool,
) -> Result<()> {
    let before = current.get(Deployment::ENDPOINTS)?.required()?;
    let actual = data.required("endpoints")?.array()?;
    if !removing {
        exact(before.len() == actual.len())?;
    }
    for endpoint in actual {
        let address = Address::read(View::new(endpoint)?)?;
        let old = address.id.inspect(|v| {
            find(
                &before,
                ResourceId::new(v).map_err(|_| ContractError::Value)?,
            )
        })??;
        address.unchanged(&old)?;
        exact(address.disabled == old.disabled)?;
    }
    Ok(())
}

fn checked<'a>(
    s: Subject<'_>,
    current: &'a ControlResponse<GetDeployment>,
) -> Result<Endpoints<'a>> {
    let deployment = deployments::current(s, current, false)?;
    deployment.get(Deployment::ENDPOINTS)?.required()
}

pub(super) fn request(s: Subject<'_>, op: &str, choice: Review<'_>) -> Result<()> {
    match (op, choice) {
        (api::GetDeploymentCertificate::ID, Review::Certificate(current)) => {
            for item in checked(s, current)?.iter() {
                if Address::read(item?)?.network.is_some() {
                    return Ok(());
                }
            }
            Err(ContractError::Combination)
        }
        (
            api::CreateEndpoint::ID,
            Review::AddEndpoint {
                current,
                exposure: want,
            },
        ) => {
            let additional = exposure(required(s.fields, "endpoint")?)?;
            consent(additional == want)?;
            let previous = checked(s, current)?;
            if previous.len() >= MAX_ENDPOINTS {
                return Err(ContractError::Limit);
            }
            for item in previous.iter() {
                if approved(Address::read(item?)?.network, want.private_network)? {
                    return Err(ContractError::Duplicate);
                }
            }
            Ok(())
        }
        (
            api::UpdateEndpoint::ID,
            Review::Authentication {
                current,
                endpoint,
                disable_auth,
            },
        ) => {
            exact(endpoint.as_str() == text(s, "endpoint_id")?)?;
            consent(disable_auth == boolean(required(s.fields, "disable_auth")?)?)?;
            let old = find(&checked(s, current)?, endpoint)?;
            valid(old.disabled != disable_auth)
        }
        (api::DeleteEndpoint::ID, Review::RemoveEndpoint { current, endpoint }) => {
            exact(endpoint.as_str() == text(s, "endpoint_id")?)?;
            let previous = checked(s, current)?;
            find(&previous, endpoint)?;
            if previous.len() <= 1 {
                return Err(ContractError::Combination);
            }
            Ok(())
        }
        _ => Err(ContractError::Intent),
    }
}

pub(super) fn response(s: Subject<'_>, op: &str, data: &Value) -> Result<()> {
    let address = Address::read(View::new(data)?)?;
    address.validate(true)?;
    match (op, review(s.intent)?) {
        (
            api::CreateEndpoint::ID,
            Review::AddEndpoint {
                current,
                exposure: want,
            },
        ) => {
            exact(approved(address.network, want.private_network)?)?;
            exact(address.disabled == want.disable_auth)?;
            for item in checked(s, current)?.iter() {
                let prior = Address::read(item?)?;
                if same_value(address.id, prior.id)? || equivalent(address.url, prior.url)? {
                    return Err(ContractError::Duplicate);
                }
            }
            Ok(())
        }
        (
            api::UpdateEndpoint::ID,
            Review::Authentication {
                current,
                endpoint,
                disable_auth,
            },
        ) => {
            address.unchanged(&find(&checked(s, current)?, endpoint)?)?;
            exact(address.disabled == disable_auth)
        }
        _ => Err(ContractError::Intent),
    }
}
