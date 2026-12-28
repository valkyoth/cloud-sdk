use core::fmt;

use super::IdentityError;

macro_rules! identifier {
    ($name:ident, $doc:literal, $validate:ident, $error:ident) => {
        #[doc = $doc]
        #[derive(Clone, Copy, Eq, Hash, Ord, PartialEq, PartialOrd)]
        pub struct $name<'a>(&'a str);

        impl<'a> $name<'a> {
            /// Validates without trimming, decoding or normalizing.
            pub fn new(value: &'a str) -> Result<Self, IdentityError> {
                if $validate(value) {
                    Ok(Self(value))
                } else {
                    Err(IdentityError::$error)
                }
            }

            /// Returns the exact validated spelling for wire use.
            #[must_use]
            pub const fn as_str(self) -> &'a str {
                self.0
            }
        }

        impl fmt::Debug for $name<'_> {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(concat!(stringify!($name), "([redacted])"))
            }
        }
    };
}

identifier!(
    ProjectId,
    "A non-nil project UUID, distinct from an organization.",
    uuid,
    InvalidId
);
identifier!(
    OrganizationId,
    "A non-nil organization UUID.",
    uuid,
    InvalidId
);
identifier!(
    ResourceId,
    "A non-nil UUID for a UUID-addressed resource.",
    uuid,
    InvalidId
);
identifier!(
    ResourceName,
    "One nonempty, unreserved ASCII path segment (up to 1024 bytes), never a path.",
    name,
    InvalidName
);
identifier!(
    BucketName,
    "A bucket name usable for path addressing. Dots preclude virtual hosting.",
    bucket,
    InvalidBucket
);

fn uuid(value: &str) -> bool {
    value.len() == 36
        && value != "00000000-0000-0000-0000-000000000000"
        && value.bytes().enumerate().all(|(index, b)| match index {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_digit() || matches!(b, b'a'..=b'f'),
        })
}

fn name(value: &str) -> bool {
    !matches!(value, "" | "." | "..")
        && value.len() <= 1024
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b'~'))
}

fn bucket(value: &str) -> bool {
    (3..=63).contains(&value.len())
        && !(value.split('.').count() == 4
            && value.bytes().all(|b| b.is_ascii_digit() || b == b'.'))
        && value.split('.').all(|label| {
            !label.is_empty()
                && !label.starts_with('-')
                && !label.ends_with('-')
                && !label.starts_with("xn--")
                && label
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
}

/// Exact account bindings. An absent identifier is forbidden, never a wildcard.
///
/// A default project can share an organization's UUID; its role still matters.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AccountScope<'a> {
    /// Explicitly neither project nor organization scoped, e.g. a public catalog.
    Unscoped,
    /// Organization but no project.
    Organization(OrganizationId<'a>),
    /// Project but no organization.
    Project(ProjectId<'a>),
    /// Project in a caller-selected organization.
    OrganizationProject {
        /// Expected organization.
        organization: OrganizationId<'a>,
        /// Expected project.
        project: ProjectId<'a>,
    },
}

impl<'a> AccountScope<'a> {
    /// Returns the project binding if present.
    #[must_use]
    pub const fn project(self) -> Option<ProjectId<'a>> {
        match self {
            Self::Project(id) | Self::OrganizationProject { project: id, .. } => Some(id),
            Self::Organization(_) | Self::Unscoped => None,
        }
    }

    /// Returns the organization binding if present.
    #[must_use]
    pub const fn organization(self) -> Option<OrganizationId<'a>> {
        match self {
            Self::Organization(id)
            | Self::OrganizationProject {
                organization: id, ..
            } => Some(id),
            Self::Project(_) | Self::Unscoped => None,
        }
    }
}
