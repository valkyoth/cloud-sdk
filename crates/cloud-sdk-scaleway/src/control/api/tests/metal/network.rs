use super::*;
use MetalNetwork as Net;

mod flexible;
mod private;

const IP: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
const DNS: &str = "node.example.test";

fn net<'a, O: Operation>(path: &'a [&'a str], action: Net<'a>) -> MetalReview<'a> {
    review::<O>(path).change(Change::Network(action))
}

#[test]
fn reverse_dns_binds_both_paths_and_any_returned_server() -> Result<()> {
    use bm::UpdateIP as Patch;
    let review = net::<Patch>(&[SERVER, IP], Net::Reverse(DNS));
    let case = cx(&review);
    let response = format!(
        r#"{{"id":"{IP}","address":"192.0.2.10","version":"IPv4","reverse":"{DNS}","reverse_status":"pending"}}"#
    );
    let result = case.exchange(
        Patch::request(SERVER, IP, DNS)?,
        Method::Patch,
        &format!("{BM}/servers/{SERVER}/ips/{IP}"),
        Some(r#"{"reverse":"node.example.test"}"#),
        &response,
    );
    assert!(
        result
            .data()?
            .get(bm::IP::REVERSE_STATUS)?
            .required()?
            .inspect(|v| v == "pending")?
    );
    case.rejects(&Patch::request(OTHER, IP, DNS)?, Scope);
    case.rejects(&Patch::request(SERVER, OTHER, DNS)?, Scope);
    case.rejects(&Patch::request(SERVER, IP, "other.example.test")?, Denied);
    for invalid in [
        "",
        "localhost",
        "*.example",
        "foo..example",
        "space .example",
        "a.example..",
        "host.example/",
        "::1",
        "192.0.2.1",
        "-host.example",
        "node.test\n",
    ] {
        case.rejects(&Patch::request(SERVER, IP, invalid)?, Value);
    }
    for (reply, error) in [
        (response.replace(IP, OTHER), Scope),
        (response.replace(DNS, "spoofed.example.test"), Scope),
        (response.replace("192.0.2.10", "bad"), Value),
        (response.replace("IPv4", "IPv6"), Scope),
        (
            response.replacen('{', &format!(r#"{{"server_id":"{OTHER}","#), 1),
            Scope,
        ),
        (response.replacen('{', r#"{"zone":"fr-par-2","#, 1), Scope),
    ] {
        bad(case, Patch::request(SERVER, IP, DNS)?, &reply, error);
    }
    Ok(())
}
