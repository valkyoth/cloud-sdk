use super::*;

const FILTERS: &str = r#"{"publish":{"policy":"accept","topics":["site/+/temperature"]},"subscribe":{"policy":"accept","topics":[]}}"#;

pub(super) fn item() -> String {
    format!(
        concat!(
            r#"{{"id":"{}","srn":"srn://iot-hub.scw.eu/regions/fr-par/devices/{}","region":"fr-par","#,
            r#""hub_id":"{}","name":"meter","status":"enabled","description":"lab","is_connected":false,"#,
            r#""allow_insecure":false,"allow_multiple_connections":false,"has_custom_certificate":false,"message_filters":{}}}"#
        ),
        DEVICE, DEVICE, HUB, FILTERS
    )
}

pub(super) fn issuance() -> String {
    format!(
        r#"{{"device":{},"certificate":{{"crt":{CRT_JSON},"key":{KEY_JSON}}}}}"#,
        item()
    )
}

pub(super) fn policy() -> DevicePolicy<'static> {
    DevicePolicy {
        allow_insecure: false,
        multiple: false,
        publish: Filters::Accept(&["site/+/temperature"]),
        subscribe: Filters::Accept(&[]),
        templates: false,
    }
}

fn rule<'a>(
    policy: &'a str,
    topics: &'a [&'a str],
) -> Result<Record<'a, DeviceMessageFiltersRuleInput>> {
    DeviceMessageFiltersRuleInput::object()?
        .with(DeviceMessageFiltersRuleInput::POLICY, policy)?
        .with(DeviceMessageFiltersRuleInput::TOPICS, topics)
}

fn rules<'a>(
    publish: &'a Record<'a, DeviceMessageFiltersRuleInput>,
    subscribe: &'a Record<'a, DeviceMessageFiltersRuleInput>,
) -> Result<Record<'a, DeviceMessageFiltersInput>> {
    DeviceMessageFiltersInput::object()?
        .with(DeviceMessageFiltersInput::PUBLISH, publish)?
        .with(DeviceMessageFiltersInput::SUBSCRIBE, subscribe)
}

