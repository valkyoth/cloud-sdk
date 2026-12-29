use cloud_sdk::{ServiceId, service_id};
use core::fmt;

use super::{BucketName, IdentityError, Locality, Region, ResourceId, ResourceName, Zone};

/// Maximum accepted resource URI size including scheme and partition.
pub const MAX_SRN_BYTES: usize = 2048;

/// Scaleway resource namespace. This is not a DNS suffix allowlist for HTTPS.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Partition {
    /// Public European partition.
    ScwEu,
}

impl Partition {
    /// Returns the SRN partition identifier.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ScwEu => "scw.eu",
        }
    }
}

/// A checked Scaleway Resource Name from the reviewed SRN table.
///
/// This is a resource identifier, not a URL to fetch. A valid SRN does not
/// prove project membership. The product slug may differ from the API slug.
#[derive(Clone, Copy, Eq, PartialEq)]
pub struct Srn<'a> {
    value: &'a str,
    product: &'a str,
    service: ServiceId,
    locality: Locality,
    parent: Option<(&'a str, &'a str)>,
    kind: &'a str,
    id: &'a str,
}

impl<'a> Srn<'a> {
    /// Parses one canonical URI, rejecting unknown products, kinds and partitions.
    ///
    /// Object keys use the unreserved, slash-separated subset; no escapes,
    /// empty components, relative segments or query/fragment delimiters.
    pub fn parse(value: &'a str) -> Result<Self, IdentityError> {
        if value.len() > MAX_SRN_BYTES {
            return Err(IdentityError::InvalidSrn);
        }
        let (authority, path) = value
            .strip_prefix("srn://")
            .and_then(|s| s.split_once('/'))
            .ok_or(IdentityError::InvalidSrn)?;
        let product = authority
            .strip_suffix(".scw.eu")
            .ok_or(IdentityError::InvalidSrn)?;
        let (locality, path) = parse_locality(path)?;
        let (kind, tail) = path.split_once('/').ok_or(IdentityError::InvalidSrn)?;
        let (id, child) = match tail.split_once('/') {
            Some((id, child)) => (id, Some(child)),
            None => (tail, None),
        };
        let service = validate_root(product, locality, kind, id)?;
        let (parent, kind, id) = match child {
            Some(child) if product == "generative-apis" => {
                let model = child
                    .strip_prefix("models/")
                    .and_then(|v| v.strip_suffix("/consumption-limit"))
                    .ok_or(IdentityError::InvalidSrn)?;
                ResourceName::new(model)?;
                (Some((kind, id)), "consumption-limit", model)
            }
            Some(child)
                if matches!(
                    (product, locality, kind, child),
                    (
                        "cockpit",
                        Locality::Regional(_),
                        "projects",
                        "alert-manager"
                    ) | ("cockpit", Locality::Global, "projects", "grafana")
                        | ("elastic-metal", Locality::Zonal(_), "servers", "bmc-access")
                        | ("domain", Locality::Global, "dns-zones", "ssl-certificate")
                ) =>
            {
                (Some((kind, id)), child, id)
            }
            Some(child) => {
                let (subkind, subid) = child.split_once('/').ok_or(IdentityError::InvalidSrn)?;
                validate_child(product, kind, subkind, subid)?;
                (Some((kind, id)), subkind, subid)
            }
            None if matches!(product, "cockpit" | "generative-apis") && kind == "projects" => {
                return Err(IdentityError::InvalidSrn);
            }
            None => (None, kind, id),
        };
        Ok(Self {
            value,
            product,
            service,
            locality,
            parent,
            kind,
            id,
        })
    }

    /// Returns the exact URI, which may contain a private resource name.
    #[must_use]
    pub const fn as_str(self) -> &'a str {
        self.value
    }

    /// Returns the SRN product slug, not necessarily the service's API path.
    #[must_use]
    pub const fn product(self) -> &'a str {
        self.product
    }

    /// Returns the SDK service identity associated with the product.
    #[must_use]
    pub const fn service(self) -> ServiceId {
        self.service
    }

    /// Returns the reviewed partition.
    #[must_use]
    pub const fn partition(self) -> Partition {
        Partition::ScwEu
    }

    /// Returns the URI's locality, not an inferred hosting region.
    #[must_use]
    pub const fn locality(self) -> Locality {
        self.locality
    }

    /// Returns the parent resource kind and identifier for nested SRNs.
    #[must_use]
    pub const fn parent(self) -> Option<(&'a str, &'a str)> {
        self.parent
    }

    /// Returns the leaf resource kind.
    #[must_use]
    pub const fn resource_type(self) -> &'a str {
        self.kind
    }

    /// Returns the leaf identifier. An object key may contain slashes.
    /// A singleton (Grafana, alert manager, BMC access or a DNS zone's certificate)
    /// is identified by its parent ID and its own distinct resource type.
    #[must_use]
    pub const fn resource_id(self) -> &'a str {
        self.id
    }

    /// Checks the expected resource scope, without interpreting a missing
    /// locality or parent as a wildcard. Compare the full SRN for exact identity.
    pub fn verify_scope(
        self,
        service: ServiceId,
        locality: Locality,
        parent: Option<(&str, &str)>,
        kind: &str,
    ) -> Result<(), IdentityError> {
        if self.service == service
            && self.locality == locality
            && self.parent == parent
            && self.kind == kind
        {
            Ok(())
        } else {
            Err(IdentityError::SrnMismatch)
        }
    }
}

