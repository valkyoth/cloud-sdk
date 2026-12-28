use super::*;
use api::{DeploymentQuantization as Precision, Model};

pub(super) fn current<'a>(
    s: Subject<'_>,
    response: &'a ControlResponse<GetDeployment>,
    deleting: bool,
) -> Result<View<'a, Deployment>> {
    let before = response.data()?;
    same(
        before.get(Deployment::PROJECT_ID)?.required()?,
        project(s)?.as_str(),
    )?;
    same(before.get(Deployment::REGION)?.required()?, "fr-par")?;
    if let Some(id) = s.get("deployment_id") {
        same(before.get(Deployment::ID)?.required()?, id.text()?)?;
    }
    let status = before.get(Deployment::STATUS)?.required()?;
    consent(status.inspect(|v| v == "ready" || deleting && v == "error")?)?;
    Ok(before)
}

fn precision(before: &View<'_, Deployment>) -> Result<Option<u32>> {
    match before.get(Deployment::QUANTIZATION)? {
        Presence::Value(q) => Ok(Some(q.get(Precision::BITS)?.required()?)),
        Presence::Absent => Ok(None),
        Presence::Null => Err(ContractError::Value),
    }
}

fn license(
    s: Subject<'_>,
    model: &View<'_, Model>,
    capacity: Capacity<'_>,
    creating: bool,
) -> Result<()> {
    let terms = model.get(Model::HAS_EULA)?.required()?;
    if creating {
        consent(matches!(s.get("accept_eula"), Some(Part::Bool(true))) == terms)?;
    }
    match (terms, capacity.accepted) {
        (false, None) => Ok(()),
        (true, Some(agreement)) => {
            same(model.get(Model::ID)?.required()?, agreement.model.as_str())?;
            agreement
                .terms
                .data()?
                .get(api::Eula::CONTENT)?
                .required()?;
            Ok(())
        }
        _ => Err(ContractError::Intent),
    }
}

fn replicas(s: Subject<'_>, previous: Option<u32>) -> Result<u32> {
    let value = |key| -> Result<u32> {
        match s.get(key) {
            Some(part) => u32::try_from(part.integer()?).map_err(|_| ContractError::Value),
            None => previous.ok_or(ContractError::Missing),
        }
    };
    let min = value("min_size")?;
    valid(min > 0)?;
    if min != value("max_size")? {
        return Err(ContractError::Combination);
    }
    Ok(min)
}

fn capacity(
    s: Subject<'_>,
    plan: Capacity<'_>,
    prior: Option<&View<'_, Deployment>>,
) -> Result<()> {
    let model = models::current(s, plan.model)?;
    consent(
        model
            .get(Model::STATUS)?
            .required()?
            .inspect(|v| v == "ready")?,
    )?;
    token(plan.node_type)?;
    let (previous, previous_bits) = if let Some(old) = prior {
        same(
            old.get(Deployment::NODE_TYPE_NAME)?.required()?,
            plan.node_type,
        )?;
        if s.get("model_id").is_none() {
            let id = old.get(Deployment::MODEL_ID)?.required()?;
            id.inspect(|v| same(model.get(Model::ID)?.required()?, v))??;
        }
        (
            Some(old.get(Deployment::MIN_SIZE)?.required()?),
            precision(old)?,
        )
    } else {
        exact(text(s, "node_type_name")? == plan.node_type)?;
        (None, None)
    };
    consent(replicas(s, previous)? == plan.replicas)?;
    catalog::offer(plan, previous.is_none_or(|old| plan.replicas > old))?;
    let explicit = match s.get("quantization") {
        Some(q) => {
            let bits = required(object(q)?, "bits")?.integer()?;
            Some(u32::try_from(bits).map_err(|_| ContractError::Value)?)
        }
        None => previous_bits,
    };
    consent(plan.quantization_bits == explicit)?;
    let native = model.get(Model::PARAMETER_SIZE_BITS)?.required()?;
    let bits = explicit.unwrap_or(native);
    valid(bits > 0 && bits <= native)?;
    catalog::supports(&model, plan.node_type, bits)?;
    license(s, &model, plan, prior.is_none())
}

pub(super) fn request(s: Subject<'_>, op: &str, choice: Review<'_>) -> Result<()> {
    match (op, choice) {
        (
            api::CreateDeployment::ID,
            Review::Create {
                name,
                capacity: plan,
                endpoints,
            },
        ) => {
            exact(name == text(s, "name")?)?;
            endpoints::initial(s, endpoints)?;
            capacity(s, plan, None)
        }
        (
            api::UpdateDeployment::ID,
            Review::Update {
                current: checked,
                capacity: plan,
            },
        ) => {
            if let Some(id) = s.get("model_id") {
                valid(ResourceId::new(id.text()?).is_ok())?;
            }
            capacity(s, plan, Some(&current(s, checked, false)?))
        }
        (api::DeleteDeployment::ID, Review::Delete(checked)) => {
            current(s, checked, true).map(|_| ())
        }
        _ => Err(ContractError::Intent),
    }
}

