use super::*;
use ftp::{
    ChangeFtpAccountPassword as RotateFtp, CreateFtpAccount as AddFtp, ListFtpAccounts as Ftp,
    RemoveFtpAccount as RemoveFtp,
};
use mail::{
    ChangeMailAccountPassword as RotateMail, CreateMailAccount as AddMail,
    ListMailAccounts as Mail, RemoveMailAccount as RemoveMail,
};

const DIRECTORY: &str = "/home/owner/public_html/incoming";
const LOGIN: &str = "uploads";
const FTP: &str = r#"{"username":"uploads","path":"/home/owner/public_html/incoming"}"#;
const EMAIL: &str = r#"{"domain":"store.example.test","username":"sales"}"#;
const PRIMARY: HostingDomain<'static> = HostingDomain {
    name: DOMAIN,
    website: None,
};

#[test]
fn password_input_clears_accepted_and_rejected_material() -> Result<()> {
    let mut invalid_utf8 = sample_password(19).into_bytes();
    invalid_utf8.push(0xff);
    for mut bytes in [
        invalid_utf8,
        sample_password(257).into_bytes(),
        format!("{}\n{}", sample_password(10), sample_password(1)).into_bytes(),
        sample_password(5).into_bytes(),
        format!(" {}", sample_password(12)).into_bytes(),
        sample_password(0).into_bytes(),
    ] {
        assert!(HostingPassword::new(&mut bytes).is_err());
        assert!(bytes.iter().all(|b| *b == 0));
    }
    let mut bytes = sample_password(12).into_bytes();
    let guard = HostingPassword::new(&mut bytes)?;
    let req = AddMail::request(HOST, DOMAIN, "sales", guard.expose()?)?;
    assert_eq!(format!("{req:?}"), "Record([redacted])");
    drop(req);
    drop(guard);
    assert_eq!(bytes, [0; 12]);
    Ok(())
}

