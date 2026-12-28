use super::*;
use crate::credentials::{Credentials, MAX_TOKEN_BYTES, ProductToken};
use crate::endpoint::ReturnedUrl;
use cloud_sdk::authentication::{CredentialLifetime, CredentialTimestamp};
use cloud_sdk_sanitization::SecretBoxBytes;

/// No implied grants. Write-only does not authorize queries or rule edits.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Grant {
    /// Query metrics.
    ReadMetrics,
    /// Ingest metrics.
    WriteMetrics,
    /// Full access to metrics rules.
    MetricsRules,
    /// Query logs.
    ReadLogs,
    /// Ingest logs.
    WriteLogs,
    /// Full access to log rules.
    LogsRules,
    /// Query traces.
    ReadTraces,
    /// Ingest traces.
    WriteTraces,
    /// Full access to the project's regional alert manager.
    AlertManager,
}

impl Grant {
    /// Regional v1 wire value for CreateToken or ListTokens.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ReadMetrics => "read_only_metrics",
            Self::WriteMetrics => "write_only_metrics",
            Self::MetricsRules => "full_access_metrics_rules",
            Self::ReadLogs => "read_only_logs",
            Self::WriteLogs => "write_only_logs",
            Self::LogsRules => "full_access_logs_rules",
            Self::ReadTraces => "read_only_traces",
            Self::WriteTraces => "write_only_traces",
            Self::AlertManager => "full_access_alert_manager",
        }
    }

    /// The one endpoint class to which this grant can apply.
    #[must_use]
    pub const fn kind(self) -> CockpitKind {
        match self {
            Self::ReadMetrics | Self::WriteMetrics | Self::MetricsRules => CockpitKind::Metrics,
            Self::ReadLogs | Self::WriteLogs | Self::LogsRules => CockpitKind::Logs,
            Self::ReadTraces | Self::WriteTraces => CockpitKind::Traces,
            Self::AlertManager => CockpitKind::AlertManager,
        }
    }

    fn known(value: &str) -> bool {
        [
            Self::ReadMetrics,
            Self::WriteMetrics,
            Self::MetricsRules,
            Self::ReadLogs,
            Self::WriteLogs,
            Self::LogsRules,
            Self::ReadTraces,
            Self::WriteTraces,
            Self::AlertManager,
        ]
        .iter()
        .any(|g| g.as_str() == value)
    }
}

fn input<'a>(s: Subject<'a>) -> Result<&'a [Part<'a>]> {
    let grants = items(s, "token_scopes")?;
    text_array(grants, 9, 64)?;
    valid(!grants.is_empty())?;
    for g in grants {
        valid(Grant::known(g.text()?))?;
    }
    Ok(grants)
}

pub(super) fn request(s: Subject<'_>, op: &str, a: Action<'_>) -> Result<()> {
    match (op, a) {
        ("GetToken", Action::GetToken(id)) => bind(s, "token_id", id.as_str()),
        ("ListTokens", Action::Inspect) => {
            if s.get("token_scopes").is_some() {
                input(s)?;
            }
            Ok(())
        }
        ("CreateToken", Action::IssueToken(name, approved)) => {
            bind(s, "name", name)?;
            let requested = input(s)?;
            consent(
                requested.len() == approved.len()
                    && requested
                        .iter()
                        .all(|p| approved.iter().any(|g| p.text() == Ok(g.as_str()))),
            )
        }
        ("DeleteToken", Action::RevokeToken(old)) => {
            observed(old.get(r::Token::PROJECT_ID)?, project(s)?)?;
            observed(old.get(r::Token::REGION)?, region(s)?.as_str())?;
            observed(old.get(r::Token::ID)?, required(s, "token_id")?)
        }
        _ => Err(ContractError::Intent),
    }
}

fn protect(key: &str) -> Result<ProductToken> {
    bound(key.len(), MAX_TOKEN_BYTES)?;
    let bytes = SecretBoxBytes::try_from_slice(key.as_bytes(), MAX_TOKEN_BYTES)
        .map_err(|_| ContractError::Allocation)?;
    ProductToken::from_protected(bytes).map_err(|_| ContractError::Value)
}

pub(super) fn response(s: Subject<'_>, op: &str, v: &Value, a: Action<'_>) -> Result<()> {
    let check = |row: &Value| -> Result<()> {
        scope(s, row)?;
        row.required("project_id")?;
        row.required("region")?;
        let id = row.required("id")?;
        valid(id.with_text(|x| ResourceName::new(x).is_ok())?)?;
        if let Some(expected) = s.path("token_id") {
            echo(id, expected)?;
        }
        check_text(row, "name", 255)?;
        each(row, "scopes", "", 9, |val| {
            valid(val.with_text(Grant::known)?)
        })?;
        let scopes = row.required("scopes")?.array()?;
        if let Action::IssueToken(name, approved) = a {
            equal(row.required("name")?, name)?;
            same(scopes.len() == approved.len())?;
            for actual in scopes {
                same(actual.with_text(|v| approved.iter().any(|g| v == g.as_str()))?)?;
            }
            // Validate against the same C7 profile used during consumption.
            drop(row.required("secret_key")?.with_text(protect)??);
        } else if s.get("token_scopes").is_some() {
            let filter = items(s, "token_scopes")?;
            same(
                scopes
                    .iter()
                    .any(|v| filter.iter().any(|f| echo(v, f).is_ok())),
            )?;
        }
        Ok(())
    };
    match op {
        "GetToken" | "CreateToken" => check(v),
        "ListTokens" => each(v, "tokens", "id", 100, check),
        _ => Err(ContractError::Route),
    }
}

