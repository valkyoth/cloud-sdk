use super::*;

pub(super) fn consent(check: bool) -> Result<()> {
    check.then_some(()).ok_or(ContractError::Intent)
}

pub(super) fn scope(check: bool) -> Result<()> {
    check.then_some(()).ok_or(ContractError::Scope)
}

pub(super) fn valid(check: bool) -> Result<()> {
    check.then_some(()).ok_or(ContractError::Value)
}

pub(super) fn limit(n: usize, cap: usize) -> Result<()> {
    (n <= cap).then_some(()).ok_or(ContractError::Limit)
}

pub(super) fn text<'a>(s: Subject<'a>, name: &str) -> Result<&'a str> {
    s.get(name).ok_or(ContractError::Missing)?.text()
}

pub(super) fn plain(value: &str, max: usize) -> Result<()> {
    limit(value.len(), max)?;
    valid(!value.contains(char::is_control))
}

pub(super) fn local(value: &str) -> Result<()> {
    limit(value.len(), 64)?;
    valid(
        !value.split('.').any(str::is_empty)
            && value
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'+')),
    )
}

pub(super) fn domain(value: &str) -> Result<()> {
    limit(value.len(), 253)?;
    valid(
        value.contains('.')
            && value.split('.').all(|label| {
                !label.is_empty()
                    && label.len() <= 63
                    && !label.starts_with('-')
                    && !label.ends_with('-')
                    && label
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-')
            })
            && value
                .rsplit('.')
                .next()
                .is_some_and(|tld| tld.bytes().any(|b| b.is_ascii_alphabetic())),
    )
}

pub(super) fn address(value: &str) -> Result<(&str, &str)> {
    limit(value.len(), 254)?;
    let (name, host) = value.split_once('@').ok_or(ContractError::Value)?;
    local(name)?;
    domain(host)?;
    Ok((name, host))
}

pub(super) fn password(value: &str) -> Result<()> {
    // Opaque caller-owned storage. Never copy, trim or include in diagnostics.
    plain(value, 1024)?;
    valid(!value.trim().is_empty())
}

pub(super) fn read<'a>(v: &'a Value, key: &str) -> Result<Observed<'a>> {
    Observed::text(v.get(key)?.ok_or(ContractError::Missing)?)
}

pub(super) fn identifier<'a>(v: &'a Value, key: &str) -> Result<Observed<'a>> {
    let field = read(v, key)?;
    valid(field.inspect(|s| ResourceId::new(s).is_ok())?)?;
    Ok(field)
}

pub(super) fn matches_id(field: Observed<'_>, expected: &str) -> Result<()> {
    scope(field.inspect(|s| s == expected)?)
}

pub(super) fn same(a: Observed<'_>, b: Observed<'_>) -> Result<bool> {
    a.inspect(|x| b.inspect(|y| x == y))?
}

pub(super) fn verify_account(
    account: AccountScope<'_>,
    org: Observed<'_>,
    project: Observed<'_>,
) -> Result<()> {
    if let Some(expected) = account.organization() {
        matches_id(org, expected.as_str())?;
    }
    if let Some(expected) = account.project() {
        matches_id(project, expected.as_str())?;
    }
    Ok(())
}

pub(super) fn identity(s: Subject<'_>, v: &Value, path: &str) -> Result<()> {
    let id = identifier(v, "id")?;
    if let Some(expected) = s.path(path) {
        matches_id(id, expected.text()?)?;
    }
    verify_account(
        s.account(),
        identifier(v, "organization_id")?,
        identifier(v, "project_id")?,
    )
}

pub(super) fn time(v: &Value, key: &str) -> Result<Option<Timestamp>> {
    let Some(value) = v.get(key)?.filter(|t| t.kind() != Json::Null) else {
        return Ok(None);
    };
    Ok(Some(value.with_text(Timestamp::parse)??))
}

pub(super) fn audit(v: &Value) -> Result<()> {
    if let (Some(first), Some(last)) = (time(v, "created_at")?, time(v, "updated_at")?) {
        valid(first <= last)?;
    }
    Ok(())
}

pub(super) fn status(s: Subject<'_>, v: &Value, known: &[&str]) -> Result<()> {
    let state = read(v, "status")?;
    valid(state.inspect(|t| known.contains(&t))?)?;
    if let Some(filter) = s.query("status") {
        matches_id(state, filter.text()?)?;
    }
    if let Some(Part::Array(statuses)) = s.query("statuses") {
        scope(state.inspect(|t| statuses.iter().any(|n| n.text() == Ok(t)))?)?;
    }
    Ok(())
}

pub(super) fn complete<O: Operation>(response: &ControlResponse<O>, max: usize) -> Result<()> {
    let page = response.page().ok_or(ContractError::Intent)?;
    limit(page.count(), max)?;
    consent(page.total() == Some(u64::try_from(page.count()).map_err(|_| ContractError::Limit)?))
}

// A private route is bound to the returned mailbox's full ownership tuple,
// not to an ID from an unrelated list, target string or caller-supplied URL.
pub(super) fn parent<'a>(
    s: Subject<'_>,
    response: &'a ControlResponse<GetMailbox>,
) -> Result<View<'a, Mailbox>> {
    let view = response.data()?;
    verify_account(
        s.account(),
        view.get(Mailbox::ORGANIZATION_ID)?.required()?,
        view.get(Mailbox::PROJECT_ID)?.required()?,
    )?;
    if let Some(id) = s.get("mailbox_id") {
        matches_id(view.get(Mailbox::ID)?.required()?, id.text()?)?;
    }
    Ok(view)
}

pub(super) fn ready(v: &View<'_, Mailbox>) -> Result<()> {
    // Missing commitment information or a pending loss of access isn't a
    // safe basis for provisioning new delivery paths or editing the account.
    v.get(Mailbox::SUBSCRIPTION_PERIOD)?.required()?;
    consent(!matches!(
        v.get(Mailbox::DELETION_SCHEDULED_AT)?,
        Presence::Value(_)
    ))?;
    consent(
        v.get(Mailbox::STATUS)?
            .required()?
            .inspect(|state| state == "ready")?,
    )
}
