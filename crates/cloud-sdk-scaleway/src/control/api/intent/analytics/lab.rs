//! Clusters for Apache Spark on Data Lab v1beta1. No Spark job or notebook session API.
use super::*;
use crate::control::datalab::v1beta1::api::Datalab;

mod catalog;
mod locations;
pub use catalog::ReferenceStatus;

/// Cluster lifecycle. Unknown and changing states do not authorize mutation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum State {
    /// Serving workloads.
    Ready,
    /// Provisioning or reconfiguring.
    Pending,
    /// Deletion requested.
    Deleting,
    /// Service reports removal.
    Deleted,
    /// Service lock.
    Locked,
    /// Failed; reconcile independently.
    Failed,
    /// No known status.
    Unknown,
}
fn state(raw: &str) -> State {
    match raw {
        "ready" => State::Ready,
        "creating" | "updating" => State::Pending,
        "deleting" => State::Deleting,
        "deleted" => State::Deleted,
        "locked" => State::Locked,
        "error" => State::Failed,
        _ => State::Unknown,
    }
}
impl View<'_, Datalab> {
    /// Observe the service's reported cluster state. Does not open a session.
    pub fn cluster_state(&self) -> Result<State> {
        self.get(Datalab::STATUS)?.required()?.inspect(state)
    }
}

/// Exact independent decision on a regional, potentially recurring compute and storage cost.
#[derive(Clone, Copy)]
pub struct Cluster<'a> {
    /// Cluster name.
    pub name: &'a str,
    /// Current supported Apache Spark version.
    pub spark: &'a str,
    /// Node offering for the main node.
    pub main: &'a str,
    /// Node offering for the worker group.
    pub worker: &'a str,
    /// Number of workers, excluding the main node.
    pub workers: u32,
    /// Persistent sbs_5k storage in bytes.
    pub storage: u64,
    /// Explicit notebook exposure.
    pub notebook: bool,
    /// Private network verified in the reviewed region and project.
    pub network: ResourceId<'a>,
}

/// Identity and state previously observed for this exact cluster.
#[derive(Clone, Copy)]
pub struct Existing<'a> {
    /// Cluster ID.
    pub id: ResourceId<'a>,
    /// Current private network.
    pub network: ResourceId<'a>,
    /// Checked worker count before modification.
    pub workers: u32,
    /// Last checked cluster state.
    pub state: State,
}

