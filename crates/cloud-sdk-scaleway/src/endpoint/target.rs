use cloud_sdk::authentication::AuthenticationScope;
use cloud_sdk::buffer::encode_snapshot;
use cloud_sdk::transport::{BoundTransport, RequestQuery, RequestTarget};

use super::{
    CockpitKind, ControlPlane, Destination, EndpointError, GenerativePath, Route, S3Address,
};
use crate::identity::{
    AccountScope, Locality, MessagingArn, ProjectId, ResourceName, valid_messaging_name,
};

/// An independent request target paired with the exact selected destination.
///
/// This checks routing invariants, not operation support, IAM, body fields,
/// cost, replay policy, or mutation intent. It is not an execution permit.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BoundTarget<'a> {
    destination: Destination<'a>,
    target: RequestTarget<'a>,
}

impl<'a> BoundTarget<'a> {
    /// Returns the checked destination.
    #[must_use]
    pub const fn destination(self) -> Destination<'a> {
        self.destination
    }

    /// Returns the original, unmodified neutral target.
    #[must_use]
    pub const fn target(self) -> RequestTarget<'a> {
        self.target
    }

    /// Validates the actual transport and independently bound credential
    /// before the operation asks for any secret or signing material.
    pub fn verify(
        self,
        transport: &(impl BoundTransport + ?Sized),
        credential: AuthenticationScope<'_>,
        scratch: &mut [u8],
    ) -> Result<(), EndpointError> {
        self.destination
            .authentication(scratch)?
            .verify(transport, credential)
    }
}

impl<'a> Destination<'a> {
    /// Checks the scope of a queue, topic or subscription ARN. The operation
    /// must still compare the specific resource to its independent expectation.
    pub fn verify_messaging_scope(self, arn: MessagingArn<'_>) -> Result<(), EndpointError> {
        if self.service() != arn.service() || self.locality() != Locality::Regional(arn.region()) {
            return Err(EndpointError::RouteMismatch);
        }
        if self.account.project() != Some(arn.project()) {
            return Err(EndpointError::AccountMismatch);
        }
        Ok(())
    }

    /// Builds the independent expected Queues URL path for comparison with
    /// a returned QueueUrl. The host still comes only from this destination.
    pub fn queue_target(
        self,
        name: ResourceName<'_>,
        output: &'a mut [u8],
    ) -> Result<BoundTarget<'a>, EndpointError> {
        if !matches!(self.route, Route::Sqs(_)) || !valid_messaging_name(name.as_str()) {
            return Err(EndpointError::RouteMismatch);
        }
        let project = self
            .account
            .project()
            .ok_or(EndpointError::AccountMismatch)?;
        let len = encode_snapshot(
            (project, name),
            output,
            EndpointError::Capacity,
            |(project, name), writer| {
                writer.string("/project-")?;
                writer.string(project.as_str())?;
                writer.byte(b'/')?;
                writer.string(name.as_str())
            },
        )?;
        let path = super::written(output, len)?;
        self.bind(RequestTarget::new(path).map_err(EndpointError::InvalidTarget)?)
    }

    /// Checks the origin-form request against this route. Never use a
    /// response URL to supply the independent expected target.
    pub fn bind(self, target: RequestTarget<'a>) -> Result<BoundTarget<'a>, EndpointError> {
        let path = target.path().as_str();
        let project = self.account.project().map(ProjectId::as_str);
        match target.query() {
            RequestQuery::Absent => {}
            RequestQuery::Canonical(query) => check_account_query(query, self.account)?,
            RequestQuery::Form(_) | RequestQuery::ProviderLink(_) => {
                return Err(EndpointError::RouteMismatch);
            }
        }
        let admitted = match self.route {
            Route::Control(route) => control(route, self.account, path)?,
            Route::S3(_, S3Address::Regional) => path == "/",
            Route::S3(_, S3Address::Path(bucket)) => {
                path.split('/').nth(1) == Some(bucket.as_str())
            }
            Route::S3(_, S3Address::VirtualHosted(_)) => true,
            Route::Sqs(_) => queue(path, project)?,
            Route::Sns(_) => path == "/",
            Route::Registry(_, namespace) => {
                path == "/v2/"
                    || path
                        .strip_prefix("/v2/")
                        .is_some_and(|tail| tail.split('/').next() == Some(namespace.as_str()))
            }
            Route::Cockpit(_, kind, _) => cockpit(kind, path),
            Route::Generative(mode) => generative(mode, project, path)?,
        };
        if !admitted {
            return Err(EndpointError::RouteMismatch);
        }
        Ok(BoundTarget {
            destination: self,
            target,
        })
    }
}

