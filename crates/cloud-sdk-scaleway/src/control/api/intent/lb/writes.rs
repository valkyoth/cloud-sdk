//! Closed operation table. Even a generated mutation needs product review.
use super::*;

#[derive(Clone, Copy)]
pub(super) struct Fields<'a>(pub &'a [Assigned<'a>]);

impl<'a> Fields<'a> {
    pub fn raw(self, key: &str) -> Option<&'a Part<'a>> {
        input::find(self.0, Location::Body, key)
    }

    pub fn get(self, key: &str) -> Option<&'a Part<'a>> {
        self.raw(key).filter(|p| !matches!(p, Part::Null))
    }

    pub fn need(self, key: &str) -> Result<&'a Part<'a>> {
        self.get(key).ok_or(ContractError::Missing)
    }

    pub fn text(self, key: &str) -> Result<&'a str> {
        self.need(key)?.text()
    }

    pub fn optional(self, key: &str) -> Result<Option<&'a str>> {
        self.get(key).map(Part::text).transpose()
    }

    pub fn on(self, key: &str) -> bool {
        matches!(self.get(key), Some(Part::Bool(true)))
    }

    pub fn object(part: &'a Part<'a>) -> Result<Self> {
        match part {
            Part::Object(fields) => Ok(Self(fields)),
            _ => Err(ContractError::Value),
        }
    }

    pub fn child(self, key: &str) -> Result<Self> {
        Self::object(self.need(key)?)
    }

    pub fn list(self, key: &str) -> Result<&'a [Part<'a>]> {
        match self.need(key)? {
            Part::Array(items) => {
                limit(items.len(), 256)?;
                Ok(items)
            }
            _ => Err(ContractError::Value),
        }
    }
}

fn action(spec: &Spec, name: &str, f: Fields<'_>) -> Result<(LbChange, bool)> {
    use LbChange::*;
    use Risk::{BillableDestructive, BillableMutation, Destructive, Mutation};
    let (risk, effect, traffic) = match (name, spec.method) {
        ("CreateLb", Method::Post) => (BillableMutation, Provision, true),
        ("CreateIp", Method::Post) => (BillableMutation, Provision, false),
        ("MigrateLb", Method::Post) => (BillableDestructive, Resize, true),
        ("UpdateLb", Method::Put) | ("UpdateIp", Method::Patch) => (Destructive, Replace, true),
        ("DeleteLb", Method::Delete) => {
            let effect = match input::find(f.0, Location::Query, "release_ip") {
                Some(Part::Bool(true)) => DeleteReleasingIps,
                Some(Part::Bool(false)) => DeleteKeepingIps,
                _ => return Err(ContractError::Missing),
            };
            (Destructive, effect, true)
        }
        ("ReleaseIp", Method::Delete) => (Destructive, ReleaseIp, true),
        ("TransferToIpam", Method::Post) => (Destructive, Transfer, true),
        ("MoveRegionalIpamIP", Method::Post) => (Destructive, Failover, true),
        ("CreateSubscriber" | "SubscribeToLb", Method::Post) => (Mutation, Notify, false),
        ("UpdateSubscriber", Method::Put) => (Destructive, Notify, false),
        ("DeleteSubscriber" | "UnsubscribeFromLb", Method::Delete) => (Destructive, Remove, false),
        ("UpdateCertificate", Method::Put) => (Mutation, Configure, false),
        ("CreateCertificate", Method::Post) => {
            let effect = if f.get("custom_certificate").is_some() {
                Import
            } else {
                Issue
            };
            (Mutation, effect, false)
        }
        (
            "AttachIpamIP"
            | "AttachPrivateNetwork"
            | "CreateAcl"
            | "CreateBackend"
            | "CreateFrontend"
            | "CreateRoute"
            | "AddBackendServers",
            Method::Post,
        ) => (Mutation, Add, true),
        (
            "DeleteAcl"
            | "DeleteBackend"
            | "DeleteFrontend"
            | "DeleteCertificate"
            | "DeleteRoute"
            | "RemoveBackendServers",
            Method::Delete,
        )
        | ("DetachPrivateNetwork", Method::Post) => (Destructive, Remove, true),
        ("SetAcls" | "SetBackendServers", Method::Put) => {
            let key = if name == "SetAcls" {
                "acls"
            } else {
                "server_ip"
            };
            (
                Destructive,
                if f.list(key)?.is_empty() {
                    Clear
                } else {
                    Replace
                },
                true,
            )
        }
        (
            "UpdateAcl" | "UpdateBackend" | "UpdateFrontend" | "UpdateHealthCheck" | "UpdateRoute",
            Method::Put,
        ) => (Destructive, Replace, true),
        _ => return Err(ContractError::Route),
    };
    let empty = matches!(
        name,
        "DeleteAcl"
            | "DeleteBackend"
            | "DeleteCertificate"
            | "DeleteFrontend"
            | "DeleteLb"
            | "DeleteRoute"
            | "DeleteSubscriber"
            | "DetachPrivateNetwork"
            | "MoveRegionalIpamIP"
            | "ReleaseIp"
    );
    let experimental = name == "TransferToIpam";
    let sensitive = !empty
        && !experimental
        && !matches!(
            name,
            "CreateIp" | "UpdateIp" | "CreateRoute" | "UpdateRoute"
        );
    if spec.owner != 36
        || spec.risk != risk
        || spec.sensitive_read != sensitive
        || !matches!(
            (empty, experimental, spec.reply),
            (true, false, schema::Reply::Empty204)
                | (false, true, schema::Reply::Json2xx)
                | (false, false, schema::Reply::Json200)
        )
        || spec.experimental != experimental
        || spec.precondition != (name != "CreateSubscriber")
    {
        return Err(ContractError::Route);
    }
    Ok((effect, traffic))
}

