use super::*;
use crate::control::kafka::v1alpha1::api::*;

fn user() -> String {
    format!(
        r#"{{"cluster_id":"{CLUSTER}","username":"{USER}","region":"fr-par","srn":"srn://kafka.scw.eu/regions/fr-par/clusters/{CLUSTER}/users/{USER}"}}"#
    )
}

#[test]
fn nested_users_and_password_rotation() -> Result<()> {
    let path = format!("{K}/clusters/{CLUSTER}/users");
    let r = review::<ListUsers>(StreamAction::KafkaCluster(id(CLUSTER)));
    let users = approved(&r).exchange(
        ListUsers::request(CLUSTER)?
            .with(ListUsers::PAGE_SIZE, 1)?
            .with(ListUsers::ORDER_BY, "name_asc")?
            .with(ListUsers::NAME, "ingest")?,
        Method::Get,
        &format!("{path}?page_size=1&order_by=name_asc&name=ingest"),
        None,
        &page("users", &user()),
    );
    assert_eq!(users.page().and_then(Page::total), Some(1));
    for bad in [
        user().replace(CLUSTER, OTHER),
        user().replace(&format!("/{CLUSTER}/users/"), &format!("/{OTHER}/users/")),
        user().replace(&format!("/users/{USER}"), "/users/wrong"),
        user().replace("\"username\"", r#""password":"fixture","username""#),
    ] {
        approved(&r).rejects_body(&ListUsers::request(CLUSTER)?, &path, &page("users", &bad));
    }
    let r = review::<UpdateUser>(StreamAction::RotatePassword {
        cluster: id(CLUSTER),
        username: USER,
    });
    let password = sample_password(22);
    approved(&r).rejects(
        &UpdateUser::request(CLUSTER, "other", &password)?,
        ContractError::Scope,
    );
    let short = sample_password(5);
    approved(&r).rejects(
        &UpdateUser::request(CLUSTER, USER, &short)?,
        ContractError::Value,
    );
    let control = format!("{}\n{}", sample_password(7), sample_password(9));
    approved(&r).rejects(
        &UpdateUser::request(CLUSTER, USER, &control)?,
        ContractError::Value,
    );
    let request = UpdateUser::request(CLUSTER, USER, &password)?;
    assert_eq!(format!("{request:?}"), "Record([redacted])");
    let _ = approved(&r).exchange(
        request,
        Method::Patch,
        &format!("{path}/{USER}"),
        Some(&format!(r#"{{"password":"{password}"}}"#)),
        &user(),
    );
    Ok(())
}

#[test]
fn ca_file_is_opaque_and_scoped_and_renewal_is_not_a_download() -> Result<()> {
    let path = format!("{K}/clusters/{CLUSTER}");
    let cert = format!("{path}/certificate-authority");
    let r = review::<GetClusterCertificateAuthority>(StreamAction::KafkaCluster(id(CLUSTER)));
    let file = r#"{"name":"cluster.pem","content_type":"application/x-pem-file","content":"Zml4dHVyZQ=="}"#;
    let response = approved(&r).exchange(
        GetClusterCertificateAuthority::request(CLUSTER)?,
        Method::Get,
        &cert,
        None,
        file,
    );
    let mut buffer = [1; 32];
    assert!(response.with_kafka_ca(&mut buffer, |v| v == b"fixture")?);
    assert_eq!(buffer, [0; 32]);
    let mut small = [1; 2];
    assert_eq!(
        response.with_kafka_ca(&mut small, |_| ()),
        Err(ContractError::Limit)
    );
    assert_eq!(small, [0; 2]);
    for invalid in [
        file.replace("cluster.pem", "../unsafe.pem"),
        file.replace("Zml4dHVyZQ==", ""),
        file.replace("==", "!!"),
        file.replace("\"name\"", &format!(r#""cluster_id":"{OTHER}","name""#)),
    ] {
        approved(&r).rejects_body(
            &GetClusterCertificateAuthority::request(CLUSTER)?,
            &cert,
            &invalid,
        );
    }
    let renewal = RenewClusterCertificateAuthority::request(CLUSTER)?;
    approved(&r).rejects(&renewal, ContractError::Intent);
    let renew =
        review::<RenewClusterCertificateAuthority>(StreamAction::RenewAuthority(id(CLUSTER)));
    let _ = approved(&renew).exchange(
        renewal,
        Method::Post,
        &format!("{path}/renew-certificate-authority"),
        Some("{}"),
        "",
    );
    Ok(())
}
