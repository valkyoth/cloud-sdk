//! Scoped order observation via ListTasks, never a polling URL.
use super::*;
use crate::control::domain::v2beta1::registrar::{
    ListTasks, ListTasksResponse, OrderResponse, Task,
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
use schema::Source;

pub(super) fn observed(s: Subject<'_>, op: &str, v: &Value) -> Result<()> {
    let transfers = op == "ListInboundTransfers";
    let items = v
        .required(if transfers {
            "inbound_transfers"
        } else {
            "tasks"
        })?
        .array()?;
    for (i, item) in items.iter().enumerate() {
        ownership(s, item, !transfers)?;
        let id = item.required("id")?;
        checked(id, uuid)?;
        unique(prior(items, i)?, item, "id")?;
        checked(item.required("status")?, label)?;
        if let Some(domain) = present(item, "domain")? {
            checked(domain, names::domain)?;
        }
        if let Some(wanted) = s.query("domain") {
            echo(item.required("domain")?, wanted)?;
        }
        if let Some(message) = present(item, "message")? {
            limit(message.with_text(str::len)?, 4096)?;
        }
        let (start, end) = if transfers {
            checked(item.required("task_id")?, uuid)?;
            checked(item.required("domain")?, names::domain)?;
            ("created_at", "last_updated_at")
        } else {
            checked(item.required("type")?, label)?;
            zones::srn(item, "tasks", id)?;
            for (query, key) in [("types", "type"), ("statuses", "status")] {
                let value = item.required(key)?;
                if let Some(Part::Array(wanted)) = s.query(query)
                    && !wanted.iter().any(|part| echo(value, part).is_ok())
                {
                    return Err(ContractError::Scope);
                }
            }
            ("started_at", "updated_at")
        };
        if let (Some(a), Some(b)) = (when(item, start)?, when(item, end)?)
            && a > b
        {
            return Err(ContractError::Value);
        }
    }
    Ok(())
}

fn identity(value: Observed<'_>, expected: &str) -> Result<()> {
    if !value.inspect(|text| text == expected)? {
        return Err(ContractError::Scope);
    }
    Ok(())
}

impl View<'_, OrderResponse> {
    /// Compare a caller-retained task identifier with the checked order.
    /// The order is an acknowledgement, not evidence that payment, transfer
    /// or all domain registrations have succeeded.
    pub fn verify_dns_task(&self, id: ResourceId<'_>) -> Result<()> {
        identity(self.get(OrderResponse::TASK_ID)?.required()?, id.as_str())
    }
}

impl<'a> DnsReview<'a> {
    fn task_scope(&self) -> Result<(AccountScope<'a>, &'static str)> {
        let (account, change) = self.binding.ok_or(ContractError::Intent)?;
        consent(self.cost().is_some() && account != AccountScope::Unscoped)?;
        let kind = match (self.operation, change) {
            ("domain/v2beta1/RegistrarApi/BuyDomains", DnsChange::Buy) => "create_domain",
            (
                "domain/v2beta1/RegistrarApi/RenewDomains",
                DnsChange::Renew | DnsChange::LateRenew,
            ) => "renew_domain",
            ("domain/v2beta1/RegistrarApi/TransferInDomain", DnsChange::Transfer) => {
                "transfer_domain"
            }
            ("domain/v2beta1/RegistrarApi/TradeDomain", DnsChange::Trade) => "trade_domain",
            _ => return Err(ContractError::Intent),
        };
        Ok((account, kind))
    }

    /// Build a local waiter for one independently retained, matched order
    /// task. Use a fresh selection per operation, domain set and cost.
    pub fn dns_task(&self, id: ResourceId<'a>, selection: ScopeValue<'a>) -> Result<TaskKey<'a>> {
        let (account, kind) = self.task_scope()?;
        let spec = &ListTasks::SPEC;
        let destination = Destination::control(spec.route(Locality::Global)?, account)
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
            AsyncResourceId::new(id.as_str()).map_err(|_| ContractError::Value)?,
            AsyncResourceText::new(kind).map_err(|_| ContractError::Value)?,
        ))
    }

    /// Return None for a page without the task. This never implies absence
    /// or completion. Respect Retry-After independently, bound traversal,
    /// and verify all affected domains and contacts after task success.
    pub fn dns_observation(
        &self,
        id: ResourceId<'a>,
        selection: ScopeValue<'a>,
        page: &ControlResponse<ListTasks>,
    ) -> Result<Option<TaskObservation<'a>>> {
        let key = self.dns_task(id, selection)?;
        let (account, kind) = self.task_scope()?;
        let tasks = page.data()?.get(ListTasksResponse::TASKS)?.required()?;
        for task in tasks.iter() {
            let item = task?;
            if !item
                .get(Task::ID)?
                .required()?
                .inspect(|text| text == id.as_str())?
            {
                continue;
            }
            identity(item.get(Task::TYPE_)?.required()?, kind)?;
            if let Some(org) = account.organization() {
                identity(item.get(Task::ORGANIZATION_ID)?.required()?, org.as_str())?;
            }
            if let Some(project) = account.project() {
                identity(item.get(Task::PROJECT_ID)?.required()?, project.as_str())?;
            }
            if let Presence::Value(name) = item.get(Task::DOMAIN)?
                && !name.inspect(|text| self.offers.iter().any(|offer| offer.domain == text))?
            {
                return Err(ContractError::Scope);
            }
            let state = item
                .get(Task::STATUS)?
                .required()?
                .inspect(|status| match status {
                    "new" | "pending" => TaskState::Known(AsyncResourceStatus::Running),
                    "waiting_payment" => TaskState::Known(AsyncResourceStatus::WaitingForInput),
                    "success" => TaskState::Known(AsyncResourceStatus::Succeeded),
                    "error" => TaskState::Known(AsyncResourceStatus::Failed),
                    _ => TaskState::Unknown,
                })?;
            return Ok(Some(
                TaskObservation::new(key, state, &[]).map_err(|_| ContractError::Value)?,
            ));
        }
        Ok(None)
    }
}
