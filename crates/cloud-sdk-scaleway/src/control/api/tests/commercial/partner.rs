use super::super::super::partner::v1::api::*;
use super::*;

fn provider() -> Case<'static> {
    Case {
        intent: Intent::default()
            .sensitive()
            .partner_access(owner(), None)
            .accept_commercial_terms(),
        ..Case::default()
    }
}

fn customer() -> Case<'static> {
    let customer = ok(OrganizationId::new(ID));
    Case {
        account: AccountScope::Organization(customer),
        intent: provider()
            .intent
            .partner_access(owner(), Some(customer))
            .accept_commercial_terms(),
        ..Case::default()
    }
}

#[test]
fn separate_partner_and_customer_scopes_and_nullable_update() -> Result<()> {
    let path = "/partner/v1/organizations";
    let org = format!(
        r#"{{"id":"{ID}","name":"Customer","email":"a@example.org","owner_firstname":"Alex","owner_lastname":"Example","customer_id":"cust-1","status":"opened","srn":"srn://account.scw.eu/organizations/{ID}"}}"#
    );
    let list = ListOrganizations::request()?
        .with(ListOrganizations::PAGE_SIZE, 2)?
        .with(ListOrganizations::STATUS, "opened")?
        .with(ListOrganizations::CUSTOMER_ID, "cust-1")?;
    let result = provider().exchange(
        list,
        Method::Get,
        &format!("{path}?page_size=2&status=opened&customer_id=cust-1"),
        None,
        &format!(r#"{{"organizations":[{org}],"total_count":1}}"#),
    );
    assert_eq!(result.page().map(Page::count), Some(1));
    let create = CreateOrganization::request(
        ORG,
        "a@example.org",
        "Customer",
        "Alex",
        "Example",
        "cust-1",
    )?;
    let _ = provider().exchange(create, Method::Post, path,
        Some(&format!(r#"{{"partner_id":"{ORG}","email":"a@example.org","organization_name":"Customer","owner_firstname":"Alex","owner_lastname":"Example","customer_id":"cust-1"}}"#)), &org);
    let path = format!("{path}/{ID}");
    let _ = customer().exchange(
        GetOrganization::request(ID)?,
        Method::Get,
        &path,
        None,
        &org,
    );
    let _ = customer().exchange(
        UpdateOrganization::request(ID)?
            .with(UpdateOrganization::CUSTOMER_ID, "cust-1")?
            .with_null(UpdateOrganization::COMMENT)?,
        Method::Patch,
        &path,
        Some(r#"{"customer_id":"cust-1","comment":null}"#),
        &org,
    );
    Ok(())
}

#[test]
fn explicit_lock_unlock_json_and_admin_invitation_204() -> Result<()> {
    let cx = customer();
    let path = format!("/partner/v1/organizations/{ID}");
    assert_eq!(LockOrganization::RISK, Risk::Destructive);
    let _ = cx.exchange(
        LockOrganization::request(ID)?,
        Method::Post,
        &format!("{path}/lock"),
        Some("{}"),
        &format!(r#"{{"id":"{ID}","status":"locked","locked_by":"partner"}}"#),
    );
    let _ = cx.exchange(
        UnlockOrganization::request(ID)?,
        Method::Post,
        &format!("{path}/unlock"),
        Some("{}"),
        &format!(r#"{{"id":"{ID}","status":"opened"}}"#),
    );
    let input = sample_password(16);
    let invite = RequestAdminRole::request(ID, "demo", "demo@example.org", &input)?;
    assert_eq!(format!("{invite:?}"), "Record([redacted])");
    let _ = cx.exchange(
        invite,
        Method::Post,
        &format!("{path}/request-admin-role"),
        Some(&format!(
            r#"{{"username":"demo","email":"demo@example.org","password":"{input}"}}"#
        )),
        "",
    );
    Ok(())
}

#[test]
fn partner_rejects_missing_grants_and_mixed_identities() -> Result<()> {
    financial().rejects(&ListOrganizations::request()?, ContractError::Intent);
    provider().rejects(
        &CreateOrganization::request(OTHER, "a@example.org", "Example", "A", "B", "1")?,
        ContractError::Scope,
    );
    provider().rejects(&GetOrganization::request(ORG)?, ContractError::Scope);
    customer().rejects(&LockOrganization::request(OTHER)?, ContractError::Scope);
    customer().rejects(&ListOrganizations::request()?, ContractError::Scope);
    customer().rejects(&UpdateOrganization::request(ID)?, ContractError::Missing);
    customer().rejects(
        &UpdateOrganization::request(ID)?.with_null(UpdateOrganization::CUSTOMER_ID)?,
        ContractError::Value,
    );
    customer().rejects(
        &RequestAdminRole::request(ID, "a", "a@example.org", &sample_password(0))?,
        ContractError::Value,
    );
    let no_terms = Case {
        intent: Intent::default()
            .sensitive()
            .partner_access(owner(), Some(ok(OrganizationId::new(ID)))),
        ..customer()
    };
    Case {
        intent: provider()
            .intent
            .partner_access(owner(), Some(ok(OrganizationId::new(ID)))),
        ..customer()
    }
    .rejects(&LockOrganization::request(ID)?, ContractError::Intent);
    no_terms.rejects(
        &RequestAdminRole::request(ID, "a", "a@example.org", &sample_password(16))?,
        ContractError::Intent,
    );
    let path = format!("/partner/v1/organizations/{ID}");
    for data in [
        format!(r#"{{"id":"{ORG}","status":"opened"}}"#),
        format!(
            r#"{{"id":"{ID}","status":"opened","srn":"srn://account.scw.eu/organizations/{OTHER}"}}"#
        ),
        format!(r#"{{"id":"{ID}","status":"opened","srn":"srn://account.scw.eu/projects/{ID}"}}"#),
    ] {
        customer().rejects_body(&GetOrganization::request(ID)?, &path, &data);
    }
    Ok(())
}
