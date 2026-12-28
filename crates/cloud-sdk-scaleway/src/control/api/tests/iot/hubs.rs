use super::*;

fn plan() -> HubSettings<'static> {
    HubSettings {
        name: "sensors",
        plan: "plan_dedicated",
        disable_events: false,
        prefix: "$SCW/events",
        provision: false,
    }
}

#[test]
fn scoped_hubs_and_billable_lifecycle() -> Result<()> {
    let list = ListHubs::request()?
        .with(ListHubs::PROJECT_ID, PROJECT)?
        .with(ListHubs::ORGANIZATION_ID, ORG)?
        .with(ListHubs::PAGE, 1)?
        .with(ListHubs::PAGE_SIZE, 2)?
        .with(ListHubs::ORDER_BY, "name_asc")?
        .with(ListHubs::NAME, "sensors")?;
    let path = format!("{BASE}/hubs");
    let filter = format!(
        "page=1&page_size=2&order_by=name_asc&project_id={PROJECT}&organization_id={ORG}&name=sensors"
    );
    let data = cx(&approved::<ListHubs>(Action::Hubs)).exchange(
        list,
        Method::Get,
        &format!("{path}?{filter}"),
        None,
        &page("hubs", &hub()),
    );
    assert_eq!(data.page().and_then(Page::total), Some(1));
    let plan = plan();
    let _ = cx(&approved::<CreateHub>(Action::CreateHub(&plan))).exchange(
        CreateHub::request("sensors",PROJECT,"plan_dedicated")?
            .with(CreateHub::DISABLE_EVENTS,false)?
            .with(CreateHub::EVENTS_TOPIC_PREFIX,"$SCW/events")?,
        Method::Post,&path,
        Some(&format!(r#"{{"name":"sensors","project_id":"{PROJECT}","product_plan":"plan_dedicated","disable_events":false,"events_topic_prefix":"$SCW/events"}}"#)),
        &hub().replace("ready","enabling"),
    );
    let current = read_hub(&hub())?;
    let before = current.data()?;
    let path = format!("{path}/{HUB}");
    let target = HubSettings {
        plan: "plan_ha",
        disable_events: true,
        ..plan
    };
    let change = Action::ChangeHub {
        before: &before,
        settings: &target,
    };
    let _ = cx(&approved::<UpdateHub>(change)).exchange(
        UpdateHub::request(HUB)?
            .with(UpdateHub::PRODUCT_PLAN, "plan_ha")?
            .with(UpdateHub::DISABLE_EVENTS, true)?,
        Method::Patch,
        &path,
        Some(r#"{"product_plan":"plan_ha","disable_events":true}"#),
        &hub()
            .replace("plan_dedicated", "plan_ha")
            .replace("disable_events\":false", "disable_events\":true"),
    );
    let power = Action::PowerHub(&before);
    cx(&approved::<EnableHub>(power)).rejects(&EnableHub::request(HUB)?, ContractError::Intent);
    let response = cx(&approved::<DisableHub>(power)).exchange(
        DisableHub::request(HUB)?,
        Method::Post,
        &format!("{path}/disable"),
        Some("{}"),
        &hub()
            .replace("ready", "disabled")
            .replace("enabled\":true", "enabled\":false")
            .replace("count\":2", "count\":0"),
    );
    let disabled = response.data()?;
    let _ = cx(&approved::<EnableHub>(Action::PowerHub(&disabled))).exchange(
        EnableHub::request(HUB)?,
        Method::Post,
        &format!("{path}/enable"),
        Some("{}"),
        &hub(),
    );
    let delete = |devices| {
        approved::<DeleteHub>(Action::DestroyHub {
            before: &before,
            devices,
        })
    };
    cx(&delete(false)).rejects(&DeleteHub::request(HUB)?, ContractError::Intent);
    let request = DeleteHub::request(HUB)?.with(DeleteHub::DELETE_DEVICES, true)?;
    cx(&delete(false)).rejects(&request, ContractError::Intent);
    let _ = cx(&delete(true)).exchange(
        request,
        Method::Delete,
        &format!("{path}?delete_devices=true"),
        None,
        "",
    );
    Ok(())
}

#[test]
fn explicit_authority_rotation_precedes_automatic_enrollment() -> Result<()> {
    let path = format!("{BASE}/hubs/{HUB}/ca");
    let r = review::<GetHubCA>(Action::InspectHub, Credentials::InspectAuthority);
    let response = cx(&r).exchange(
        GetHubCA::request(HUB)?,
        Method::Get,
        &path,
        None,
        &format!(r#"{{"ca_cert_pem":{CRT_JSON}}}"#),
    );
    assert!(
        response
            .data()?
            .get(GetHubCAResponse::CA_CERT_PEM)?
            .required()?
            .inspect(|s| s == CRT)?
    );
    let current = read_hub(&hub())?;
    let old = current.data()?;
    let auto = HubSettings {
        provision: true,
        ..plan()
    };
    let update = UpdateHub::request(HUB)?.with(UpdateHub::ENABLE_DEVICE_AUTO_PROVISIONING, true)?;
    let invalid = Action::ChangeHub {
        before: &old,
        settings: &auto,
    };
    cx(&approved::<UpdateHub>(invalid)).rejects(&update, ContractError::Intent);
    let change = Action::InstallAuthority {
        before: &old,
        ca: CRT,
        challenge: PROOF,
    };
    let set = SetHubCA::request(HUB, CRT, PROOF)?;
    cx(&approved::<SetHubCA>(change)).rejects(&set, ContractError::Intent);
    let r = review::<SetHubCA>(change, Credentials::ReplaceAuthority);
    let custom = hub().replace("has_custom_ca\":false", "has_custom_ca\":true");
    let rotated = cx(&r).exchange(
        set,
        Method::Post,
        &path,
        Some(&format!(
            r#"{{"ca_cert_pem":{CRT_JSON},"challenge_cert_pem":{PROOF_JSON}}}"#
        )),
        &custom,
    );
    let before = rotated.data()?;
    let result = cx(&approved::<UpdateHub>(Action::ChangeHub {
        before: &before,
        settings: &auto,
    }))
    .exchange(
        update,
        Method::Patch,
        &format!("{BASE}/hubs/{HUB}"),
        Some(r#"{"enable_device_auto_provisioning":true}"#),
        &custom.replace("provisioning\":false", "provisioning\":true"),
    );
    let live = result.data()?;
    let blocked = Action::InstallAuthority {
        before: &live,
        ca: CRT,
        challenge: PROOF,
    };
    cx(&review::<SetHubCA>(blocked, Credentials::ReplaceAuthority))
        .rejects(&SetHubCA::request(HUB, CRT, PROOF)?, ContractError::Intent);
    let repeated = Action::InstallAuthority {
        before: &old,
        ca: CRT,
        challenge: CRT,
    };
    cx(&review::<SetHubCA>(repeated, Credentials::ReplaceAuthority)).rejects(
        &SetHubCA::request(HUB, CRT, CRT)?,
        ContractError::Combination,
    );
    Ok(())
}

#[test]
fn no_cross_project_parent_or_reused_approval() -> Result<()> {
    let get = GetHub::request(HUB)?;
    let r = approved::<GetHub>(Action::InspectHub);
    let case = cx(&r);
    Case {
        intent: Intent::default().iot(&r),
        ..case
    }
    .rejects(&get, ContractError::Intent);
    Case {
        intent: case.intent.accept_contract(),
        ..case
    }
    .rejects(&get, ContractError::Intent);
    let issue = Review::new::<GetHub>(
        org(),
        Region::FrPar,
        Some(id(HUB)),
        Action::InspectHub,
        Credentials::None,
    );
    cx(&issue).rejects(&get, ContractError::Scope);
    case.rejects(&GetHub::request(OTHER)?, ContractError::Scope);
    case.rejects(&DisableHub::request(HUB)?, ContractError::Intent);
    let list = approved::<ListHubs>(Action::Hubs);
    cx(&list).rejects(&ListHubs::request()?, ContractError::Scope);
    cx(&list).rejects(
        &ListHubs::request()?.with(ListHubs::PROJECT_ID, ORG)?,
        ContractError::Scope,
    );
    cx(&list).rejects(
        &ListHubs::request()?
            .with(ListHubs::PROJECT_ID, PROJECT)?
            .with(ListHubs::PAGE_SIZE, 101)?,
        ContractError::Limit,
    );
    let item = hub();
    for invalid in [
        item.replace(ORG, OTHER),
        item.replace(PROJECT, OTHER),
        item.replace(HUB, OTHER),
        item.replace("fr-par", "nl-ams"),
        item.replace("/hubs/", "/devices/"),
        item.replace(".scw.cloud", ".scw.cloud.invalid"),
        item.replace("count\":2", "count\":5"),
        item.replace("provisioning\":false", "provisioning\":true"),
        item.replace("$SCW/events", "test/#"),
        item.replace("plan_dedicated", "plan_unknown"),
        item.replace("iot.fr-par", "user@iot.fr-par"),
    ] {
        case.rejects_body(&get, &format!("{BASE}/hubs/{HUB}"), &invalid);
    }
    let beta = HubTwinsGraphiteConfigInput::object()?.with(
        HubTwinsGraphiteConfigInput::PUSH_URI,
        "https://logs.example",
    )?;
    cx(&approved::<CreateHub>(Action::CreateHub(&plan()))).rejects(
        &CreateHub::request("sensors", PROJECT, "plan_dedicated")?
            .with(CreateHub::TWINS_GRAPHITE_CONFIG, &beta)?,
        ContractError::Combination,
    );
    Ok(())
}
