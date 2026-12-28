use super::*;
use source::Parent;

pub(super) fn apply(
    s: Subject<'_>,
    parent: Parent<'_>,
    job: &ControlResponse<v1::GetMaintenance>,
) -> Result<()> {
    let v = job.data()?;
    observed(
        v.get(v1::Maintenance::ID)?.required()?,
        field(s, "maintenance_id")?.text()?,
    )?;
    parent
        .id
        .inspect(|id| observed(v.get(v1::Maintenance::INSTANCE_ID)?.required()?, id))??;
    consent(
        v.get(v1::Maintenance::STATUS)?
            .required()?
            .inspect(|v| v == "planned")?,
    )?;
    consent(!matches!(
        v.get(v1::Maintenance::APPLIED_AT)?,
        Presence::Value(_)
    ))
}

fn validate(s: Subject<'_>, data: &Value) -> Result<()> {
    identifier(s, data, "maintenances")?;
    check_account(s.account(), data)?;
    data.required("status")?.with_text(label)??;
    if let (Some(a), Some(b)) = (when(data, "starts_at")?, when(data, "stops_at")?) {
        valid(a < b)?;
    }
    let workflow = data.required("workflow")?;
    for (arm, field) in [
        ("engine_upgrade", "new_version_id"),
        ("service_update", "service_name"),
        ("infrastructure_update", "kubernetes_version_name"),
    ] {
        if let Some(item) = present(workflow, arm)? {
            return item.required(field)?.with_text(label)?;
        }
    }
    Err(ContractError::Combination)
}

pub(super) fn child(s: Subject<'_>, data: &Value, id: &Value) -> Result<()> {
    validate(s, data)?;
    scoped(same_text(id, data.required("instance_id")?)?)
}

pub(super) fn check(s: Subject<'_>, data: &Value) -> Result<()> {
    validate(s, data)?;
    if let Some(id) = s.get("maintenance_id") {
        echo(data.required("id")?, id)?;
    }
    let review = approval(s.intent)?;
    bind(
        data.required("instance_id")?,
        source::parent(s, Track::Stable, review)?.id,
    )?;
    if let Some(Change::ApplyMaintenance(job)) = review.effect {
        let expected = job.data()?.get(v1::Maintenance::WORKFLOW)?.required()?;
        let actual = data.required("workflow")?;
        macro_rules! compare {
            ($key:ident,$ty:ident,$field:ident) => {
                if let Presence::Value(before) = expected.get(v1::Workflow::$key)? {
                    let field = v1::$ty::$field;
                    let returned = actual
                        .required(v1::Workflow::$key.name())?
                        .required(field.name())?;
                    bind(returned, before.get(field)?.required()?)?;
                }
            };
        }
        compare!(ENGINE_UPGRADE, EngineUpgrade, NEW_VERSION_ID);
        compare!(SERVICE_UPDATE, ServiceUpdate, SERVICE_NAME);
        compare!(
            INFRASTRUCTURE_UPDATE,
            InfrastructureUpdate,
            KUBERNETES_VERSION_NAME
        );
    }
    Ok(())
}
