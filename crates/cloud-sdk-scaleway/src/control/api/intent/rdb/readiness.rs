//! A local "is this resource ready?" watch. RDB does not issue a mutation
//! task ID. Never turn a source backup's readiness into a restore result.
use super::*;
use crate::control::rdb::v1::api::{
    DatabaseBackup, GetDatabaseBackup, GetInstance, GetInstanceLog, GetReadReplica, GetSnapshot,
    Instance, InstanceLog, ReadReplica, Snapshot,
};
use crate::workflow::{
    OperationPolicy, TaskKey, TaskObservation, TaskState, WorkflowKey, WorkflowScope,
};
use cloud_sdk::async_resource::{AsyncResourceId, AsyncResourceStatus, AsyncResourceText};
use cloud_sdk::authentication::ScopeValue;
use cloud_sdk::operation::{
    CostIntent, OperationImpact, OperationMetadata, RequestIdPolicy, RequestSemantics,
    RetryEligibility,
};

fn resource<'a, O: Operation>(record: &Record<'a, O>, field: &str) -> Result<&'a str> {
    input::find(&record.values, Location::Path, field)
        .ok_or(ContractError::Missing)?
        .text()
}

fn task<'a, O: Operation>(
    id: &'a str,
    account: AccountScope<'a>,
    region: Region,
    selection: ScopeValue<'a>,
) -> Result<TaskKey<'a>> {
    uuid(id)?;
    if account == AccountScope::Unscoped {
        return Err(ContractError::Scope);
    }
    let spec = &O::SPEC;
    read(spec, operation(spec)?)?;
    let destination = Destination::control(spec.route(Locality::Regional(region))?, account)
        .map_err(|_| ContractError::Route)?;
    let scope = WorkflowScope::from_destination(destination).map_err(|_| ContractError::Scope)?;
    let metadata = OperationMetadata::new(
        OperationImpact::ReadOnly,
        RequestSemantics::Safe,
        RetryEligibility::Never,
        CostIntent::NoKnownCost,
        RequestIdPolicy::Protected,
    )
    .map_err(|_| ContractError::Route)?;
    let policy = OperationPolicy::new(spec.service, spec.operation, spec.method, metadata);
    Ok(TaskKey::new(
        WorkflowKey::new(policy, scope, selection),
        AsyncResourceId::new(id).map_err(|_| ContractError::Value)?,
        AsyncResourceText::new(O::ID).map_err(|_| ContractError::Value)?,
    ))
}

fn matches(value: Observed<'_>, expected: &str) -> Result<()> {
    if !value.inspect(|text| text == expected)? {
        return Err(ContractError::Scope);
    }
    Ok(())
}

fn state(status: &str, running: &[&str]) -> TaskState {
    TaskState::Known(match status {
        "ready" => AsyncResourceStatus::Succeeded,
        "error" | "deleting" => AsyncResourceStatus::Failed,
        "disk_full" | "locked" => AsyncResourceStatus::WaitingForInput,
        text if running.contains(&text) => AsyncResourceStatus::Running,
        _ => return TaskState::Unknown,
    })
}

macro_rules! readiness {
    ($get:ident, $model:ident, $path:literal, $running:expr,
        |$data:ident,$account:ident $(,$arg:ident:$ty:ty)*| $verify:block) => {
        impl<'a> Record<'a,$get> {
            /// Create a local readiness key for this GET. Use a fresh selection
            /// per attempt, parent, target and cost decision. This is not a
            /// remote task ID, a polling request or a retry authorization.
            pub fn rdb_task(&self, account:AccountScope<'a>, region:Region, selection:ScopeValue<'a>)->Result<TaskKey<'a>>{
                task::<$get>(resource(self,$path)?,account,region,selection)
            }

            /// Observe the same regional resource on a fresh GET. Carry the
            /// original account, selection and independently verified ownership.
            /// Respect Retry-After separately. Only readiness is observed, not
            /// execution, data integrity, deletion or a usable download.
            pub fn rdb_observation(&self,$account:AccountScope<'a>,region:Region,selection:ScopeValue<'a>,
                reply:&ControlResponse<$get>,$($arg:$ty),*)->Result<TaskObservation<'a>>{
                let key=self.rdb_task($account,region,selection)?;
                let $data=reply.data()?;
                matches($data.get($model::ID)?.required()?,resource(self,$path)?)?;
                matches($data.get($model::REGION)?.required()?,region.as_str())?;
                $verify
                let state=$data.get($model::STATUS)?.required()?.inspect(|status|state(status,$running))?;
                TaskObservation::new(key,state,&[]).map_err(|_|ContractError::Value)
            }
        }
    };
}

readiness!(
    GetInstance,
    Instance,
    "instance_id",
    &[
        "provisioning",
        "configuring",
        "autohealing",
        "initializing",
        "backuping",
        "snapshotting",
        "restarting"
    ],
    |data, account| {
        if let Some(org) = account.organization() {
            matches(
                data.get(Instance::ORGANIZATION_ID)?.required()?,
                org.as_str(),
            )?;
        }
        if let Some(project) = account.project() {
            matches(
                data.get(Instance::PROJECT_ID)?.required()?,
                project.as_str(),
            )?;
        }
    }
);
readiness!(
    GetReadReplica,
    ReadReplica,
    "read_replica_id",
    &["provisioning", "initializing", "configuring", "promoting"],
    |data, account, primary: ResourceId<'_>| {
        matches(
            data.get(ReadReplica::INSTANCE_ID)?.required()?,
            primary.as_str(),
        )?;
    }
);
readiness!(
    GetDatabaseBackup,
    DatabaseBackup,
    "database_backup_id",
    &["creating", "restoring", "exporting"],
    |data, account, source: ResourceId<'_>, database: &str| {
        matches(
            data.get(DatabaseBackup::INSTANCE_ID)?.required()?,
            source.as_str(),
        )?;
        matches(
            data.get(DatabaseBackup::DATABASE_NAME)?.required()?,
            database,
        )?;
    }
);
readiness!(
    GetSnapshot,
    Snapshot,
    "snapshot_id",
    &["creating", "restoring"],
    |data, account, source: ResourceId<'_>| {
        matches(
            data.get(Snapshot::INSTANCE_ID)?.required()?,
            source.as_str(),
        )?;
    }
);
readiness!(
    GetInstanceLog,
    InstanceLog,
    "instance_log_id",
    &["creating"],
    |data, account| {}
);
