use super::*;
use q::CreateSessionRequestBookingDemand as Demand;

pub(super) fn proof<'a>(request: &'a Record<'a, q::CreateSession>) -> QaasReview<'a> {
    review(request, QaasChange::CreateSession)
        .evidence(QaasEvidence::Platform(id(PLATFORM)))
        .state("available")
        .duration_limit(dur("60s"))
        .priced(price())
}

#[test]
fn booked_session_review_includes_slot_model_and_duration() -> Result<()> {
    let demand = Demand::object()?
        .with(Demand::STARTED_AT, START)?
        .with(Demand::FINISHED_AT, END)?
        .with(Demand::DESCRIPTION, "demo")?
        .with(Demand::TIME_ZONE, "Europe/Paris")?;
    let make = || {
        q::CreateSession::request(PROJECT, PLATFORM, "30s")?
            .with(q::CreateSession::NAME, "demo")?
            .with(q::CreateSession::MAX_IDLE_DURATION, "10s")?
            .with(q::CreateSession::TAGS, &["one"])?
            .with(q::CreateSession::DEDUPLICATION_ID, "once")?
            .with(q::CreateSession::BOOKING_DEMAND, &demand)?
            .with(q::CreateSession::MODEL_ID, MODEL)?
            .with(q::CreateSession::PARAMETERS, SETTINGS)
    };
    let wire = format!(
        r#"{{"project_id":"{PROJECT}","platform_id":"{PLATFORM}","name":"demo","max_idle_duration":"10s","max_duration":"30s","tags":["one"],"deduplication_id":"once","booking_demand":{{"started_at":"{START}","finished_at":"{END}","description":"demo","time_zone":"Europe/Paris"}},"model_id":"{MODEL}","parameters":"{{\"fixture\":true}}"}}"#
    );
    let reply = plus(
        &session("starting"),
        &format!(
            r#""booking_id":"{BOOKING}","deduplication_id":"once","model_id":"{MODEL}","parameters":"{{\"fixture\":true}}""#
        ),
    );
    let _ = run(
        &proof(&make()?).booking(booking()).model(id(MODEL)),
        make()?,
        Method::Post,
        "sessions",
        Some(&wire),
        &reply,
    );
    let direct = || q::CreateSession::request(PROJECT, PLATFORM, "30s");
    let _ = run(
        &proof(&direct()?),
        direct()?,
        Method::Post,
        "sessions",
        Some(&format!(
            r#"{{"project_id":"{PROJECT}","platform_id":"{PLATFORM}","max_duration":"30s"}}"#
        )),
        &session("running"),
    );
    Ok(())
}

#[test]
fn sessions_with_repeated_filters_and_paginated_acls() -> Result<()> {
    let _ = read(
        q::GetSession::request(SESSION)?,
        &format!("sessions/{SESSION}"),
        &session("running"),
    );
    let _ = read(
        q::ListSessions::request(PROJECT)?
            .with(q::ListSessions::PLATFORM_ID, PLATFORM)?
            .with(q::ListSessions::TAGS, &["one"])?
            .with(q::ListSessions::PAGE, 1)?
            .with(q::ListSessions::PAGE_SIZE, 5)?
            .with(q::ListSessions::ORDER_BY, "created_at_asc")?,
        &format!(
            "sessions?platform_id={PLATFORM}&tags=one&page=1&page_size=5&order_by=created_at_asc&project_id={PROJECT}"
        ),
        &page("sessions", &session("running")),
    );
    let acl = || {
        q::ListSessionACLs::request(SESSION)?
            .with(q::ListSessionACLs::PAGE, 1)?
            .with(q::ListSessionACLs::PAGE_SIZE, 100)?
            .with(q::ListSessionACLs::ORDER_BY, "access_asc")
    };
    let _ = run(
        &review(&acl()?, QaasChange::Inspect).evidence(session_ev()),
        acl()?,
        Method::Get,
        &format!("sessions/{SESSION}/acls?page=1&page_size=100&order_by=access_asc"),
        None,
        &page("acls", r#""read_job""#),
    );
    Ok(())
}

#[test]
fn repricing_termination_and_removal_require_separate_permits() -> Result<()> {
    let path = format!("sessions/{SESSION}");
    let update = || {
        q::UpdateSession::request(SESSION)?
            .with(q::UpdateSession::MAX_IDLE_DURATION, "10s")?
            .with(q::UpdateSession::MAX_DURATION, "30.000s")?
            .with(q::UpdateSession::NAME, "demo")?
            .with(q::UpdateSession::TAGS, &["one"])
    };
    let _ = run(
        &review(&update()?, QaasChange::UpdateSession)
            .evidence(session_ev())
            .state("running")
            .previous_durations(dur("20s"), Some(dur("5s")))
            .duration_limit(dur("60s"))
            .priced(price()),
        update()?,
        Method::Patch,
        &path,
        Some(
            r#"{"name":"demo","max_idle_duration":"10s","max_duration":"30.000s","tags":["one"]}"#,
        ),
        &session("running"),
    );
    let stop = || q::TerminateSession::request(SESSION);
    let _ = run(
        &review(&stop()?, QaasChange::TerminateSession)
            .evidence(session_ev())
            .state("running")
            .include_dependents(),
        stop()?,
        Method::Post,
        &format!("{path}/terminate"),
        Some("{}"),
        &session("stopping"),
    );
    let delete = || q::DeleteSession::request(SESSION);
    let _ = run(
        &review(&delete()?, QaasChange::DeleteSession)
            .evidence(session_ev())
            .state("stopped")
            .include_dependents(),
        delete()?,
        Method::Delete,
        &path,
        None,
        "",
    );
    Ok(())
}

#[test]
fn booking_scope_and_description_only_patch() -> Result<()> {
    let path = format!("bookings/{BOOKING}");
    let selected = QaasEvidence::Booking(id(BOOKING));
    let get = || q::GetBooking::request(BOOKING);
    let _ = run(
        &review(&get()?, QaasChange::Inspect).evidence(selected),
        get()?,
        Method::Get,
        &path,
        None,
        &slot("validated"),
    );
    let project_only = || q::ListBookings::request()?.with(q::ListBookings::PROJECT_ID, PROJECT);
    let _ = run(
        &review(&project_only()?, QaasChange::Inspect),
        project_only()?,
        Method::Get,
        &format!("bookings?project_id={PROJECT}"),
        None,
        &page("bookings", &slot("validated")),
    );
    let list = || {
        q::ListBookings::request()?
            .with(q::ListBookings::PROJECT_ID, PROJECT)?
            .with(q::ListBookings::PLATFORM_ID, PLATFORM)?
            .with(q::ListBookings::PAGE, 1)?
            .with(q::ListBookings::PAGE_SIZE, 10)?
            .with(q::ListBookings::ORDER_BY, "started_at_desc")
    };
    let _ = run(
        &review(&list()?, QaasChange::Inspect).evidence(QaasEvidence::Platform(id(PLATFORM))),
        list()?,
        Method::Get,
        &format!(
            "bookings?project_id={PROJECT}&platform_id={PLATFORM}&page=1&page_size=10&order_by=started_at_desc"
        ),
        None,
        &page("bookings", &slot("waiting")),
    );
    let edit = || q::UpdateBooking::request(BOOKING)?.with(q::UpdateBooking::DESCRIPTION, "demo");
    let _ = run(
        &review(&edit()?, QaasChange::UpdateBooking)
            .evidence(selected)
            .state("validated"),
        edit()?,
        Method::Patch,
        &path,
        Some(r#"{"description":"demo"}"#),
        &slot("validated"),
    );
    Ok(())
}
