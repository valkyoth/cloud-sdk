//! Distribution v2 document identity, role selection and scoped challenges.
use cloud_sdk_scaleway::{
    identity::{ProjectId, Region},
    registry::{
        Blob, Challenge, DescriptorRole, Digest, MAX_DESCRIPTORS, Manifest, ManifestType,
        Reference, Repository,
    },
};

fn documents(data: &[u8]) -> bool {
    let mut matched = false;
    for kind in [
        ManifestType::Oci,
        ManifestType::Docker,
        ManifestType::OciIndex,
        ManifestType::DockerList,
    ] {
        let Ok(m) = Manifest::parse(kind, data) else {
            continue;
        };
        matched = true;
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
    matched
}

pub fn exercise(data: &[u8]) -> bool {
    let mut valid = documents(data);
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
    if let Ok(tag) = Reference::tag(s) {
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
