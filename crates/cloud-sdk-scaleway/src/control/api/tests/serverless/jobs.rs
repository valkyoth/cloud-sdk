use super::*;

mod alpha1;
mod alpha2;
mod failures;

const IMAGE: &str = "rg.fr-par.scw.cloud/sample/runner:v3";
const SCHEDULE: Schedule<'_> = Schedule {
    expression: "0 6 * * 1-5",
    timezone: "Europe/Paris",
};
const CRON: &str = r#"{"schedule":"0 6 * * 1-5","timezone":"Europe/Paris"}"#;

fn definition() -> String {
    format!(
        r#"{{"id":"{WORK}","name":"runner","cpu_limit":1000,"memory_limit":2048,"local_storage_capacity":4096,"image_uri":"{IMAGE}","project_id":"{PROJECT}","job_timeout":"600s","region":"fr-par"}}"#
    )
}

fn policy() -> JobPolicy<'static> {
    JobPolicy {
        cpu: Some(1000),
        memory: Some(2048),
        storage: Some(4096),
        image: Some(IMAGE),
        timeout: Some("600s"),
        ..JobPolicy::default()
    }
}

fn run(state: &str) -> String {
    format!(
        r#"{{"id":"{OTHER}","job_definition_id":"{WORK}","state":"{state}","created_at":"2026-02-28T00:00:00Z","region":"fr-par"}}"#
    )
}

fn ended(state: &str, fields: &str) -> String {
    run(state).replace(
        r#""region""#,
        &format!(r#""terminated_at":"{END}",{fields},"region""#),
    )
}

fn start(replicas: u32, retries: u32) -> Change<'static> {
    Change::Job(JobChange::Start {
        definition: rid(WORK),
        replicas,
        retries,
        variables: None,
    })
}

fn stop(observed: RunState) -> Change<'static> {
    Change::Job(JobChange::Stop {
        definition: rid(WORK),
        run: rid(OTHER),
        observed,
    })
}

fn secret(version: &str) -> JobSecret<'_> {
    JobSecret {
        manager: rid(NS),
        version,
        mount: Mount::Variable("REFERENCE"),
    }
}

fn attachment() -> String {
    format!(
        r#"{{"secret_id":"{LINK}","secret_manager_id":"{NS}","secret_manager_version":"2","env_var":{{"name":"REFERENCE"}}}}"#
    )
}

fn second_attachment() -> String {
    attachment().replace(
        r#""env_var""#,
        &format!(r#""job_definition_id":"{WORK}","region":"fr-par","env_var""#),
    )
}
