use super::*;

/// A domain already associated with this hosting. For a secondary domain
/// supply the exact website from this hosting's latest website inventory.
#[derive(Clone, Copy)]
pub struct HostingDomain<'a> {
    /// Confirmed full domain.
    pub name: &'a str,
    /// None selects a primary domain; otherwise supply the ListWebsites review and row.
    pub website: Option<(&'a HostingReview<'a>, &'a View<'a, site::Website>)>,
}

/// A new database grants at most one user access.
#[derive(Clone, Copy)]
pub enum HostingGrant<'a> {
    /// Create a database without granting access.
    None,
    /// Create one new account with this final username.
    New(&'a str),
    /// Assign one observed account with this final username.
    Existing(&'a str, &'a View<'a, db::DatabaseUser>),
}

/// A change to a single edge of the database access graph. Both views
/// must come from the same hosting as the request, before the change.
#[derive(Clone, Copy)]
pub struct HostingAccess<'a> {
    /// Independently reviewed database name, including any prefix.
    pub database: &'a str,
    /// Independently reviewed login, including any prefix.
    pub username: &'a str,
    /// GetDatabase with complete membership.
    pub resource: &'a View<'a, db::Database>,
    /// GetDatabaseUser with complete grants.
    pub user: &'a View<'a, db::DatabaseUser>,
}

/// Scoped domain ownership evidence. Keep both observations with the
/// exact project, name and region from which they were obtained.
#[derive(Clone, Copy)]
pub struct HostingZone<'a> {
    /// Reviewed full domain.
    pub name: &'a str,
    /// Independently confirmed parent DNS zone.
    pub zone: &'a str,
    /// GetDomain for this name.
    pub domain: &'a View<'a, dns::Domain>,
    /// Original CheckUserOwnsDomain review; its response only echoes a boolean.
    pub check: &'a HostingReview<'a>,
    /// CheckUserOwnsDomain for this name and project.
    pub ownership: &'a View<'a, dns::CheckUserOwnsDomainResponse>,
}

/// One explicit synchronization selection; never grants permission to
/// modify an unrelated parent zone.
#[derive(Clone, Copy)]
pub struct HostingSync<'a> {
    /// Independently confirmed scope and ownership.
    pub zone: HostingZone<'a>,
    /// Additional website's ListWebsites review and row, unless primary.
    pub website: Option<(&'a HostingReview<'a>, &'a View<'a, site::Website>)>,
    /// Exact automatic configuration. For custom-only synchronization this must stay unchanged.
    pub configuration: HostingDns,
    /// Deprecated custom records, exact (name, type) pairs in request order.
    pub custom: &'a [(&'a str, &'a str)],
}

/// Evidence for irreversible website changes. Supply the entire dependency
/// inventory for this site and confirm there are no other storage consumers.
#[derive(Clone, Copy)]
pub struct HostingWipe<'a> {
    /// Confirmed hosting.
    pub hosting: &'a str,
    /// Confirmed website.
    pub name: &'a str,
    /// Exact directory reviewed for data loss.
    pub path: &'a str,
    /// Observed website from this hosting.
    pub website: &'a View<'a, site::Website>,
    /// Number of linked mail accounts, across all pages.
    pub mail_accounts: u64,
    /// Number of overlapping FTP roots, across all pages.
    pub ftp_accounts: u64,
    /// Number of other websites or users sharing the affected data.
    pub other_consumers: u64,
    /// The caller has verified a recoverable, independent backup.
    pub backup_verified: bool,
}

/// Selection for exactly one hosting sub-API request. Use final identities
/// including any cPanel prefix. Passwords never belong in the selection.
#[derive(Clone, Copy)]
#[non_exhaustive]
pub enum HostingService<'a> {
    /// Inventory without a separate target or filter.
    List,
    /// Get one database.
    Database(&'a str),
    /// Get or create a database user.
    DatabaseUser(&'a str),
    /// Create one database with an exact grant decision.
    CreateDatabase(&'a str, HostingGrant<'a>),
    /// Change one password or delete an unassigned user.
    ManageUser(&'a str, &'a View<'a, db::DatabaseUser>),
    /// Delete one unassigned database.
    DeleteDatabase(&'a str, &'a View<'a, db::Database>),
    /// Assign or unassign a single user, as selected by the operation.
    Access(HostingAccess<'a>),
    /// List FTP or mail accounts only for this domain.
    Filter(HostingDomain<'a>),
    /// Create, rotate or delete an FTP account with this precise root.
    Ftp {
        /// Approved FTP login, not the hosting's main user.
        username: &'a str,
        /// Approved path within the hosting's home.
        path: &'a str,
        /// Observed row for rotation and deletion only.
        current: Option<&'a View<'a, ftp::FtpAccount>>,
    },
    /// Create, rotate or delete one mailbox.
    Mail {
        /// Hosting domain, not the panel hostname.
        domain: HostingDomain<'a>,
        /// Local part only.
        username: &'a str,
        /// Observed row for rotation and deletion only.
        current: Option<&'a View<'a, mail::MailAccount>>,
    },
    /// Expose a new website after verifying DNS ownership.
    CreateWebsite(HostingZone<'a>),
    /// Wipe content or delete a website after checking its dependencies.
    Wipe(&'a HostingWipe<'a>),
    /// GetDomain, CheckUserOwnsDomain or SearchDomains selection.
    Domain(&'a str),
    /// Inspect DNS records for a hosting domain.
    Records(HostingDomain<'a>),
    /// Synchronize a reviewed selection.
    Sync(&'a HostingSync<'a>),
    /// Check availability under one advertised free root domain.
    Free {
        /// Prefix only.
        slug: &'a str,
        /// Selected full root domain.
        root: &'a str,
        /// Fresh ListFreeRootDomains page from this region.
        catalog: &'a View<'a, free::ListFreeRootDomainsResponse>,
    },
}
