//! Public, global v1alpha1 only. Unknown rows cannot inherit a nearby policy.
use super::*;

pub(super) fn operation(s: Subject<'_>, spec: &Spec) -> Result<&'static str> {
    spec.verify(s.destination)?;
    let op = contract(spec)?;
    if s.destination.locality() != Locality::Global {
        return Err(ContractError::Route);
    }
    if spec.sensitive_read && !s.intent.sensitive {
        return Err(ContractError::Intent);
    }
    if (spec.method != Method::Get || spec.sensitive_read) && s.account().project().is_none() {
        return Err(ContractError::Scope);
    }
    Ok(op)
}

fn contract(spec: &Spec) -> Result<&'static str> {
    if spec.owner != 70
        || spec.service.as_str() != "qaas"
        || spec.version != ApiVersion::V1Alpha1
        || spec.experimental
        || !spec.locations.admits(Locality::Global)
    {
        return Err(ContractError::Route);
    }
    let op = spec
        .key
        .strip_prefix("qaas/v1alpha1/Api/")
        .ok_or(ContractError::Route)?;
    let (operation, template) = match op {
        "CancelJob" => ("cancel_job", "/jobs/{job_id}/cancel"),
        "CancelProcess" => ("cancel_process", "/processes/{process_id}/cancel"),
        "CreateJob" => ("create_job", "/jobs"),
        "CreateModel" => ("create_model", "/models"),
        "CreateProcess" => ("create_process", "/processes"),
        "CreateSession" => ("create_session", "/sessions"),
        "DeleteJob" => ("delete_job", "/jobs/{job_id}"),
        "DeleteProcess" => ("delete_process", "/processes/{process_id}"),
        "DeleteSession" => ("delete_session", "/sessions/{session_id}"),
        "GetApplication" => ("get_application", "/applications/{application_id}"),
        "GetBooking" => ("get_booking", "/bookings/{booking_id}"),
        "GetJob" => ("get_job", "/jobs/{job_id}"),
        "GetJobCircuit" => ("get_job_circuit", "/jobs/{job_id}/circuit"),
        "GetModel" => ("get_model", "/models/{model_id}"),
        "GetPlatform" => ("get_platform", "/platforms/{platform_id}"),
        "GetProcess" => ("get_process", "/processes/{process_id}"),
        "GetSession" => ("get_session", "/sessions/{session_id}"),
        "ListApplications" => ("list_applications", "/applications"),
        "ListBookings" => ("list_bookings", "/bookings"),
        "ListJobResults" => ("list_job_results", "/jobs/{job_id}/results"),
        "ListJobs" => ("list_jobs", "/jobs"),
        "ListModels" => ("list_models", "/models"),
        "ListPlatforms" => ("list_platforms", "/platforms"),
        "ListProcessResults" => ("list_process_results", "/processes/{process_id}/results"),
        "ListProcesses" => ("list_processes", "/processes"),
        "ListSessionACLs" => ("list_session_ac_ls", "/sessions/{session_id}/acls"),
        "ListSessions" => ("list_sessions", "/sessions"),
        "TerminateSession" => ("terminate_session", "/sessions/{session_id}/terminate"),
        "UpdateBooking" => ("update_booking", "/bookings/{booking_id}"),
        "UpdateJob" => ("update_job", "/jobs/{job_id}"),
        "UpdateProcess" => ("update_process", "/processes/{process_id}"),
        "UpdateSession" => ("update_session", "/sessions/{session_id}"),
        _ => return Err(ContractError::Route),
    };
    if spec.operation.as_str().strip_prefix("qaas_v1alpha1_api_") != Some(operation)
        || spec.template.strip_prefix("/qaas/v1alpha1") != Some(template)
    {
        return Err(ContractError::Route);
    }
    let (method, risk, sensitive) = match op {
        "GetApplication" | "ListApplications" | "GetPlatform" | "ListPlatforms" => {
            (Method::Get, Risk::Read, false)
        }
        "GetBooking" | "GetJob" | "GetJobCircuit" | "GetModel" | "GetProcess" | "GetSession"
        | "ListBookings" | "ListJobResults" | "ListJobs" | "ListModels" | "ListProcessResults"
        | "ListProcesses" | "ListSessionACLs" | "ListSessions" => (Method::Get, Risk::Read, true),
        "CreateJob" | "CreateModel" | "CreateProcess" | "CreateSession" => {
            (Method::Post, Risk::BillableMutation, true)
        }
        "CancelJob" | "CancelProcess" | "TerminateSession" => {
            (Method::Post, Risk::Destructive, true)
        }
        "DeleteJob" | "DeleteProcess" | "DeleteSession" => {
            (Method::Delete, Risk::Destructive, false)
        }
        "UpdateBooking" | "UpdateJob" | "UpdateProcess" => (Method::Patch, Risk::Mutation, true),
        "UpdateSession" => (Method::Patch, Risk::BillableDestructive, true),
        _ => return Err(ContractError::Route),
    };
    let collection = match op {
        "ListApplications" => Some("applications"),
        "ListBookings" => Some("bookings"),
        "ListJobResults" => Some("job_results"),
        "ListJobs" => Some("jobs"),
        "ListModels" => Some("models"),
        "ListPlatforms" => Some("platforms"),
        "ListProcessResults" => Some("process_results"),
        "ListProcesses" => Some("processes"),
        "ListSessionACLs" => Some("acls"),
        "ListSessions" => Some("sessions"),
        _ => None,
    };
    let body = if matches!(method, Method::Get | Method::Delete) {
        schema::Body::None
    } else {
        schema::Body::Json
    };
    if method != spec.method
        || risk != spec.risk
        || spec.precondition != (method != Method::Get)
        || spec.sensitive_read != sensitive
        || spec.body != body
        || !matches!(
            (method == Method::Delete, spec.reply),
            (true, schema::Reply::Empty204) | (false, schema::Reply::Json200)
        )
        || spec.pages.map(|p| p.name) != collection
        || spec.pages.is_some_and(|p| {
            p.style != schema::Paging::PageSize
                || p.maximum != 100
                || p.kind != schema::Collection::Array
                || !matches!(p.total, schema::Total::Body)
        })
    {
        return Err(ContractError::Route);
    }
    Ok(op)
}

