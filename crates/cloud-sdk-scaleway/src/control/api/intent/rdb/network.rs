//! Public endpoints differ for a primary and a read replica. A Private
//! Network uses one static address or IPAM, not an implicit fallback.
use super::changes::{bind_path, consent, retention};
use super::*;

fn spec(item: Fields<'_>, replica: bool) -> Result<bool> {
    if item.count() != 1 {
        return Err(ContractError::Combination);
    }
    if item.get("private_network").is_none() {
        item.child(if replica {
            "direct_access"
        } else {
            "load_balancer"
        })?;
        return Ok(false);
    }
    let network = item.child("private_network")?;
    uuid(network.text("private_network_id")?)?;
    match (network.optional("service_ip")?, network.get("ipam_config")) {
        (Some(text), None) => {
            let ip = resources::service_ip(text)?;
            if ip.is_unspecified() || ip.is_loopback() || ip.is_broadcast() || ip.is_multicast() {
                return Err(ContractError::Value);
            }
        }
        (None, Some(ipam)) => {
            Fields::object(ipam)?;
        }
        _ => return Err(ContractError::Combination),
    }
    Ok(true)
}

pub(super) fn specs(
    items: &[Part<'_>],
    replica: bool,
    mut public: bool,
    mut private: bool,
) -> Result<()> {
    limit(items.len(), 2)?;
    for item in items {
        let slot = if spec(Fields::object(item)?, replica)? {
            &mut private
        } else {
            &mut public
        };
        if *slot {
            return Err(ContractError::Duplicate);
        }
        *slot = true;
    }
    Ok(())
}

fn existing(s: Subject<'_>, fields: Fields<'_>, op: &str, r: &RdbReview<'_>) -> Result<RdbChange> {
    let RdbEvidence::Replica {
        replica,
        primary,
        public,
        private,
    } = r.evidence
    else {
        return Err(ContractError::Intent);
    };
    bind_path(s, "read_replica_id", replica.as_str())?;
    if replica == primary || public.is_some() && public == private {
        return Err(ContractError::Scope);
    }
    match op {
        "CreateReadReplicaEndpoint" => {
            let items = fields.list("endpoint_spec")?;
            if items.is_empty() {
                return Err(ContractError::Missing);
            }
            specs(items, true, public.is_some(), private.is_some())?;
            Ok(RdbChange::Attach)
        }
        "DeleteReadReplica" => {
            consent(r.interruption)?;
            retention(r, None)?;
            Ok(RdbChange::Delete)
        }
        "ResetReadReplica" => {
            consent(r.interruption)?;
            retention(r, None)?;
            Ok(RdbChange::Reset)
        }
        "PromoteReadReplica" => {
            consent(r.privileges && r.interruption)?;
            Ok(RdbChange::Promote)
        }
        _ => Err(ContractError::Route),
    }
}

pub(super) fn check(
    s: Subject<'_>,
    fields: Fields<'_>,
    op: &str,
    r: &RdbReview<'_>,
) -> Result<RdbChange> {
    if op != "ResetReadReplica" {
        consent(r.network)?;
    }
    match op {
        "CreateEndpoint" => {
            spec(fields.child("endpoint_spec")?, false)?;
            Ok(RdbChange::Attach)
        }
        "MigrateEndpoint" | "DeleteEndpoint" => {
            let RdbEvidence::Endpoint {
                endpoint,
                source,
                destination,
            } = r.evidence
            else {
                return Err(ContractError::Intent);
            };
            bind_path(s, "endpoint_id", endpoint.as_str())?;
            consent(r.interruption)?;
            match (op, destination) {
                ("DeleteEndpoint", None) => Ok(RdbChange::Detach),
                ("MigrateEndpoint", Some(target))
                    if target != source && fields.text("instance_id")? == target.as_str() =>
                {
                    Ok(RdbChange::Migrate)
                }
                _ => Err(ContractError::Scope),
            }
        }
        "CreateReadReplica" => {
            let RdbEvidence::ReplicaCount(primary, count) = r.evidence else {
                return Err(ContractError::Intent);
            };
            if fields.text("instance_id")? != primary.as_str() {
                return Err(ContractError::Scope);
            }
            if count >= 3 {
                return Err(ContractError::Limit);
            }
            if fields.get("endpoint_spec").is_some() {
                specs(fields.list("endpoint_spec")?, true, false, false)?;
            }
            Ok(RdbChange::Provision)
        }
        "CreateReadReplicaEndpoint"
        | "ResetReadReplica"
        | "DeleteReadReplica"
        | "PromoteReadReplica" => existing(s, fields, op, r),
        _ => Err(ContractError::Route),
    }
}

pub(super) fn attached(wanted: Fields<'_>, item: &Value) -> Result<()> {
    if wanted.get("private_network").is_some() {
        let requested = wanted.child("private_network")?;
        let observed = item.required("private_network")?;
        echo(
            observed.required("private_network_id")?,
            requested.need("private_network_id")?,
        )?;
        let mode = if let Some(ip) = requested.optional("service_ip")? {
            equal(observed.required("service_ip")?, ip)?;
            "static"
        } else {
            "ipam"
        };
        if let Some(value) = observed.get("provisioning_mode")? {
            equal(value, mode)?;
        }
    } else {
        let key = if wanted.get("direct_access").is_some() {
            "direct_access"
        } else {
            "load_balancer"
        };
        present(item, key)?.ok_or(ContractError::Scope)?;
    }
    Ok(())
}

pub(super) fn topology(
    fields: Fields<'_>,
    item: &Value,
    replica: bool,
    r: &RdbReview<'_>,
) -> Result<()> {
    let key = if replica {
        "endpoint_spec"
    } else {
        "init_endpoints"
    };
    let wanted = if fields.get(key).is_some() {
        fields.list(key)?
    } else {
        &[]
    };
    let (public, private, existing) = match r.evidence {
        RdbEvidence::Replica {
            public, private, ..
        } if replica => (public, private, true),
        _ => (None, None, false),
    };
    let items = if let Some(endpoints) = item.get("endpoints")? {
        endpoints.array()?
    } else {
        &[]
    };
    for (private_slot, old) in [(true, private), (false, public)] {
        let mut requested = None;
        for spec in wanted {
            let spec = Fields::object(spec)?;
            if spec.get("private_network").is_some() == private_slot {
                requested = Some(spec);
            }
        }
        let mut found = false;
        for current in items {
            if present(current, "private_network")?.is_some() != private_slot {
                continue;
            }
            found = true;
            if let Some(id) = old {
                equal(current.required("id")?, id.as_str())?;
            } else if let Some(expected) = requested {
                attached(expected, current)?;
            } else if existing || private_slot {
                return Err(ContractError::Scope);
            }
        }
        // A newly provisioning instance can still be waiting for its IP.
        // Reset and endpoint attachment, however, must preserve existing IDs.
        if !found
            && (old.is_some()
                || requested.is_some()
                    && (existing || item.required("status")?.with_text(|v| v == "ready")?))
        {
            return Err(ContractError::Scope);
        }
    }
    Ok(())
}
