use super::*;
use attributes::Kind;

const EVERYONE: &str = "http://acs.amazonaws.com/groups/global/AllUsers";
const AUTHENTICATED: &str = "http://acs.amazonaws.com/groups/global/AuthenticatedUsers";
const CONFIG: F<'_> = F::record(
    "AccessControlPolicy",
    &[
        F::record("Owner", discover::OWNER),
        F::record(
            "AccessControlList",
            &[F::record(
                "Grant",
                &[
                    F::record("Grantee", &[opt("ID"), opt("DisplayName"), opt("URI")]),
                    F::text("Permission"),
                ],
            )
            .occurs(Occurs::OneOrMore)],
        ),
    ],
);

pub(super) fn encode(acl: &Acl) -> Result<Text> {
    let mut doc = Document::new("AccessControlPolicy")?;
    doc.start("Owner")?;
    doc.leaf("ID", acl.owner.id.as_str())?;
    doc.end()?;
    doc.start("AccessControlList")?;
    for grant in &acl.grants {
        doc.start("Grant")?;
        doc.start("Grantee")?;
        match &grant.grantee {
            Grantee::User(id) => doc.leaf("ID", id.as_str())?,
            Grantee::AllUsers => doc.leaf("URI", EVERYONE)?,
            Grantee::AuthenticatedUsers => doc.leaf("URI", AUTHENTICATED)?,
        }
        doc.end()?;
        doc.leaf("Permission", grant.permission.token())?;
        doc.end()?;
    }
    doc.end()?;
    attributes::insert(doc.finish(CONFIG)?.as_str(), &acl.grants)
}

pub(super) fn decode(d: &Data<'_>, bytes: &[u8]) -> Result<Acl> {
    let (text, kinds) =
        attributes::extract(core::str::from_utf8(bytes).map_err(|_| Error::Response)?)?;
    let mut ns = Build::new(192);
    write!(
        ns,
        "http://s3.{}.scw.cloud/{}",
        d.client.region.as_str(),
        d.client.bucket().ok_or(Error::Scope)?.as_str()
    )?;
    let mut kinds = kinds.into_iter();
    xml::document_ns(
        text.as_str().as_bytes(),
        CONFIG,
        Some(ns.0.as_str()),
        |root| {
            let owner = discover::owner(xml::child(root, "Owner")?, d.client.owner)?;
            let grants = xml::many(xml::child(root, "AccessControlList")?, "Grant", 100, |n| {
                let grantee = xml::child(n, "Grantee")?;
                let id = xml::optional(grantee, "ID")?;
                let uri = xml::optional(grantee, "URI")?;
                let grantee = match (kinds.next(), id, uri.as_ref().map(Text::as_str)) {
                    (Some(Kind::User), Some(id), None) => Grantee::User(id),
                    (Some(Kind::Group), None, Some(uri))
                        if grantee.single("DisplayName")?.is_none() =>
                    {
                        match uri {
                            EVERYONE => Grantee::AllUsers,
                            AUTHENTICATED => Grantee::AuthenticatedUsers,
                            _ => return Err(Error::Response),
                        }
                    }
                    _ => return Err(Error::Response),
                };
                Ok(Grant {
                    grantee,
                    permission: Permission::parse(xml::required(n, "Permission")?.as_str())?,
                })
            })?;
            if kinds.next().is_some() {
                return Err(Error::Response);
            }
            let acl = Acl { owner, grants };
            acl.validate(d.key.is_some(), false)
                .map_err(|_| Error::Response)?;
            Ok(acl)
        },
    )
}
