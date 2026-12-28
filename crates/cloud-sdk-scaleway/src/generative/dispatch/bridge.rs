use super::*;
use cloud_sdk::{
    authentication::{
        AsyncAuthenticatedTransport, AuthenticatedRequest, BlockingAuthenticatedTransport,
        LocalAsyncAuthenticatedTransport,
    },
    transport::{
        AsyncResponseStaging, EndpointIdentity, EndpointIdentityError, ResponseCompletion,
        ResponseWriter,
    },
};

pub(super) struct Bridge<'a, T, const LOCAL: bool> {
    pub(super) client: &'a T,
    pub(super) context: Context<'a>,
    pub(super) header: Result<HeaderValue<'a>, Error>,
}

impl<T: BoundTransport, const LOCAL: bool> BoundTransport for Bridge<'_, T, LOCAL> {
    fn endpoint_identity(&self) -> Result<EndpointIdentity<'_>, EndpointIdentityError> {
        self.client.endpoint_identity()
    }
}

impl<T: BoundTransport, const LOCAL: bool> Bridge<'_, T, LOCAL> {
    pub(super) fn check(
        &self,
        request: AuthenticatedRequest<'_, '_>,
    ) -> Result<HeaderValue<'_>, Failure> {
        let dst = self.context.bound.destination();
        if self.context.auth != request.policy()
            || self.context.bound.target() != request.transport_request().target()
            || dst.verify_transport(self.client).is_err()
        {
            return Err(Failure::not_sent(Error::Binding));
        }
        self.header.map_err(Failure::not_sent)
    }
}

pub(super) fn transport(error: impl DeliveryClassified) -> Failure {
    failure(
        error.delivery_phase(),
        error.observed_status(),
        Error::Transport,
    )
}

impl<T: BlockingAuthorizedRawHttpExecutor> BlockingAuthenticatedTransport for Bridge<'_, T, false>
where
    T::Error: DeliveryClassified,
{
    type Error = Failure;

    fn send_authenticated(
        &self,
        request: AuthenticatedRequest<'_, '_>,
        response: &mut ResponseWriter<'_>,
    ) -> Result<(), Failure> {
        let header = self.check(request)?;
        self.client
            .execute_authorized(
                self.context.bound.destination().identity(),
                header,
                request.transport_request(),
                request.response_policy(),
                response,
            )
            .map_err(transport)
    }
}

macro_rules! asynchronous {
    ($raw:ident,$auth:ident,$method:ident,$send:ident,$local:literal $(,$sync:ident)?)=>{
        impl<T:$raw $(+ $sync)?> $auth for Bridge<'_, T,$local>
        where T::Error:DeliveryClassified{
            type Error=Failure;
            async fn $method<'t,'r,'p,'w,'b>(&'t self,request:AuthenticatedRequest<'r,'p>,response:AsyncResponseStaging<'w,'b>)
                ->Result<ResponseCompletion,Failure> where 't:'w,'r:'w,'p:'w,'b:'w{
                let header=self.check(request)?;
                self.client.$send(self.context.bound.destination().identity(),header,
                    request.transport_request(),request.response_policy(),response).await.map_err(transport)
            }
        }
    };
}

asynchronous!(
    AsyncAuthorizedRawHttpExecutor,
    AsyncAuthenticatedTransport,
    send_authenticated,
    execute_authorized,
    false,
    Sync
);
asynchronous!(
    LocalAuthorizedRawHttpExecutor,
    LocalAsyncAuthenticatedTransport,
    send_authenticated_local,
    execute_authorized_local,
    true
);
