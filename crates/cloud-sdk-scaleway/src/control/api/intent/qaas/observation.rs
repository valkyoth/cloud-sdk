//! Local, identity-bound observations for explicit GETs. No waiter can
//! perform a request or replay a submission on its own.
use super::*;
use crate::control::qaas::v1alpha1::api::{
    Booking, GetBooking, GetJob, GetProcess, GetSession, Job, Process, Session,
};
use crate::workflow::{
    OperationPolicy, TaskKey, TaskObservation, TaskState, WorkflowKey, WorkflowScope,
};
use cloud_sdk::async_resource::{
    AsyncResourceId, AsyncResourceStatus as Status, AsyncResourceText,
};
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

fn key<'a, O: Operation>(
    id: &'a str,
    account: AccountScope<'a>,
    selection: ScopeValue<'a>,
) -> Result<TaskKey<'a>> {
    uuid(id)?;
    if account.project().is_none() {
        return Err(ContractError::Scope);
    }
    let spec = &O::SPEC;
    let destination = Destination::control(spec.route(Locality::Global)?, account)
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

fn identity(value: Observed<'_>, expected: &str) -> Result<()> {
    if !value.inspect(|id| id == expected)? {
        return Err(ContractError::Scope);
    }
    Ok(())
}

fn state(kind: &str, value: &str) -> TaskState {
    TaskState::Known(match (kind, value) {
        ("job" | "process", "completed") | ("booking", "validated") | ("session", "running") => {
            Status::Succeeded
        }
        ("job" | "booking", "waiting")
        | ("process" | "session", "starting")
        | ("booking", "validating")
        | ("job" | "process", "running")
        | ("job" | "process" | "booking", "cancelling") => Status::Running,
        ("session", "stopped" | "stopping") | ("job" | "process" | "booking", "error") => {
            Status::Failed
        }
        ("job" | "process" | "booking", "cancelled") => return TaskState::Cancelled,
        _ => return TaskState::Unknown,
    })
}

macro_rules! watch {
    ($get:ident,$model:ident,$field:literal,$kind:literal,
        |$data:ident,$account:ident $(,$arg:ident)*| $verify:block)=>{
        impl<'a> Record<'a,$get>{
            /// Local task key for this exact GET, not a provider task ID.
            /// Use a fresh selection per parent, attempt and cost approval.
            pub fn qaas_task(&self,account:AccountScope<'a>,selection:ScopeValue<'a>)->Result<TaskKey<'a>>{
                key::<$get>(resource(self,$field)?,account,selection)
            }

            /// Observe the same project and resource after a fresh checked GET.
            /// Verify ownership independently where the service omits scope.
            /// A session watch reports readiness, not termination; a booking
            /// watch reports validation, not delivery. No result or link is used.
            pub fn qaas_observation(&self,$account:AccountScope<'a>,selection:ScopeValue<'a>,
                reply:&ControlResponse<$get>,$($arg:ResourceId<'_>),*)->Result<TaskObservation<'a>>{
                let key=self.qaas_task($account,selection)?;
                let $data=reply.data()?;
                identity($data.get($model::ID)?.required()?,resource(self,$field)?)?;
                $verify
                let state=$data.get($model::STATUS)?.required()?.inspect(|s|state($kind,s))?;
                TaskObservation::new(key,state,&[]).map_err(|_|ContractError::Value)
            }
        }
    };
}

watch!(GetJob, Job, "job_id", "job", |data, account, session| {
    identity(data.get(Job::SESSION_ID)?.required()?, session.as_str())?;
});
watch!(
    GetBooking,
    Booking,
    "booking_id",
    "booking",
    |data, account| {}
);
watch!(
    GetSession,
    Session,
    "session_id",
    "session",
    |data, account, platform| {
        identity(
            data.get(Session::PROJECT_ID)?.required()?,
            account.project().ok_or(ContractError::Scope)?.as_str(),
        )?;
        identity(
            data.get(Session::PLATFORM_ID)?.required()?,
            platform.as_str(),
        )?;
    }
);
watch!(
    GetProcess,
    Process,
    "process_id",
    "process",
    |data, account, application, platform| {
        identity(
            data.get(Process::PROJECT_ID)?.required()?,
            account.project().ok_or(ContractError::Scope)?.as_str(),
        )?;
        identity(
            data.get(Process::PLATFORM_ID)?.required()?,
            platform.as_str(),
        )?;
        identity(
            data.get(Process::APPLICATION_ID)?.required()?,
            application.as_str(),
        )?;
    }
);
