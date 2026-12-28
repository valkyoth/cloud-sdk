use super::*;

fn member(v: &str, lo: u8, hi: u8) -> Result<u8> {
    valid(v.len() <= 2 && v.bytes().all(|b| b.is_ascii_digit()))?;
    let n = v.parse::<u8>().map_err(|_| ContractError::Value)?;
    valid((lo..=hi).contains(&n))?;
    Ok(n)
}

// Syntax and range checks only. The caller reviews actual frequency, timezone transitions and cost.
fn expression(value: &str) -> Result<()> {
    text(value, 128)?;
    let mut fields = value.split(' ');
    for (lo, hi) in [(0, 59), (0, 23), (1, 31), (1, 12), (0, 7)] {
        let field = fields.next().ok_or(ContractError::Value)?;
        for part in field.split(',') {
            let range = if let Some((range, step)) = part.split_once('/') {
                valid(range == "*" || range.contains('-'))?;
                member(step, 1, hi)?;
                range
            } else {
                part
            };
            if range == "*" {
                continue;
            }
            if let Some((left, right)) = range.split_once('-') {
                valid(member(left, lo, hi)? <= member(right, lo, hi)?)?;
            } else {
                member(range, lo, hi)?;
            }
        }
    }
    valid(fields.next().is_none())
}

fn zone(v: &str) -> Result<()> {
    text(v, 64)?;
    valid(
        matches!(v, "UTC" | "GMT")
            || v.contains('/')
                && v.split('/').all(|segment| {
                    segment
                        .as_bytes()
                        .first()
                        .is_some_and(u8::is_ascii_alphabetic)
                        && segment
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'+' | b'-'))
                }),
    )
}

fn overlap(value: &str) -> Result<Overlap> {
    match value {
        "forbid" => Ok(Overlap::Forbid),
        "buffer_one" => Ok(Overlap::BufferOne),
        "buffer_all" => Ok(Overlap::BufferAll),
        "allow_all" => Ok(Overlap::AllowAll),
        _ => Err(ContractError::Value),
    }
}
pub(super) fn check(s: Subject<'_>, expected: Option<Schedule<'_>>) -> Result<()> {
    let Some(review) = expected else {
        return confirm(s.get("cron_schedule").is_none());
    };
    let config = nested(s, "cron_schedule")?;
    expression(review.expression)?;
    zone(review.timezone)?;
    confirm(
        required(config, "schedule")? == review.expression
            && required(config, "timezone_identifier")? == review.timezone
            && overlap(required(config, "overlap")?)? == review.overlap,
    )
}

pub(super) fn returned(s: Subject<'_>, data: &Value, creating: bool) -> Result<()> {
    let Some(row) = response::present(data, "cron_schedule")? else {
        return scope(s.get("cron_schedule").is_none());
    };
    row.required("schedule")?.with_text(expression)??;
    row.required("timezone_identifier")?.with_text(zone)??;
    row.required("overlap")?.with_text(overlap)??;
    if s.get("cron_schedule").is_some() {
        let config = nested(s, "cron_schedule")?;
        for key in ["schedule", "timezone_identifier", "overlap"] {
            response::returned(config, row, key)?;
        }
    } else if creating {
        return Err(ContractError::Scope);
    }
    Ok(())
}
