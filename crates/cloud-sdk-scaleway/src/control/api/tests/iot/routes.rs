use super::*;

const QUERY: &str = "INSERT INTO readings VALUES ($TOPIC, $PAYLOAD)";
const REST: &str = "https://receiver.example/data";
const TOPIC: &str = "lab/+/input";
const S3_JSON: &str = r#"{"bucket_region":"nl-ams","bucket_name":"iot-archive","object_prefix":"day/","strategy":"per_message"}"#;
const REST_JSON: &str =
    r#"{"verb":"post","uri":"https://receiver.example/data","headers":{"X-Site":"lab"}}"#;
const DB_JSON: &str = r#"{"host":"db.example","port":5432,"dbname":"telemetry","username":"writer","password":"fixture","query":"INSERT INTO readings VALUES ($TOPIC, $PAYLOAD)","engine":"postgresql"}"#;

fn plan(export: Export<'_>) -> RoutePlan<'_> {
    RoutePlan {
        name: "sink",
        topic: TOPIC,
        wildcards: true,
        export,
    }
}

fn route(kind: &str, config: &str) -> String {
    format!(
        r#"{{"id":"{ROUTE}","region":"fr-par","hub_id":"{HUB}","name":"sink","topic":"{TOPIC}","type":"{kind}"{config}}}"#
    )
}

fn full(kind: &str, field: &str, json: &str) -> String {
    route(
        kind,
        &format!(r#","srn":"srn://iot-hub.scw.eu/regions/fr-par/routes/{ROUTE}","{field}":{json}"#),
    )
}

fn body(field: &str, json: &str) -> String {
    format!(r#"{{"name":"sink","hub_id":"{HUB}","topic":"{TOPIC}","{field}":{json}}}"#)
}

fn read(value: &str) -> Result<ControlResponse<GetRoute>> {
    let get = review::<GetRoute>(Action::InspectRoute(id(ROUTE)), Credentials::InspectRoute);
    Ok(cx(&get).exchange(
        GetRoute::request(ROUTE)?,
        Method::Get,
        &format!("{BASE}/routes/{ROUTE}"),
        None,
        value,
    ))
}

fn bucket(prefix: &str) -> Export<'_> {
    Export::Bucket {
        region: Region::NlAms,
        bucket: ok(BucketName::new("iot-archive")),
        prefix,
        overwrite: false,
    }
}

fn db(server: &str) -> Export<'_> {
    Export::Database {
        engine: "postgresql",
        host: server,
        port: 5432,
        database: "telemetry",
        user: "writer",
        query: QUERY,
    }
}

fn rest(uri: &str) -> Export<'_> {
    Export::Rest {
        verb: "post",
        uri,
        headers: &["X-Site"],
    }
}