#[test]
fn ftp_filter_identity_and_root_permissions() -> Result<()> {
    let source = get(&active())?;
    let current = source.data()?;
    let base = format!("{BASE}/hostings/{HOST}/ftp-accounts");
    let filter = manage::<Ftp>(&current, Service::Filter(PRIMARY));
    let req = || {
        Ftp::request(HOST)?
            .with(Ftp::DOMAIN, DOMAIN)?
            .with(Ftp::ORDER_BY, "username_desc")?
            .with(Ftp::PAGE_SIZE, 5)?
            .with(Ftp::PAGE, 1)
    };
    let list = sensitive(&filter).exchange(
        req()?,
        Method::Get,
        &format!("{base}?page=1&page_size=5&order_by=username_desc&domain={DOMAIN}"),
        None,
        &page("ftp_accounts", FTP),
    );
    one(&list);
    let item = list
        .data()?
        .get(ftp::ListFtpAccountsResponse::FTP_ACCOUNTS)?
        .required()?
        .iter()
        .next()
        .ok_or(Missing)??;
    let add = manage::<AddFtp>(
        &current,
        Service::Ftp {
            username: LOGIN,
            path: DIRECTORY,
            current: None,
        },
    );
    let password = sample_password(12);
    let _ = sensitive(&add).exchange(
        AddFtp::request(HOST, LOGIN, DIRECTORY, &password)?,
        Method::Post,
        &base,
        Some(&format!(
            r#"{{"username":"uploads","path":"/home/owner/public_html/incoming","password":"{password}"}}"#
        )),
        FTP,
    );
    let target = Service::Ftp {
        username: LOGIN,
        path: DIRECTORY,
        current: Some(&item),
    };
    let rotate = manage::<RotateFtp>(&current, target);
    let new = || RotateFtp::request(HOST, LOGIN, &password);
    let _ = sensitive(&rotate).exchange(
        new()?,
        Method::Post,
        &format!("{base}/{LOGIN}/change-password"),
        Some(&format!(r#"{{"password":"{password}"}}"#)),
        FTP,
    );
    let delete = manage::<RemoveFtp>(&current, target);
    let _ = cx(&delete).exchange(
        RemoveFtp::request(HOST, LOGIN)?,
        Method::Delete,
        &format!("{base}/{LOGIN}"),
        None,
        FTP,
    );
    sensitive(&filter.change(Change::Observe)).rejects(&req()?, Denied);
    cx(&filter).rejects(&req()?, Denied);
    bad(
        sensitive(&filter),
        req()?,
        &page("ftp_accounts", &FTP.replace(LOGIN, "uploads@other.test")),
        Scope,
    );
    bad(
        sensitive(&filter),
        req()?,
        &page(
            "ftp_accounts",
            &format!("{FTP},{}", FTP.replace(LOGIN, "Uploads")),
        ),
        Duplicate,
    );
    bad(
        sensitive(&rotate),
        new()?,
        &FTP.replace(DIRECTORY, "public_html"),
        Scope,
    );
    bad(
        sensitive(&rotate),
        new()?,
        &FTP.replace(DIRECTORY, "/home/stranger/incoming"),
        Scope,
    );
    bad(
        sensitive(&rotate),
        new()?,
        &FTP.replace(LOGIN, "other"),
        Scope,
    );
    sensitive(&rotate.service(Service::Ftp {
        username: LOGIN,
        path: "public_html",
        current: Some(&item),
    }))
    .rejects(&new()?, Scope);
    cx(&delete.service(Service::Ftp {
        username: LOGIN,
        path: DIRECTORY,
        current: None,
    }))
    .rejects(&RemoveFtp::request(HOST, LOGIN)?, Denied);
    sensitive(&add).rejects(
        &AddFtp::request(HOST, LOGIN, "public_html", &password)?,
        Denied,
    );
    let short = sample_password(5);
    sensitive(&add).rejects(&AddFtp::request(HOST, LOGIN, DIRECTORY, &short)?, Value);
    Ok(())
}

#[test]
fn ftp_rejects_main_user_and_ambiguous_storage() -> Result<()> {
    let source = get(&active())?;
    let current = source.data()?;
    let password = sample_password(12);
    for (name, path, error) in [
        (USER, DIRECTORY, Denied),
        ("OWNER", DIRECTORY, Denied),
        ("owner@store.example.test", DIRECTORY, Denied),
        ("uploads@other.test", DIRECTORY, Scope),
        (LOGIN, "/home/owner2/data", Scope),
        (LOGIN, "/", Scope),
        (LOGIN, "/home/owner/", Value),
        (LOGIN, "public_html//uploads", Value),
        (LOGIN, "public_html/../mail", Value),
        (LOGIN, "public_html/%2f", Value),
        (LOGIN, "public_html\\file", Value),
        (LOGIN, "public_html/.ssh", Value),
        (LOGIN, "file://path", Value),
    ] {
        let add = manage::<AddFtp>(
            &current,
            Service::Ftp {
                username: name,
                path,
                current: None,
            },
        );
        sensitive(&add).rejects(&AddFtp::request(HOST, name, path, &password)?, error);
    }
    Ok(())
}

#[test]
fn mail_compound_identity_and_removal_by_post() -> Result<()> {
    let source = get(&active())?;
    let current = source.data()?;
    let host = format!("{BASE}/hostings/{HOST}");
    let filter = manage::<Mail>(&current, Service::Filter(PRIMARY));
    let req = || {
        Mail::request(HOST)?
            .with(Mail::DOMAIN, DOMAIN)?
            .with(Mail::ORDER_BY, "domain_asc")?
            .with(Mail::PAGE_SIZE, 5)?
            .with(Mail::PAGE, 1)
    };
    let list = sensitive(&filter).exchange(
        req()?,
        Method::Get,
        &format!("{host}/mail-accounts?page=1&page_size=5&order_by=domain_asc&domain={DOMAIN}"),
        None,
        &page("mail_accounts", EMAIL),
    );
    one(&list);
    let item = list
        .data()?
        .get(mail::ListMailAccountsResponse::MAIL_ACCOUNTS)?
        .required()?
        .iter()
        .next()
        .ok_or(Missing)??;
    let add = manage::<AddMail>(
        &current,
        Service::Mail {
            username: "sales",
            domain: PRIMARY,
            current: None,
        },
    );
    let password = sample_password(12);
    let body =
        format!(r#"{{"domain":"store.example.test","username":"sales","password":"{password}"}}"#);
    let _ = sensitive(&add).exchange(
        AddMail::request(HOST, DOMAIN, "sales", &password)?,
        Method::Post,
        &format!("{host}/mail-accounts"),
        Some(&body),
        EMAIL,
    );
    let target = Service::Mail {
        username: "sales",
        domain: PRIMARY,
        current: Some(&item),
    };
    let rotate = manage::<RotateMail>(&current, target);
    let new = || RotateMail::request(HOST, DOMAIN, "sales", &password);
    let _ = sensitive(&rotate).exchange(
        new()?,
        Method::Post,
        &format!("{host}/change-mail-password"),
        Some(&body),
        EMAIL,
    );
    let remove = manage::<RemoveMail>(&current, target);
    let _ = cx(&remove).exchange(
        RemoveMail::request(HOST, DOMAIN, "sales")?,
        Method::Post,
        &format!("{host}/remove-mail-account"),
        Some(EMAIL),
        EMAIL,
    );
    let other = EMAIL.replace(DOMAIN, "other.example.test");
    let pair = format!(r#"{{"mail_accounts":[{EMAIL},{other}],"total_count":"2"}}"#);
    let unfiltered = filter.change(Change::Observe);
    let both = sensitive(&unfiltered).exchange(
        Mail::request(HOST)?,
        Method::Get,
        &format!("{host}/mail-accounts"),
        None,
        &pair,
    );
    assert_eq!(both.page().map(Page::count), Some(2));
    bad(
        sensitive(&filter),
        req()?,
        &page("mail_accounts", &other),
        Scope,
    );
    bad(
        sensitive(&filter),
        req()?,
        &page(
            "mail_accounts",
            &format!("{EMAIL},{}", EMAIL.replace("sales", "Sales")),
        ),
        Duplicate,
    );
    bad(sensitive(&rotate), new()?, &other, Scope);
    bad(
        sensitive(&rotate),
        new()?,
        &EMAIL.replace("sales", "accounting"),
        Scope,
    );
    bad(
        sensitive(&rotate),
        new()?,
        &EMAIL.replacen('{', r#"{"Password":"redacted","#, 1),
        Value,
    );
    sensitive(&add).rejects(
        &AddMail::request(HOST, "other.example.test", "sales", &password)?,
        Denied,
    );
    let other_domain = HostingDomain {
        name: "other.example.test",
        website: None,
    };
    sensitive(&add.service(Service::Mail {
        username: "sales",
        domain: other_domain,
        current: None,
    }))
    .rejects(
        &AddMail::request(HOST, other_domain.name, "sales", &password)?,
        Scope,
    );
    for login in ["sales@other.test", "..", "*", "a..b", "input "] {
        sensitive(&add.service(Service::Mail {
            username: login,
            domain: PRIMARY,
            current: None,
        }))
        .rejects(&AddMail::request(HOST, DOMAIN, login, &password)?, Value);
    }
    sensitive(&rotate.service(Service::Mail {
        username: "sales",
        domain: PRIMARY,
        current: None,
    }))
    .rejects(&new()?, Denied);
    cx(&remove.service(Service::Mail {
        username: "other",
        domain: PRIMARY,
        current: Some(&item),
    }))
    .rejects(&RemoveMail::request(HOST, DOMAIN, "other")?, Scope);
    Ok(())
}

#[test]
fn observing_a_main_ftp_account_does_not_authorize_its_removal() -> Result<()> {
    let source = get(&active())?;
    let current = source.data()?;
    let list = selected::<Ftp>(&current, Change::Observe);
    let response = sensitive(&list).exchange(
        Ftp::request(HOST)?,
        Method::Get,
        &format!("{BASE}/hostings/{HOST}/ftp-accounts"),
        None,
        &page(
            "ftp_accounts",
            r#"{"username":"owner","path":"/home/owner"}"#,
        ),
    );
    let entry = response
        .data()?
        .get(ftp::ListFtpAccountsResponse::FTP_ACCOUNTS)?
        .required()?
        .iter()
        .next()
        .ok_or(Missing)??;
    let remove = manage::<RemoveFtp>(
        &current,
        Service::Ftp {
            username: USER,
            path: "/home/owner",
            current: Some(&entry),
        },
    );
    cx(&remove).rejects(&RemoveFtp::request(HOST, USER)?, Denied);
    Ok(())
}
