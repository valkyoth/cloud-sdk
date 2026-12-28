use super::{Action, Effect, Error, Operation, Prepared, Response};
use crate::{
    SCALEWAY_PROVIDER_ID, endpoint::Destination, signing::SignedRequest, workflow::OperationPolicy,
};
use cloud_sdk::{
    authentication::{AuthenticationScopePolicy, UnixTime},
    operation::{
        ContentTypePolicy, CostIntent, OperationId, OperationImpact, OperationMetadata,
        PreparedRequest, ProviderService, RequestBodySensitivity, RequestIdPolicy,
        RequestSemantics, ResponseBodyPolicy, ResponsePolicy, RetryEligibility,
    },
    transport::{
        EndpointIdentity, HeaderName, HeaderValue, MediaType, RawResponsePolicy, RequestHeader,
        RequestHeaders, RequestTarget, ResponseMediaPolicy, StatusCode, TransportRequest,
    },
};

impl Action {
    /// Static operation ID for the neutral SDK. Never derived from the form body.
    #[must_use]
    pub const fn operation_name(self) -> &'static str {
        match self {
            Action::CreateQueue => "sqs_create_queue",
            Action::ReceiveMessage => "sqs_receive_message",
            Action::SendMessage => "sqs_send_message",
            Action::SendMessageBatch => "sqs_send_message_batch",
            Action::ListQueues => "sqs_list_queues",
            Action::DeleteMessage => "sqs_delete_message",
            Action::DeleteMessageBatch => "sqs_delete_message_batch",
            Action::DeleteQueue => "sqs_delete_queue",
            Action::GetQueueUrl => "sqs_get_queue_url",
            Action::GetQueueAttributes => "sqs_get_queue_attributes",
            Action::SetQueueAttributes => "sqs_set_queue_attributes",
            Action::ChangeMessageVisibility => "sqs_change_message_visibility",
            Action::ChangeMessageVisibilityBatch => "sqs_change_message_visibility_batch",
            Action::PurgeQueue => "sqs_purge_queue",
            Action::CreateTopic => "sns_create_topic",
            Action::DeleteTopic => "sns_delete_topic",
            Action::ListTopics => "sns_list_topics",
            Action::ListSubscriptions => "sns_list_subscriptions",
            Action::ListSubscriptionsByTopic => "sns_list_subscriptions_by_topic",
            Action::Publish => "sns_publish",
            Action::PublishBatch => "sns_publish_batch",
            Action::Subscribe => "sns_subscribe",
            Action::Unsubscribe => "sns_unsubscribe",
            Action::GetTopicAttributes => "sns_get_topic_attributes",
            Action::SetTopicAttributes => "sns_set_topic_attributes",
            Action::ConfirmSubscription => "sns_confirm_subscription",
            Action::GetSubscriptionAttributes => "sns_get_subscription_attributes",
            Action::SetSubscriptionAttributes => "sns_set_subscription_attributes",
        }
    }

    pub(super) fn policy(self, destination: Destination<'_>) -> Result<OperationPolicy, Error> {
        let id = OperationId::new(self.operation_name()).map_err(|_| Error::Invalid)?;
        let policy = OperationPolicy::new(
            destination.service(),
            id,
            cloud_sdk::Method::Post,
            self.metadata()?,
        );
        Ok(
            if matches!(self.effect(), Effect::Acknowledge | Effect::Destroy) {
                policy.require_remote_check()
            } else {
                policy
            },
        )
    }

    fn metadata(self) -> Result<OperationMetadata, Error> {
        // The neutral SDK does not authorize direct read-only POST. Even
        // inspection is a single, explicitly budgeted messaging transaction.
        let impact = match self.effect() {
            Effect::Acknowledge | Effect::Destroy => OperationImpact::Destructive,
            _ => OperationImpact::Mutation,
        };
        OperationMetadata::new(
            impact,
            RequestSemantics::NonIdempotent,
            RetryEligibility::Never,
            CostIntent::MayIncurCost,
            RequestIdPolicy::Discard,
        )
        .map_err(|_| Error::Intent)
    }
}