#[test]
fn provision_and_inventory_device() -> Result<()> {
    let path = format!("{BASE}/devices");
    let list = ListDevices::request()?
        .with(ListDevices::HUB_ID, HUB)?
        .with(ListDevices::NAME, "meter")?
        .with(ListDevices::ALLOW_INSECURE, false)?
        .with(ListDevices::STATUS, "enabled")?
        .with(ListDevices::PAGE_SIZE, 2)?
        .with(ListDevices::PAGE, 1)?
        .with(ListDevices::ORDER_BY, "name_asc")?;
    let result = cx(&approved::<ListDevices>(Action::InspectHub)).exchange(
        list,Method::Get,
        &format!("{path}?page=1&page_size=2&order_by=name_asc&name=meter&hub_id={HUB}&allow_insecure=false&status=enabled"),
        None,&page("devices",&item()));
    assert_eq!(result.page().map(Page::count), Some(1));
    let hub = read_hub(&hub())?;
    let before = hub.data()?;
    let policy = policy();
    let action = Action::CreateDevice {
        hub: &before,
        name: "meter",
        policy: &policy,
    };
    let publish = rule("accept", &["site/+/temperature"])?;
    let subscribe = rule("accept", &[])?;
    let filters = rules(&publish, &subscribe)?;
    let request = CreateDevice::request("meter", HUB, false, false, &filters)?
        .with(CreateDevice::DESCRIPTION, "lab")?;
    cx(&approved::<CreateDevice>(action)).rejects(&request, ContractError::Intent);
    let response = cx(&review::<CreateDevice>(action,Credentials::IssueDevice)).exchange(
        request,Method::Post,&path,
        Some(&format!(r#"{{"name":"meter","hub_id":"{HUB}","allow_insecure":false,"allow_multiple_connections":false,"message_filters":{FILTERS},"description":"lab"}}"#)),
        &issuance());
    let cert = response
        .data()?
        .get(CreateDeviceResponse::CERTIFICATE)?
        .required()?;
    assert_eq!(
        format!("{:?}", cert.get(Certificate::KEY)?.required()?),
        "Observed([redacted])"
    );
    assert!(
        response.with_device_identity(id(HUB), |id, crt, key| id == DEVICE
            && crt == CRT
            && key.contains("RklYVFVSRQ=="))?
    );
    Ok(())
}

#[test]
fn credential_boundaries() -> Result<()> {
    let path = format!("{BASE}/devices/{DEVICE}");
    let cert = format!("{path}/certificate");
    let inspect = Action::InspectDevice(id(DEVICE));
    let get = GetDeviceCertificate::request(DEVICE)?;
    let result = format!(r#"{{"device":{},"certificate_pem":{CRT_JSON}}}"#, item());
    let read = review::<GetDeviceCertificate>(inspect, Credentials::InspectDevice);
    let read = cx(&read);
    let _ = read.exchange(get, Method::Get, &cert, None, &result);
    for invalid in [
        result.replace(CRT_JSON, KEY_JSON),
        result.replace("QUJD", "????"),
        result.replace("QUJD", ""),
        issuance(),
    ] {
        read.rejects_body(&GetDeviceCertificate::request(DEVICE)?, &cert, &invalid);
    }
    let old = read_device(&item())?;
    let before = old.data()?;
    let pin = Action::PinDevice(&before, CRT);
    let setter = SetDeviceCertificate::request(DEVICE, CRT)?;
    cx(&review::<SetDeviceCertificate>(
        pin,
        Credentials::InspectDevice,
    ))
    .rejects(&setter, ContractError::Intent);
    let _ = cx(&review::<SetDeviceCertificate>(pin, Credentials::PinDevice)).exchange(
        setter,
        Method::Put,
        &cert,
        Some(&format!(r#"{{"certificate_pem":{CRT_JSON}}}"#)),
        &result.replace(
            "has_custom_certificate\":false",
            "has_custom_certificate\":true",
        ),
    );
    let renew = Action::RenewDevice(&before);
    let key = RenewDeviceCertificate::request(DEVICE)?;
    cx(&review::<RenewDeviceCertificate>(
        renew,
        Credentials::IssueDevice,
    ))
    .rejects(&key, ContractError::Intent);
    let result = cx(&review::<RenewDeviceCertificate>(
        renew,
        Credentials::RotateDevice,
    ))
    .exchange(
        key,
        Method::Post,
        &format!("{path}/renew-certificate"),
        Some("{}"),
        &issuance(),
    );
    assert!(result.with_device_identity(id(HUB), id(DEVICE), |d, c, _| d == DEVICE && c == CRT)?);
    Ok(())
}

#[test]
fn restricted_activation_and_reviewed_move() -> Result<()> {
    let path = format!("{BASE}/devices/{DEVICE}");
    let old = read_device(&item())?;
    let before = old.data()?;
    let weaker = DevicePolicy {
        allow_insecure: true,
        multiple: true,
        ..policy()
    };
    let insecure = item()
        .replace("allow_insecure\":false", "allow_insecure\":true")
        .replace(
            "allow_multiple_connections\":false",
            "allow_multiple_connections\":true",
        );
    let change = Action::ChangeDevice {
        before: &before,
        policy: &weaker,
        move_to: None,
    };
    let updated = cx(&approved::<UpdateDevice>(change)).exchange(
        UpdateDevice::request(DEVICE)?
            .with(UpdateDevice::ALLOW_INSECURE, true)?
            .with(UpdateDevice::ALLOW_MULTIPLE_CONNECTIONS, true)?
            .with_null(UpdateDevice::DESCRIPTION)?,
        Method::Patch,
        &path,
        Some(r#"{"description":null,"allow_insecure":true,"allow_multiple_connections":true}"#),
        &insecure.replace("\"lab\"", "\"\""),
    );
    let current = updated.data()?;
    let disabled = cx(&approved::<DisableDevice>(Action::Deactivate(&current))).exchange(
        DisableDevice::request(DEVICE)?,
        Method::Post,
        &format!("{path}/disable"),
        Some("{}"),
        &insecure.replace("enabled", "disabled"),
    );
    let off = disabled.data()?;
    cx(&approved::<EnableDevice>(Action::Activate(&off, &policy())))
        .rejects(&EnableDevice::request(DEVICE)?, ContractError::Scope);
    let _ = cx(&approved::<EnableDevice>(Action::Activate(&off, &weaker))).exchange(
        EnableDevice::request(DEVICE)?,
        Method::Post,
        &format!("{path}/enable"),
        Some("{}"),
        &insecure,
    );
    let destination = Review::new::<GetHub>(
        project(),
        Region::FrPar,
        Some(id(OTHER)),
        Action::InspectHub,
        Credentials::None,
    );
    let target = cx(&destination).exchange(
        GetHub::request(OTHER)?,
        Method::Get,
        &format!("{BASE}/hubs/{OTHER}"),
        None,
        &hub().replace(HUB, OTHER),
    );
    let target = target.data()?;
    let move_to = UpdateDevice::request(DEVICE)?.with(UpdateDevice::HUB_ID, OTHER)?;
    let policy = policy();
    let review = |move_to| {
        approved::<UpdateDevice>(Action::ChangeDevice {
            before: &before,
            policy: &policy,
            move_to,
        })
    };
    cx(&review(None)).rejects(&move_to, ContractError::Intent);
    let currency = ok(CurrencyCode::new("EUR"));
    assert!(PlanCost::new(currency, 2, 100, 99).is_err());
    let quote = ok(PlanCost::new(currency, 2, 100, 120));
    let _ = cx(&review(Some((&target, MoveCost::Quoted(&quote))))).exchange(
        move_to,
        Method::Patch,
        &path,
        Some(&format!(r#"{{"hub_id":"{OTHER}"}}"#)),
        &item().replace(HUB, OTHER),
    );
    let _ = cx(&approved::<DeleteDevice>(Action::DestroyDevice(&before))).exchange(
        DeleteDevice::request(DEVICE)?,
        Method::Delete,
        &path,
        None,
        "",
    );
    Ok(())
}

#[test]
fn filters_fail_closed_on_policy_mismatch_or_malformed_templates() -> Result<()> {
    let v = read_device(&item())?;
    let old = v.data()?;
    for (topic, error) in [
        ("a+/", ContractError::Value),
        ("#/a", ContractError::Value),
        ("a/##", ContractError::Value),
        ("a/\0", ContractError::Value),
        ("{{device.name}}/#", ContractError::Intent),
    ] {
        let list = [topic];
        let policy = DevicePolicy {
            publish: Filters::Accept(&list),
            ..policy()
        };
        let action = Action::ChangeDevice {
            before: &old,
            policy: &policy,
            move_to: None,
        };
        let a = rule("accept", &list)?;
        let b = rule("accept", &[])?;
        let rules = rules(&a, &b)?;
        cx(&approved::<UpdateDevice>(action)).rejects(
            &UpdateDevice::request(DEVICE)?.with(UpdateDevice::MESSAGE_FILTERS, &rules)?,
            error,
        );
    }
    let publish = rule("accept", &["site/+/temperature"])?;
    let reject = rule("reject", &[])?;
    let rules = rules(&publish, &reject)?;
    let allowed = policy();
    let action = Action::ChangeDevice {
        before: &old,
        policy: &allowed,
        move_to: None,
    };
    let request = UpdateDevice::request(DEVICE)?.with(UpdateDevice::MESSAGE_FILTERS, &rules)?;
    cx(&approved::<UpdateDevice>(action)).rejects(&request, ContractError::Scope);
    let list = approved::<ListDevices>(Action::InspectHub);
    cx(&list).rejects(&ListDevices::request()?, ContractError::Scope);
    let r = approved::<GetDevice>(Action::InspectDevice(id(DEVICE)));
    for bad in [
        item().replace(HUB, OTHER),
        item().replace(DEVICE, OTHER),
        item().replace("/devices/", "/routes/"),
        item().replace("site/+", "site/#"),
        item().replace("accept", "unknown"),
        item().replace("site/+", "{{ not.valid }}"),
        issuance(),
    ] {
        cx(&r).rejects_body(
            &GetDevice::request(DEVICE)?,
            &format!("{BASE}/devices/{DEVICE}"),
            &bad,
        );
    }
    Ok(())
}
