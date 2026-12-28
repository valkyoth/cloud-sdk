use super::super::instance::{
    v1::api as v1,
    v2alpha1::{api as alpha, volume},
};
use super::*;
use crate::identity::Zone;
use alloc::{format, string::String};
use cloud_sdk::transport::{DeliveryClassified, DeliveryPhase, HeaderSensitivity, ResponseHeaders};

mod alpha_network;
mod alpha_reads;
mod alpha_servers;
mod alpha_templates;
mod alpha_volumes;
mod autoscale;
mod catalog;
mod invalid_alpha;
mod invalid_mutations;
mod invalid_reads;
mod product_links;
mod v1_disks;
mod v1_network;
mod v1_reads;
mod v1_rules;
mod v1_servers;

const INSTANCE: &str = "/instance/v1/zones/fr-par-1";
const ALPHA: &str = "/instance/v2alpha1/zones/fr-par-1";
const ID: &str = "33333333-3333-4333-8333-333333333333";
const OTHER: &str = "44444444-4444-4444-8444-444444444444";

fn case() -> Case<'static> {
    Case {
        account: project(),
        locality: Locality::Zonal(Zone::FrPar1),
        intent: Intent::default().sensitive(),
    }
}

fn review<O: Operation>(path: &'static [&'static str]) -> ComputeIntent<'static> {
    ComputeIntent::for_operation::<O>(project(), Zone::FrPar1, path)
}

fn write<'a>(evidence: &'a ComputeIntent<'a>) -> Case<'a> {
    Case {
        intent: Intent::default().sensitive().compute(evidence),
        ..case()
    }
}

fn owned() -> String {
    format!(r#""id":"{ID}","project":"{PROJECT}","organization":"{ORG}","zone":"fr-par-1""#)
}

fn zonal() -> String {
    format!(r#""id":"{ID}","project_id":"{PROJECT}","zone":"fr-par-1""#)
}

// Header-count pages, explicit status codes and malformed success payloads need
// additional fixture metadata. Keep method, path, body and status independent of O.
struct Reply<'a> {
    status: StatusCode,
    body: &'a str,
    total: Option<&'a [u8]>,
    reject: bool,
}

impl Case<'_> {
    fn created<O: Operation>(
        self,
        request: Record<'_, O>,
        path: &str,
        data: &str,
        body: &str,
    ) -> Result<()> {
        let _ = self
            .compute_exchange(
                request,
                Method::Post,
                path,
                Some(data),
                Reply {
                    status: StatusCode::CREATED,
                    body,
                    total: None,
                    reject: false,
                },
            )?
            .ok_or(ContractError::Missing)?;
        Ok(())
    }

    fn malformed<O: Operation>(
        self,
        request: Record<'_, O>,
        method: Method,
        path: &str,
        data: &str,
        body: &str,
    ) -> Result<()> {
        let _ = self.compute_exchange(
            request,
            method,
            path,
            Some(data),
            Reply {
                status: StatusCode::OK,
                body,
                total: None,
                reject: true,
            },
        )?;
        Ok(())
    }

    fn compute_exchange<O: Operation>(
        self,
        request: Record<'_, O>,
        method: Method,
        path: &str,
        data: Option<&str>,
        reply: Reply<'_>,
    ) -> Result<Option<ControlResponse<O>>> {
        let headers: &[RequestHeader<'_>] = if data.is_some() {
            &[
                RequestHeader::accept(MediaType::JSON),
                RequestHeader::content_type(ContentType::JSON),
            ]
        } else {
            &[RequestHeader::accept(MediaType::JSON)]
        };
        let expected = ExpectedRequest::new(method, ok(RequestTarget::new(path)))
            .with_body(data.unwrap_or_default().as_bytes())
            .with_headers(ok(RequestHeaders::new(headers)));
        let fixture = ok(FixtureBody::new(reply.body.as_bytes()));
        let mut received = ok(ResponseFixture::success_at(reply.status, fixture))
            .with_content_type("application/json");
        let mut storage = [0; 128];
        if let Some(total) = reply.total {
            let mut retained = ResponseHeaders::new(&mut storage);
            ok(retained.try_push("X-Total-Count", total, HeaderSensitivity::Sensitive));
            received = received.with_headers(retained);
        }
        let cases = [MockExchange::new(expected, received)];
        let mut last = None;
        for mode in 0..3 {
            let client = self.client::<O>(&cases);
            let prepared = client.prepare(&request, self.intent)?;
            prepared.inspect(|verb, target, body| {
                assert_eq!(verb, method);
                assert_eq!(target, path);
                assert_eq!(body, data.map(str::as_bytes));
            })?;
            let mut plans = PlanStorage::new();
            if O::RISK != Risk::Read {
                assert!(prepared.review(Decision::Read, &mut plans).is_err());
            }
            let mut review = ok(prepared.review(decision(O::RISK), &mut plans));
            let mut permit = ok(review.authorize(CLOCK()));
            let mut body = [0; 4096];
            let mut headers = [0; 1024];
            let result = match mode {
                0 => permit.execute_blocking(&client, &CLOCK, WALL, &mut body, &mut headers),
                1 => send(permit.execute_async(&client, &CLOCK, WALL, &mut body, &mut headers)),
                _ => ready(permit.execute_local_async(
                    &client,
                    &CLOCK,
                    WALL,
                    &mut body,
                    &mut headers,
                )),
            };
            assert!(client.transport.is_complete(), "{}", O::ID);
            assert!(body.iter().chain(&headers).all(|b| *b == 0));
            if reply.reject {
                let error = result.err().ok_or(ContractError::Value)?;
                assert!(matches!(error, CallError::Decode(_)), "{}: {error}", O::ID);
                assert_eq!(error.delivery_phase(), DeliveryPhase::ResponseStarted);
            } else {
                let value = result.unwrap_or_else(|e| unreachable!("{} mode {mode}: {e}", O::ID));
                assert_eq!(value.metadata().status, reply.status);
                verified::<O>(mode);
                last = Some(value);
            }
        }
        Ok(last)
    }

    fn header_page<O: Operation>(
        self,
        request: Record<'_, O>,
        path: &str,
        body: &str,
    ) -> Result<ControlResponse<O>> {
        let response = self
            .compute_exchange(
                request,
                Method::Get,
                path,
                None,
                Reply {
                    status: StatusCode::OK,
                    body,
                    total: Some(b"13"),
                    reject: false,
                },
            )?
            .ok_or(ContractError::Missing)?;
        assert_eq!(response.page().and_then(Page::total), Some(13));
        assert_eq!(response.page().map(Page::count), Some(1));
        Ok(response)
    }
}