pub(super) fn validate(s: Subject<'_>, data: &Value) -> Result<()> {
    resource(s, data, "deployments")?;
    data.required("node_type_name")?.with_text(token)??;
    data.required("model_id")?;
    data.required("model_name")?.with_text(label)??;
    let (ready, removed) = data.required("status")?.with_text(|v| match v {
        "ready" => Ok((true, false)),
        "deleting" | "deleted" => Ok((false, true)),
        "unknown_status" | "creating" | "deploying" | "error" | "locked" | "scaling" => {
            Ok((false, false))
        }
        _ => Err(ContractError::Value),
    })??;
    let min = data.required("min_size")?.unsigned()?;
    let max = data.required("max_size")?.unsigned()?;
    let size = data.required("size")?.unsigned()?;
    valid(min == max && (removed || min > 0))?;
    // The observed pool may lag the target in either direction during scaling.
    valid(!ready || min == size)?;
    if let Some(parameters) = data.get("quantization")? {
        valid(parameters.required("bits")?.unsigned()? > 0)?;
    }
    endpoints::validate(data, ready, removed)
}

fn tags(s: Subject<'_>, before: Option<&View<'_, Deployment>>, data: &Value) -> Result<()> {
    let actual = data
        .get("tags")?
        .map(Value::array)
        .transpose()?
        .unwrap_or_default();
    if let Some(tags) = s.get("tags") {
        let desired = array(tags)?;
        exact(desired.len() == actual.len())?;
        for (tag, result) in desired.iter().zip(actual) {
            echo(result, tag)?;
        }
    } else if let Some(old) = before
        && let Presence::Value(previous) = old.get(Deployment::TAGS)?
    {
        exact(previous.len() == actual.len())?;
        for (prior, result) in previous.iter().zip(actual) {
            unchanged(prior?, result)?;
        }
    } else {
        exact(actual.is_empty())?;
    }
    Ok(())
}

fn resulting(
    s: Subject<'_>,
    plan: Capacity<'_>,
    before: Option<&View<'_, Deployment>>,
    data: &Value,
) -> Result<()> {
    let model = plan.model.data()?;
    unchanged(
        model.get(Model::ID)?.required()?,
        data.required("model_id")?,
    )?;
    unchanged(
        model.get(Model::NAME)?.required()?,
        data.required("model_name")?,
    )?;
    equal(data.required("node_type_name")?, plan.node_type)?;
    exact(data.required("min_size")?.unsigned()? == u64::from(plan.replicas))?;
    let returned = precision(&View::new(data)?)?;
    if let Some(bits) = plan.quantization_bits {
        exact(returned == Some(bits))?;
    } else if let Some(bits) = returned {
        exact(bits == model.get(Model::PARAMETER_SIZE_BITS)?.required()?)?;
    }
    valid(
        data.required("status")?
            .with_text(|x| !matches!(x, "deleted" | "deleting" | "unknown_status"))?,
    )?;
    if let Some(name) = s.get("name") {
        echo(data.required("name")?, name)?;
    } else if let Some(old) = before {
        unchanged(
            old.get(Deployment::NAME)?.required()?,
            data.required("name")?,
        )?;
    }
    tags(s, before, data)
}

pub(super) fn response(s: Subject<'_>, op: &str, data: &Value) -> Result<()> {
    validate(s, data)?;
    if let Some(id) = s.path("deployment_id") {
        echo(data.required("id")?, id)?;
    }
    if op == GetDeployment::ID {
        return Ok(());
    }
    match (op, review(s.intent)?) {
        (
            api::CreateDeployment::ID,
            Review::Create {
                capacity,
                endpoints,
                ..
            },
        ) => {
            resulting(s, capacity, None, data)?;
            endpoints::created(data, endpoints)
        }
        (
            api::UpdateDeployment::ID,
            Review::Update {
                current: observed,
                capacity,
            },
        ) => {
            let old = current(s, observed, false)?;
            resulting(s, capacity, Some(&old), data)?;
            endpoints::preserved(&old, data, false)
        }
        (api::DeleteDeployment::ID, Review::Delete(observed)) => {
            let old = current(s, observed, true)?;
            valid(
                data.required("status")?
                    .with_text(|x| matches!(x, "deleting" | "deleted"))?,
            )?;
            for (field, key) in [
                (Deployment::NAME, "name"),
                (Deployment::NODE_TYPE_NAME, "node_type_name"),
                (Deployment::MODEL_ID, "model_id"),
                (Deployment::MODEL_NAME, "model_name"),
            ] {
                unchanged(old.get(field)?.required()?, data.required(key)?)?;
            }
            endpoints::preserved(&old, data, true)
        }
        _ => Err(ContractError::Intent),
    }
}
