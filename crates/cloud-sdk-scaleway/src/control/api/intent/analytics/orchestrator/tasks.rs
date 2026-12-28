use super::*;

const KINDS: [&str; 10] = [
    "serverless_job_task_run_details",
    "raise_task_run_details",
    "set_task_run_details",
    "call_http_task_run_details",
    "wait_task_run_details",
    "serverless_function_task_run_details",
    "run_serverless_container_task_run_details",
    "call_serverless_container_task_run_details",
    "object_storage_task_run_details",
    "generative_api_task_run_details",
];

fn count(total: &mut usize, value: &str, max: usize) -> Result<()> {
    document(value, max)?;
    *total = total.checked_add(value.len()).ok_or(ContractError::Limit)?;
    bound(*total, 131_072)
}

fn diagnostics(data: &Value, total: &mut usize, state: State) -> Result<()> {
    if let Some(value) = response::present(data, "output")? {
        value.with_text(|v| count(total, v, 32_768))??;
    }
    if let Some(error) = response::present(data, "error_message")? {
        error.with_text(|v| {
            valid(state != State::Succeeded || v.is_empty())?;
            count(total, v, 4096)
        })??;
    }
    Ok(())
}

fn detail(key: &str, row: &Value, state: State, total: &mut usize) -> Result<()> {
    response::protected(row)?;
    diagnostics(row, total, state)?;
    if let Some(reason) = response::present(row, "reason")? {
        reason.with_text(|v| {
            text(v, 64)?;
            valid(state != State::Succeeded || v.starts_with("unknown_"))
        })??;
    }
    match key {
        "serverless_job_task_run_details" => {
            for field in ["job_definition_id", "job_run_id"] {
                if let Some(value) = response::present(row, field)? {
                    value.with_text(id)??;
                } else if state == State::Succeeded {
                    return Err(ContractError::Missing);
                }
            }
            if let Some(code) = response::present(row, "exit_code")? {
                valid(state != State::Succeeded || validation::signed(code)? == 0)?;
            }
        }
        "run_serverless_container_task_run_details" => {
            if let Some(container) = response::present(row, "container_id")? {
                container.with_text(id)??;
            }
            if let Some(image) = response::present(row, "image_url")? {
                image.with_text(|v| {
                    text(v, 512)?;
                    let reference = v.strip_prefix("https://").unwrap_or(v);
                    let (host, path) = reference.split_once('/').ok_or(ContractError::Value)?;
                    valid(
                        !host.is_empty()
                            && !path.is_empty()
                            && !host.contains('@')
                            && !v.contains(['?', '#', '\\', ' '])
                            && !path.contains(".."),
                    )
                })??;
            }
        }
        "object_storage_task_run_details" => {
            if let Some(action) = response::present(row, "action")? {
                action.with_text(|v| text(v, 128))??;
            }
        }
        _ => {}
    }
    Ok(())
}

fn iteration(row: &Value) -> Result<Option<i64>> {
    response::present(row, "run_iteration")?
        .map(validation::signed)
        .transpose()
}

pub(super) fn check(data: &Value, verbose: bool, parent: State) -> Result<()> {
    let mut total = 0usize;
    diagnostics(data, &mut total, parent)?;
    if data.get("task_runs")?.is_none() {
        return Ok(());
    }
    let tasks = response::collection(data, "task_runs", "id", 128)?;
    for (i, row) in tasks.iter().enumerate() {
        response::protected(row)?;
        row.required("id")?.with_text(id)??;
        let name = row.required("task_name")?;
        name.with_text(|v| text(v, 128))??;
        let pass = iteration(row)?;
        valid(pass.is_none_or(|v| (0..=1_000_000).contains(&v)))?;
        for previous in tasks.iter().take(i) {
            if response::same(name, previous.required("task_name")?)?
                && pass == iteration(previous)?
            {
                return Err(ContractError::Duplicate);
            }
        }
        let state = runs::lifecycle(row)?;
        if parent == State::Succeeded {
            valid(state.terminal())?;
        }
        diagnostics(row, &mut total, state)?;
        if let Some(input) = response::present(row, "input")? {
            valid(verbose)?;
            input.with_text(|v| {
                count(&mut total, v, 16_384)?;
                crate::wire::json::decode(v.as_bytes(), 16_384)?;
                Ok::<_, ContractError>(())
            })??;
        }
        let mut found = false;
        for key in KINDS {
            if let Some(item) = response::present(row, key)? {
                if found {
                    return Err(ContractError::Combination);
                }
                found = true;
                detail(key, item, state, &mut total)?;
            }
        }
        if !found && state == State::Succeeded {
            return Err(ContractError::Missing);
        }
    }
    Ok(())
}
