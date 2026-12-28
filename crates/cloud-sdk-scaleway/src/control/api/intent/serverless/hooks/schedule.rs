use super::*;

// A bounded numeric UNIX cron subset. Never evaluate schedules or start a local timer.
pub(in super::super) fn cron(value: &str) -> Result<()> {
    text(value, 128)?;
    let mut fields = value.split(' ');
    for (low, high) in [(0, 59), (0, 23), (1, 31), (1, 12), (0, 7)] {
        let field = fields.next().ok_or(ContractError::Value)?;
        for part in field.split(',') {
            let range = if let Some((range, step)) = part.split_once('/') {
                valid(range == "*" || range.contains('-'))?;
                component(step, 1, high)?;
                range
            } else {
                part
            };
            if range == "*" {
                continue;
            }
            if let Some((a, b)) = range.split_once('-') {
                valid(component(a, low, high)? <= component(b, low, high)?)?;
            } else {
                component(range, low, high)?;
            }
        }
    }
    valid(fields.next().is_none())
}

fn component(value: &str, low: u8, high: u8) -> Result<u8> {
    valid(value.len() <= 2 && value.bytes().all(|b| b.is_ascii_digit()))?;
    let n = value.parse::<u8>().map_err(|_| ContractError::Value)?;
    valid((low..=high).contains(&n))?;
    Ok(n)
}

pub(super) fn check(s: Subject<'_>, expected: Option<&str>) -> Result<()> {
    let supplied = optional(s, "schedule")?;
    supplied.map(cron).transpose()?;
    confirm(supplied == expected)?;
    if let Some(Part::Map(args)) = s.get("args") {
        bound(args.len(), 64)?;
        for (k, _) in args {
            text(k, 128)?;
        }
    }
    Ok(())
}
