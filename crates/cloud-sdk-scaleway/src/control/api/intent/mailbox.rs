//! C63: public global Mailbox management, never mail access or delivery.

use super::*;
use crate::{
    control::mailbox::v1alpha1::api::*,
    identity::ResourceId,
    wire::{json::Kind as Json, scalar::Timestamp},
};
use MailboxChange as Change;
use check::*;
use review::bound;
pub use review::{MailboxChange, MailboxReview, MailboxRouting, MailboxTerm};

mod accounts;
mod check;
mod domains;
mod review;
mod routing;

// The shared model checker allows unknown output members. These private
// records have no extension buckets: don't retain an unexpected secret echo.
fn closed(def: &Definition, value: &Value) -> Result<()> {
    output::visit(value, |key, node| {
        let field = def
            .fields
            .iter()
            .find(|f| f.name == key)
            .ok_or(ContractError::Value)?;
        match field.rule.kind {
            schema::Kind::Object(inner) => closed(inner(), node),
            schema::Kind::List(list) => {
                if let schema::Kind::Object(inner) = list.kind {
                    for item in node.array()? {
                        closed(inner(), item)?;
                    }
                }
                Ok(())
            }
            _ => Ok(()),
        }
    })
}

fn check_spec<O: Operation>(spec: &Spec) -> Result<&'static Definition> {
    let source = O::SPEC;
    if spec.method != source.method
        || spec.template != source.template
        || spec.operation != source.operation
        || spec.body != source.body
        || spec.reply != source.reply
        || spec.risk != source.risk
        || spec.precondition != source.precondition
        || spec.sensitive_read != source.sensitive_read
    {
        return Err(ContractError::Route);
    }
    Ok(<O::Output as schema::Sealed>::definition())
}

