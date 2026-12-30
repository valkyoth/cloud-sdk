use super::*;
use cloud_sdk::transport::{
    EndpointIdentity, HeaderValue as Credential, MediaType, ResponseMediaPolicy,
    TransferAuthorization,
};
use http::header::{CONTENT_RANGE, TRANSFER_ENCODING};
use tokio::time::timeout_at;

impl RawHyperClient {
    pub(crate) async fn open_events<'buffer>(
        &self,
        expected: EndpointIdentity<'_>,
        credential: Credential<'_>,
        request: TransportRequest<'_>,
        policy: RawResponsePolicy<'_>,
        sink: &mut impl RawResponseSink<'buffer>,
    ) -> Result<(ResponseCompletion, Option<StreamingResponse>), RawTransportFailure> {
        self.check_authorized_target(expected)
            .map_err(TransportFailure::not_sent)?;
        let limit = policy.body_limit(StatusCode::OK);
        let headers = request.headers();
        let event = MediaType::EVENT_STREAM;
        if request.method() != Method::Post
            || request.body().is_empty()
            || credential.as_str().is_empty()
            || headers.get("accept").map(|h| h.value().as_str()) != Some(event.as_str())
            || headers.as_slice().iter().any(|h| {
                !h.name().eq_ignore_ascii_case("accept")
                    && !h.name().eq_ignore_ascii_case("content-type")
            })
            || !policy.admits_header("content-type")
            || limit == 0
            || policy.media_policy(StatusCode::OK) != ResponseMediaPolicy::Required(&[event])
        {
            return Err(TransportFailure::not_sent(RawHttpError::RequestBuildFailed));
        }

        let deadline = self.stream_deadline()?;
        let prepared =
            self.prepare_transfer(request, TransferAuthorization::Authorization(credential))?;
        let (status, response) = self
            .exchange_head(prepared, deadline, policy.informational_limit())
            .await?;
        let reject = |e| TransportFailure::response_started_with_status(status, e);
        let head = response.headers();
        let streaming = status == StatusCode::OK;
        if status.is_success() && !streaming {
            return Err(reject(RawHttpError::InvalidStatus));
        }
        let capacity = if streaming {
            limit
        } else {
            sink.body_capacity()
        };
        let length = transfer::identity_framing(head).map_err(reject)?;
        let body_limit = inspect_response_head(
            Method::Post,
            status,
            head,
            policy,
            sink.headers_mut()
                .map_err(|_| reject(RawHttpError::ResponseCommitFailed))?,
            capacity,
        )
        .map_err(reject)?;
        if !streaming {
            // A non-200 head cannot become a live source. Retain the checked
            // error response for normal quota and credential handling.
            let size = timeout_at(
                deadline,
                read_bounded_body(response.into_body(), sink, body_limit),
            )
            .await
            .map_err(|_| reject(RawHttpError::TimedOut))?
            .map_err(|e| e.with_observed_status(status))?;
            return Ok((
                ResponseCompletion::new(status, size, ResponseMetadata::EMPTY),
                None,
            ));
        }
        if head.contains_key(CONTENT_RANGE)
            || length == Some(0)
            || (length.is_none() && !head.contains_key(TRANSFER_ENCODING))
        {
            return Err(reject(RawHttpError::InvalidNoBodyFraming));
        }
        let maximum =
            u64::try_from(body_limit).map_err(|_| reject(RawHttpError::ResponseTooLarge))?;
        let max_frames = body_limit.max(cloud_sdk::transport::MAX_RESPONSE_CHUNKS);
        let source = StreamingResponse::from_head(response, deadline, maximum, max_frames, length);
        Ok((
            ResponseCompletion::new(status, 0, ResponseMetadata::EMPTY),
            Some(source),
        ))
    }
}
