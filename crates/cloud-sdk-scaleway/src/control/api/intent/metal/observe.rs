use super::*;
use crate::workflow::TaskState;
use cloud_sdk::async_resource::AsyncResourceStatus as Status;

/// Specific condition being observed by a caller-controlled bounded waiter.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MetalGoal<'a> {
    /// Server has reached the ready state.
    Ready,
    /// Server is stopped, not deallocated.
    Stopped,
    /// Exact OS installation is completed and the server is ready.
    Installed {
        /// Independently selected operating system.
        os_id: &'a str,
        /// Independently selected host.
        hostname: &'a str,
    },
}

impl View<'_, bm::Server> {
    /// Observe one server for a bounded `TaskWaiter`. This never dispatches.
    /// A ready server alone does not establish completion of a particular
    /// reinstall: verify the transition independently when repeating an OS.
    pub fn metal_state(&self, goal: MetalGoal<'_>) -> Result<TaskState> {
        let state =
            self.get(bm::Server::STATUS)?
                .required()?
                .inspect(|s| match s {
                    "error" | "out_of_stock" => TaskState::Known(Status::Failed),
                    "delivering" | "starting" | "stopping" | "ordered" | "migrating"
                    | "resetting" => TaskState::Known(Status::Running),
                    "ready" if goal != MetalGoal::Stopped => TaskState::Known(Status::Succeeded),
                    "stopped" if goal == MetalGoal::Stopped => TaskState::Known(Status::Succeeded),
                    _ => TaskState::Unknown,
                })?;
        let MetalGoal::Installed {
            os_id,
            hostname: host,
        } = goal
        else {
            return Ok(state);
        };
        if matches!(state, TaskState::Unknown | TaskState::Known(Status::Failed)) {
            return Ok(state);
        }
        let Presence::Value(install) = self.get(bm::Server::INSTALL)? else {
            return Ok(TaskState::Unknown);
        };
        let Presence::Value(status) = install.get(bm::ServerInstall::STATUS)? else {
            return Ok(TaskState::Unknown);
        };
        if !install
            .get(bm::ServerInstall::OS_ID)?
            .required()?
            .inspect(|s| s == os_id)?
            || !install
                .get(bm::ServerInstall::HOSTNAME)?
                .required()?
                .inspect(|s| s == host)?
        {
            return Err(ContractError::Scope);
        }
        status.inspect(|s| match s {
            "error" => TaskState::Known(Status::Failed),
            "installing" | "to_install" => TaskState::Known(Status::Running),
            "completed" => state,
            _ => TaskState::Unknown,
        })
    }
}

impl<'a> View<'a, bm::BatchCreateServersResponse> {
    /// Look up an explicit installation hostname in a checked batch, never
    /// by position. `None` is unresolved, not a rejection or retry permission.
    pub fn metal_host(&self, host: &str) -> Result<Option<View<'a, bm::Server>>> {
        hostname(host)?;
        let servers = self
            .get(bm::BatchCreateServersResponse::SERVERS)?
            .required()?;
        for server in servers.iter() {
            let server = server?;
            if let Presence::Value(install) = server.get(bm::Server::INSTALL)?
                && let Presence::Value(name) = install.get(bm::ServerInstall::HOSTNAME)?
                && name.inspect(|name| name == host)?
            {
                return Ok(Some(server));
            }
        }
        Ok(None)
    }
}