fn control(
    route: ControlPlane,
    account: AccountScope<'_>,
    path: &str,
) -> Result<bool, EndpointError> {
    let mut parts = path.split('/').skip(1);
    let service = route.service().as_str();
    if parts.next() != Some(service) || parts.next() != Some(route.version().as_str()) {
        return Ok(false);
    }
    let locality_ok = match route.locality() {
        Locality::Global => true,
        Locality::Regional(region) => {
            parts.next() == Some("regions") && parts.next() == Some(region.as_str())
        }
        Locality::Zonal(zone) => {
            parts.next() == Some("zones") && parts.next() == Some(zone.as_str())
        }
    };
    let Some(collection) = parts.next() else {
        return Ok(false);
    };
    let child = parts.next();
    if !locality_ok
        || !route.admits_collection(collection, child.is_some())
        || ResourceName::new(collection).is_err()
    {
        return Ok(false);
    }
    if let Some(id) = child {
        match (service, collection) {
            ("account", "projects")
            | ("edge-services", "billing" | "current-plan")
            | ("transactional-email", "project")
                if account.project().map(ProjectId::as_str) != Some(id) =>
            {
                return Err(EndpointError::AccountMismatch);
            }
            ("iam" | "partner", "organizations")
                if account.organization().map(|org| org.as_str()) != Some(id) =>
            {
                return Err(EndpointError::AccountMismatch);
            }
            _ => {}
        }
    }
    Ok(true)
}

fn check_account_query(
    query: cloud_sdk::transport::CanonicalQuery<'_>,
    account: AccountScope<'_>,
) -> Result<(), EndpointError> {
    let mut project = account.project().map(ProjectId::as_str);
    let mut organization = account.organization().map(|org| org.as_str());
    for pair in query.pairs() {
        let expected = match pair.key() {
            "project_id" | "project" => project.take(),
            "organization_id" | "organization" => organization.take(),
            _ => continue,
        };
        if expected.is_none() || expected != pair.value() {
            return Err(EndpointError::AccountMismatch);
        }
    }
    Ok(())
}

fn queue(path: &str, project: Option<&str>) -> Result<bool, EndpointError> {
    if path == "/" {
        return Ok(true);
    }
    let mut parts = path.split('/').skip(1);
    let owner = parts.next().and_then(|part| part.strip_prefix("project-"));
    if owner.is_none() || owner != project {
        return Err(EndpointError::AccountMismatch);
    }
    let Some(name) = parts.next() else {
        return Ok(false);
    };
    Ok(parts.next().is_none() && valid_messaging_name(name))
}

fn generative(
    mode: GenerativePath,
    project: Option<&str>,
    path: &str,
) -> Result<bool, EndpointError> {
    let path = match mode {
        GenerativePath::Project => {
            let Some(path) = project.and_then(|id| path.strip_prefix('/')?.strip_prefix(id)) else {
                return Err(EndpointError::AccountMismatch);
            };
            path
        }
        GenerativePath::DefaultProject => path,
    };
    Ok(match path {
        "/v1/models" => mode == GenerativePath::DefaultProject,
        "/v1/responses"
        | "/v1/chat/completions"
        | "/v1/audio/transcriptions"
        | "/v1/embeddings"
        | "/v1/rerank"
        | "/v1/batches" => true,
        _ => path.strip_prefix("/v1/batches/").is_some_and(|tail| {
            let id = tail.strip_suffix("/cancel").unwrap_or(tail);
            ResourceName::new(id).is_ok()
        }),
    })
}

fn cockpit(kind: CockpitKind, path: &str) -> bool {
    let child = |prefix| {
        path.strip_prefix(prefix)
            .is_some_and(|tail| !tail.is_empty())
    };
    match kind {
        CockpitKind::Metrics => {
            matches!(
                path,
                "/api/v1/push" | "/otlp/v1/metrics" | "/federate" | "/prometheus/config/v1/rules"
            ) || child("/prometheus/config/v1/rules/")
                || child("/prometheus/api/v1/label/")
                || matches!(
                    path.strip_prefix("/prometheus/api/v1/"),
                    Some(
                        "query"
                            | "query_range"
                            | "query_exemplars"
                            | "series"
                            | "labels"
                            | "metadata"
                            | "read"
                            | "status/buildinfo"
                            | "rules"
                            | "alerts"
                    )
                )
        }
        CockpitKind::Logs => {
            matches!(
                path,
                "/otlp/v1/logs"
                    | "/api/prom/rules"
                    | "/prometheus/api/v1/rules"
                    | "/prometheus/api/v1/alerts"
            ) || child("/loki/api/v1/label/")
                || child("/loki/api/v1/rules/")
                || child("/api/prom/rules/")
                || matches!(
                    path.strip_prefix("/loki/api/v1/"),
                    Some(
                        "push"
                            | "query"
                            | "query_range"
                            | "labels"
                            | "label"
                            | "tail"
                            | "series"
                            | "rules"
                    )
                )
        }
        CockpitKind::Traces => {
            matches!(
                path,
                "/otlp/v1/traces"
                    | "/jaeger"
                    | "/zipkin"
                    | "/api/echo"
                    | "/api/search"
                    | "/api/search/tags"
                    | "/api/v2/search/tags"
            ) || child("/api/traces/")
                || ["/api/search/tag/", "/api/v2/search/tag/"]
                    .iter()
                    .any(|prefix| {
                        path.strip_prefix(prefix)
                            .and_then(|tail| tail.strip_suffix("/values"))
                            .is_some_and(|name| !name.is_empty() && !name.contains('/'))
                    })
        }
        CockpitKind::AlertManager => path == "/api/v1/alerts" || child("/alertmanager/"),
    }
}
