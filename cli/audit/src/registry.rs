use url::Url;

use crate::vuln::PackageSource;
use crate::vuln_address::printed_address;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RegistryMirror {
    line: usize,
    url: Url,
}

impl RegistryMirror {
    #[must_use]
    #[inline]
    pub fn address(&self) -> String {
        printed_address(self.url.as_str())
    }

    #[must_use]
    #[inline]
    pub fn covers(&self, registry: &str) -> bool {
        Url::parse(registry).is_ok_and(|found| {
            is_same_host(&self.url, &found)
                && folder(&found)
                    .strip_prefix(folder(&self.url))
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        })
    }

    #[must_use]
    #[inline]
    pub const fn line(&self) -> usize {
        self.line
    }

    pub(crate) fn parse(line: usize, address: &str) -> Option<Self> {
        let url = Url::parse(address).ok()?;
        let is_plain = url.has_host()
            && url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
            && url.fragment().is_none();
        is_plain.then_some(Self { line, url })
    }
}

fn folder(url: &Url) -> &str {
    url.path().trim_end_matches('/')
}

fn is_same_host(left: &Url, right: &Url) -> bool {
    left.scheme() == right.scheme()
        && left.host() == right.host()
        && left.port_or_known_default() == right.port_or_known_default()
}

pub(crate) fn registry_source(address: &str, public: &[&str]) -> PackageSource {
    let is_public = Url::parse(address).is_ok_and(|found| {
        public
            .iter()
            .filter_map(|known| Url::parse(known).ok())
            .any(|known| is_same_host(&known, &found) && folder(&known) == folder(&found))
    });
    if is_public {
        PackageSource::Registry
    } else {
        PackageSource::PrivateRegistry(address.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mirror_covers_its_address_and_what_is_below_it() {
        for (mirror, registry, is_covered) in [
            (
                "https://m.example.com",
                "https://m.example.com/simple",
                true,
            ),
            ("https://m.example.com", "https://M.example.com:443/", true),
            (
                "https://m.example.com/pub/",
                "https://m.example.com/pub",
                true,
            ),
            (
                "https://m.example.com/pub",
                "https://m.example.com/pub/a/",
                true,
            ),
            (
                "https://m.example.com/pub",
                "https://a:b@m.example.com/pub",
                true,
            ),
            (
                "https://m.example.com/pub",
                "https://m.example.com/public",
                false,
            ),
            (
                "https://m.example.com/pub",
                "https://m.example.com/own",
                false,
            ),
            (
                "https://m.example.com/pub",
                "https://m.example.com/pub/../own",
                false,
            ),
            ("https://m.example.com", "http://m.example.com", false),
            ("https://m.example.com", "https://m.example.com:8443", false),
            (
                "https://m.example.com",
                "https://m.example.com.example.org",
                false,
            ),
            ("https://m.example.com", "../packages", false),
        ] {
            let found = RegistryMirror::parse(1, mirror).expect(mirror);
            assert_eq!(found.covers(registry), is_covered, "{mirror} {registry}");
        }
    }
}