const XML: &[MediaType<'static>] = &[MediaType::APPLICATION_XML, MediaType::TEXT_XML];

impl<T: Operation> Prepared<'_, T> {
    pub(super) fn snapshot<'r>(
        &'r self,
        destination: Destination<'r>,
        binding: AuthenticationScopePolicy<'r>,
        headers: &'r [RequestHeader<'r>],
        limit: usize,
    ) -> Result<PreparedRequest<'r>, Error> {
        if destination.identity().host() != self.authority() {
            return Err(Error::Scope);
        }
        let target = RequestTarget::new(self.target()).map_err(|_| Error::Scope)?;
        let route = destination.bind(target).map_err(|_| Error::Scope)?;
        let request = TransportRequest::new(self.method(), route.target())
            .with_body(self.body())
            .with_headers(RequestHeaders::new(headers).map_err(|_| Error::Invalid)?);
        let service = ProviderService::new(
            SCALEWAY_PROVIDER_ID,
            destination.service(),
            destination.policy(),
        );
        let raw = RawResponsePolicy::new(
            limit,
            limit.min(65_536),
            ResponseMediaPolicy::Required(XML),
            ResponseMediaPolicy::Required(XML),
            &[HeaderName::new("content-type").map_err(|_| Error::MediaType)?],
            1,
        )
        .map_err(|_| Error::Limit)?;
        let policy = ResponsePolicy::new(
            &[StatusCode::OK],
            ContentTypePolicy::Required(XML),
            ResponseBodyPolicy::Required,
            limit,
        )
        .map_err(|_| Error::Invalid)?;
        let id = OperationId::new(T::ACTION.operation_name()).map_err(|_| Error::Invalid)?;
        Ok(PreparedRequest::new(
            request,
            service,
            T::ACTION.metadata()?,
            policy,
            binding,
            raw,
            RequestBodySensitivity::Sensitive,
        )
        .map_err(|_| Error::Intent)?
        .with_operation_id(id))
    }

    pub(super) fn finish(
        &self,
        reply: cloud_sdk::operation::CheckedResponseGuard<'_>,
    ) -> Result<Response<T::Output>, Error> {
        reply.decode_owned(|response| {
            if response.headers().len() != 1 {
                return Err(Error::MediaType);
            }
            let media = response.content_type().ok_or(Error::MediaType)?;
            self.checked_response(response.status().get(), media.as_str(), response.body())
        })
    }

    pub(super) fn service_error(
        &self,
        reply: cloud_sdk::transport::TransportResponse<'_, '_>,
    ) -> Error {
        let Ok(Some(media)) = reply.content_type() else {
            return Error::MediaType;
        };
        if reply.headers().len() != 1 {
            return Error::MediaType;
        }
        self.checked_response(reply.status().get(), media.as_str(), reply.body())
            .err()
            .unwrap_or(Error::Response)
    }
}

// Host is represented by the checked transport binding; the authorization
// value has its own protected handoff. No additional headers are synthesized.
pub(super) fn handoff<'a>(
    signed: &'a SignedRequest<'_>,
    actual: EndpointIdentity<'_>,
    time: UnixTime,
    entries: &'a mut [RequestHeader<'a>; 2],
) -> Result<(TransportRequest<'a>, HeaderValue<'a>), Error> {
    let (head, body) = signed.open(actual, time).map_err(|_| Error::Signing)?;
    let mut authorization = None;
    let mut host = false;
    let mut content = false;
    let mut date = false;
    for header in head.headers() {
        let value = header.value();
        match header.name() {
            "host" if !host && value == actual.host() => host = true,
            "authorization" if authorization.is_none() => {
                authorization = Some(HeaderValue::new(value).map_err(|_| Error::Signing)?);
            }
            "content-type" if !content && value == crate::wire::aws_query::CONTENT_TYPE => {
                content = true;
                entries[0] =
                    RequestHeader::sensitive("content-type", value).map_err(|_| Error::Signing)?;
            }
            "x-amz-date" if !date => {
                date = true;
                entries[1] =
                    RequestHeader::sensitive("x-amz-date", value).map_err(|_| Error::Signing)?;
            }
            _ => return Err(Error::Signing),
        }
    }
    if !host || !date || !content {
        return Err(Error::Signing);
    }
    let wire = TransportRequest::new(head.method(), head.target())
        .with_body(body)
        .with_headers(RequestHeaders::new(entries).map_err(|_| Error::Signing)?);
    Ok((wire, authorization.ok_or(Error::Signing)?))
}