#[test]
fn export_inventory_and_object_storage() -> Result<()> {
    let path = format!("{BASE}/routes");
    let list = ListRoutes::request()?
        .with(ListRoutes::HUB_ID, HUB)?
        .with(ListRoutes::NAME, "sink")?
        .with(ListRoutes::PAGE, 1)?
        .with(ListRoutes::PAGE_SIZE, 2)?
        .with(ListRoutes::ORDER_BY, "name_asc")?;
    let result = cx(&approved::<ListRoutes>(Action::InspectHub)).exchange(
        list,
        Method::Get,
        &format!("{path}?page=1&page_size=2&order_by=name_asc&hub_id={HUB}&name=sink"),
        None,
        &page("routes", &route("s3", "")),
    );
    assert_eq!(result.page().map(Page::count), Some(1));
    let s3 = CreateRouteRequestS3Config::object()?
        .with(CreateRouteRequestS3Config::BUCKET_REGION, "nl-ams")?
        .with(CreateRouteRequestS3Config::BUCKET_NAME, "iot-archive")?
        .with(CreateRouteRequestS3Config::OBJECT_PREFIX, "day/")?
        .with(CreateRouteRequestS3Config::STRATEGY, "per_message")?;
    let request = CreateRoute::request("sink", HUB, TOPIC)?.with(CreateRoute::S3_CONFIG, &s3)?;
    let policy = plan(bucket("day/"));
    let create = approved::<CreateRoute>(Action::CreateRoute(&policy, 0));
    cx(&create).rejects(
        &CreateRoute::request("sink", HUB, TOPIC)?,
        ContractError::Missing,
    );
    cx(&approved::<CreateRoute>(Action::CreateRoute(
        &RoutePlan {
            wildcards: false,
            ..policy
        },
        0,
    )))
    .rejects(&request, ContractError::Intent);
    cx(&approved::<CreateRoute>(Action::CreateRoute(
        &plan(bucket("../")),
        0,
    )))
    .rejects(&request, ContractError::Value);
    cx(&approved::<CreateRoute>(Action::CreateRoute(&policy, 100)))
        .rejects(&request, ContractError::Limit);
    let no_dual =
        CreateRouteRequestRestConfig::object()?.with(CreateRouteRequestRestConfig::VERB, "post")?;
    cx(&create).rejects(
        &CreateRoute::request("sink", HUB, TOPIC)?
            .with(CreateRoute::S3_CONFIG, &s3)?
            .with(CreateRoute::REST_CONFIG, &no_dual)?,
        ContractError::Combination,
    );
    let source = full("s3", "s3_config", S3_JSON);
    let _ = cx(&create).exchange(
        request,
        Method::Post,
        &path,
        Some(&body("s3_config", S3_JSON)),
        &source,
    );
    let response = read(&source)?;
    let before = response.data()?;
    let dest = format!("{path}/{ROUTE}");
    let update = UpdateRouteRequestS3Config::object()?
        .with(UpdateRouteRequestS3Config::OBJECT_PREFIX, "hour/")?;
    let _ = cx(&approved::<UpdateRoute>(Action::ChangeRoute(
        &before,
        &plan(bucket("hour/")),
    )))
    .exchange(
        UpdateRoute::request(ROUTE)?.with(UpdateRoute::S3_CONFIG, &update)?,
        Method::Patch,
        &dest,
        Some(r#"{"s3_config":{"object_prefix":"hour/"}}"#),
        &source.replace("day/", "hour/"),
    );
    let del = approved::<DeleteRoute>(Action::DestroyRoute(&before));
    cx(&del).rejects(&DeleteRoute::request(OTHER)?, ContractError::Scope);
    let _ = cx(&del).exchange(
        DeleteRoute::request(ROUTE)?,
        Method::Delete,
        &dest,
        None,
        "",
    );
    Ok(())
}

#[test]
fn database_route_requires_new_password_on_retarget() -> Result<()> {
    use CreateRouteRequestDatabaseConfig as D;
    let config = D::object()?
        .with(D::HOST, "db.example")?
        .with(D::PORT, 5432)?
        .with(D::DBNAME, "telemetry")?
        .with(D::USERNAME, "writer")?
        .with(D::PASSWORD, "fixture")?
        .with(D::QUERY, QUERY)?
        .with(D::ENGINE, "postgresql")?;
    let request =
        CreateRoute::request("sink", HUB, TOPIC)?.with(CreateRoute::DB_CONFIG, &config)?;
    let policy = plan(db("db.example"));
    let action = Action::CreateRoute(&policy, 1);
    cx(&approved::<CreateRoute>(action)).rejects(&request, ContractError::Intent);
    let response = full("database", "db_config", DB_JSON);
    let _ = cx(&review::<CreateRoute>(
        action,
        Credentials::DatabasePassword,
    ))
    .exchange(
        request,
        Method::Post,
        &format!("{BASE}/routes"),
        Some(&body("db_config", DB_JSON)),
        &response,
    );
    let result = read(&response)?;
    let current = result.data()?;
    let db_config = current.get(Route::DB_CONFIG)?.required()?;
    assert_eq!(
        format!(
            "{:?}",
            db_config.get(RouteDatabaseConfig::PASSWORD)?.required()?
        ),
        "Observed([redacted])"
    );
    let new = plan(db("other.example"));
    let change = Action::ChangeRoute(&current, &new);
    let update = UpdateRouteRequestDatabaseConfig::object()?
        .with(UpdateRouteRequestDatabaseConfig::HOST, "other.example")?;
    let r = review::<UpdateRoute>(change, Credentials::DatabasePassword);
    cx(&r).rejects(
        &UpdateRoute::request(ROUTE)?.with(UpdateRoute::DB_CONFIG, &update)?,
        ContractError::Intent,
    );
    let update = update.with(UpdateRouteRequestDatabaseConfig::PASSWORD, "replacement")?;
    let _ = cx(&r).exchange(
        UpdateRoute::request(ROUTE)?.with(UpdateRoute::DB_CONFIG, &update)?,
        Method::Patch,
        &format!("{BASE}/routes/{ROUTE}"),
        Some(r#"{"db_config":{"host":"other.example","password":"replacement"}}"#),
        &response
            .replace("db.example", "other.example")
            .replace("fixture", "masked"),
    );
    Ok(())
}

#[test]
fn https_bridge_is_pinned_and_case_insensitive_header_conflicts_fail() -> Result<()> {
    use CreateRouteRequestRestConfig as C;
    let config = C::object()?
        .with(C::VERB, "post")?
        .with(C::URI, REST)?
        .with(C::HEADERS, &[("X-Site", "lab")])?;
    let request =
        CreateRoute::request("sink", HUB, TOPIC)?.with(CreateRoute::REST_CONFIG, &config)?;
    let policy = plan(rest(REST));
    for (keys, error) in [
        (&["Host"][..], ContractError::Value),
        (&["X-Auth-Token"][..], ContractError::Value),
        (&["X-Mqtt-Topic"][..], ContractError::Value),
        (&["X-A", "x-a"][..], ContractError::Duplicate),
    ] {
        let p = plan(Export::Rest {
            verb: "post",
            uri: REST,
            headers: keys,
        });
        cx(&review::<CreateRoute>(
            Action::CreateRoute(&p, 1),
            Credentials::RestHeaders,
        ))
        .rejects(&request, error);
    }
    let create = review::<CreateRoute>(Action::CreateRoute(&policy, 1), Credentials::RestHeaders);
    let response = full("rest", "rest_config", REST_JSON);
    let _ = cx(&create).exchange(
        request,
        Method::Post,
        &format!("{BASE}/routes"),
        Some(&body("rest_config", REST_JSON)),
        &response,
    );
    let result = read(&response)?;
    let current = result.data()?;
    let new = plan(rest("https://new.example/input"));
    let change = Action::ChangeRoute(&current, &new);
    let r = review::<UpdateRoute>(change, Credentials::RestHeaders);
    let update = UpdateRouteRequestRestConfig::object()?.with(
        UpdateRouteRequestRestConfig::URI,
        "https://new.example/input",
    )?;
    cx(&r).rejects(
        &UpdateRoute::request(ROUTE)?.with(UpdateRoute::REST_CONFIG, &update)?,
        ContractError::Intent,
    );
    let update = update.with(UpdateRouteRequestRestConfig::HEADERS, &[("X-Site", "new")])?;
    let _ = cx(&r).exchange(
        UpdateRoute::request(ROUTE)?.with(UpdateRoute::REST_CONFIG, &update)?,
        Method::Patch,
        &format!("{BASE}/routes/{ROUTE}"),
        Some(r#"{"rest_config":{"uri":"https://new.example/input","headers":{"X-Site":"new"}}}"#),
        &response
            .replace(REST, "https://new.example/input")
            .replace("\"lab\"", "\"new\""),
    );
    Ok(())
}

#[test]
fn metadata_patch_cannot_hide_a_different_destination() -> Result<()> {
    let source = full("rest", "rest_config", REST_JSON);
    let response = read(&source)?;
    let old = response.data()?;
    let request = UpdateRoute::request(ROUTE)?.with(UpdateRoute::NAME, "next")?;
    let wrong = RoutePlan {
        name: "next",
        ..plan(rest("https://new.example/input"))
    };
    let forged = Action::ChangeRoute(&old, &wrong);
    cx(&review::<UpdateRoute>(forged, Credentials::InspectRoute))
        .rejects(&request, ContractError::Scope);
    let target = RoutePlan {
        name: "next",
        ..plan(rest(REST))
    };
    let change = Action::ChangeRoute(&old, &target);
    cx(&approved::<UpdateRoute>(change)).rejects(&request, ContractError::Intent);
    let r = review::<UpdateRoute>(change, Credentials::InspectRoute);
    let path = format!("{BASE}/routes/{ROUTE}");
    let payload = r#"{"name":"next"}"#;
    let desired = source.replace("sink", "next");
    for bad in [
        desired.replace(REST, "https://wrong.example/data"),
        desired.replace("X-Site", "X-Added"),
        desired.replace("post", "delete"),
        desired.replace(TOPIC, "#"),
    ] {
        failures::checked(cx(&r), &request, Method::Patch, &path, payload, &bad, None)?;
    }
    let _ = cx(&r).exchange(request, Method::Patch, &path, Some(payload), &desired);
    Ok(())
}

#[test]
fn no_retargeting_or_secret_fields_in_summaries() -> Result<()> {
    let get = review::<GetRoute>(Action::InspectRoute(id(ROUTE)), Credentials::InspectRoute);
    let response = full("rest", "rest_config", REST_JSON);
    for bad in [
        response.replace(HUB, OTHER),
        response.replace(ROUTE, OTHER),
        response.replace("https://", "http://"),
        response.replace("https://", "https://user@"),
        response.replace(REST, "https://api.scaleway.com/data"),
        response.replace(REST, "https://localhost/a"),
        response.replace(REST, "https://127.0.0.1/"),
        response.replace(REST, "https://host.example/path?token=v"),
        response.replace("X-Site", "X-Auth-Token"),
        response.replace("X-Site", "Host"),
        response.replace("X-Site", r#"x-site":"old","X-Site"#),
        response.replace("\"lab\"", r#""a\r\nInjected: yes""#),
        response.replace("lab/+/input", "lab/#/input"),
        response.replace("rest_config", "s3_config"),
    ] {
        cx(&get).rejects_body(
            &GetRoute::request(ROUTE)?,
            &format!("{BASE}/routes/{ROUTE}"),
            &bad,
        );
    }
    let list = approved::<ListRoutes>(Action::InspectHub);
    cx(&list).rejects_body(
        &ListRoutes::request()?.with(ListRoutes::HUB_ID, HUB)?,
        &format!("{BASE}/routes?hub_id={HUB}"),
        &page("routes", &response),
    );
    Ok(())
}
