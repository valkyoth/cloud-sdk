use super::schema::{Location, Spec};
use super::*;
use crate::identity::{AccountScope, ProjectId};

mod account;

/// Independent deletion evidence, not inferred from the operation being authorized.
///
/// Only supply this after a fresh read and a separate check that the project is
/// active, unprotected and not the default. Neither variant accepts the default
/// organization project. An ordinary removal does not grant cascading authority.
#[derive(Clone, Copy)]
pub enum ProjectRemoval<'a> {
    /// Confirmed empty. No child resources may be deleted.
    Empty(ProjectId<'a>),
    /// Destruction of the reviewed project and **all** its resources.
    WithResources {
        /// Independently reviewed project.
        id: ProjectId<'a>,
        /// Exact name from the independent observation.
        name: &'a str,
    },
}

/// Extra operation-specific acknowledgements. None grants transport authority.
///
/// Scope, account permissions, cost and destructive approval, permit validity
/// and remote-state checks remain independent of these acknowledgements.
#[derive(Default, Clone, Copy)]
#[must_use]
pub struct Intent<'a> {
    experimental: bool,
    sensitive: bool,
    contract: bool,
    removal: Option<ProjectRemoval<'a>>,
}

impl<'a> Intent<'a> {
    /// Enable one SDK-backed experimental operation in a reviewed integration.
    pub const fn experimental(mut self) -> Self {
        self.experimental = true;
        self
    }
    /// Permit retrieval or handling of protected output or a one-time credential.
    pub const fn sensitive(mut self) -> Self {
        self.sensitive = true;
        self
    }
    /// Confirm the exact organization and applicable terms were independently reviewed.
    pub const fn accept_contract(mut self) -> Self {
        self.contract = true;
        self
    }
    /// Confirm the scope of a single project removal.
    pub const fn remove_project(mut self, evidence: ProjectRemoval<'a>) -> Self {
        self.removal = Some(evidence);
        self
    }
}

#[derive(Clone, Copy)]
pub(super) struct Subject<'a> {
    pub destination: Destination<'a>,
    pub fields: &'a [Assigned<'a>],
}

impl<'a> Subject<'a> {
    pub fn account(self) -> AccountScope<'a> {
        self.destination.account()
    }

    pub fn get(self, name: &str) -> Option<&'a Part<'a>> {
        self.fields
            .iter()
            .find(|f| f.field.name == name)
            .map(|p| &p.part)
    }

    pub fn path(self, name: &str) -> Option<&'a Part<'a>> {
        input::find(self.fields, Location::Path, name)
    }

    pub fn query(self, name: &str) -> Option<&'a Part<'a>> {
        input::find(self.fields, Location::Query, name)
    }

    pub fn check(self, spec: &Spec, intent: Intent<'_>) -> Result<()> {
        if spec.experimental && !intent.experimental || spec.sensitive_read && !intent.sensitive {
            return Err(ContractError::Intent);
        }
        let org = self.account().organization().map(|id| id.as_str());
        let project = self.account().project().map(ProjectId::as_str);
        for pair in self.fields {
            let expected = match pair.field.name {
                "organization_id" | "organization" => org,
                "project_id" | "project" => project,
                _ => continue,
            };
            if expected.is_none() || Some(pair.part.text()?) != expected {
                return Err(ContractError::Scope);
            }
        }
        if let Some(Part::Array(ids)) = self.get("project_ids") {
            for id in ids {
                if project.is_some() && Some(id.text()?) != project {
                    return Err(ContractError::Scope);
                }
            }
        }
        if let Some(pages) = spec.pages {
            if let Some(size) = self.query("page_size").or_else(|| self.query("per_page"))
                && !(1..=i128::from(pages.maximum)).contains(&size.integer()?)
            {
                return Err(ContractError::Limit);
            }
            if let Some(page) = self.query("page")
                && page.integer()? < 1
            {
                return Err(ContractError::Value);
            }
        }
        account::request(self, spec, intent)
    }

    pub fn check_result(self, spec: &Spec, data: &Value) -> Result<()> {
        check_account(self.account(), data)?;
        account::response(self, spec, data)
    }
}

fn check_account(scope: AccountScope<'_>, data: &Value) -> Result<()> {
    for (field, expected) in [
        (
            "organization_id",
            scope.organization().map(|id| id.as_str()),
        ),
        ("project_id", scope.project().map(ProjectId::as_str)),
    ] {
        if let (Some(expected), Some(value)) = (expected, data.get(field)?) {
            equal(value, expected)?;
        }
    }
    Ok(())
}

fn equal(value: &Value, expected: &str) -> Result<()> {
    if !value.with_text(|s| s == expected)? {
        return Err(ContractError::Scope);
    }
    Ok(())
}

fn echo(value: &Value, part: &Part<'_>) -> Result<()> {
    let ok = match part {
        Part::Text(s) => value.with_text(|v| v == *s)?,
        Part::Signed(n) => validation::signed(value)? == *n,
        Part::Unsigned(n) => validation::unsigned(value)? == *n,
        _ => false,
    };
    if !ok {
        return Err(ContractError::Scope);
    }
    Ok(())
}