/// Independently selected, verified data-plane audience. No returned host is retained.
#[derive(Clone, Copy)]
pub struct Target<'a> {
    project: ProjectId<'a>,
    region: Region,
    id: ResourceId<'a>,
    grant: Grant,
}

impl<'a> Target<'a> {
    /// Compare a checked source against an independently selected project,
    /// region, UUID and permission. Never write into a provider-managed source.
    pub fn source(
        source: &View<'_, r::DataSource>,
        project: ProjectId<'a>,
        region: Region,
        id: ResourceId<'a>,
        grant: Grant,
    ) -> Result<Self> {
        consent(grant != Grant::AlertManager)?;
        observed(source.get(r::DataSource::PROJECT_ID)?, project.as_str())?;
        observed(source.get(r::DataSource::REGION)?, region.as_str())?;
        observed(source.get(r::DataSource::ID)?, id.as_str())?;
        observed(source.get(r::DataSource::TYPE_)?, grant.kind().label())?;
        if matches!(
            grant,
            Grant::WriteMetrics | Grant::WriteLogs | Grant::WriteTraces
        ) {
            consent(
                source
                    .get(r::DataSource::ORIGIN)?
                    .required()?
                    .inspect(|v| matches!(v, "external" | "custom"))?,
            )?;
        }
        let target = Self {
            project,
            region,
            id,
            grant,
        };
        target.verify(source.get(r::DataSource::URL)?.required()?)?;
        Ok(target)
    }

    /// Compare the enabled manager URL with the independently verified
    /// manager UUID, not the project ID or a source ID.
    pub fn manager(
        manager: &View<'_, r::AlertManager>,
        project: ProjectId<'a>,
        region: Region,
        id: ResourceId<'a>,
    ) -> Result<Self> {
        observed(manager.get(r::AlertManager::PROJECT_ID)?, project.as_str())?;
        observed(manager.get(r::AlertManager::REGION)?, region.as_str())?;
        consent(
            manager
                .get(r::AlertManager::ALERT_MANAGER_ENABLED)?
                .required()?,
        )?;
        let target = Self {
            project,
            region,
            id,
            grant: Grant::AlertManager,
        };
        target.verify(
            manager
                .get(r::AlertManager::ALERT_MANAGER_URL)?
                .required()?,
        )?;
        Ok(target)
    }

    fn verify(self, url: Observed<'_>) -> Result<()> {
        let mut host = [0; 253];
        let dest = self.destination(&mut host)?;
        url.inspect(|v| ReturnedUrl::new(v).and_then(|u| u.verify_base(dest)))?
            .map_err(|_| ContractError::Scope)
    }

    /// Build the same project-only scope used by Cockpit query and ingest clients.
    pub fn destination<'b>(self, host: &'b mut [u8]) -> Result<Destination<'b>>
    where
        'a: 'b,
    {
        same(self.id.as_str() != self.project.as_str())?;
        Destination::cockpit(self.project, self.region, self.grant.kind(), self.id, host)
            .map_err(|_| ContractError::Scope)
    }

    /// Exact selected grant. Supply only this grant to the corresponding client.
    #[must_use]
    pub const fn grant(self) -> Grant {
        self.grant
    }
}

impl ControlResponse<r::CreateToken> {
    /// Consume the checked issuance response into one generation-scoped C7
    /// product credential, without an unprotected owned token. Other grants
    /// on the server token are not additional SDK audience permissions.
    /// Record the token ID before consumption for independent revocation.
    pub fn into_cockpit_credentials<'a>(
        self,
        target: Target<'a>,
        expected_name: &str,
        host: &'a mut [u8],
        audience: &'a mut [u8],
        lifetime: Option<CredentialLifetime>,
        now: CredentialTimestamp,
    ) -> Result<Credentials<'a, ProductToken>> {
        let token = self.data()?;
        observed(token.get(r::Token::PROJECT_ID)?, target.project.as_str())?;
        observed(token.get(r::Token::REGION)?, target.region.as_str())?;
        observed(token.get(r::Token::NAME)?, expected_name)?;
        let scopes = token.get(r::Token::SCOPES)?.required()?;
        let mut found = false;
        for g in scopes.iter() {
            found |= g?.inspect(|s| s == target.grant.as_str())?;
        }
        consent(found)?;
        let binding = target
            .destination(host)?
            .authentication(audience)
            .map_err(|_| ContractError::Scope)?;
        let scope = binding
            .credential_scope()
            .map_err(|_| ContractError::Scope)?;
        let secret = token
            .get(r::Token::SECRET_KEY)?
            .required()?
            .inspect(protect)??;
        Credentials::new(scope, secret, lifetime, now).map_err(|_| ContractError::Value)
    }
}
