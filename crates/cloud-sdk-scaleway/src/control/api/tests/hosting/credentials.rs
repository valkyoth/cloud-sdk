use super::*;
use api::{CreateSession as Login, ResetHostingPassword as Rotate};

#[test]
fn session_uses_the_reviewed_dashboard_and_never_opens_it() -> Result<()> {
    let source = get(&active())?;
    let plan = source.data()?;
    let action = selected::<Login>(&plan, Change::Session(DASH));
    let case = sensitive(&action);
    let req = || Login::request(HOST);
    let url = format!("{DASH}/login/?session=synthetic");
    let result = case.exchange(
        req()?,
        Method::Post,
        &format!("{BASE}/hostings/{HOST}/sessions"),
        Some("{}"),
        &format!(r#"{{"url":"{url}"}}"#),
    );
    result.with_hosting_session(|value| assert_eq!(value, url))?;
    cx(&action).rejects(&req()?, Denied);
    sensitive(&action.change(Change::Session("https://panel.example.test")))
        .rejects(&req()?, Scope);
    sensitive(&action.change(Change::Session("https://panel.example.test:2083/login")))
        .rejects(&req()?, Value);
    sensitive(&action.current(&plan, "unreviewed")).rejects(&req()?, Scope);
    for (url, error) in [
        ("https://panel.example.test.evil.test:2083/login", Scope),
        ("https://panel.example.test:2096/login", Scope),
        ("http://panel.example.test/login", Value),
        ("https://user@panel.example.test/login", Value),
        ("https://panel.example.test:2083/", Value),
        ("https://panel.example.test:2083/login#fragment", Value),
    ] {
        bad(case, req()?, &format!(r#"{{"url":"{url}"}}"#), error);
    }
    Ok(())
}

#[test]
fn password_decoding_is_scoped_canonical_and_wipes_every_buffer() -> Result<()> {
    let reply = active().replace("password_b64\":null", r#"password_b64":"WFhYWA==""#);
    let source = get(&reply)?;
    let plan = source.data()?;
    let user = plan.get(api::Hosting::USER)?.required()?;
    let mut scratch = [1; 32];
    user.with_hosting_password(&mut scratch, |bytes| assert_eq!(bytes, b"XXXX"))?;
    assert_eq!(scratch, [0; 32]);
    let action = selected::<Rotate>(&plan, Change::ResetPassword);
    let case = sensitive(&action);
    cx(&action).rejects(&Rotate::request(HOST)?, Denied);
    let path = format!("{BASE}/hostings/{HOST}/reset-password");
    for reply in [
        r#"{"one_time_password_b64":"WFhYWA=="}"#,
        r#"{"one_time_password":"XXXX"}"#,
        r#"{"one_time_password":"XXXX","one_time_password_b64":"WFhYWA=="}"#,
    ] {
        let response = case.exchange(
            Rotate::request(HOST)?,
            Method::Post,
            &path,
            Some("{}"),
            reply,
        );
        let view = response.data()?;
        scratch.fill(1);
        view.with_hosting_password(&mut scratch, |bytes| assert_eq!(bytes, b"XXXX"))?;
        assert_eq!(scratch, [0; 32]);
    }
    let mut short = [1; 3];
    assert_eq!(user.with_hosting_password(&mut short, |_| ()), Err(Limit));
    assert_eq!(short, [0; 3]);
    for (reply, error) in [
        (r#"{"one_time_password_b64":"?invalid"}"#, Value),
        (
            r#"{"one_time_password_b64":"WFhYWA==","one_time_password":"YYYY"}"#,
            Combination,
        ),
        (r#"{"one_time_password_b64":"/w=="}"#, Value),
        (r#"{"one_time_password_b64":"Cg=="}"#, Value),
        (r#"{"one_time_password_b64":""}"#, Missing),
        ("{}", Missing),
    ] {
        bad(case, Rotate::request(HOST)?, reply, error);
    }
    bad(
        case,
        Rotate::request(HOST)?,
        &format!(r#"{{"one_time_password_b64":"{}"}}"#, "A".repeat(1400)),
        Limit,
    );
    Ok(())
}
