use super::*;
use crate::credentials::OneTimeSecret;
use cloud_sdk_sanitization::SecretBoxBytes;

fn login(name: &str) -> Result<()> {
    label(name, 128)?;
    valid(!name.eq_ignore_ascii_case("admin") && name.trim() == name)
}

pub(super) fn request(s: Subject<'_>, op: &str, a: Action<'_>) -> Result<()> {
    match (op, a) {
        (
            "GetCurrentPlan"
            | "GetGrafana"
            | "ListGrafanaProductDashboards"
            | "ListGrafanaUsers"
            | "ListPlans",
            Action::Inspect,
        )
        | ("SyncGrafanaDataSources", Action::SyncAll) => Ok(()),
        ("GetGrafanaProductDashboard", Action::Dashboard(name)) => {
            valid(ResourceName::new(name).is_ok())?;
            bind(s, "dashboard_name", name)
        }
        ("SelectPlan", Action::Plan(old)) => {
            observed(old.get(g::Plan::NAME)?, required(s, "plan_name")?)
        }
        ("CreateGrafanaUser", Action::GrafanaUser(name, role)) => {
            login(name)?;
            bind(s, "login", name)?;
            bind(
                s,
                "role",
                match role {
                    Role::Viewer => "viewer",
                    Role::Editor => "editor",
                },
            )
        }
        ("ResetGrafanaUserPassword" | "DeleteGrafanaUser", Action::ExistingUser(tenant, old)) => {
            same(tenant.as_str() == project(s)?)?;
            let id = old.get(g::GrafanaUser::ID)?.required()?;
            old.get(g::GrafanaUser::LOGIN)?
                .required()?
                .inspect(login)??;
            same(id > 0 && number(s, "grafana_user_id")? == Some(u64::from(id)))
        }
        _ => Err(ContractError::Intent),
    }
}

fn plan(s: Subject<'_>, v: &Value, a: Action<'_>) -> Result<()> {
    use g::Plan as P;
    scope(s, v)?;
    valid(
        v.required("name")?
            .with_text(|x| matches!(x, "premium" | "free" | "custom"))?,
    )?;
    if let Some(k) = s.get("plan_name") {
        echo(v.required("name")?, k)?;
    }
    for field in [
        P::RETENTION_METRICS_INTERVAL,
        P::RETENTION_LOGS_INTERVAL,
        P::RETENTION_TRACES_INTERVAL,
    ] {
        let value = optional(v, field.name())?;
        if let Some(t) = value {
            valid(t.with_text(Duration::parse)??.seconds() > 0)?;
        }
        if let Action::Plan(old) = a {
            match old.get(field)? {
                Presence::Value(x) => {
                    x.inspect(|p| equal(value.ok_or(ContractError::Missing)?, p))??
                }
                _ => same(value.is_none())?,
            }
        }
    }
    for field in [
        P::SAMPLE_INGESTION_PRICE,
        P::LOGS_INGESTION_PRICE,
        P::TRACES_INGESTION_PRICE,
        P::MONTHLY_PRICE,
    ] {
        let price = get_num(v, field.name())?;
        if let Action::Plan(old) = a {
            same(price == u64::from(old.get(field)?.required()?))?;
        }
    }
    Ok(())
}

fn dashboard(s: Subject<'_>, v: &Value) -> Result<()> {
    scope(s, v)?;
    check_text(v, "name", 255)?;
    check_text(v, "title", 512)?;
    if let Some(input) = s.path("dashboard_name") {
        echo(v.required("name")?, input)?;
    }
    v.required("url")?
        .with_text(|url| urls::grafana(url, project(s)?, true))??;
    for key in ["tags", "variables"] {
        if v.get(key)?.is_some() {
            strings(v, key, 128, 255)?;
        }
    }
    if s.get("tags").is_some() {
        let filter = items(s, "tags")?;
        same(
            v.required("tags")?
                .array()?
                .iter()
                .any(|tag| filter.iter().any(|f| echo(tag, f).is_ok())),
        )?;
    }
    Ok(())
}