#[test]
fn source_and_route_drift_cannot_inherit_an_existing_review() {
    use crate::control::qaas::v1alpha1::api as q;
    use schema::Source;
    assert_eq!(contract(&q::GetPlatform::SPEC), Ok("GetPlatform"));
    for wrong in [
        schema::Spec {
            operation: q::GetJob::SPEC.operation,
            ..q::GetPlatform::SPEC
        },
        schema::Spec {
            experimental: true,
            ..q::GetPlatform::SPEC
        },
        schema::Spec {
            sensitive_read: true,
            ..q::GetPlatform::SPEC
        },
        schema::Spec {
            owner: 14,
            ..q::GetPlatform::SPEC
        },
        schema::Spec {
            key: "qaas/v1alpha1/Api/Unexpected",
            ..q::GetPlatform::SPEC
        },
        schema::Spec {
            template: "/qaas/v1alpha1/platforms",
            ..q::GetPlatform::SPEC
        },
        schema::Spec {
            method: Method::Post,
            ..q::GetPlatform::SPEC
        },
        schema::Spec {
            version: ApiVersion::V1,
            ..q::GetPlatform::SPEC
        },
        schema::Spec {
            body: schema::Body::Json,
            ..q::GetPlatform::SPEC
        },
        schema::Spec {
            risk: Risk::Mutation,
            ..q::GetPlatform::SPEC
        },
        schema::Spec {
            reply: schema::Reply::Empty204,
            ..q::GetPlatform::SPEC
        },
        schema::Spec {
            precondition: true,
            ..q::GetPlatform::SPEC
        },
        schema::Spec {
            pages: q::ListPlatforms::SPEC.pages,
            ..q::GetPlatform::SPEC
        },
    ] {
        assert_eq!(contract(&wrong), Err(ContractError::Route));
    }
}
