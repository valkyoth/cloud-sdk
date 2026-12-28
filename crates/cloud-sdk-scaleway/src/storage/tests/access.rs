use super::*;
use crate::{
    identity::ResourceId,
    storage::{
        access::*,
        bucket::Owner,
        object::{Object, Properties, Upload},
    },
};

mod lock;

fn version() -> Object<'static> {
    ok(ok(Object::current("record")).at("v+1"))
}

fn acl() -> Acl {
    Acl {
        owner: Owner {
            id: ok(Text::new(PROJECT)),
            display_name: None,
        },
        grants: vec![
            Grant {
                grantee: Grantee::User(ok(Text::new(PROJECT))),
                permission: Permission::FullControl,
            },
            Grant {
                grantee: Grantee::AllUsers,
                permission: Permission::Read,
            },
        ],
    }
}

#[test]
fn bucket_and_version_acls() {
    let mut scratch = EndpointStorage::new();
    let client = storage(&mut scratch);
    let acl = acl();
    let update = AclUpdate::Replace(&acl);
    assert_eq!(client.put_bucket_acl(update).err(), Some(Error::Scope));
    let c = ok(client.with_expected_owner(PROJECT));
    let put = || c.put_bucket_acl(update);
    let req = ok(put());
    let xml = ok(core::str::from_utf8(req.body()));
    assert!(xml.contains(r#"xsi:type="CanonicalUser""#));
    assert!(xml.contains(r#"xsi:type="Group""#));
    assert!(req.header("content-md5").is_some());
    assert_eq!(
        ok(put())
            .approve(Action::PutBucketAcl, Intent::Security, budget())
            .err(),
        Some(Error::Consent)
    );
    ok(exchange(
        put,
        Action::PutBucketAcl,
        Intent::Publish,
        200,
        &[],
        b"",
    ));
    let get = || c.get_bucket_acl();
    let result = ok(exchange(
        get,
        Action::GetBucketAcl,
        Intent::Read,
        200,
        XML,
        req.body(),
    ));
    assert_eq!(result.value.grants, acl.grants);
    let obj = || c.get_object_acl(version());
    assert_eq!(ok(obj()).target(), "/record?acl&versionId=v%2B1");
    assert_eq!(
        ok(exchange(
            obj,
            Action::GetObjectAcl,
            Intent::Read,
            200,
            XML,
            req.body()
        ))
        .value
        .owner
        .id
        .as_str(),
        PROJECT
    );
    let put = || {
        c.put_object_acl(
            version(),
            AclUpdate::Canned(CannedAcl::BucketOwnerFullControl),
        )
    };
    assert_eq!(
        ok(put()).header("x-amz-acl"),
        Some("bucket-owner-full-control")
    );
    ok(exchange(
        put,
        Action::PutObjectAcl,
        Intent::Security,
        200,
        &[],
        b"",
    ));
    assert!(
        c.put_bucket_acl(AclUpdate::Canned(CannedAcl::BucketOwnerRead))
            .is_err()
    );
    let foreign = ok(c.with_expected_owner(OTHER));
    assert_eq!(
        exchange(
            || foreign.get_bucket_acl(),
            Action::GetBucketAcl,
            Intent::Read,
            200,
            XML,
            req.body()
        )
        .err(),
        Some(Error::Scope)
    );
    for raw in [
        xml.replace("XMLSchema-instance", "XMLSchema-mismatch"),
        xml.replace("CanonicalUser", "Group"),
        xml.replace("AllUsers", "AllUsers/extra"),
        xml.replace("xsi:type=", r#"xsi:type="Group" xsi:type="#),
        xml.replace("xsi:type", "type"),
        xml.replace("FULL_CONTROL", "UNLISTED"),
        xml.replace("Grant>", "Grant extra='1'>"),
    ] {
        assert!(
            exchange(
                get,
                Action::GetBucketAcl,
                Intent::Read,
                200,
                XML,
                raw.as_bytes()
            )
            .is_err()
        );
    }
}

#[test]
fn acl_replacement_cannot_drop_owner_or_grant_group_administration() {
    let mut scratch = EndpointStorage::new();
    let c = ok(storage(&mut scratch).with_expected_owner(PROJECT));
    let mut a = acl();
    let grant = a.grants.last_mut().unwrap_or_else(|| unreachable!());
    grant.permission = Permission::Write;
    assert!(c.put_object_acl(version(), AclUpdate::Replace(&a)).is_err());
    assert!(c.put_bucket_acl(AclUpdate::Replace(&a)).is_ok());
    a.grants
        .last_mut()
        .unwrap_or_else(|| unreachable!())
        .permission = Permission::WriteAcl;
    assert_eq!(
        c.put_bucket_acl(AclUpdate::Replace(&a)).err(),
        Some(Error::Unsupported)
    );
    a.grants.clear();
    a.grants.push(Grant {
        grantee: Grantee::User(ok(Text::new(OTHER))),
        permission: Permission::FullControl,
    });
    assert_eq!(
        c.put_bucket_acl(AclUpdate::Replace(&a)).err(),
        Some(Error::Consent)
    );
    for canned in [
        CannedAcl::PublicRead,
        CannedAcl::PublicReadWrite,
        CannedAcl::AuthenticatedRead,
    ] {
        assert_eq!(
            ok(c.put_bucket_acl(AclUpdate::Canned(canned)))
                .approve(Action::PutBucketAcl, Intent::Security, budget())
                .err(),
            Some(Error::Consent)
        );
    }
}

#[test]
fn website_is_local_and_never_resolves_redirects() {
    let mut scratch = EndpointStorage::new();
    let c = storage(&mut scratch);
    let site = ok(Website::new("index.html", Some("errors/a&b")));
    let put = || c.put_bucket_website(&site);
    let doc = ok(put());
    assert!(ok(core::str::from_utf8(doc.body())).contains("a&amp;b"));
    ok(exchange(
        put,
        Action::PutBucketWebsite,
        Intent::Publish,
        200,
        &[],
        b"",
    ));
    let get = || c.get_bucket_website();
    assert_eq!(
        ok(exchange(
            get,
            Action::GetBucketWebsite,
            Intent::Read,
            200,
            XML,
            doc.body()
        ))
        .value,
        site
    );
    let bad=b"<WebsiteConfiguration><RedirectAllRequestsTo><HostName>example.invalid</HostName></RedirectAllRequestsTo></WebsiteConfiguration>";
    assert!(exchange(get, Action::GetBucketWebsite, Intent::Read, 200, XML, bad).is_err());
    ok(exchange(
        || c.delete_bucket_website(),
        Action::DeleteBucketWebsite,
        Intent::Security,
        204,
        &[],
        b"",
    ));
    for key in [
        "https://example.invalid",
        "//example.invalid",
        "../x",
        "x/",
        "a:%2f",
    ] {
        assert!(Website::new("index.html", Some(key)).is_err());
    }
    assert!(Website::new("dir/index.html", None).is_err());
}

#[test]
fn encryption_rule_and_mandatory_kms_confirmation() {
    let mut scratch = EndpointStorage::new();
    let c = storage(&mut scratch);
    let key = Key {
        project: c.project(),
        region: c.region(),
        id: ok(ResourceId::new(OTHER)),
    };
    let kms = |key| Encryption::Kms {
        key,
        bucket_key: true,
    };
    let put = || c.put_bucket_encryption(kms(key));
    let req = ok(put());
    ok(exchange(
        put,
        Action::PutBucketEncryption,
        Intent::Security,
        200,
        &[],
        b"",
    ));
    let get = || c.get_bucket_encryption();
    assert_eq!(
        ok(exchange(
            get,
            Action::GetBucketEncryption,
            Intent::Read,
            200,
            XML,
            req.body()
        ))
        .value,
        EncryptionStatus::Kms {
            id: ok(Text::new(OTHER)),
            bucket_key: true
        }
    );
    let native = ok(c.put_bucket_encryption(Encryption::Native));
    assert_eq!(
        ok(exchange(
            get,
            Action::GetBucketEncryption,
            Intent::Read,
            200,
            XML,
            native.body()
        ))
        .value,
        EncryptionStatus::Native
    );
    let bad = ok(core::str::from_utf8(req.body())).replace("aws:kms", "AES256");
    assert!(
        exchange(
            get,
            Action::GetBucketEncryption,
            Intent::Read,
            200,
            XML,
            bad.as_bytes()
        )
        .is_err()
    );
    ok(exchange(
        || c.delete_bucket_encryption(),
        Action::DeleteBucketEncryption,
        Intent::RemoveProtection,
        204,
        &[],
        b"",
    ));

    let upload = |encryption| {
        c.put_object(
            ok(ObjectKey::new("x")),
            b"abc",
            Upload {
                properties: Properties {
                    encryption: Some(encryption),
                    ..Default::default()
                },
                ..Default::default()
            },
        )
    };
    for mismatch in [
        Key {
            region: Region::NlAms,
            ..key
        },
        Key {
            project: ok(ProjectId::new(OTHER)),
            ..key
        },
    ] {
        assert_eq!(
            c.put_bucket_encryption(kms(mismatch)).err(),
            Some(Error::Scope)
        );
        assert_eq!(upload(kms(mismatch)).err(), Some(Error::Scope));
    }
    let prepare = || upload(kms(key));
    let name = "x-amz-server-side-encryption-aws-kms-key-id";
    assert_eq!(ok(prepare()).header(name), Some(OTHER));
    let run = |id| {
        exchange(
            prepare,
            Action::PutObject,
            Intent::Write,
            200,
            &[
                ("etag", "valid"),
                ("x-amz-server-side-encryption", "aws:kms"),
                (name, id),
                ("x-amz-server-side-encryption-bucket-key-enabled", "true"),
            ],
            b"",
        )
    };
    ok(run(OTHER));
    assert_eq!(run(PROJECT).err(), Some(Error::Integrity));
    assert_eq!(
        exchange(
            prepare,
            Action::PutObject,
            Intent::Write,
            200,
            &[("etag", "missing")],
            b""
        )
        .err(),
        Some(Error::Integrity)
    );
}

pub(super) fn exercise() {
    bucket_and_version_acls();
    website_is_local_and_never_resolves_redirects();
    encryption_rule_and_mandatory_kms_confirmation();
    lock::exercise();
}
