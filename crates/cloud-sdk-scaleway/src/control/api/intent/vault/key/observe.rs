use super::*;

struct ObservedKey {
    algorithm: Algorithm,
    state: State,
    rotations: u32,
    protected: bool,
    locked: bool,
    policy: Option<Rotation>,
}

fn read(s: Subject<'_>, v: &Value) -> Result<ObservedKey> {
    entity(s, v, "keys", "key_id")?;
    let algorithm = algorithm::observed(v.required("usage")?)?;
    let managed = v.required("origin")?.with_text(|x| x == "scaleway_kms")?;
    v.required("protection_level")?;
    let deleted = time(v, "deletion_requested_at")?;
    let state = v.required("state")?.with_text(|x| match (x, deleted) {
        ("enabled", None) => Ok(State::Enabled),
        ("disabled", None) => Ok(State::Disabled),
        ("pending_key_material", None) if !managed => Ok(State::Pending),
        ("scheduled_for_deletion", Some(t)) => Ok(State::Scheduled(t)),
        _ => Err(ContractError::Value),
    })??;
    let protected = v.required("protected")?.boolean()?;
    valid(!protected || deleted.is_none())?;
    let policy = present(v, "rotation_policy")?
        .map(|p| -> Result<_> {
            valid(managed)?;
            let period = p
                .required("rotation_period")?
                .with_text(Duration::parse)??;
            interval(period, 86_400)?;
            let next = time(p, "next_rotation_at")?;
            if let Some(t) = next {
                valid(time(v, "created_at")?.is_none_or(|created| t > created))?;
            }
            Ok(Rotation { period, next })
        })
        .transpose()?;
    Ok(ObservedKey {
        algorithm,
        state,
        rotations: number(v, "rotation_count")?,
        protected,
        locked: v.required("locked")?.boolean()?,
        policy,
    })
}

pub(super) fn list(s: Subject<'_>, data: &Value) -> Result<()> {
    strict::<k::ListKeysResponse>(data)?;
    let items = data.required("keys")?.array()?;
    unique(items, Some("id"), 100)?;
    for item in items {
        let o = read(s, item)?;
        scope(matches!(o.state, State::Scheduled(_)) == flag(s, "scheduled_for_deletion")?)?;
        scope(optional(s, "usage")?.is_none_or(|usage| usage == o.algorithm.usage()))?;
        returned(s, item, "protection_level")?;
    }
    Ok(())
}

pub(super) fn rotations(s: Subject<'_>, data: &Value) -> Result<()> {
    strict::<k::ListKeyRotationsResponse>(data)?;
    let items = data.required("rotations")?.array()?;
    unique(items, Some("index"), 100)?;
    for item in items {
        returned(s, item, "key_id")?;
        number(item, "index")?;
        item.required("manually_rotated")?.boolean()?;
        dates(item)?;
        let status = item.required("status")?;
        selected(s, "status", status)?;
        valid(status.with_text(|v| v == "deleted")? == time(item, "deleted_at")?.is_some())?;
    }
    Ok(())
}

fn schedule(expected: Option<Rotation>, actual: Option<Rotation>, now: Timestamp) -> Result<()> {
    match (expected, actual) {
        (None, None) => Ok(()),
        (Some(a), Some(b)) => scope(
            a.period == b.period
                && b.next
                    .is_some_and(|t| t > now && a.next.is_none_or(|approved| approved == t)),
        ),
        _ => Err(ContractError::Scope),
    }
}

pub(super) fn key(s: Subject<'_>, op: &str, v: &Value) -> Result<()> {
    strict::<k::Key>(v)?;
    let o = read(s, v)?;
    if op == "GetKey" {
        return Ok(());
    }
    let (now, action) = reviewed(s)?;
    let (origin, level, algorithm, policy) = match action {
        Action::CreateKey(c) => {
            let state = if c.origin == Origin::Managed {
                State::Enabled
            } else {
                State::Pending
            };
            scope(o.state == state && o.rotations == 0 && o.protected == c.protected)?;
            (c.origin, c.level, c.algorithm, c.rotation)
        }
        Action::Key(key, change) => {
            let mut expected = key;
            match change {
                Change::Disable => expected.state = State::Disabled,
                Change::Enable | Change::Import(_) => expected.state = State::Enabled,
                Change::Protect => expected.protected = true,
                Change::Unprotect => expected.protected = false,
                Change::Update(Some(policy)) => expected.rotation = Some(policy),
                Change::Update(None) => (),
                Change::RestoreBefore(_) => {
                    valid(!matches!(o.state, State::Scheduled(_)))?;
                    expected.state = o.state;
                }
                Change::Rotate => {
                    expected.rotations =
                        key.rotations.checked_add(1).ok_or(ContractError::Limit)?;
                    if let Some(policy) = expected.rotation.as_mut() {
                        policy.next = None;
                    }
                }
                _ => return Err(ContractError::Intent),
            }
            scope(
                o.state == expected.state
                    && o.rotations == expected.rotations
                    && o.protected == expected.protected,
            )?;
            (key.origin, key.level, key.algorithm, expected.rotation)
        }
        _ => return Err(ContractError::Intent),
    };
    scope(o.algorithm == algorithm && !o.locked)?;
    equal(v.required("origin")?, origin.name())?;
    equal(v.required("protection_level")?, level.name())?;
    schedule(policy, o.policy, now)
}

/// Inert envelope check only. No DER parsing, key verification or trust decision.
pub(super) fn public(data: &Value) -> Result<()> {
    strict::<k::PublicKey>(data)?;
    data.required("pem")?.with_text(|text| {
        limit(text.len(), 16_384)?;
        let mut lines = text.lines();
        valid(
            lines.next() == Some("-----BEGIN PUBLIC KEY-----")
                && lines.next_back() == Some("-----END PUBLIC KEY-----"),
        )?;
        let mut lines = lines.peekable();
        valid(lines.peek().is_some())?;
        while let Some(line) = lines.next() {
            valid(
                !line.is_empty()
                    && line.len() <= 76
                    && base64_ng::ct::STANDARD.validate(line.as_bytes()),
            )?;
            if lines.peek().is_some() {
                valid(!line.contains('='))?;
            }
        }
        Ok(())
    })?
}
