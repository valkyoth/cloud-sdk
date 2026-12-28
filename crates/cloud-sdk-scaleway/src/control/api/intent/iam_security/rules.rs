use super::*;
use alloc::vec::Vec;

const SETS: &str = "permission_set_names";
const PROJECTS: &str = "project_ids";
const ORG: &str = "organization_id";

pub(super) fn name(text: &str) -> Result<()> {
    label(text, 255)?;
    if !text
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b"-_.:".contains(&b))
    {
        return Err(ContractError::Value);
    }
    Ok(())
}

pub(super) fn validate(s: Subject<'_>, reviewed: &[PolicyRule<'_>]) -> Result<()> {
    let rules = items(s, "rules")?;
    if rules.len() > 100 {
        return Err(ContractError::Limit);
    }
    confirm(rules.len() == reviewed.len())?;
    let mut canonical = Vec::new();
    canonical
        .try_reserve_exact(rules.len())
        .map_err(|_| ContractError::Allocation)?;
    for (input, decision) in rules.iter().zip(reviewed) {
        let rule = object(s, input)?;
        let permissions = items(rule, SETS)?;
        unique(permissions, 100, name)?;
        if permissions.is_empty() {
            return Err(ContractError::Missing);
        }
        confirm(permissions.len() == decision.permissions.len())?;
        for (item, expected) in permissions.iter().zip(decision.permissions) {
            confirm(item.text()? == *expected)?;
        }
        let condition = optional(rule, "condition")?;
        if let Some(value) = condition {
            label(value, 4_096)?;
        }
        confirm(
            condition == decision.condition
                && flag(rule, "deny")?.unwrap_or(false) == decision.deny,
        )?;
        match decision.scope {
            RuleScope::Organization => {
                let expected = s.account().organization().ok_or(ContractError::Scope)?;
                exact(optional(rule, ORG)? == Some(expected.as_str()))?;
            }
            RuleScope::Projects(projects) => {
                let selection = items(rule, PROJECTS)?;
                if selection.is_empty() {
                    return Err(ContractError::Missing);
                }
                unique(selection, 1_000, id)?;
                confirm(selection.len() == projects.len())?;
                for (selected, project) in selection.iter().zip(projects) {
                    exact(selected.text()? == project.as_str())?;
                }
            }
        }
        canonical.push(Selection::new(rule)?);
    }
    canonical.sort_unstable();
    if canonical.windows(2).any(|pair| pair.first() == pair.last()) {
        return Err(ContractError::Duplicate);
    }
    Ok(())
}

pub(super) fn response(s: Subject<'_>, op: &str, data: &Value) -> Result<()> {
    let rules = rows(data, "rules", "id", id)?;
    let organization = s.account().organization().ok_or(ContractError::Scope)?;
    for rule in rules {
        let permissions = rule.required(SETS)?.array()?;
        if permissions.is_empty() {
            return Err(ContractError::Missing);
        }
        unique_values(permissions, None, name)?;
        rule.required("deny")?.boolean()?;
        if let Some(org) = present(rule, ORG)? {
            equal(org, organization.as_str())?;
        } else if let Some(projects) = present(rule, PROJECTS)? {
            if projects.array()?.is_empty() {
                return Err(ContractError::Missing);
            }
            unique_values(projects.array()?, None, id)?;
        } else if op == "ListRules" {
            checked_id(rule, "account_root_user_id")?;
        } else {
            return Err(ContractError::Scope);
        }
    }
    if op == "SetRules" {
        let sent = items(s, "rules")?;
        exact(rules.len() == sent.len())?;
        let mut pending = alloc::vec::Vec::new();
        pending
            .try_reserve_exact(rules.len())
            .map_err(|_| ContractError::Allocation)?;
        pending.extend(rules);
        for part in sent {
            let request = Selection::new(object(s, part)?)?;
            let index = pending
                .iter()
                .position(|row| request.matches(row).is_ok())
                .ok_or(ContractError::Scope)?;
            pending.swap_remove(index);
        }
    }
    Ok(())
}

// Compare as sets only after verifying the exact reviewed wire order. Sort
// borrowed inputs, not copies of protected data returned by the provider.
#[derive(Eq, PartialEq, Ord, PartialOrd)]
struct Selection<'a> {
    deny: bool,
    condition: &'a str,
    org: Option<&'a str>,
    permissions: Vec<&'a str>,
    projects: Vec<&'a str>,
}

impl<'a> Selection<'a> {
    fn new(rule: Subject<'a>) -> Result<Self> {
        let org = optional(rule, ORG)?;
        Ok(Self {
            deny: flag(rule, "deny")?.unwrap_or(false),
            condition: optional(rule, "condition")?.unwrap_or_default(),
            org,
            permissions: sorted(items(rule, SETS)?)?,
            projects: if org.is_some() {
                Vec::new()
            } else {
                sorted(items(rule, PROJECTS)?)?
            },
        })
    }

    fn matches(&self, data: &Value) -> Result<()> {
        exact(self.deny == data.required("deny")?.boolean()?)?;
        if let Some(got) = data.get("condition")? {
            equal(got, self.condition)?;
        } else {
            exact(self.condition.is_empty())?;
        }
        matches_list(&self.permissions, data.required(SETS)?.array()?)?;
        if let Some(expected) = self.org {
            equal(data.required(ORG)?, expected)
        } else {
            matches_list(&self.projects, data.required(PROJECTS)?.array()?)
        }
    }
}

fn sorted<'a>(items: &[Part<'a>]) -> Result<Vec<&'a str>> {
    let mut values = Vec::new();
    values
        .try_reserve_exact(items.len())
        .map_err(|_| ContractError::Allocation)?;
    for item in items {
        values.push(item.text()?);
    }
    values.sort_unstable();
    Ok(values)
}

fn matches_list(sent: &[&str], got: &[Value]) -> Result<()> {
    exact(sent.len() == got.len())?;
    for value in got {
        exact(value.with_text(|name| sent.binary_search(&name).is_ok())?)?;
    }
    Ok(())
}
