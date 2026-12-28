use super::*;

pub(super) struct Snapshot {
    pub mailbox: ControlResponse<GetMailbox>,
    pub aliases: ControlResponse<ListAliases>,
    pub rules: ControlResponse<ListForwardings>,
    pub policy: ControlResponse<GetMailboxForwarding>,
}

impl Snapshot {
    pub fn new() -> Result<Self> {
        let mailbox = get_box("ready")?;
        let aliases = alias_list(&mailbox, &page("aliases", &alias(ALIAS, "sales", "ready")))?;
        let rules = rule_list(
            &mailbox,
            &page("forwardings", &forwarding(RULE, "first", "ready")),
        )?;
        one(&aliases);
        one(&rules);
        let policy = reviewed!(
            GetMailboxForwarding::request(BOX)?,
            Change::Inspect(&mailbox),
            Get,
            &format!("{ROOT}/mailboxes/{BOX}/forwarding"),
            None,
            &settings(false, true)
        );
        Ok(Self {
            mailbox,
            aliases,
            rules,
            policy,
        })
    }

    pub fn routing(&self) -> MailboxRouting<'_> {
        MailboxRouting {
            mailbox: &self.mailbox,
            aliases: &self.aliases,
            forwardings: &self.rules,
            settings: &self.policy,
        }
    }
}

pub(super) fn alias_list(
    parent: &ControlResponse<GetMailbox>,
    data: &str,
) -> Result<ControlResponse<ListAliases>> {
    let parents = [parent];
    Ok(reviewed!(
        ListAliases::request(PROJECT)?.with(ListAliases::MAILBOX_ID, BOX)?,
        Change::Inventory(&parents),
        Get,
        &format!("{ROOT}/aliases?mailbox_id={BOX}&project_id={PROJECT}"),
        None,
        data
    ))
}

pub(super) fn rule_list(
    parent: &ControlResponse<GetMailbox>,
    data: &str,
) -> Result<ControlResponse<ListForwardings>> {
    let parents = [parent];
    Ok(reviewed!(
        ListForwardings::request()?
            .with(ListForwardings::MAILBOX_ID, BOX)?
            .with(ListForwardings::PROJECT_ID, PROJECT)?,
        Change::Inventory(&parents),
        Get,
        &format!("{ROOT}/forwardings?mailbox_id={BOX}&project_id={PROJECT}"),
        None,
        data
    ))
}

