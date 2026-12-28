use super::*;
use crate::identity::LocalityPolicy;

pub trait Sealed {
    fn definition() -> &'static Definition;
}

pub trait Source {
    const SPEC: Spec;
}

pub struct Definition {
    pub(super) fields: &'static [&'static Member],
    pub(super) exactly_one: &'static [&'static [&'static str]],
    pub(super) at_most_one: &'static [&'static [&'static str]],
    pub(super) money: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Location {
    Path,
    Query,
    Body,
    Raw,
}

pub(super) struct Member {
    pub name: &'static str,
    pub location: Location,
    pub required: bool,
    pub rule: Rule,
}

#[derive(Clone, Copy)]
#[expect(
    dead_code,
    reason = "The field compiler also covers the staged storage and networking formats"
)]
pub(super) enum Kind {
    String,
    Timestamp,
    Duration,
    Base64,
    Uuid,
    Srn,
    Ip,
    Cidr,
    U32,
    U64,
    I32,
    I64,
    F32,
    F64,
    Boolean,
    Binary,
    Point,
    Structured,
    Csv,
    Object(fn() -> &'static Definition),
    List(&'static Rule),
    Map(&'static Rule),
}

#[derive(Clone, Copy)]
pub(super) struct Rule {
    pub kind: Kind,
    pub nullable: bool,
    pub lower: Option<i128>,
    pub upper: Option<i128>,
    pub choices: &'static [&'static str],
    pub pattern: Option<&'static [u8]>,
}

impl Rule {
    pub const fn new(kind: Kind) -> Self {
        Self {
            kind,
            nullable: false,
            lower: None,
            upper: None,
            choices: &[],
            pattern: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Body {
    None,
    Json,
    Binary,
}

pub(super) use crate::control::execute::Success as Reply;

#[derive(Clone, Copy, PartialEq, Eq)]
#[expect(dead_code, reason = "PerPage belongs to Instance v1")]
pub(super) enum Paging {
    PageSize,
    PerPage,
    PageToken,
}

#[derive(Clone, Copy, PartialEq, Eq)]
#[expect(
    dead_code,
    reason = "File and map collection sources are staged for Billing and Instance"
)]
pub(super) enum Collection {
    Array,
    Map,
    File,
}

#[derive(Clone, Copy)]
pub(super) struct Pages {
    pub style: Paging,
    pub maximum: u32,
    pub name: &'static str,
    pub kind: Collection,
    pub header: bool,
}

pub struct Spec {
    pub(super) key: &'static str,
    pub(super) owner: u8,
    pub(super) operation: OperationId,
    pub(super) service: ServiceId,
    pub(super) version: ApiVersion,
    pub(super) locations: LocalityPolicy<'static>,
    pub(super) method: Method,
    pub(super) template: &'static str,
    pub(super) body: Body,
    pub(super) reply: Reply,
    pub(super) pages: Option<Pages>,
    pub(super) risk: Risk,
    pub(super) precondition: bool,
    pub(super) sensitive_read: bool,
    pub(super) experimental: bool,
}

impl Spec {
    pub(super) fn route(&self, locality: Locality) -> Result<ControlPlane> {
        ControlPlane::new(self.service, self.version, locality, self.locations)
            .map_err(|_| ContractError::Route)
    }

    pub(super) fn verify(&self, destination: Destination<'_>) -> Result<()> {
        let control = self.route(destination.locality())?;
        let expected = Destination::control(control, destination.account())
            .map_err(|_| ContractError::Route)?;
        if destination != expected {
            return Err(ContractError::Route);
        }
        Ok(())
    }
}
