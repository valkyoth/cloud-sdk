//! ACL, policy, website, encryption and retention operations.
//! These are full replacements. No automatic merging, public grants,
//! retention bypass, cross-bucket routing or remote URL resolution.

mod acl;
mod encryption;
mod lock;
pub mod policy;
mod website;

pub use acl::{Acl, AclUpdate, CannedAcl, Grant, Grantee, Permission};
pub use encryption::{Encryption, EncryptionStatus, Key};
pub use lock::{DefaultRetention, Hold, Lock, Mode, Period, Retention, RetentionUpdate};
pub use website::Website;

use super::{
    Action, Error, Intent, Request, Result, Storage, Text,
    build::{DELETED, OK},
    document::Document,
    object::{Object, mutate},
    request::{Check, Data},
    text::{Build, bounded, reserve},
    xml::{self, opt},
};
use crate::wire::xml::{Field as F, Occurs};