impl fmt::Debug for Srn<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Srn([redacted])")
    }
}

fn parse_locality(path: &str) -> Result<(Locality, &str), IdentityError> {
    if let Some(tail) = path.strip_prefix("regions/") {
        let (region, rest) = tail.split_once('/').ok_or(IdentityError::InvalidSrn)?;
        Ok((Locality::Regional(Region::parse(region)?), rest))
    } else if let Some(tail) = path.strip_prefix("zones/") {
        let (zone, rest) = tail.split_once('/').ok_or(IdentityError::InvalidSrn)?;
        Ok((Locality::Zonal(Zone::parse(zone)?), rest))
    } else {
        Ok((Locality::Global, path))
    }
}

// The SRN table is not the control-plane product catalog: IPAM and VPN,
// for example, have resources with distinct locality dimensions.
fn validate_root(
    product: &str,
    locality: Locality,
    kind: &str,
    id: &str,
) -> Result<ServiceId, IdentityError> {
    use Locality::{Global, Regional, Zonal};

    let service = match (product, locality, kind) {
        ("elastic-metal", Zonal(_), "os" | "options" | "offers" | "servers" | "settings") => {
            service_id!("baremetal")
        }
        ("object", Global, "buckets") => service_id!("s3"),
        ("inference", Regional(Region::FrPar), "deployments" | "models") => {
            service_id!("inference")
        }
        ("generative-apis", Global, "projects") => service_id!("generative-apis"),
        (
            "account",
            Global,
            "accounts"
            | "contract-signatures"
            | "contracts"
            | "mailing-list-subscriptions"
            | "mfas"
            | "organizations"
            | "phone-validations"
            | "projects"
            | "support-plans"
            | "technical-account-managers"
            | "users",
        ) => service_id!("account"),
        ("annotations", Global, "bindings" | "keys" | "values") => service_id!("annotations"),
        ("apple-silicon", Zonal(_), "connectivity-diagnostics" | "runners" | "servers") => {
            service_id!("apple-silicon")
        }
        ("audit-trail", Regional(_), "alert-rules" | "custom-alert-rules" | "export-jobs") => {
            service_id!("audit-trail")
        }
        ("autoscaling", Zonal(_), "groups") => service_id!("autoscaling"),
        ("cockpit", Global | Regional(_), "projects")
        | ("cockpit", Regional(_), "data-sources" | "exporters") => service_id!("cockpit"),
        ("containers", Regional(_), "containers" | "domains" | "namespaces" | "triggers") => {
            service_id!("containers")
        }
        ("data-orchestrator", Regional(_), "workflow-definitions" | "workflow-runs") => {
            service_id!("data-orchestrator")
        }
        (
            "datalab",
            Regional(_),
            "datalabs" | "cluster-versions" | "node-types" | "notebook-versions",
        ) => service_id!("datalab"),
        ("dataviz", Regional(_), "deployments" | "endpoints" | "node-types" | "versions") => {
            service_id!("dataviz")
        }
        ("domain", Global, "contacts" | "dns-zones" | "domains" | "tasks" | "tlds") => {
            service_id!("domain")
        }
        (
            "functions",
            Regional(_),
            "crons" | "domains" | "functions" | "namespaces" | "triggers",
        ) => service_id!("functions"),
        (
            "iam",
            Global,
            "applications" | "api-keys" | "customer-levels" | "groups" | "jwts" | "limits" | "logs"
            | "permission-sets" | "policies" | "quota" | "rules" | "saml" | "saml-certificates"
            | "scim" | "scim-tokens" | "ssh-keys" | "users",
        ) => service_id!("iam"),
        ("block", Zonal(_), "snapshots" | "volumes" | "volume-types") => service_id!("block"),
        ("datawarehouse", Regional(_), "deployments" | "endpoints") => service_id!("datawarehouse"),
        ("file", Regional(_), "attachments" | "file-systems" | "snapshots") => service_id!("file"),
        ("registry", Regional(_), "images" | "namespaces" | "tags") => service_id!("registry"),
        ("flexible-ip", Zonal(_), "flexible-ips") => service_id!("flexible-ip"),
        (
            "instance",
            Zonal(_),
            "dedicated-pools"
            | "placement-groups"
            | "private-network-interfaces"
            | "security-groups"
            | "snapshots"
            | "templates"
            | "volumes"
            | "servers",
        ) => service_id!("instance"),
        (
            "interlink",
            Regional(_),
            "dedicated-connections" | "links" | "partners" | "pops" | "routing-policies",
        ) => service_id!("interlink"),
        ("iot-hub", Regional(_), "hubs" | "devices" | "routes" | "networks") => service_id!("iot"),
        ("ipam", Regional(_) | Zonal(_), "ips") => service_id!("ipam"),
        ("jobs", Regional(_), "job-definitions" | "job-runs" | "secrets" | "triggers") => {
            service_id!("serverless-jobs")
        }
        (
            "k8s",
            Regional(_),
            "acl-rules" | "clusters" | "cluster-types" | "nodes" | "pools" | "versions",
        ) => service_id!("k8s"),
        ("kafka", Regional(_), "clusters" | "endpoints" | "node-types" | "versions") => {
            service_id!("kafka")
        }
        ("key-manager", Regional(_), "keys") => service_id!("key-manager"),
        (
            "lb",
            Zonal(_),
            "acls" | "backends" | "certificates" | "frontends" | "ips" | "lbs" | "lb-types"
            | "routes" | "subscribers",
        ) => service_id!("lb"),
        ("messageq", Regional(_), "deployments" | "endpoints" | "node-types" | "versions") => {
            service_id!("messageq")
        }
        ("mongodb", Regional(_), "instances" | "maintenances" | "snapshots") => {
            service_id!("mongodb")
        }
        ("notification-center", Global, "contacts" | "notifications") => {
            service_id!("notification-center")
        }
        (
            "quantum",
            Global,
            "applications" | "bookings" | "jobs" | "models" | "platforms" | "processes"
            | "sessions",
        ) => service_id!("qaas"),
        ("redis", Zonal(_), "clusters")
        | ("redis", Regional(_), "instances" | "node-types" | "versions") => service_id!("redis"),
        ("searchdb", Regional(_), "deployments" | "endpoints" | "node-types" | "versions") => {
            service_id!("searchdb")
        }
        ("public-gateway", Zonal(_), "gateways" | "gateway-networks" | "ips" | "pat-rules") => {
            service_id!("vpc-gw")
        }
        ("s2s-vpn", Regional(_), "connections" | "customer-gateways" | "routing-policies")
        | ("s2s-vpn", Zonal(_), "vpn-gateways") => service_id!("s2s-vpn"),
        ("secret-manager", Regional(_), "secrets") => service_id!("secret-manager"),
        ("serverless-db", Regional(_), "backups" | "databases" | "versions") => {
            service_id!("serverless-sqldb")
        }
        (
            "vpc",
            Regional(_),
            "ingress-rules" | "private-networks" | "routes" | "subnets" | "vpcs" | "vpc-connectors",
        ) => service_id!("vpc"),
        ("vps", Global, "locations" | "offers" | "os" | "servers") => service_id!("vps"),
        ("webhosting", Regional(_), "hostings") => service_id!("webhosting"),
        _ => return Err(IdentityError::InvalidSrn),
    };
    match kind {
        "buckets" => {
            BucketName::new(id)?;
        }
        "domains" | "dns-zones" | "tlds" if product == "domain" => {
            ResourceName::new(id)?;
        }
        "api-keys" | "quota" | "jwts" | "cluster-types" | "versions" | "volume-types"
        | "lb-types" | "node-types" | "cluster-versions" | "notebook-versions" => {
            ResourceName::new(id)?;
        }
        _ => {
            ResourceId::new(id)?;
        }
    }
    Ok(service)
}

fn validate_child(product: &str, parent: &str, kind: &str, id: &str) -> Result<(), IdentityError> {
    match (product, parent, kind) {
        ("cockpit", "data-sources", "exporters") | ("dataviz", "deployments", "certificates") => {
            ResourceId::new(id)?;
        }
        ("object", "buckets", "objects") if id.len() <= 1024 => {
            for part in id.split('/') {
                ResourceName::new(part)?;
            }
        }
        ("secret-manager", "secrets", "versions")
            if !id.starts_with('0')
                && id.bytes().all(|b| b.is_ascii_digit())
                && id.parse::<u32>().is_ok() => {}
        // These usernames admit a literal '$' in an SRN segment. This is
        // resource data, not a percent-encoded HTTP path or a general alias.
        ("searchdb" | "messageq", "deployments", "users") if id.contains('$') => {
            if id.len() > 128
                || !id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'$'))
            {
                return Err(IdentityError::InvalidSrn);
            }
        }
        ("datawarehouse", "deployments", "users" | "databases")
        | ("kafka", "clusters", "users")
        | ("dataviz" | "messageq" | "searchdb", "deployments", "users") => {
            ResourceName::new(id)?;
        }
        _ => return Err(IdentityError::InvalidSrn),
    }
    Ok(())
}