fn user(s: Subject<'_>, v: &Value, a: Action<'_>) -> Result<()> {
    scope(s, v)?;
    valid(get_num(v, "id")? > 0)?;
    v.required("login")?.with_text(login)??;
    valid(
        v.required("role")?
            .with_text(|r| matches!(r, "viewer" | "editor"))?,
    )?;
    if !matches!(a, Action::Inspect) {
        check_text(v, "password", 4096)?;
        if let Action::ExistingUser(_, old) = a {
            same(number(s, "grafana_user_id")? == Some(get_num(v, "id")?))?;
            for field in [g::GrafanaUser::LOGIN, g::GrafanaUser::ROLE] {
                let expected = v.required(field.name())?;
                old.get(field)?
                    .required()?
                    .inspect(|x| equal(expected, x))??;
            }
        } else {
            echo_input(s, v, "role")?;
            echo_input(s, v, "login")?;
        }
    }
    Ok(())
}

pub(super) fn response(s: Subject<'_>, op: &str, v: &Value, a: Action<'_>) -> Result<()> {
    match op {
        "GetGrafana" => {
            let id = v.required("project_id")?;
            let tenant = project(s)?;
            srn(s, v, "grafana", id, Some(("projects", tenant)))?;
            valid(validation::signed(v.required("grafana_org_id")?)? > 0)?;
            v.required("grafana_url")?
                .with_text(|url| urls::grafana(url, tenant, false))?
        }
        "GetCurrentPlan" | "SelectPlan" => plan(s, v, a),
        "ListPlans" => each(v, "plans", "name", 100, |p| plan(s, p, a)),
        "ListGrafanaProductDashboards" => each(v, "dashboards", "name", 100, |d| dashboard(s, d)),
        "GetGrafanaProductDashboard" => dashboard(s, v),
        "CreateGrafanaUser" | "ResetGrafanaUserPassword" => user(s, v, a),
        "ListGrafanaUsers" => {
            let seq = v.required("grafana_users")?.array()?;
            let mut ids = [0; 100];
            each(v, "grafana_users", "login", ids.len(), |row| {
                user(s, row, a)
            })?;
            for (id, row) in ids.iter_mut().zip(seq) {
                *id = get_num(row, "id")?;
            }
            let used = ids.get_mut(..seq.len()).ok_or(ContractError::Limit)?;
            used.sort_unstable();
            valid(!used.windows(2).any(|p| matches!(p,[a,b] if a==b)))
        }
        _ => Err(ContractError::Route),
    }
}

fn password(user: View<'_, g::GrafanaUser>, id: u32, name: &str) -> Result<OneTimeSecret> {
    same(user.get(g::GrafanaUser::ID)?.required()? == id)?;
    observed(user.get(g::GrafanaUser::LOGIN)?, name)?;
    user.get(g::GrafanaUser::PASSWORD)?
        .required()?
        .inspect(|value| {
            let bytes = SecretBoxBytes::try_from_slice(value.as_bytes(), 4096)
                .map_err(|_| ContractError::Allocation)?;
            OneTimeSecret::from_protected(bytes).map_err(|_| ContractError::Value)
        })?
}

impl ControlResponse<g::CreateGrafanaUser> {
    /// Move the legacy password into protected storage after matching user identity.
    /// This grants no IAM login or Cockpit data-plane access.
    pub fn into_grafana_password(self, id: u32, login: &str) -> Result<OneTimeSecret> {
        password(self.data()?, id, login)
    }
}

impl ControlResponse<g::ResetGrafanaUserPassword> {
    /// Consume the reset response. Do not retry if delivery or storage is uncertain.
    pub fn into_grafana_password(self, id: u32, login: &str) -> Result<OneTimeSecret> {
        password(self.data()?, id, login)
    }
}