#[test]
fn alias_lifecycle_checks_parent_address_and_description() -> Result<()> {
    let source = Snapshot::new()?;
    let routing = source.routing();
    let path = format!("{ROOT}/aliases/{ALIAS}");
    let result = reviewed!(
        GetAlias::request(ALIAS)?,
        Change::Inspect(&source.mailbox),
        Get,
        &path,
        None,
        &alias(ALIAS, "sales", "ready")
    );
    let address = result.data()?.get(Alias::EMAIL)?.required()?;
    assert!(address.inspect(|s| s == "sales@example.test")?);
    let _ = reviewed!(
        CreateAlias::request("team", BOX)?.with(CreateAlias::DESCRIPTION, "Primary")?,
        Change::CreateAlias {
            routing,
            address: "team@example.test"
        },
        Post,
        &format!("{ROOT}/aliases"),
        Some(&format!(
            r#"{{"local_part":"team","mailbox_id":"{BOX}","description":"Primary"}}"#
        )),
        &alias(NEW, "team", "provisioning")
    );
    let _ = reviewed!(
        UpdateAlias::request(ALIAS)?.with(UpdateAlias::DESCRIPTION, "Team")?,
        Change::UpdateAlias(routing),
        Patch,
        &path,
        Some(r#"{"description":"Team"}"#),
        &alias(ALIAS, "sales", "ready").replace("Primary", "Team")
    );
    let _ = reviewed!(
        UpdateAlias::request(ALIAS)?.with_null(UpdateAlias::DESCRIPTION)?,
        Change::UpdateAlias(routing),
        Patch,
        &path,
        Some(r#"{"description":null}"#),
        &alias(ALIAS, "sales", "ready").replace("Primary", "")
    );
    let _ = reviewed!(
        DeleteAlias::request(ALIAS)?,
        Change::DeleteAlias(routing),
        Delete,
        &path,
        None,
        &alias(ALIAS, "sales", "deleting")
    );
    Ok(())
}

#[test]
fn destination_and_policy_have_independent_destructive_reviews() -> Result<()> {
    let source = Snapshot::new()?;
    let routing = source.routing();
    let path = format!("{ROOT}/forwardings/{RULE}");
    let result = reviewed!(
        GetForwarding::request(RULE)?,
        Change::Inspect(&source.mailbox),
        Get,
        &path,
        None,
        &forwarding(RULE, "first", "ready")
    );
    assert!(
        result
            .data()?
            .get(Forwarding::EMAIL)?
            .required()?
            .inspect(|s| s == "first@outside.test")?
    );
    let destination = "second@outside.test";
    let _ = reviewed!(
        CreateForwarding::request(BOX, destination)?,
        Change::CreateForwarding {
            routing,
            destination
        },
        Post,
        &format!("{ROOT}/forwardings"),
        Some(&format!(
            r#"{{"mailbox_id":"{BOX}","email":"second@outside.test"}}"#
        )),
        &forwarding(NEW, "second", "provisioning")
    );
    let _ = reviewed!(
        UpdateForwarding::request(RULE, destination)?,
        Change::UpdateForwarding {
            routing,
            destination
        },
        Patch,
        &path,
        Some(r#"{"email":"second@outside.test"}"#),
        &forwarding(RULE, "second", "updating")
    );
    let _ = reviewed!(
        DeleteForwarding::request(RULE)?,
        Change::DeleteForwarding(routing),
        Delete,
        &path,
        None,
        &forwarding(RULE, "first", "deleting")
    );
    let config = format!("{ROOT}/mailboxes/{BOX}/forwarding");
    let r = reviewed!(
        UpdateMailboxForwarding::request(BOX)?.with(UpdateMailboxForwarding::ENABLED, true)?,
        Change::ForwardingPolicy {
            routing,
            enabled: true,
            keep_copy: true
        },
        Patch,
        &config,
        Some(r#"{"enabled":true}"#),
        &settings(true, true)
    );
    assert!(r.data()?.get(MailboxForwarding::KEEP_COPY)?.required()?);
    let _ = reviewed!(
        UpdateMailboxForwarding::request(BOX)?
            .with(UpdateMailboxForwarding::ENABLED, true)?
            .with(UpdateMailboxForwarding::KEEP_COPY, false)?,
        Change::ForwardingPolicy {
            routing,
            enabled: true,
            keep_copy: false
        },
        Patch,
        &config,
        Some(r#"{"keep_copy":false,"enabled":true}"#),
        &settings(true, false)
    );
    Ok(())
}

#[test]
fn scoped_filtered_pages_never_replace_parent_identity() -> Result<()> {
    let source = get_box("ready")?;
    let parents = [&source];
    let change = Change::Inventory(&parents);
    let filtered = reviewed!(
        ListAliases::request(PROJECT)?
            .with(ListAliases::ORDER_BY, "name_asc")?
            .with(ListAliases::PAGE, 1)?
            .with(ListAliases::PAGE_SIZE, 100)?
            .with(ListAliases::STATUS, "ready")?,
        change,
        Get,
        &format!(
            "{ROOT}/aliases?order_by=name_asc&page=1&page_size=100&status=ready&project_id={PROJECT}"
        ),
        None,
        &page("aliases", &alias(ALIAS, "sales", "ready"))
    );
    one(&filtered);
    let list = || {
        ListForwardings::request()?
            .with(ListForwardings::ORGANIZATION_ID, ORG)?
            .with(ListForwardings::PAGE, 1)?
            .with(ListForwardings::PAGE_SIZE, 10)?
            .with(ListForwardings::ORDER_BY, "email_desc")?
            .with(ListForwardings::STATUS, "ready")
    };
    let input = list()?;
    let evidence = MailboxReview::new(org(), &input, change);
    let org_only = Case {
        account: org(),
        ..approved(&evidence)
    };
    let path = format!(
        "{ROOT}/forwardings?order_by=email_desc&page=1&page_size=10\
         &status=ready&organization_id={ORG}"
    );
    let result = org_only.exchange(
        list()?,
        Method::Get,
        &path,
        None,
        &page("forwardings", &forwarding(RULE, "first", "ready")),
    );
    one(&result);
    private().rejects(&input, ContractError::Scope);
    Ok(())
}
