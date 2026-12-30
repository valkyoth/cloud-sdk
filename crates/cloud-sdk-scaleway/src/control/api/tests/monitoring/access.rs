use super::deployments::current;
use super::*;
use d::*;

#[test]
fn endpoint_visibility_service_and_last_access_are_separate() -> Result<()> {
    let response = current()?;
    let old = response.data()?;
    let expected = Service {
        account: project(),
        deployment: id(DV),
        endpoint: id(ENDPOINT),
        exposure: Exposure::Private(id(PN)),
        name: "grafana",
        port: 443,
        url: "https://viz.example.test",
    };
    old.check_dataviz_service(expected)?;
    for wrong in [
        Service {
            endpoint: id(OTHER),
            ..expected
        },
        Service {
            exposure: Exposure::Public,
            ..expected
        },
        Service {
            url: "https://other.example.test",
            ..expected
        },
        Service {
            port: 8443,
            ..expected
        },
    ] {
        assert_eq!(old.check_dataviz_service(wrong), Err(ContractError::Scope));
    }
    let public = InputEndpointSpecPublicDetails::object()?;
    let spec = InputEndpointSpec::object()?.with(InputEndpointSpec::PUBLIC, &public)?;
    let _=alpha(&review::<CreateEndpoint>(Action::Deployment(&old,Change::AddEndpoint(Exposure::Public)))).exchange(
        CreateEndpoint::request(DV,&spec)?,Method::Post,&format!("{D}/endpoints"),
        Some(&format!(r#"{{"deployment_id":"{DV}","endpoint_spec":{{"public":{{}}}}}}"#)),
        &format!(r#"{{"id":"{OTHER}","region":"fr-par","public":{{}},"private_network":null,"services":[{{"name":"grafana","port":8443,"url":"https://public.example.test:8443"}}]}}"#));
    let req = DeleteEndpoint::request(ENDPOINT)?;
    alpha(&review::<DeleteEndpoint>(Action::Deployment(
        &old,
        Change::RemoveEndpoint(id(ENDPOINT), false),
    )))
    .rejects(&req, ContractError::Intent);
    let _ = alpha(&review::<DeleteEndpoint>(Action::Deployment(
        &old,
        Change::RemoveEndpoint(id(ENDPOINT), true),
    )))
    .exchange(
        req,
        Method::Delete,
        &format!("{D}/endpoints/{ENDPOINT}"),
        None,
        "",
    );
    Ok(())
}

#[test]
fn users_are_bound_to_deployment_and_exact_username() -> Result<()> {
    let response = current()?;
    let old = response.data()?;
    let user = Action::Deployment(&old, Change::User("viewer"));
    let path = format!("{D}/deployments/{DV}/users");
    let row = format!(
        r#"{{"username":"viewer","deployment_id":"{DV}","region":"fr-par","srn":"srn://dataviz.scw.eu/regions/fr-par/deployments/{DV}/users/viewer"}}"#
    );
    let _ = alpha(&review::<ListUsers>(Action::Deployment(
        &old,
        Change::Inventory,
    )))
    .exchange(
        ListUsers::request(DV)?
            .with(ListUsers::PAGE, 1)?
            .with(ListUsers::PAGE_SIZE, 2)?
            .with(ListUsers::NAME, "view")?,
        Method::Get,
        &format!("{path}?page=1&page_size=2&name=view"),
        None,
        &page("users", &row),
    );
    let initial = sample_password(15);
    let _ = alpha(&review::<CreateUser>(user)).exchange(
        CreateUser::request(DV, "viewer", &initial)?,
        Method::Post,
        &path,
        Some(&format!(
            r#"{{"username":"viewer","password":"{initial}"}}"#
        )),
        &row,
    );
    let reset = review::<UpdateUser>(user);
    let changed = sample_password(16);
    alpha(&reset).rejects(
        &UpdateUser::request(OTHER, "viewer", &changed)?,
        ContractError::Scope,
    );
    alpha(&reset).rejects(
        &UpdateUser::request(DV, "manager", &changed)?,
        ContractError::Scope,
    );
    let short = sample_password(5);
    alpha(&reset).rejects(
        &UpdateUser::request(DV, "viewer", &short)?,
        ContractError::Value,
    );
    let _ = alpha(&reset).exchange(
        UpdateUser::request(DV, "viewer", &changed)?,
        Method::Patch,
        &format!("{path}/viewer"),
        Some(&format!(r#"{{"password":"{changed}"}}"#)),
        &row,
    );
    let _ = alpha(&review::<DeleteUser>(user)).exchange(
        DeleteUser::request(DV, "viewer")?,
        Method::Delete,
        &format!("{path}/viewer"),
        None,
        "",
    );
    Ok(())
}

#[test]
fn certificate_install_list_get_and_delete_are_distinct_from_ca_download() -> Result<()> {
    let response = current()?;
    let old = response.data()?;
    let path = format!("{D}/deployments/{DV}/certificates");
    let pem = "-----BEGIN CERTIFICATE-----\nYWJj\n-----END CERTIFICATE-----\n";
    let quoted = r#"-----BEGIN CERTIFICATE-----\nYWJj\n-----END CERTIFICATE-----\n"#;
    let row = format!(
        r#"{{"id":"{CERT}","name":"client","content":"{quoted}","deployment_id":"{DV}","region":"fr-par","srn":"srn://dataviz.scw.eu/regions/fr-par/deployments/{DV}/certificates/{CERT}"}}"#
    );
    let trust = Action::Deployment(&old, Change::Trust("client", pem));
    let _ = alpha(&review::<CreateCertificate>(trust)).exchange(
        CreateCertificate::request(DV, "client", pem)?,
        Method::Post,
        &path,
        Some(&format!(r#"{{"name":"client","content":"{quoted}"}}"#)),
        &row,
    );
    let private = pem.replace("CERTIFICATE", "PRIVATE KEY");
    alpha(&review::<CreateCertificate>(Action::Deployment(
        &old,
        Change::Trust("client", &private),
    )))
    .rejects(
        &CreateCertificate::request(DV, "client", &private)?,
        ContractError::Value,
    );
    let _ = alpha(&review::<ListCertificates>(Action::Deployment(
        &old,
        Change::Inventory,
    )))
    .exchange(
        ListCertificates::request(DV)?
            .with(ListCertificates::ORDER_BY, "created_at_desc")?
            .with(ListCertificates::NAME, "client")?,
        Method::Get,
        &format!("{path}?order_by=created_at_desc&name=client"),
        None,
        &page("certificates", &row),
    );
    let read = Action::Deployment(&old, Change::Certificate(id(CERT)));
    let _ = alpha(&review::<GetCertificate>(read)).exchange(
        GetCertificate::request(DV, CERT)?,
        Method::Get,
        &format!("{path}/{CERT}"),
        None,
        &row,
    );
    let _ = alpha(&review::<DeleteCertificate>(read)).exchange(
        DeleteCertificate::request(DV, CERT)?,
        Method::Delete,
        &format!("{path}/{CERT}"),
        None,
        "",
    );
    let ca = alpha(&review::<DownloadDeploymentCertificateAuthority>(
        Action::Deployment(&old, Change::Authority),
    ))
    .exchange(
        DownloadDeploymentCertificateAuthority::request(DV)?,
        Method::Get,
        &format!("{D}/deployments/{DV}/certificate-authority"),
        None,
        r#"{"name":"ca.crt","content_type":"application/octet-stream","content":"YWJj"}"#,
    );
    let mut scratch = [0x55; 32];
    ca.with_dataviz_ca(&mut scratch, |bytes| assert_eq!(bytes, b"abc"))?;
    assert_eq!(scratch, [0; 32]);
    let mut small = [0x55; 2];
    assert_eq!(
        ca.with_dataviz_ca(&mut small, |_| ()),
        Err(ContractError::Limit)
    );
    assert_eq!(small, [0; 2]);
    Ok(())
}
