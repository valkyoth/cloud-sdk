use super::*;
use crate::wire::scalar::Timestamp;
use core::net::IpAddr;

macro_rules! tokens {
    ($(#[$meta:meta])* $name:ident { $($variant:ident => $token:literal,)+ })=>{
        $(#[$meta])*
        #[derive(Clone,Copy,Debug,Eq,PartialEq)]
        #[non_exhaustive]
        pub enum $name {
            $(#[doc=$token] $variant,)+
        }
        impl $name {
            /// Exact provider spelling.
            #[must_use]
            pub const fn token(self)->&'static str {
                match self {$(Self::$variant=>$token,)+}
            }

            pub(super) fn parse(text:&str)->Result<Self> {
                match text {$($token=>Ok(Self::$variant),)+ _=>Err(Error::Unsupported)}
            }
        }
    };
}

tokens! {
    /// Supported comparisons. Null is specific to conditional object creation.
    Operator {
        Bool=>"Bool", IpAddress=>"IpAddress", NotIpAddress=>"NotIpAddress",
        StringEquals=>"StringEquals", StringNotEquals=>"StringNotEquals",
        StringEqualsIgnoreCase=>"StringEqualsIgnoreCase",
        StringNotEqualsIgnoreCase=>"StringNotEqualsIgnoreCase",
        StringLike=>"StringLike", StringNotLike=>"StringNotLike",
        DateGreaterThan=>"DateGreaterThan", DateGreaterThanEquals=>"DateGreaterThanEquals",
        DateLessThan=>"DateLessThan", DateLessThanEquals=>"DateLessThanEquals",
        Null=>"Null",
    }
}

tokens! {
    /// Admitted context keys. No arbitrary header or IAM attribute lookup.
    Key {
        SourceIp=>"aws:SourceIp", SourceVpc=>"aws:SourceVpc", Referer=>"aws:Referer",
        CurrentTime=>"aws:CurrentTime", EpochTime=>"aws:EpochTime",
        SecureTransport=>"aws:SecureTransport", Prefix=>"s3:prefix",
        IfMatch=>"s3:if-match", IfNoneMatch=>"s3:if-none-match",
        ObjectCreationOperation=>"s3:ObjectCreationOperation",
    }
}

/// One operator-key test with its policy string value(s).
#[derive(Debug, Eq, PartialEq)]
pub struct Condition {
    /// Exact comparison.
    pub operator: Operator,
    /// Compatible context key.
    pub key: Key,
    /// One or more distinct unescaped values.
    pub values: Vec<Text>,
}

fn address(text: &str) -> Result<()> {
    let (addr, bits) = text
        .split_once('/')
        .map_or((text, None), |(a, b)| (a, Some(b)));
    let parsed = addr.parse::<IpAddr>().map_err(|_| Error::Input)?;
    if let Some(b) = bits {
        let mask = b.parse::<u8>().map_err(|_| Error::Input)?;
        if !b.bytes().all(|c| c.is_ascii_digit()) || mask > if parsed.is_ipv4() { 32 } else { 128 }
        {
            return Err(Error::Input);
        }
    }
    Ok(())
}

impl Condition {
    fn check(&self, actions: &[Permission]) -> Result<()> {
        use Operator::{
            Bool, DateGreaterThan, DateGreaterThanEquals, DateLessThan, DateLessThanEquals,
            IpAddress, NotIpAddress, Null, StringEquals, StringEqualsIgnoreCase, StringLike,
            StringNotEquals, StringNotEqualsIgnoreCase, StringNotLike,
        };
        unique(&self.values, 100)?;
        let string = matches!(
            self.operator,
            StringEquals
                | StringNotEquals
                | StringEqualsIgnoreCase
                | StringNotEqualsIgnoreCase
                | StringLike
                | StringNotLike
        );
        let date = matches!(
            self.operator,
            DateGreaterThan | DateGreaterThanEquals | DateLessThan | DateLessThanEquals
        );
        let put = actions == [Permission::PutObject];
        let list = actions.iter().all(|a| {
            matches!(
                a,
                Permission::ListBucket
                    | Permission::ListBucketVersions
                    | Permission::ListBucketMultipartUploads
            )
        });
        let one = self.values.len() == 1;
        for value in &self.values {
            let v = value.as_str();
            bounded(v, 2048)?;
            match self.key {
                Key::SourceIp if matches!(self.operator, IpAddress | NotIpAddress) => address(v)?,
                Key::SourceVpc if matches!(self.operator, StringEquals | StringNotEquals) => {
                    ResourceId::new(v).map_err(|_| Error::Input)?;
                }
                Key::Referer if string => (),
                Key::Prefix if list && string => bounded(v, 1024)?,
                Key::CurrentTime if date && one => {
                    Timestamp::parse(v).map_err(|_| Error::Input)?;
                }
                Key::EpochTime if date && one && v.bytes().all(|c| c.is_ascii_digit()) => {
                    v.parse::<u64>().map_err(|_| Error::Input)?;
                }
                Key::SecureTransport
                    if self.operator == Bool && one && matches!(v, "true" | "false") => {}
                Key::ObjectCreationOperation
                    if put && self.operator == Bool && one && v == "true" => {}
                Key::IfMatch | Key::IfNoneMatch
                    if put && self.operator == Null && one && v == "false" => {}
                _ => return Err(Error::Unsupported),
            }
        }
        Ok(())
    }
}

pub(super) fn validate(s: &Statement) -> Result<()> {
    if s.conditions.len() > 32 {
        return Err(Error::Limit);
    }
    for (i, c) in s.conditions.iter().enumerate() {
        if s.conditions
            .iter()
            .take(i)
            .any(|p| p.operator == c.operator && p.key == c.key)
        {
            return Err(Error::Input);
        }
        c.check(&s.actions)?;
    }
    Ok(())
}