pub(super) fn check(s: Subject<'_>, spec: &Spec, intent: Intent<'_>, name: &str) -> Result<()> {
    let f = Fields(s.fields);
    let (effect, traffic) = action(spec, name, f)?;
    let Approval::Lb(review) = intent.approval else {
        return Err(ContractError::Intent);
    };
    review.verify(s, spec, effect, traffic)?;
    if matches!(name, "CreateLb" | "CreateIp" | "CreateSubscriber") {
        let field = if s.account().project().is_some() {
            "project_id"
        } else {
            "organization_id"
        };
        if f.get(field).is_none() {
            return Err(ContractError::Scope);
        }
    }
    if let Some(name) = f.optional("name")? {
        syntax::label(name)?;
    }
    if let Some(description) = f.optional("description")? {
        limit(description.len(), 4096)?;
    }
    for key in [
        "ip_id",
        "lb_id",
        "backend_id",
        "frontend_id",
        "certificate_id",
        "subscriber_id",
        "private_network_id",
        "ipam_id",
    ] {
        if let Some(id) = f.optional(key)? {
            uuid(id)?;
        }
    }
    for key in ["ip_ids", "ipam_ip_ids", "ipam_ids"] {
        if f.get(key).is_some() {
            let ids = f.list(key)?;
            if key == "ipam_ids" {
                // Currently one pre-reserved IPv4 address per Private Network.
                limit(ids.len(), 1)?;
            }
            unique_inputs(ids, uuid)?;
        }
    }
    if f.get("tags").is_some() && !f.list("tags")?.is_empty() {
        unique_inputs(f.list("tags")?, syntax::label)?;
    }
    match name {
        "CreateLb" | "MigrateLb" | "UpdateLb" => balancer(name, f, review),
        "CreateIp" | "UpdateIp" => address(name, f),
        "CreateCertificate" => material::certificate(f),
        "CreateSubscriber" | "UpdateSubscriber" => material::subscriber(f),
        "CreateRoute" | "UpdateRoute" => policy::route(s, f, review),
        "CreateAcl" | "UpdateAcl" => policy::acl(f),
        "SetAcls" => policy::acls(f.list("acls")?),
        "CreateBackend" | "UpdateBackend" => pool::backend(f, review),
        "CreateFrontend" | "UpdateFrontend" => pool::frontend(f),
        "AddBackendServers" | "RemoveBackendServers" | "SetBackendServers" => {
            pool::servers(f.list("server_ip")?, name == "SetBackendServers")
        }
        "UpdateHealthCheck" => pool::health(f),
        // Only the closed action table above can admit a path/ID-only call.
        _ => Ok(()),
    }
}

fn balancer(name: &str, f: Fields<'_>, review: LbReview<'_>) -> Result<()> {
    if name != "UpdateLb" {
        syntax::label(f.text("type")?)?;
    }
    match f.optional("ssl_compatibility_level")? {
        Some("ssl_compatibility_level_unknown") => return Err(ContractError::Value),
        Some("ssl_compatibility_level_old") if !review.weaker_tls => {
            return Err(ContractError::Intent);
        }
        _ => {}
    }
    if name == "CreateLb" {
        // The documented default is to allocate a flexible public IPv4.
        // Never allow an implicit allocation or two competing sources.
        f.need("assign_flexible_ip")?;
        let sources = ["ip_id", "ip_ids", "ipam_ip_ids"]
            .iter()
            .filter(|k| f.get(k).is_some())
            .count();
        if sources > 1 || sources != 0 && f.on("assign_flexible_ip") {
            return Err(ContractError::Combination);
        }
    }
    Ok(())
}

fn address(name: &str, f: Fields<'_>) -> Result<()> {
    if let Some(reverse) = f.optional("reverse")? {
        syntax::dns(reverse.strip_suffix('.').unwrap_or(reverse))?;
    }
    if name == "UpdateIp"
        && !["reverse", "lb_id", "tags"]
            .iter()
            .any(|k| f.raw(k).is_some())
    {
        return Err(ContractError::Missing);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::control::lb::v1::zoned::{GetLb, MigrateLb};
    use schema::Source;

    #[test]
    fn changed_contract_never_inherits_a_known_admission() -> Result<()> {
        let mut get = GetLb::SPEC;
        assert!(read(operation(&get)?, &get).is_ok());
        get.key = "lb/v1/ZonedApi/GetNewResource";
        assert!(read(operation(&get)?, &get).is_err());
        get.key = "lb/v1/RegionalApi/GetLb";
        assert_eq!(operation(&get), Err(ContractError::Route));
        let mut get = GetLb::SPEC;
        get.sensitive_read = false;
        assert!(read("GetLb", &get).is_err());

        let accepted = |spec: &Spec| {
            operation(spec)
                .and_then(|name| action(spec, name, Fields(&[])))
                .is_ok()
        };
        assert!(accepted(&MigrateLb::SPEC));
        for change in [
            Spec {
                key: "lb/v1/ZonedApi/NewAction",
                ..MigrateLb::SPEC
            },
            Spec {
                method: Method::Get,
                ..MigrateLb::SPEC
            },
            Spec {
                risk: Risk::Mutation,
                ..MigrateLb::SPEC
            },
            Spec {
                precondition: false,
                ..MigrateLb::SPEC
            },
            Spec {
                sensitive_read: false,
                ..MigrateLb::SPEC
            },
            Spec {
                reply: schema::Reply::Empty204,
                ..MigrateLb::SPEC
            },
        ] {
            assert!(!accepted(&change));
        }
        Ok(())
    }
}
