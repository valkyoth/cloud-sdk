use super::*;
use crate::control::domain::v2beta1::registrar::{
    InboundTransfer, ListInboundTransfers as Transfers, ListInboundTransfersResponse as Results,
    ListTasks,
};
use alloc::string::String;

const DOMAIN: &str = "example.test";
const FIRST: &str = "33333333-3333-4333-8333-333333333333";
const SECOND: &str = "44444444-4444-4444-8444-444444444444";

fn path(number: u32) -> String {
    format!(
        "/domain/v2beta1/inbound-transfers?page={number}&page_size=1&project_id={PROJECT}&organization_id={ORG}&domain={DOMAIN}"
    )
}

fn payload(id: &str, task: &str, domain: &str) -> String {
    format!(
        r#"{{"total_count":2,"inbound_transfers":[{{"id":"{id}","project_id":"{PROJECT}","domain":"{domain}","status":"done","task_id":"{task}"}}]}}"#
    )
}

#[test]
fn required_first_page_is_consumed_once_and_filters_survive_advancement() -> Result<()> {
    let first = path(1);
    let second = path(2);
    let a = payload(FIRST, "55555555-5555-4555-8555-555555555555", DOMAIN);
    let b = payload(SECOND, "66666666-6666-4666-8666-666666666666", DOMAIN);
    let exchanges = [page(&first, &a), page(&second, &b)];
    for mode in 0..3 {
        let client = cx().client::<Transfers>(&exchanges);
        let request = Transfers::request(1, PROJECT, ORG, DOMAIN)?;
        let mut pager = ok(client.pages(request, cx().intent, 1, limits(), PageStorage::Numbered));
        for id in [FIRST, SECOND] {
            let reply = next(&mut pager, mode).ok_or(ContractError::Missing)?;
            let rows = reply.data()?.get(Results::INBOUND_TRANSFERS)?.required()?;
            assert_eq!(rows.len(), 1);
            let row = rows.iter().next().ok_or(ContractError::Missing)??;
            assert!(
                row.get(InboundTransfer::ID)?
                    .required()?
                    .inspect(|v| v == id)?
            );
            assert_eq!(pager.progress().total, Some(2));
            assert_eq!(pager.progress().complete, id == SECOND);
        }
        assert_eq!(pager.progress().pages, 2);
        assert_eq!(pager.progress().items, 2);
        assert!(next(&mut pager, mode).is_none());
        assert!(client.transport.is_complete());
    }
    Ok(())
}

#[test]
fn required_page_exception_is_not_a_resume_or_size_override() -> Result<()> {
    let client = cx().client::<Transfers>(&[]);
    let pages = |req| client.pages(req, cx().intent, 1, limits(), PageStorage::Numbered);
    for start in [-1, 0, 2, i32::MAX] {
        assert!(matches!(
            pages(Transfers::request(start, PROJECT, ORG, DOMAIN)?),
            Err(PageError::Contract(ContractError::Combination))
        ));
    }
    let sized = Transfers::request(1, PROJECT, ORG, DOMAIN)?.with(Transfers::PAGE_SIZE, 1)?;
    assert!(matches!(
        pages(sized),
        Err(PageError::Contract(ContractError::Combination))
    ));
    let other = ListTasks::request()?
        .with(ListTasks::PROJECT_ID, PROJECT)?
        .with(ListTasks::PAGE, 1)?;
    assert!(matches!(
        client.pages(other, cx().intent, 1, limits(), PageStorage::Numbered),
        Err(PageError::Contract(ContractError::Combination))
    ));
    assert!(client.transport.is_complete());
    Ok(())
}

#[test]
fn required_page_does_not_bypass_second_page_domain_validation() -> Result<()> {
    let first = path(1);
    let second = path(2);
    let a = payload(FIRST, "55555555-5555-4555-8555-555555555555", DOMAIN);
    let b = payload(SECOND, "66666666-6666-4666-8666-666666666666", "other.test");
    let exchanges = [page(&first, &a), page(&second, &b)];
    for mode in 0..3 {
        let client = cx().client::<Transfers>(&exchanges);
        let request = Transfers::request(1, PROJECT, ORG, DOMAIN)?;
        let mut pager = ok(client.pages(request, cx().intent, 1, limits(), PageStorage::Numbered));
        assert!(next(&mut pager, mode).is_some());
        let progress = pager.progress();
        let mut body = [0x88; 4096];
        let mut headers = [0x88; 1024];
        let result = match mode {
            0 => pager.next_blocking(WALL, &mut body, &mut headers),
            1 => send(pager.next_async(WALL, &mut body, &mut headers)),
            _ => ready(pager.next_local_async(WALL, &mut body, &mut headers)),
        };
        assert!(matches!(
            result,
            Err(PageError::Call(CallError::Decode(ContractError::Scope)))
        ));
        assert!(body.iter().chain(&headers).all(|&b| b == 0));
        assert_eq!(pager.progress(), progress);
        assert!(matches!(
            pager.next_blocking(WALL, &mut body, &mut headers),
            Err(PageError::Before(ProgressError::Cancelled))
        ));
        assert!(client.transport.is_complete());
    }
    Ok(())
}
