use super::*;

fn create<'a>(publish: bool, resale: bool) -> Result<Record<'a, reg::CreateContact>> {
    reg::CreateContact::request(reg::CreateContactFields {
        project_id: PROJECT,
        legal_form: "individual",
        firstname: "Example",
        lastname: "Holder",
        email: "owner@example.test",
        phone_number: "+33.123456789",
        address_line_1: "Example Street 1",
        zip: "75000",
        city: "Paris",
        country: "FR",
        resale,
        whois_opt_in: publish,
    })
}

#[test]
fn create_get_and_edit_a_private_contact() -> Result<()> {
    let response = contact();
    let create_body = format!(
        r#"{{"project_id":"{PROJECT}","legal_form":"individual","firstname":"Example","lastname":"Holder","email":"owner@example.test","phone_number":"+33.123456789","address_line_1":"Example Street 1","zip":"75000","city":"Paris","country":"FR","resale":false,"whois_opt_in":false}}"#
    );
    let _ = run(
        &review(&create(false, false)?, DnsChange::CreateContact),
        create(false, false)?,
        Method::Post,
        "contacts",
        Some(&create_body),
        &response,
    );
    let path = format!("contacts/{CONTACT}");
    let _ = read(reg::GetContact::request(CONTACT)?, &path, &response);
    let update = || {
        reg::UpdateContact::request(CONTACT)?
            .with(reg::UpdateContact::EMAIL, "new@example.test")?
            .with(reg::UpdateContact::WHOIS_OPT_IN, false)
    };
    let _ = run(
        &review(&update()?, DnsChange::UpdateContact),
        update()?,
        Method::Patch,
        &path,
        Some(r#"{"email":"new@example.test","whois_opt_in":false}"#),
        &response.replace("owner@", "new@"),
    );
    Ok(())
}

#[test]
fn contact_role_maps_filters_and_compatibility_report() -> Result<()> {
    let names = [NAME];
    let request = reg::ListContacts::request()?
        .with(reg::ListContacts::PROJECT_ID, PROJECT)?
        .with(reg::ListContacts::DOMAIN, NAME)?
        .with(reg::ListContacts::ROLE, "owner")?
        .with(reg::ListContacts::COMPATIBILITY_DOMAINS, &names)?
        .with(reg::ListContacts::COMPATIBILITY_ROLE, "owner")?;
    let item = format!(
        r#"{{"contact":{},"roles":{{"{NAME}":{{"is_owner":true}}}},"domains_count":"1","compatibility_states":{{"{NAME}":"compatible"}}}}"#,
        contact()
    );
    let _ = read(
        request,
        &format!(
            "contacts?domain={NAME}&project_id={PROJECT}&role=owner&compatibility_domains={NAME}&compatibility_role=owner"
        ),
        &page("contacts", &item),
    );
    let check = || {
        reg::CheckContactsCompatibility::request()?
            .with(reg::CheckContactsCompatibility::DOMAINS, &names)?
            .with(reg::CheckContactsCompatibility::OWNER_CONTACT_ID, CONTACT)
    };
    let _ = run(
        &review(&check()?, DnsChange::CheckContacts),
        check()?,
        Method::Post,
        "check-contacts-compatibility",
        Some(&format!(
            r#"{{"domains":["{NAME}"],"owner_contact_id":"{CONTACT}"}}"#
        )),
        r#"{"compatible":false,"owner_check_result":{"compatible":false,"state":"missing_parameters","findings":[{"tld":"test","state":"missing_parameters","missing_field":"state"}]}}"#,
    );
    let change =
        || reg::UpdateDomain::request(NAME)?.with(reg::UpdateDomain::TECHNICAL_CONTACT_ID, CONTACT);
    let updated = domain().replace(
        r#""epp_code":[]"#,
        &format!(r#""technical_contact":{}"#, contact()),
    );
    let _ = run(
        &review(&change()?, DnsChange::AssignContacts)
            .evidence(registrar(DnsChange::AssignContacts)),
        change()?,
        Method::Patch,
        &format!("domains/{NAME}"),
        Some(&format!(r#"{{"technical_contact_id":"{CONTACT}"}}"#)),
        &updated,
    );
    Ok(())
}

#[test]
fn pii_authorization_and_unapproved_publication_fail_locally() -> Result<()> {
    let request = reg::GetContact::request(CONTACT)?;
    Case {
        intent: Intent::default(),
        ..cx()
    }
    .rejects(&request, ContractError::Intent);
    for req in [create(true, false)?, create(false, true)?] {
        approved(&review(&req, DnsChange::CreateContact)).rejects(&req, ContractError::Intent);
    }
    let req = reg::UpdateContact::request(CONTACT)?.with(reg::UpdateContact::COUNTRY, "NL")?;
    approved(&review(&req, DnsChange::UpdateContact)).rejects(&req, ContractError::Combination);
    let req = reg::UpdateContact::request(CONTACT)?
        .with(reg::UpdateContact::EMAIL, "bad\n@example.test")?;
    approved(&review(&req, DnsChange::UpdateContact)).rejects(&req, ContractError::Value);
    let req =
        reg::UpdateDomain::request(NAME)?.with(reg::UpdateDomain::OWNER_CONTACT_ID, CONTACT)?;
    approved(
        &review(&req, DnsChange::AssignContacts).evidence(registrar(DnsChange::AssignContacts)),
    )
    .rejects(&req, ContractError::Combination);
    let req = reg::ListContacts::request()?
        .with(reg::ListContacts::PROJECT_ID, PROJECT)?
        .with(reg::ListContacts::COMPATIBILITY_ROLE, "owner")?;
    cx().rejects(&req, ContractError::Combination);
    Ok(())
}
