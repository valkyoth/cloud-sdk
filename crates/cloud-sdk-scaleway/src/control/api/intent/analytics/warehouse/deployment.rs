use super::*;
use crate::control::datawarehouse::v1beta1::api::Deployment;

fn state(raw: &str) -> State {
    match raw {
        "ready" => State::Ready,
        "stopped" => State::Stopped,
        "deleting" => State::Deleting,
        "creating" | "configuring" | "deploying" | "starting" | "stopping" | "locking"
        | "unlocking" => State::Pending,
        "locked" => State::Locked,
        "error" | "encryption_key_error" => State::Failed,
        _ => State::Unknown,
    }
}

impl View<'_, Deployment> {
    /// Observe the reported state without polling or assuming success.
    pub fn warehouse_state(&self) -> Result<State> {
        self.get(Deployment::STATUS)?.required()?.inspect(state)
    }
    /// Read all dimensions together before reviewing a partial resize.
    pub fn warehouse_sizing(&self) -> Result<Sizing> {
        Ok(Sizing {
            minimum: self.get(Deployment::CPU_MIN)?.required()?,
            maximum: self.get(Deployment::CPU_MAX)?.required()?,
            replicas: self.get(Deployment::REPLICA_COUNT)?.required()?,
            shards: self.get(Deployment::SHARD_COUNT)?.required()?,
            ram_per_cpu: self.get(Deployment::RAM_PER_CPU)?.required()?,
        })
    }
}

pub(super) fn version(value: &str) -> Result<()> {
    text(value, 32)?;
    let v = value.strip_prefix('v').ok_or(ContractError::Value)?;
    valid(!v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()))
}

fn check(size: Sizing) -> Result<()> {
    valid(
        (1..=256).contains(&size.maximum)
            && (1..=size.maximum).contains(&size.minimum)
            && (1..=16).contains(&size.replicas)
            && (1..=64).contains(&size.shards)
            && (1..=128).contains(&size.ram_per_cpu),
    )?;
    let cpus = size
        .shards
        .checked_mul(size.replicas)
        .and_then(|n| n.checked_mul(size.maximum))
        .ok_or(ContractError::Limit)?;
    if cpus > 4096
        || cpus
            .checked_mul(size.ram_per_cpu)
            .is_none_or(|n| n > 65_536)
    {
        return Err(ContractError::Limit);
    }
    Ok(())
}

fn sizing(data: &Value) -> Result<Sizing> {
    let value = Sizing {
        minimum: response::number(data, "cpu_min")?,
        maximum: response::number(data, "cpu_max")?,
        replicas: response::number(data, "replica_count")?,
        shards: response::number(data, "shard_count")?,
        ram_per_cpu: response::number(data, "ram_per_cpu")?,
    };
    check(value)?;
    Ok(value)
}

fn threshold(value: f64) -> Result<u64> {
    valid(value.is_finite() && (0.0..=1.0).contains(&value) && !value.is_sign_negative())?;
    Ok(value.to_bits())
}
fn factor(s: Subject<'_>, expected: Option<f64>) -> Result<()> {
    let actual = match s.get("move_factor") {
        Some(Part::Double(value)) => Some(threshold(*value)?),
        None => None,
        _ => return Err(ContractError::Value),
    };
    confirm(actual == expected.map(threshold).transpose()?)
}

pub(super) fn request(s: Subject<'_>, op: &str, review: Action<'_>) -> Result<()> {
    match (op, review) {
        (
            "CreateDeployment",
            Action::Create {
                name,
                version: release,
                sizing,
                endpoints,
                kms,
                move_factor,
            },
        ) => {
            confirm(
                required(s, "name")? == name
                    && required(s, "version")? == release
                    && optional(s, "kms_key_id")? == kms.map(ResourceId::as_str),
            )?;
            version(release)?;
            access::password(required(s, "password")?)?;
            check(sizing)?;
            confirm(
                number(s, "cpu_min")? == Some(sizing.minimum)
                    && number(s, "cpu_max")? == Some(sizing.maximum)
                    && number(s, "replica_count")? == Some(sizing.replicas)
                    && number(s, "shard_count")? == Some(sizing.shards)
                    && number(s, "ram_per_cpu")? == Some(sizing.ram_per_cpu),
            )?;
            factor(s, move_factor)?;
            endpoints::provision(s, endpoints)
        }
        (
            "UpdateDeployment",
            Action::Update {
                deployment,
                before,
                after,
                move_factor,
            },
        ) => {
            target(s, "deployment_id", deployment.id)?;
            confirm(deployment.state == State::Ready)?;
            check(before)?;
            check(after)?;
            let merged = Sizing {
                minimum: number(s, "cpu_min")?.unwrap_or(before.minimum),
                maximum: number(s, "cpu_max")?.unwrap_or(before.maximum),
                replicas: number(s, "replica_count")?.unwrap_or(before.replicas),
                ..before
            };
            check(merged)?;
            confirm(merged == after)?;
            factor(s, move_factor)
        }
        ("StartDeployment", Action::Start(item)) => {
            target(s, "deployment_id", item.id)?;
            confirm(item.state == State::Stopped)
        }
        ("StopDeployment", Action::Stop(item)) => {
            target(s, "deployment_id", item.id)?;
            confirm(item.state == State::Ready)
        }
        ("DeleteDeployment", Action::Delete(item)) => {
            target(s, "deployment_id", item.id)?;
            confirm(matches!(
                item.state,
                State::Ready | State::Stopped | State::Failed
            ))
        }
        _ => Err(ContractError::Intent),
    }
}

pub(super) fn preset(data: &Value) -> Result<()> {
    data.required("name")?.with_text(label)??;
    data.required("category")?.with_text(|v| text(v, 128))??;
    sizing(data)?;
    Ok(())
}

pub(super) fn response(s: Subject<'_>, data: &Value, review: Option<Action<'_>>) -> Result<()> {
    response::entity(s, data, "deployments", "deployment_id")?;
    response::project(s, data)?;
    if let Some(org) = s.account().organization() {
        equal(data.required("organization_id")?, org.as_str())?;
    }
    response::named(s, data)?;
    response::tags(s, data)?;
    data.required("version")?.with_text(version)??;
    response::returned(s, data, "version")?;
    let status = data.required("status")?.with_text(|v| {
        text(v, 64)?;
        Ok::<_, ContractError>(state(v))
    })??;
    let observed = sizing(data)?;
    let kms = response::present(data, "kms_key_id")?;
    if let Some(key) = kms {
        key.with_text(id)??;
    }
    let observed_factor = response::present(data, "move_factor")?
        .map(|v| -> Result<u64> {
            v.with_number(|value| threshold(value.parse().map_err(|_| ContractError::Value)?))?
        })
        .transpose()?;
    if let Some(Part::Double(requested)) = s.get("move_factor") {
        scope(observed_factor == Some(threshold(*requested)?))?;
    }
    let exposure = match review {
        Some(Action::Create {
            sizing,
            kms: key,
            endpoints,
            ..
        }) => {
            scope(observed == sizing && kms.is_some() == key.is_some())?;
            if let Some(key) = key {
                equal(data.required("kms_key_id")?, key.as_str())?;
            }
            Some(endpoints)
        }
        Some(Action::Update { after, .. }) => {
            scope(observed == after)?;
            None
        }
        _ => None,
    };
    endpoints::list(s, data, exposure, status == State::Ready)
}
