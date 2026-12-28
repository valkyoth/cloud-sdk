use super::*;

/// Independently confirmed account eligibility. These are not interchangeable
/// grants. In particular a linked Dedibox account does not confer VPS access.
#[derive(Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum DedicatedAccess {
    /// Phoenix server, catalog and service access in the selected zone.
    Phoenix,
    /// Linked customer with financial access to these invoices and refunds.
    Billing,
    /// Linked project with IPv6 entitlement and reviewed delegation.
    Ipv6,
    /// RPN-capable equipment in the selected project.
    Rpn,
    /// RPN SAN entitlement and private connectivity.
    San,
    /// RPN v1 group and invitation authority.
    RpnV1,
    /// RPN v2 group, membership and log authority.
    RpnV2,
    /// Separate VPS entitlement, independent of Instance and Phoenix.
    Vps,
}

/// Evidence for one typed request, not IAM, authentication or a C13 permit.
///
/// Verify ownership independently, including for path-only resources and
/// subresources that have no project or parent ID in their reply. The
/// default grants nothing. Do not retain this beyond one operation.
#[must_use]
#[derive(Default, Clone, Copy)]
pub struct DedicatedReview<'a> {
    binding: Option<(&'static str, DedicatedAccess, AccountScope<'a>, Locality)>,
    fields: &'a [Assigned<'a>],
}

impl<'a> DedicatedReview<'a> {
    /// Bind an independently approved record and the applicable entitlement
    /// to the exact account and locality. No fields are copied or logged.
    pub fn for_request<O: Operation>(
        access: DedicatedAccess,
        account: AccountScope<'a>,
        locality: Locality,
        record: &'a Record<'a, O>,
    ) -> Self {
        Self {
            binding: Some((O::ID, access, account, locality)),
            fields: &record.values,
        }
    }
}

impl<'a> Intent<'a> {
    /// Replace the previous product approval with this dedicated-service
    /// decision. Experimental and sensitive consent remain independent.
    pub const fn dedicated(mut self, review: &'a DedicatedReview<'a>) -> Self {
        self.approval = Approval::Dedicated(review);
        self
    }
}

pub(super) fn check(s: Subject<'_>, spec: &Spec, intent: Intent<'_>, access: Access) -> Result<()> {
    let service = if access == Access::Vps {
        "vps"
    } else {
        "dedibox"
    };
    if spec.service.as_str() != service
        || s.destination.service() != spec.service
        || spec.version != ApiVersion::V1
        || spec.experimental != (access != Access::Phoenix)
    {
        return Err(ContractError::Route);
    }
    let Approval::Dedicated(review) = intent.approval else {
        return Err(ContractError::Intent);
    };
    if review.binding != Some((spec.key, access, s.account(), s.destination.locality()))
        || !same_fields(s.fields, review.fields)
    {
        return Err(ContractError::Intent);
    }
    if s.account().organization().is_none()
        || s.account().project().is_none() && spec.key != virtual_server::ListServers::ID
    {
        return Err(ContractError::Scope);
    }
    for field in s.fields {
        if field.field.location == Location::Body {
            continue;
        }
        match field.part {
            Part::Unsigned(0) if field.field.name.ends_with("_id") => {
                return Err(ContractError::Value);
            }
            Part::Text(text) if field.field.location == Location::Path => opaque(text)?,
            Part::Text(text) => label(text)?,
            _ => {}
        }
    }
    Ok(())
}

fn same_fields(actual: &[Assigned<'_>], expected: &[Assigned<'_>]) -> bool {
    actual.len() == expected.len()
        && actual.iter().all(|pair| {
            input::find(expected, pair.field.location, pair.field.name)
                .is_some_and(|part| same(&pair.part, part))
        })
}

fn same(a: &Part<'_>, b: &Part<'_>) -> bool {
    match (a, b) {
        (Part::Text(x), Part::Text(y)) => x == y,
        (Part::Unsigned(x), Part::Unsigned(y)) => x == y,
        (Part::Bool(x), Part::Bool(y)) => x == y,
        (Part::Array(x), Part::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(a, b)| same(a, b))
        }
        _ => false,
    }
}
