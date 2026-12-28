use super::*;
use crate::workflow::{
    OperationPolicy, TaskKey, TaskObservation, TaskState, WorkflowKey, WorkflowScope,
};
use cloud_sdk::async_resource::{AsyncResourceId, AsyncResourceStatus, AsyncResourceText};
use cloud_sdk::authentication::ScopeValue;
use cloud_sdk::operation::{
    CostIntent, OperationImpact, OperationMetadata, RequestIdPolicy, RequestSemantics,
    RetryEligibility,
};
use schema::Source;

impl<'a> ComputeIntent<'a> {
    /// Build a local convergence watch for a reviewed GetGroup selection.
    /// Use a fresh selection identity per invocation, template and spending bound.
    /// A watch is not authorization for a mutation or a remote task identifier.
    pub fn group_task(&self, selection: ScopeValue<'a>) -> Result<TaskKey<'a>> {
        let Some((GetGroup::ID, account, zone)) = self.binding else {
            return Err(ContractError::Intent);
        };
        let [group] = self.path else {
            return Err(ContractError::Intent);
        };
        available(zone)?;
        id(group)?;
        let (template, ceiling) = self.capacity.ok_or(ContractError::Intent)?;
        id(template)?;
        if ceiling == 0 || account.project().is_none() {
            return Err(ContractError::Intent);
        }
        let spec = &GetGroup::SPEC;
        let destination = Destination::control(spec.route(Locality::Zonal(zone))?, account)
            .map_err(|_| ContractError::Route)?;
        let scope =
            WorkflowScope::from_destination(destination).map_err(|_| ContractError::Scope)?;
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
            AsyncResourceId::new(group).map_err(|_| ContractError::Value)?,
            AsyncResourceText::new(GetGroup::ID).map_err(|_| ContractError::Value)?,
        ))
    }

    /// Convert a checked matching GetGroup response into bounded waiter input.
    /// This observes convergence, not proof that a particular refresh was applied.
    /// Respect Retry-After independently before the next request. Cancel the
    /// local waiter on a contract error; no remote cancellation is implied.
    pub fn group_observation(
        &self,
        selection: ScopeValue<'a>,
        reply: &ControlResponse<GetGroup>,
    ) -> Result<TaskObservation<'a>> {
        let key = self.group_task(selection)?;
        let (_, account, zone) = self.binding.ok_or(ContractError::Intent)?;
        let project = account.project().ok_or(ContractError::Scope)?;
        let (template, ceiling) = self.capacity.ok_or(ContractError::Intent)?;
        let group = reply.data()?;
        same_group(
            &group,
            project.as_str(),
            zone,
            self.path.first().ok_or(ContractError::Intent)?,
        )?;
        same(group.get(Group::TEMPLATE_ID)?, template)?;
        let current = group.get(Group::CURRENT_SIZE)?.required()?;
        let target = group.get(Group::TARGET_SIZE)?.required()?;
        let policy = group.get(Group::SCALING_POLICY)?.required()?;
        let max = policy.get(Policy::MAXIMUM_SIZE)?.required()?;
        if current.max(target).max(max) > ceiling {
            return Err(ContractError::Limit);
        }
        let healthy =
            matches!(group.get(Group::OPEN_ALERTS)?, Presence::Value(list) if list.is_empty());
        let state = group
            .get(Group::STATUS)?
            .required()?
            .inspect(|status| match status {
                "active" if healthy && current == target => {
                    TaskState::Known(AsyncResourceStatus::Succeeded)
                }
                "active" if !healthy => TaskState::Known(AsyncResourceStatus::WaitingForInput),
                "active" | "scaling_in" | "scaling_out" | "refreshing" | "healing" => {
                    TaskState::Known(AsyncResourceStatus::Running)
                }
                "scaling_failure" | "deleting" => TaskState::Known(AsyncResourceStatus::Failed),
                _ => TaskState::Unknown,
            })?;
        TaskObservation::new(key, state, &[]).map_err(|_| ContractError::Value)
    }
}
