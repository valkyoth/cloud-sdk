use super::*;
use mq::{
    CreateUser as Add, DeleteUser as Remove, DownloadDeploymentCertificateAuthority as CA,
    ListUsers as List, UpdateUser as Rotate,
};

fn user(username: &str) -> String {
    format!(r#"{{"deployment_id":"{DEP}","username":"{username}","region":"fr-par"}}"#)
}

fn list_users() -> Result<ControlResponse<List>> {
    let list = List::request(DEP)?
        .with(List::NAME, "back")?
        .with(List::PAGE, 1)?
        .with(List::PAGE_SIZE, 5)?
        .with(List::ORDER_BY, "name_asc")?;
    let response = get(&active())?;
    let current = response.data()?;
    protected(&review::<List>(Some(DEP))).rejects(&list, Denied);
    let choice = review::<List>(Some(DEP)).current(&current);
    cx(&choice).rejects(&list, Denied);
    let account = format!(
        r#"{{"deployment_id":"{DEP}","username":"backup","region":"fr-par","srn":"srn://messageq.scw.eu/regions/fr-par/deployments/{DEP}/users/backup"}}"#
    );
    let result = protected(&choice).exchange(
        list,
        Method::Get,
        &format!("{BASE}/deployments/{DEP}/users?page=1&page_size=5&order_by=name_asc&name=back"),
        None,
        &page("users", &account),
    );
    one(&result);
    Ok(result)
}

#[test]
fn operator_management_is_bound_to_both_deployment_and_username() -> Result<()> {
    let root = format!("{BASE}/deployments/{DEP}/users");
    let response = get(&active())?;
    let current = response.data()?;
    let choice = review::<Add>(Some(DEP))
        .current(&current)
        .change(Change::AddUser("ops$"));
    let mut synthetic = sample_password(16).into_bytes();
    with_password(&mut synthetic, |password| -> Result<()> {
        let request = Add::request(DEP, "ops$", password)?;
        assert_eq!(format!("{request:?}"), "Record([redacted])");
        cx(&choice).rejects(&request, Denied);
        let _ = protected(&choice).exchange(
            request,
            Method::Post,
            &root,
            Some(&format!(r#"{{"username":"ops$","password":"{password}"}}"#)),
            &format!(
                r#"{{"deployment_id":"{DEP}","username":"ops$","region":"fr-par","srn":"srn://messageq.scw.eu/regions/fr-par/deployments/{DEP}/users/ops$"}}"#
            ),
        );
        Ok(())
    })??;
    assert!(synthetic.as_slice() == [0; 16]);
    let unconfirmed = review::<Rotate>(Some(DEP)).change(Change::RotatePassword("ops$"));
    let password = sample_password(12);
    protected(&unconfirmed).rejects(&Rotate::request(DEP, "ops$", &password)?, Denied);
    let choice = review::<Rotate>(Some(DEP))
        .current(&current)
        .change(Change::RotatePassword("ops$"));
    let mut synthetic = sample_password(16).into_bytes();
    with_password(&mut synthetic, |password| -> Result<()> {
        let request = Rotate::request(DEP, "ops$", password)?;
        cx(&choice).rejects(&request, Denied);
        let _ = protected(&choice).exchange(
            request,
            Method::Patch,
            &format!("{root}/ops%24"),
            Some(&format!(r#"{{"password":"{password}"}}"#)),
            &user("ops$"),
        );
        Ok(())
    })??;
    assert!(synthetic.as_slice() == [0; 16]);
    let observed = list_users()?;
    let entries = observed
        .data()?
        .get(mq::ListUsersResponse::USERS)?
        .required()?;
    let retained = entries.iter().next().ok_or(Missing)??;
    let removal = Change::RemoveUser {
        username: "ops$",
        retained: &retained,
    };
    let choice = review::<Remove>(Some(DEP))
        .current(&current)
        .change(removal);
    let _ = protected(&choice).exchange(
        Remove::request(DEP, "ops$")?,
        Method::Delete,
        &format!("{root}/ops%24"),
        None,
        "",
    );
    protected(&choice).rejects(&Remove::request(DEP, "other")?, Denied);
    let same = Change::RemoveUser {
        username: "backup",
        retained: &retained,
    };
    protected(&choice.change(same)).rejects(&Remove::request(DEP, "backup")?, Denied);
    Ok(())
}

#[test]
fn opaque_ca_uses_caller_storage_and_never_chooses_a_path() -> Result<()> {
    let response = get(&active())?;
    let current = response.data()?;
    protected(&review::<CA>(Some(DEP))).rejects(&CA::request(DEP)?, Denied);
    let approval = review::<CA>(Some(DEP)).current(&current);
    let case = protected(&approval);
    let request = CA::request(DEP)?;
    cx(&approval).rejects(&request, Denied);
    case.rejects(&CA::request(OTHER)?, Scope);
    let file =
        r#"{"name":"cluster.crt","content_type":"application/x-x509-ca-cert","content":"Q0E="}"#;
    let result = case.exchange(
        request,
        Method::Get,
        &format!("{BASE}/deployments/{DEP}/certificate-authority"),
        None,
        file,
    );
    let ca = result.data()?;
    let mut scratch = [7; 32];
    ca.with_rabbitmq_ca(&mut scratch, |bytes| assert_eq!(bytes, b"CA"))?;
    assert_eq!(scratch, [0; 32]);
    let mut short = [7; 1];
    assert_eq!(ca.with_rabbitmq_ca(&mut short, |_| ()), Err(Limit));
    assert_eq!(short, [0]);
    for reply in [
        file.replace("Q0E=", "!bad"),
        file.replace("Q0E=", ""),
        file.replace("cluster.crt", "../cluster.crt"),
        file.replace("application/x-x509-ca-cert", "text/html"),
    ] {
        bad(case, CA::request(DEP)?, &reply, Value);
    }
    bad(
        case,
        CA::request(DEP)?,
        &file.replacen('{', &format!(r#"{{"deployment_id":"{OTHER}","#), 1),
        Scope,
    );
    Ok(())
}

#[test]
fn secret_input_is_wiped_and_no_admin_access_is_inferred() -> Result<()> {
    for mut bytes in [[0; 16], [255; 16], [b' '; 16]] {
        assert_eq!(with_password(&mut bytes, |_| ()), Err(Value));
        assert_eq!(bytes, [0; 16]);
    }
    let mut excess = sample_password(257).into_bytes();
    assert_eq!(with_password(&mut excess, |_| ()), Err(Limit));
    assert!(excess.as_slice() == [0; 257]);
    let response = get(&active())?;
    let current = response.data()?;
    let choice = review::<Add>(Some(DEP))
        .current(&current)
        .change(Change::AddUser("ops"));
    let case = protected(&choice);
    let password = sample_password(12);
    let (short, last) = password.split_at_checked(11).ok_or(Value)?;
    let with_newline = format!("{short}\n{last}");
    case.rejects(&Add::request(DEP, "ops", short)?, Value);
    case.rejects(&Add::request(DEP, "ops", &with_newline)?, Value);
    case.rejects(&Add::request(DEP, "other", &password)?, Denied);
    case.rejects(&Add::request(OTHER, "ops", &password)?, Scope);
    protected(&choice.change(Change::AddUser("")))
        .rejects(&Add::request(DEP, "", &password)?, Value);
    for (reply, error) in [
        (user("other"), Scope),
        (user("ops").replace(DEP, OTHER), Scope),
        (user("ops").replace("fr-par", "nl-ams"), Scope),
        (
            user("ops").replacen('{', r#"{"password":"unrequested","#, 1),
            Value,
        ),
    ] {
        bad(case, Add::request(DEP, "ops", &password)?, &reply, error);
    }
    let list = review::<List>(Some(DEP)).current(&current);
    let case = protected(&list);
    bad(
        case,
        List::request(DEP)?.with(List::NAME, "back")?,
        &page("users", &user("ops")),
        Scope,
    );
    bad(
        case,
        List::request(DEP)?,
        &page("users", &format!("{},{}", user("ops"), user("ops"))),
        Duplicate,
    );
    let spoof = user("ops").replacen(
        '{',
        &format!(
            r#"{{"srn":"srn://messageq.scw.eu/regions/fr-par/deployments/{OTHER}/users/ops","#
        ),
        1,
    );
    bad(case, List::request(DEP)?, &page("users", &spoof), Scope);
    Ok(())
}
