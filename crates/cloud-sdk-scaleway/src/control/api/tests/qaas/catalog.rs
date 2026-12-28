use super::*;

pub(super) fn platform() -> String {
    format!(
        r#"{{"id":"{PLATFORM}","name":"demo","provider_name":"vendor","backend_name":"example","type":"qpu","technology":"photonic","availability":"available","max_qubit_count":2,"max_shot_count":3,"max_circuit_count":4,"price_per_hour":{{"currency_code":"EUR","units":"1","nanos":0}},"is_bookable":true,"booking_requirement":{{"min_duration":"20s","max_duration":"60s","max_booking_per_day":1}},"srn":"srn://quantum.scw.eu/platforms/{PLATFORM}"}}"#
    )
}

pub(super) fn application() -> String {
    format!(
        r#"{{"id":"{APP}","name":"demo","type":"vqe","compatible_platform_ids":["{PLATFORM}"],"input_template":"{{}}"}}"#
    )
}

#[test]
fn catalog_matches_availability_compatibility_and_limits() -> Result<()> {
    let details = read(
        q::GetPlatform::request(PLATFORM)?,
        &format!("platforms/{PLATFORM}"),
        &platform(),
    );
    let view = details.data()?;
    assert!(view.qaas_limits(id(PLATFORM))? == LIMITS);
    assert_eq!(
        view.qaas_limits(id(OTHER)).err(),
        Some(ContractError::Scope)
    );
    let _ = read(
        q::ListPlatforms::request()?
            .with(q::ListPlatforms::PAGE_SIZE, 10)?
            .with(q::ListPlatforms::PLATFORM_TYPE, "qpu")?
            .with(q::ListPlatforms::PLATFORM_TECHNOLOGY, "photonic")?
            .with(q::ListPlatforms::BACKEND_NAME, "example")?
            .with(q::ListPlatforms::PROVIDER_NAME, "vendor")?
            .with(q::ListPlatforms::NAME, "demo")?
            .with(q::ListPlatforms::PAGE, 1)?
            .with(q::ListPlatforms::ORDER_BY, "name_asc")?,
        "platforms?provider_name=vendor&backend_name=example&name=demo&platform_type=qpu&platform_technology=photonic&page=1&page_size=10&order_by=name_asc",
        &page("platforms", &platform()),
    );
    let app = read(
        q::GetApplication::request(APP)?,
        &format!("applications/{APP}"),
        &application(),
    );
    let selected = app.data()?;
    assert!(matches!(
        selected.qaas_compatibility(id(APP), id(PLATFORM))?,
        QaasEvidence::Compatibility { .. }
    ));
    for (app, target) in [(APP, OTHER), (OTHER, PLATFORM)] {
        assert_eq!(
            selected.qaas_compatibility(id(app), id(target)).err(),
            Some(ContractError::Scope)
        );
    }
    let _ = read(
        q::ListApplications::request()?
            .with(q::ListApplications::NAME, "demo")?
            .with(q::ListApplications::APPLICATION_TYPE, "vqe")?
            .with(q::ListApplications::PAGE, 1)?
            .with(q::ListApplications::PAGE_SIZE, 2)?
            .with(q::ListApplications::ORDER_BY, "type_desc")?,
        "applications?name=demo&application_type=vqe&page=1&page_size=2&order_by=type_desc",
        &page("applications", &application()),
    );
    Ok(())
}

#[test]
fn models_only_return_an_inert_reference() -> Result<()> {
    let reply = format!(
        r#"{{"id":"{MODEL}","project_id":"{PROJECT}","url":"https://storage.example.test/result"}}"#
    );
    let req = || q::CreateModel::request(PROJECT, OPAQUE);
    let _ = run(
        &review(&req()?, QaasChange::CreateModel).priced(price()),
        req()?,
        Method::Post,
        "models",
        Some(&format!(
            r#"{{"project_id":"{PROJECT}","payload":"opaque-fixture"}}"#
        )),
        &reply,
    );
    let get = read(
        q::GetModel::request(MODEL)?,
        &format!("models/{MODEL}"),
        &reply,
    );
    assert!(
        get.data()?
            .get(q::Model::URL)?
            .required()?
            .inspect(|s| s == "https://storage.example.test/result")?
    );
    let _ = read(
        q::ListModels::request(PROJECT)?
            .with(q::ListModels::PAGE, 1)?
            .with(q::ListModels::PAGE_SIZE, 1)?
            .with(q::ListModels::ORDER_BY, "created_at_desc")?,
        &format!("models?project_id={PROJECT}&page=1&page_size=1&order_by=created_at_desc"),
        &page("models", &reply),
    );
    Ok(())
}
