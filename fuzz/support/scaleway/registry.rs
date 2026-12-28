//! Distribution v2 document identity, role selection and scoped challenges.
use cloud_sdk_scaleway::{
    identity::{ProjectId, Region},
    registry::{
        Blob, Challenge, DescriptorRole, Digest, MAX_DESCRIPTORS, Manifest, ManifestType,
        Reference, Repository,
    },
};

const KINDS: [ManifestType; 4] = [
    ManifestType::Oci,
    ManifestType::Docker,
    ManifestType::OciIndex,
    ManifestType::DockerList,
];

fn documents(data: &[u8]) -> [bool; 4] {
    let mut matched = [false; 4];
    for (kind, accepted) in KINDS.into_iter().zip(&mut matched) {
        let Ok(m) = Manifest::parse(kind, data) else {
            continue;
        };
        *accepted = true;
        assert_eq!(m.kind(), kind);
        assert!(m.as_bytes() == data);
        assert_eq!(m.content(), Blob::of(data).expect("exact representation"));
        assert_eq!(m.content().size as usize, data.len());
        assert!(m.descriptors().len() <= MAX_DESCRIPTORS);
        let mut configs = 0;
        for descriptor in m.descriptors() {
            let role = descriptor.role;
            if role == DescriptorRole::Config {
                configs += 1;
            }
            if role != DescriptorRole::Subject {
                assert_eq!(role == DescriptorRole::Child, kind.is_index());
            }
            assert!(!descriptor.media_type().is_empty());
            let pin = Reference::from(descriptor.content.digest);
            assert_eq!(pin.digest(), Some(descriptor.content.digest));
            assert_eq!(
                pin.to_string().parse::<Digest>(),
                Ok(descriptor.content.digest)
            );
        }
        assert_eq!(configs, usize::from(!kind.is_index()));
        let mut trailing = data.to_vec();
        trailing.extend_from_slice(b"{}");
        assert!(Manifest::parse(kind, &trailing).is_err());
    }
    // A missing root mediaType allows both formats of the same shape.
    // A descriptor's mediaType never selects the document format.
    if matched.contains(&true) {
        match serde_json::from_slice::<serde_json::Value>(data) {
            Ok(root) => {
                let index = root.get("manifests").is_some();
                let expected = KINDS.map(|kind| {
                    kind.is_index() == index
                        && root
                            .get("mediaType")
                            .is_none_or(|media| media == kind.as_str())
                });
                assert_eq!(matched, expected);
            }
            // Uninterpreted extension numbers can exceed the reference range.
            Err(error) => assert!(error.to_string().starts_with("number out of range")),
        }
    }
    matched
}

pub fn exercise(data: &[u8]) -> bool {
    let mut valid = documents(data).contains(&true);
    let Ok(s) = core::str::from_utf8(data) else {
        return false;
    };
    let project = ProjectId::new("11111111-1111-4111-8111-111111111111").expect("project");
    if let Ok(repo) = Repository::new(project, Region::FrPar, s) {
        let host = repo.destination().identity().host();
        assert_eq!(host, "rg.fr-par.scw.cloud");
        assert!(host.len() + 1 + s.len() <= 255);
        assert_eq!(repo.name(), s);
        assert!(s.contains('/') && !s.split('/').any(str::is_empty));
        valid = true;
    }
    if let Ok(digest) = s.parse::<Digest>() {
        assert_eq!(digest.to_string(), s);
        assert_eq!(Reference::from(digest).digest(), Some(digest));
        valid = true;
    }
    let tag = Reference::tag(s);
    let tag_shape = (1..=128).contains(&s.len())
        && s.starts_with(|c: char| c == '_' || c.is_ascii_alphanumeric())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b));
    assert_eq!(tag.is_ok(), tag_shape);
    if let Ok(tag) = tag {
        assert_eq!(tag.to_string(), s);
        assert_eq!(tag.digest(), None);
        assert!((1..=128).contains(&s.len()));
        valid = true;
    }
    let repo = Repository::new(project, Region::FrPar, "team/app").expect("fixture repository");
    let read = Challenge::validate(repo, s, false);
    let write = Challenge::validate(repo, s, true);
    if let Ok(auth) = read {
        assert_eq!(write, Ok(auth));
    }
    if let Ok(Challenge::Bearer) = write {
        assert!(s.contains("https://rg.fr-par.scw.cloud/"));
    }
    valid || write.is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ManifestType::{Docker, DockerList, Oci, OciIndex};

    macro_rules! seed {
        ($name:literal) => {
            include_str!(concat!("../../seeds/scaleway_registry/", $name, ".seed"))
                .strip_suffix('\n')
                .expect("text fixture")
        };
    }

    #[test]
    fn declared_and_omitted_media_types_select_exact_formats() {
        let cases: &[(&str, &[ManifestType])] = &[
            (seed!("oci_image"), &[Oci]),
            (seed!("oci_index"), &[OciIndex]),
            (seed!("docker_image"), &[Docker]),
            (seed!("docker_list"), &[DockerList]),
            (seed!("image"), &[Oci, Docker]),
            (seed!("index"), &[OciIndex, DockerList]),
            (seed!("mismatched"), &[]),
            (seed!("duplicate"), &[]),
        ];
        for &(data, kinds) in cases {
            let expected = KINDS.map(|kind| kinds.contains(&kind));
            assert_eq!(documents(data.as_bytes()), expected);
        }
    }

    #[test]
    fn tags_and_challenge_modes_are_independent() {
        let tag = Reference::tag(seed!("tag")).expect("standalone tag");
        assert_eq!(tag.to_string(), "_Build-1.0");
        assert!(Reference::tag(seed!("bad_tag")).is_err());
        assert!(Reference::tag(&"v".repeat(128)).is_ok());
        assert!(Reference::tag(&"v".repeat(129)).is_err());
        let project = ProjectId::new("11111111-1111-4111-8111-111111111111").expect("project");
        let repo = Repository::new(project, Region::FrPar, "team/app").expect("repository");
        let basic = Some(Challenge::Basic);
        let bearer = Some(Challenge::Bearer);
        for (text, read, write) in [
            (seed!("basic"), basic, basic),
            (seed!("challenge"), bearer, bearer),
            (seed!("push"), None, bearer),
            (seed!("different"), None, None),
        ] {
            assert_eq!(Challenge::validate(repo, text, false).ok(), read);
            assert_eq!(Challenge::validate(repo, text, true).ok(), write);
        }
    }
}