fn contract(s: Subject<'_>, spec: &Spec) -> Result<&'static Definition> {
    if spec.owner != 63
        || spec.service.as_str() != "mailbox"
        || spec.version != ApiVersion::V1Alpha1
        || spec.experimental
        || s.destination.locality() != Locality::Global
    {
        return Err(ContractError::Route);
    }
    spec.verify(s.destination)?;
    macro_rules! operations {
        ($($op:ident),+) => {
            match spec.key {
                $($op::ID => check_spec::<$op>(spec),)+
                _ => Err(ContractError::Route),
            }
        };
    }
    let def = operations!(
        CreateDomain,
        GetDomain,
        ListDomains,
        DeleteDomain,
        GetDomainRecords,
        ValidateDomainRecords,
        BatchCreateMailboxes,
        GetMailbox,
        ListMailboxes,
        UpdateMailbox,
        DeleteMailbox,
        RestoreMailbox,
        CreateAlias,
        ListAliases,
        GetAlias,
        UpdateAlias,
        DeleteAlias,
        GetMailboxForwarding,
        UpdateMailboxForwarding,
        CreateForwarding,
        ListForwardings,
        GetForwarding,
        UpdateForwarding,
        DeleteForwarding
    )?;
    match spec.key {
        ListDomains::ID | ListMailboxes::ID | ListForwardings::ID => {
            // An unfiltered listing is organization-wide. Never widen a
            // project-bound client, even if it also has an organization.
            if s.account().project().is_some() {
                scope(s.query("project_id").is_some())?;
            } else {
                scope(s.account().organization().is_some() && s.query("project_id").is_none())?;
            }
        }
        _ => scope(s.account().project().is_some())?,
    }
    Ok(def)
}

fn filters(s: Subject<'_>) -> Result<()> {
    if let Some(search) = s.query("search") {
        let term = search.text()?;
        plain(term, 254)?;
        valid(!term.trim().is_empty())?;
    }
    if let Some(filter) = s.query("status") {
        valid(filter.text()? != "unknown_status")?;
    }
    if let Some(Part::Array(statuses)) = s.query("statuses") {
        valid(!statuses.is_empty())?;
        limit(statuses.len(), 11)?;
        for (i, state) in statuses.iter().enumerate() {
            let value = state.text()?;
            valid(value != "unknown_status")?;
            if statuses.iter().take(i).any(|p| p.text() == Ok(value)) {
                return Err(ContractError::Duplicate);
            }
        }
    }
    Ok(())
}

pub(super) fn request(s: Subject<'_>, spec: &Spec, intent: Intent<'_>) -> Result<()> {
    contract(s, spec)?;
    if spec.sensitive_read && !intent.sensitive {
        return Err(ContractError::Intent);
    }
    filters(s)?;
    if spec.method == Method::Patch && !s.fields.iter().any(|f| f.field.location == Location::Body)
    {
        return Err(ContractError::Missing);
    }
    match spec.key {
        ListDomains::ID | GetDomain::ID | ListMailboxes::ID | GetMailbox::ID => Ok(()),
        CreateDomain::ID | DeleteDomain::ID | GetDomainRecords::ID | ValidateDomainRecords::ID => {
            domains::request(s, spec, bound(s, spec)?)
        }
        BatchCreateMailboxes::ID | UpdateMailbox::ID | DeleteMailbox::ID | RestoreMailbox::ID => {
            accounts::request(s, spec, bound(s, spec)?)
        }
        _ => routing::request(s, spec, bound(s, spec)?),
    }
}

fn page<'a>(s: Subject<'_>, spec: &Spec, data: &'a Value) -> Result<&'a [Value]> {
    let Some(profile) = spec.pages else {
        return Ok(core::slice::from_ref(data));
    };
    let items = data.required(profile.name)?.array()?;
    let max = s
        .query("page_size")
        .map(Part::integer)
        .transpose()?
        .unwrap_or(i128::from(profile.maximum));
    limit(
        items.len(),
        usize::try_from(max).map_err(|_| ContractError::Limit)?,
    )?;
    let total = validation::unsigned(data.required("total_count")?)?;
    let page = s.query("page").map(Part::integer).transpose()?.unwrap_or(1);
    let prior = page.checked_sub(1).ok_or(ContractError::Limit)?;
    // Without an explicit page size use only provable bounds on the
    // offset. Empty pages are possible at or beyond the end, not before.
    if items.is_empty() {
        valid(prior.checked_mul(max).ok_or(ContractError::Limit)? >= i128::from(total))?;
    } else {
        let stride = if s.query("page_size").is_some() {
            max
        } else {
            1
        };
        let observed = prior
            .checked_mul(stride)
            .and_then(|n| n.checked_add(i128::try_from(items.len()).ok()?))
            .ok_or(ContractError::Limit)?;
        valid(observed <= i128::from(total))?;
    }
    Ok(items)
}

fn unique(items: &[Value]) -> Result<()> {
    let mut ids = alloc::vec::Vec::new();
    ids.try_reserve_exact(items.len())
        .map_err(|_| ContractError::Allocation)?;
    for item in items {
        // Store only references into the checked, scrubbed response.
        ids.push(identifier(item, "id")?);
    }
    distinct(&mut ids)
}

fn distinct(ids: &mut [Observed<'_>]) -> Result<()> {
    ids.sort_unstable_by(|a, b| {
        a.inspect(|x| b.inspect(|y| x.cmp(y)))
            .and_then(|v| v)
            .unwrap_or(core::cmp::Ordering::Equal)
    });
    for (a, b) in ids.iter().zip(ids.iter().skip(1)) {
        if same(*a, *b)? {
            return Err(ContractError::Duplicate);
        }
    }
    Ok(())
}

pub(super) fn response(s: Subject<'_>, spec: &Spec, data: &Value) -> Result<()> {
    let def = contract(s, spec)?;
    let items = page(s, spec, data)?;
    if spec.key == BatchCreateMailboxes::ID {
        limit(data.required("mailboxes")?.array()?.len(), 20)?;
    }
    closed(def, data)?;
    if spec.pages.is_some() {
        unique(items)?;
    }
    match spec.key {
        ValidateDomainRecords::ID => Err(ContractError::Value), // Only empty HTTP 204.
        GetDomainRecords::ID => domains::records(s, spec, data),
        GetDomain::ID | ListDomains::ID | CreateDomain::ID | DeleteDomain::ID => {
            items.iter().try_for_each(|v| domains::response(s, spec, v))
        }
        BatchCreateMailboxes::ID => accounts::batch(s, spec, data),
        GetMailbox::ID
        | ListMailboxes::ID
        | DeleteMailbox::ID
        | UpdateMailbox::ID
        | RestoreMailbox::ID => items
            .iter()
            .try_for_each(|v| accounts::response(s, spec, v)),
        _ => routing::response(s, spec, items, data),
    }
}
