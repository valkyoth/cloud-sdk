use crate::endpoint::ReturnedUrl;

use super::{Error, Repository};

/// Diagnostic only. Neither variant authorizes a follow-up request.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Challenge {
    /// Basic with a realm label or same-origin HTTPS realm.
    Basic,
    /// Bearer with a same-origin HTTPS realm and no expansion of repository scope.
    Bearer,
}

impl Challenge {
    /// Checks one quoted registry challenge. No realm, token or parameter is retained.
    /// An independent operation determines whether a push scope is appropriate.
    pub fn validate(repository: Repository<'_>, header: &str, push: bool) -> Result<Self, Error> {
        if header.len() > cloud_sdk::transport::MAX_HEADER_VALUE_BYTES
            || !header.bytes().all(|b| b.is_ascii_graphic() || b == b' ')
            || header.contains('\\')
        {
            return Err(Error::Challenge);
        }
        let (scheme, mut rest) = header.split_once(' ').ok_or(Error::Challenge)?;
        let kind = if scheme.eq_ignore_ascii_case("bearer") {
            Self::Bearer
        } else if scheme.eq_ignore_ascii_case("basic") {
            Self::Basic
        } else {
            return Err(Error::Challenge);
        };
        let mut realm = None;
        let mut service = None;
        let mut scope = None;
        loop {
            let (key, quoted) = rest.trim_start().split_once('=').ok_or(Error::Challenge)?;
            let (value, tail) = quoted
                .strip_prefix('"')
                .and_then(|s| s.split_once('"'))
                .ok_or(Error::Challenge)?;
            let dest = if key.eq_ignore_ascii_case("realm") {
                &mut realm
            } else if kind == Self::Bearer && key.eq_ignore_ascii_case("service") {
                &mut service
            } else if kind == Self::Bearer && key.eq_ignore_ascii_case("scope") {
                &mut scope
            } else {
                return Err(Error::Challenge);
            };
            if value.is_empty() || dest.replace(value).is_some() {
                return Err(Error::Challenge);
            }
            if tail.trim().is_empty() {
                break;
            }
            rest = tail
                .trim_start()
                .strip_prefix(',')
                .ok_or(Error::Challenge)?;
        }
        let realm = realm.ok_or(Error::Challenge)?;
        let destination = repository.destination();
        if kind == Self::Bearer || realm.starts_with("https://") {
            let url = realm.strip_prefix("https://").ok_or(Error::Challenge)?;
            let (base, path) = url.split_once('/').ok_or(Error::Challenge)?;
            // Validate the full URL as well as the independently selected authority.
            ReturnedUrl::new(realm).map_err(|_| Error::Challenge)?;
            if base != destination.identity().host() || path.contains('?') {
                return Err(Error::Challenge);
            }
        } else if !realm
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b" ._-".contains(&b))
        {
            return Err(Error::Challenge);
        }
        if service.is_some_and(|s| s != destination.identity().host()) {
            return Err(Error::Challenge);
        }
        if let Some(scope) = scope {
            let (name, actions) = scope
                .strip_prefix("repository:")
                .and_then(|s| s.split_once(':'))
                .ok_or(Error::Challenge)?;
            if name != repository.name()
                || !(actions == "pull"
                    || (push && matches!(actions, "push" | "pull,push" | "push,pull")))
            {
                return Err(Error::Challenge);
            }
        }
        Ok(kind)
    }
}
