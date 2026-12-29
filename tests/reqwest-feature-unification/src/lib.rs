#![forbid(unsafe_code)]

// Check the downstream traits even when Cargo only builds this fixture.
const _: fn() = || {
    use cloud_sdk::transport::{AsyncRawHttpExecutor, BlockingRawHttpExecutor};
    use cloud_sdk_reqwest::{asynchronous::RawAsyncClient, blocking::RawBlockingClient};

    fn blocking<T: BlockingRawHttpExecutor + Clone + Send + Sync>() {}
    fn asynchronous<T: AsyncRawHttpExecutor + Clone + Send + Sync>() {}
    blocking::<RawBlockingClient>();
    asynchronous::<RawAsyncClient>();
};

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use cloud_sdk_reqwest::asynchronous::{
        AsyncClientBuilder, BearerCredential as AsyncBearerCredential,
        BearerCredentialScope as AsyncBearerCredentialScope, BearerToken as AsyncBearerToken,
        CustomEndpointAcknowledgement as AsyncCustomEndpointAcknowledgement,
        HttpsEndpoint as AsyncHttpsEndpoint, RequestTimeouts as AsyncRequestTimeouts,
        UserAgent as AsyncUserAgent,
    };
    use cloud_sdk_reqwest::blocking::{
        BearerCredential, BearerCredentialScope, BearerToken, BlockingClientBuilder,
        CustomEndpointAcknowledgement, HttpsEndpoint, RequestTimeouts, UserAgent,
    };

    #[test]
    fn hardened_client_builds_with_hickory_and_http2_unified() {
        let endpoint = HttpsEndpoint::new_custom(
            "https://api.example.test/v1",
            CustomEndpointAcknowledgement::trusted_operator_configuration(),
        );
        let token = BearerToken::new("test-token");
        let user_agent = UserAgent::new("cloud-sdk-feature-unification-test/0.17");
        let timeouts = RequestTimeouts::new(Duration::from_secs(2), Duration::from_secs(1));
        let (Ok(endpoint), Ok(token), Ok(user_agent), Ok(timeouts)) =
            (endpoint, token, user_agent, timeouts)
        else {
            unreachable!("feature-unification fixture construction failed");
        };
        assert!(
            BlockingClientBuilder::new(
                endpoint.clone(),
                BearerCredential::new(
                    token,
                    BearerCredentialScope::new(
                        cloud_sdk::provider_id!("example"),
                        cloud_sdk::service_id!("compute"),
                        endpoint,
                    ),
                ),
                user_agent,
                timeouts,
            )
            .build()
            .is_ok()
        );
    }

    #[test]
    fn hardened_async_client_builds_with_hickory_and_http2_unified() {
        let runtime = tokio::runtime::Builder::new_current_thread().build();
        let Ok(runtime) = runtime else {
            unreachable!("feature-unification runtime construction failed");
        };
        runtime.block_on(async {
            let endpoint = AsyncHttpsEndpoint::new_custom(
                "https://api.example.test/v1",
                AsyncCustomEndpointAcknowledgement::trusted_operator_configuration(),
            );
            let token = AsyncBearerToken::new("test-token");
            let user_agent = AsyncUserAgent::new("cloud-sdk-feature-unification-test/0.17");
            let timeouts =
                AsyncRequestTimeouts::new(Duration::from_secs(2), Duration::from_secs(1));
            let (Ok(endpoint), Ok(token), Ok(user_agent), Ok(timeouts)) =
                (endpoint, token, user_agent, timeouts)
            else {
                unreachable!("feature-unification fixture construction failed");
            };
            assert!(
                AsyncClientBuilder::new(
                    endpoint.clone(),
                    AsyncBearerCredential::new(
                        token,
                        AsyncBearerCredentialScope::new(
                            cloud_sdk::provider_id!("example"),
                            cloud_sdk::service_id!("compute"),
                            endpoint,
                        ),
                    ),
                    user_agent,
                    timeouts,
                )
                .build()
                .is_ok()
            );
        });
    }
}
