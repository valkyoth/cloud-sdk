//! Stateless service markers. A service ID is not a trusted URL or a credential.

use crate::Scaleway;
use cloud_sdk::{ServiceId, ServiceMarker, service_id};

macro_rules! services {
    ($($service:ident => $id:literal),+ $(,)?) => {
        $(
            #[doc = concat!("Scaleway ", $id, " namespace.")]
            pub enum $service {}

            impl ServiceMarker for $service {
                type Provider = Scaleway;
                const ID: ServiceId = service_id!($id);
            }
        )+

        /// Protocol markers. A service ID alone does not distinguish credential audiences.
        pub const SERVICES: &[ServiceId] = &[$($service::ID),+];
    };
}

services! {
    Control => "control",
    ObjectStorage => "s3",
    Queues => "sqs",
    Topics => "sns",
    Registry => "registry",
    Cockpit => "cockpit",
    Generative => "generative-apis",
}
