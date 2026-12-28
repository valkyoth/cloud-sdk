use super::*;

#[test]
fn repository_reference_and_digest_grammar_is_closed() {
    let parse = |name| Repository::new(valid(ProjectId::new(PROJECT)), Region::ItMil, name);
    for name in ["team/app", "team/app--v2/linux_x86", "team/a__b.c"] {
        let repo = valid(parse(name));
        assert_eq!(repo.destination().identity().host(), "rg.it-mil.scw.eu");
        assert_eq!(repo.name(), name);
    }
    for name in [
        "",
        "team",
        "team/",
        "team//app",
        "/team/app",
        "team/../app",
        "team/App",
        "team/.hidden",
        "team/a..b",
        "team/a___b",
        "team/a_-b",
        "team/a%2Fb",
        "team/b?",
        "team/a#tag",
        "team/b:tag",
        "team/evil@host",
        "team/a\\b",
        "team/\u{e4}",
    ] {
        assert_eq!(invalid(parse(name)), Error::Repository);
    }
    let long = format!("team/{}", "a".repeat(255));
    assert_eq!(invalid(parse(&long)), Error::Repository);
    for tag in ["v2.0", "stable", "_Tag-1"] {
        assert_eq!(valid(Reference::tag(tag)).to_string(), tag);
    }
    for tag in [
        "",
        ".a",
        "-a",
        "tag/name",
        "a:tag",
        "a%00",
        "name?x",
        &"x".repeat(129),
    ] {
        assert_eq!(invalid(Reference::tag(tag)), Error::Reference);
    }
    assert!(Reference::tag(&"a".repeat(128)).is_ok());
    let digest: Digest = valid(SHA.parse());
    assert_eq!(digest, Digest::of(b"abc"));
    assert_eq!(digest.to_string(), SHA);
    assert_eq!(Reference::from(digest).digest(), Some(digest));
    for malformed in [
        "",
        "sha256:a",
        &SHA.to_ascii_uppercase(),
        &SHA.replace('a', "A"),
        &SHA.replace("sha256", "sha1"),
        &format!("{SHA}0"),
    ] {
        assert_eq!(invalid(malformed.parse::<Digest>()), Error::InvalidDigest);
    }
}

#[test]
fn challenge_scope_and_authority_are_not_ambient() {
    let validate = |s: &str| Challenge::validate(repository(), s, false);
    assert_eq!(
        valid(validate(r#"Basic realm="Registry Login""#)),
        Challenge::Basic
    );
    let valid_push = r#"Bearer realm="https://rg.fr-par.scw.cloud/token", service="rg.fr-par.scw.cloud",scope="repository:team/app:pull,push""#;
    assert_eq!(validate(valid_push), Err(Error::Challenge));
    assert_eq!(
        valid(Challenge::validate(repository(), valid_push, true)),
        Challenge::Bearer
    );
    let pull = valid_push.replace("pull,push", "pull");
    assert_eq!(valid(validate(&pull)), Challenge::Bearer);
    for value in [
        pull.replace("https://", "http://"),
        pull.replace("team/app", "team/b"),
        pull.replace("pull", "pull,delete"),
        pull.replace("cloud/token", "cloud.evil.invalid/token"),
        pull.replace("cloud/token", "cloud/token?next=abc"),
        pull.replace("cloud/token", "cloud@other.invalid/token"),
        pull.replace("cloud/token", "cloud/../token"),
        format!(r#"{pull},realm="https://other.invalid/token""#),
        format!(r#"{pull}, Basic realm="ignored""#),
        format!("{pull}\r\n"),
        format!(r#"Basic realm="http://{HOST}/login""#),
    ] {
        assert_eq!(validate(&value), Err(Error::Challenge));
    }
}

#[test]
fn index_platform_foreign_urls_and_unknown_fields_stay_data_only() {
    let index = format!(
        r#"{{"schemaVersion":2,"manifests":[{{"size":3,"digest":"{SHA}","mediaType":"application/example","platform":{{"architecture":"arm64","os":"linux","variant":"v8"}},"urls":["https://other.invalid/content"]}}],"extension":{{"schemaVersion":99,"code":"DENIED"}}}}"#
    );
    for kind in [ManifestType::OciIndex, ManifestType::DockerList] {
        let manifest = valid(Manifest::parse(kind, index.as_bytes()));
        let child = valid(manifest.descriptors().first().ok_or(()));
        assert_eq!(child.role, DescriptorRole::Child);
        assert!(child.has_urls);
        assert_eq!(child.media_type(), "application/example");
        assert_eq!(child.content, valid(Blob::of(b"abc")));
        let platform = valid(child.platform().ok_or(()));
        assert_eq!(platform.os(), "linux");
        assert_eq!(platform.architecture(), "arm64");
        assert_eq!(platform.variant(), Some("v8"));
        assert!(!format!("{manifest:?} {child:?}").contains("other.invalid"));
        assert_eq!(manifest.as_bytes(), index.as_bytes());
    }
}

#[test]
fn manifest_shape_size_duplicates_and_trailing_content_fail_closed() {
    for invalid_doc in [
        MANIFEST.replace("schemaVersion", "missing"),
        MANIFEST.replace("schemaVersion\":2", "schemaVersion\":1"),
        MANIFEST.replace("size\":3", "size\":-1"),
        MANIFEST.replace("size\":3", "size\":1.0"),
        MANIFEST.replace("size\":3", "size\":18446744073709551616"),
        MANIFEST.replace(SHA, "sha512:ab"),
        MANIFEST.replace("\"layers\":[]", "\"layers\":[false]"),
        MANIFEST.replace("\"layers\":[]", r#""layers":[],"\u006cayers":[]"#),
        MANIFEST.replace("\"layers\":[]", "\"manifests\":[]"),
        MANIFEST.replace("\"config\"", "\"extension\""),
        MANIFEST.replace(
            "application/vnd.oci.image.config.v1+json",
            "not a media type",
        ),
        format!("{MANIFEST}{{}}"),
    ] {
        assert!(Manifest::parse(ManifestType::Oci, invalid_doc.as_bytes()).is_err());
    }
    let many = format!(
        r#"{{"schemaVersion":2,"manifests":[{}{{}}]}}"#,
        format!(r#"{{"mediaType":"a/b","digest":"{SHA}","size":1}},"#).repeat(MAX_DESCRIPTORS)
    );
    assert_eq!(
        invalid(Manifest::parse(ManifestType::OciIndex, many.as_bytes())),
        Error::Limit
    );
}

#[test]
fn diagnostics_require_a_valid_complete_envelope() {
    for (code, expected) in [
        ("UNAUTHORIZED", Code::Unauthorized),
        ("BLOB_UNKNOWN", Code::BlobUnknown),
        ("TOOMANYREQUESTS", Code::TooManyRequests),
        ("EXTENSION", Code::Unknown),
    ] {
        let wire = format!(r#"{{"errors":[{{"code":"{code}","detail":{{"code":"DENIED"}}}}]}}"#);
        assert_eq!(json::first_code(wire.as_bytes()), Some(expected));
        assert_eq!(json::first_code(format!("{wire}!").as_bytes()), None);
    }
    assert_eq!(
        json::first_code(br#"{"errors":[{"code":"DENIED","code":"UNKNOWN"}]}"#),
        None
    );
    assert_eq!(
        json::first_code(br#"{"errors":[{"code":"DENIED"},{}]}"#),
        None
    );
}