/// A single cluster change.
#[derive(Clone, Copy)]
#[non_exhaustive]
pub enum Action<'a> {
    /// Provision with exact node and volume choices.
    Create(&'a Cluster<'a>),
    /// Change metadata and optionally the worker count.
    Update(Existing<'a>, Option<u32>),
    /// Remove cluster after checking active jobs and protecting persistent data.
    Delete(Existing<'a>),
}

fn choice(s: Subject<'_>) -> Result<Action<'_>> {
    match reviewed(s)? {
        Change::Lab(review) => Ok(review),
        _ => Err(ContractError::Intent),
    }
}
fn workers(count: u32) -> Result<()> {
    valid((1..=256).contains(&count))
}
fn storage(size: u64) -> Result<()> {
    valid((1_000_000_000..=64_000_000_000_000).contains(&size))
}
fn token(name: &str) -> Result<()> {
    label(name)?;
    valid(
        !name.contains(' ')
            && name
                .as_bytes()
                .first()
                .is_some_and(u8::is_ascii_alphanumeric),
    )
}
pub(super) fn request(s: Subject<'_>, op: &str) -> Result<()> {
    match op {
        "ListDatalabs"
        | "GetDatalab"
        | "ListClusterVersions"
        | "ListNotebookVersions"
        | "ListNodeTypes" => return Ok(()),
        "CreateDatalab" | "UpdateDatalab" | "DeleteDatalab" => {}
        _ => return Err(ContractError::Route),
    }
    match (op, choice(s)?) {
        ("CreateDatalab", Action::Create(config)) => {
            let main = nested(s, "main")?;
            let worker = nested(s, "worker")?;
            let volume = nested(s, "total_storage")?;
            target(s, "private_network_id", config.network)?;
            confirm(
                required(s, "name")? == config.name
                    && required(s, "spark_version")? == config.spark
                    && flag(s, "has_notebook")? == Some(config.notebook)
                    && required(main, "node_type")? == config.main
                    && required(worker, "node_type")? == config.worker
                    && number(worker, "node_count")? == Some(config.workers),
            )?;
            for kind in [config.main, config.worker, config.spark] {
                token(kind)?;
            }
            workers(config.workers)?;
            valid(required(volume, "type")? == "sbs_5k")?;
            let size = volume
                .get("size")
                .ok_or(ContractError::Missing)?
                .integer()?;
            confirm(size == i128::from(config.storage))?;
            storage(config.storage)
        }
        ("UpdateDatalab", Action::Update(item, count)) => {
            target(s, "datalab_id", item.id)?;
            confirm(item.state == State::Ready && number(s, "node_count")? == count)?;
            workers(item.workers)?;
            if let Some(count) = count {
                workers(count)?;
            }
            Ok(())
        }
        ("DeleteDatalab", Action::Delete(item)) => {
            target(s, "datalab_id", item.id)?;
            confirm(matches!(item.state, State::Ready | State::Failed))
        }
        _ => Err(ContractError::Intent),
    }
}

fn volume(row: &Value) -> Result<u64> {
    equal(row.required("type")?, "sbs_5k")?;
    let size = validation::unsigned(row.required("size")?)?;
    storage(size)?;
    Ok(size)
}

fn cluster(s: Subject<'_>, data: &Value, review: Option<Action<'_>>) -> Result<()> {
    response::entity(s, data, "datalabs", "datalab_id")?;
    response::project(s, data)?;
    response::named(s, data)?;
    response::tags(s, data)?;
    data.required("status")?.with_text(|v| text(v, 64))??;
    let network = data.required("private_network_id")?;
    network.with_text(id)??;
    data.required("spark_version")?.with_text(token)??;
    let main = data.required("main")?;
    let worker = data.required("worker")?;
    for role in [main, worker] {
        response::protected(role)?;
        role.required("node_type")?.with_text(token)??;
        if let Some(root) = response::present(role, "root_volume")? {
            volume(root)?;
        }
    }
    let count = response::number(worker, "node_count")?;
    workers(count)?;
    let bytes = volume(data.required("total_storage")?)?;
    let notebook = data.required("has_notebook")?.boolean()?;
    locations::check(data, main, notebook)?;
    match review {
        Some(Action::Create(config)) => {
            equal(network, config.network.as_str())?;
            equal(main.required("node_type")?, config.main)?;
            equal(worker.required("node_type")?, config.worker)?;
            equal(data.required("spark_version")?, config.spark)?;
            scope(notebook == config.notebook && count == config.workers && bytes == config.storage)
        }
        Some(Action::Update(item, wanted)) => {
            equal(network, item.network.as_str())?;
            scope(count == wanted.unwrap_or(item.workers))
        }
        Some(Action::Delete(item)) => equal(network, item.network.as_str()),
        None => Ok(()),
    }
}

pub(super) fn response(s: Subject<'_>, op: &str, data: &Value) -> Result<()> {
    match op {
        "GetDatalab" => cluster(s, data, None),
        "CreateDatalab" | "UpdateDatalab" | "DeleteDatalab" => cluster(s, data, Some(choice(s)?)),
        "ListDatalabs" => response::page(data, "datalabs", "id", |item| cluster(s, item, None)),
        "ListClusterVersions" => catalog::versions(s, data, "clusters", "cluster-versions"),
        "ListNotebookVersions" => catalog::versions(s, data, "notebooks", "notebook-versions"),
        "ListNodeTypes" => {
            response::page(data, "node_types", "name", |item| catalog::node(s, item))
        }
        _ => Err(ContractError::Route),
    }
}
