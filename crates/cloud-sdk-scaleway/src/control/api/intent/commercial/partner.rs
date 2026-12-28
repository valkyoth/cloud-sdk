use super::*;
use crate::identity::Srn;

pub(super) fn request(s: Subject<'_>, spec: &Spec, action: &str, intent: Intent<'_>) -> Result<()> {
    let evidence = intent.commercial();
    let Eligibility::Partner(partner, customer) = evidence.eligibility else {
        return Err(ContractError::Intent);
    };
    let owner = organization(s)?;
    if matches!(action, "ListOrganizations" | "CreateOrganization") {
        if owner != partner || customer.is_some() {
            return Err(ContractError::Scope);
        }
        if let Some(id) = s.get("partner_id")
            && id.text()? != partner.as_str()
        {
            return Err(ContractError::Scope);
        }
    } else if customer != Some(owner) || owner == partner {
        return Err(ContractError::Scope);
    }
    if spec.method != Method::Get && !evidence.terms {
        return Err(ContractError::Intent);
    }
    for field in s.fields {
        if matches!(field.part, Part::Null)
            && !matches!(field.field.name, "phone_number" | "comment")
        {
            return Err(ContractError::Value);
        }
    }
    if let Some(address) = s.get("email") {
        email(address.text()?)?;
    }
    if let (Some(status), Some(_)) = (s.get("status"), s.get("locked_by"))
        && status.text()? != "locked"
    {
        return Err(ContractError::Combination);
    }
    Ok(())
}

pub(super) fn response(s: Subject<'_>, action: &str, data: &Value) -> Result<()> {
    let owner = organization(s)?;
    let items = if action == "ListOrganizations" {
        data.required("organizations")?.array()?
    } else {
        core::slice::from_ref(data)
    };
    for item in items {
        let id = item.required("id")?;
        if let Some(target) = s.path("organization_id") {
            echo(id, target)?;
        } else if id.with_text(|v| v == owner.as_str())? {
            return Err(ContractError::Scope);
        }
        if let Some(value) = item.get("srn")? {
            value.with_text(|text| {
                let srn = Srn::parse(text).map_err(|_| ContractError::Value)?;
                if srn.resource_type() != "organizations" {
                    return Err(ContractError::Scope);
                }
                equal(id, srn.resource_id())
            })??;
        }
        for field in [
            "customer_id",
            "email",
            "status",
            "locked_by",
            "name",
            "owner_firstname",
            "owner_lastname",
        ] {
            selected(s, field, item, field)?;
        }
        selected(s, "organization_name", item, "name")?;
        let status = required_text(item, "status")?;
        match action {
            "LockOrganization" => {
                equal(status, "locked")?;
                equal(item.required("locked_by")?, "partner")?;
            }
            "UnlockOrganization" => equal(status, "opened")?,
            _ => {}
        }
    }
    Ok(())
}
