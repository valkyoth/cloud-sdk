use super::*;
use cloud_sdk_sanitization::sanitize_bytes;

macro_rules! read {
    ($name:ident,$method:ident,$transport:ident,$doc:literal $(,$async:ident, $await:ident)? $(; $sync:ident)?)=>{
        #[doc=$doc]
        pub $($async)? fn $name<O:Operation>(
            &self,request:&Record<'_,O>,intent:Intent<'_>,wall:WallClockTimestamp,
            body:&mut [u8], headers:&mut [u8],
        )->core::result::Result<ControlResponse<O>,CallError<T::Error>>
        where T: $transport $(+$sync)?, T::Error: DeliveryClassified {
            sanitize_bytes(body);
            sanitize_bytes(headers);
            if O::RISK!=Risk::Read { return Err(CallError::Contract(ContractError::Intent)) }
            let prepared=self.prepare(request,intent).map_err(CallError::Contract)?;
            let mut storage=PlanStorage::new();
            let mut checked=prepared.review(Decision::Read,&mut storage).map_err(CallError::Plan)?;
            let now=|| PermitTimestamp::from_seconds(wall.get());
            let mut authorized=checked.authorize(now()).map_err(CallError::Plan)?;
            authorized.$method(self,&now,wall,body,headers)$(.$await)?
        }
    };
}

impl<T: BoundTransport> ControlClient<'_, T> {
    read!(
        read_blocking,
        execute_blocking,
        BlockingAuthenticatedTransport,
        "Execute an uncharged, nonmutating operation once. Refuses all other risk classes."
    );
    read!(read_async,execute_async,AsyncAuthenticatedTransport,
        "Send-capable equivalent of [`Self::read_blocking`].",async,await;Sync);
    read!(
        read_local_async,
        execute_local_async,
        LocalAsyncAuthenticatedTransport,
        "Executor-local equivalent of [`Self::read_blocking`].",
        async,
        await
    );
}
