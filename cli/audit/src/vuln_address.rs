use url::Url;

const PUBLIC_HOSTS: [&str; 25] = [
    "api.github.com",
    "api.nuget.org",
    "bitbucket.org",
    "code.dlang.org",
    "codeberg.org",
    "codeload.github.com",
    "crates.io",
    "files.pythonhosted.org",
    "gist.github.com",
    "git.sr.ht",
    "github.com",
    "gitlab.com",
    "hackage.haskell.org",
    "index.crates.io",
    "opam.ocaml.org",
    "packagist.org",
    "pub.dev",
    "pypi.org",
    "raw.githubusercontent.com",
    "registry.npmjs.org",
    "repo.packagist.org",
    "rubygems.org",
    "static.crates.io",
    "www.nuget.org",
    "www.powershellgallery.com",
];

const SHORTHANDS: [(&str, &str); 4] = [
    ("bitbucket:", "https://bitbucket.org/"),
    ("gist:", "https://gist.github.com/"),
    ("github:", "https://github.com/"),
    ("gitlab:", "https://gitlab.com/"),
];

const PATH_DIGEST_LEN: usize = 32;
pub(crate) const UNREADABLE: &str = "an unreadable address";

fn is_public(url: &Url) -> bool {
    url.port().is_none()
        && url
            .host_str()
            .is_some_and(|host| PUBLIC_HOSTS.contains(&host.to_ascii_lowercase().as_str()))
}

pub(crate) fn is_public_address(reference: &str) -> bool {
    remote(reference).is_some_and(|url| is_public(&url))
}

fn remote(reference: &str) -> Option<Url> {
    let plain = reference.trim();
    let plain = plain.strip_prefix("git+").unwrap_or(plain);
    if let Some((base, rest)) = SHORTHANDS
        .iter()
        .find_map(|&(prefix, base)| Some((base, plain.strip_prefix(prefix)?)))
    {
        return Url::parse(&format!("{base}{rest}")).ok();
    }
    if plain.contains("://") {
        return Url::parse(plain).ok();
    }
    let first = plain.split('/').next().unwrap_or_default();
    let url = match first.split_once(':') {
        Some((host, _)) => {
            let path = plain.get(host.len().saturating_add(1)..)?;
            format!("ssh://{host}/{}", path.trim_start_matches('/'))
        }
        None => format!("https://{plain}"),
    };
    Url::parse(&url).ok()
}

fn is_local(reference: &str) -> bool {
    if reference.starts_with("file:") {
        return true;
    }
    if reference.contains("://") {
        return false;
    }
    let first = reference.split(['/', '\\']).next().unwrap_or_default();
    dx_path::is_absolute(reference)
        || matches!(first, "." | "..")
        || !(first.is_empty() || first.contains(['.', ':', '@']))
}

fn site(url: &Url) -> Option<String> {
    let host = url.host_str().filter(|host| !host.is_empty())?;
    let port = url
        .port()
        .map_or_else(String::new, |port| format!(":{port}"));
    Some(format!("{}://{host}{port}", url.scheme()))
}

#[must_use]
pub(crate) fn site_address(url: &Url) -> String {
    let path = if is_public(url) {
        url.path().trim_end_matches('/')
    } else {
        ""
    };
    site(url).map_or_else(
        || UNREADABLE.to_owned(),
        |address| format!("{address}{path}"),
    )
}

#[must_use]
pub(crate) fn exact_address(reference: &str) -> Option<String> {
    let plain = reference.trim();
    if is_local(plain) {
        return Some(plain.to_owned());
    }
    let url = remote(plain)?;
    let address = site(&url)?;
    let path = url.path().trim_end_matches('/');
    let full = format!("{address}{path}");
    if path.is_empty() || is_public(&url) {
        return Some(full);
    }
    let digest: String = dx_digest::sha256_hex(full.as_bytes())
        .chars()
        .take(PATH_DIGEST_LEN)
        .collect();
    Some(format!("{address}#{digest}"))
}

#[cfg(test)]
mod tests {
    use super::exact_address;

    #[test]
    fn a_private_path_is_printed_as_a_digest_without_credentials() {
        for (reference, printed) in [
            (
                "https://user:pw@github.com/o/r.git?rev=a#b",
                "https://github.com/o/r.git",
            ),
            ("git+https://GitLab.com/o/r", "https://gitlab.com/o/r"),
            ("git@github.com:o/r.git", "ssh://github.com/o/r.git"),
            ("github:o/r", "https://github.com/o/r"),
            ("gist:0123", "https://gist.github.com/0123"),
            ("https://pypi.org/simple/", "https://pypi.org/simple"),
            (
                "https://github.com:8443/made-up/r",
                "https://github.com:8443#58dfe17ea334134892a8a35fbc7c7292",
            ),
            (
                "https://pkgs.example.com/made-up/simple/",
                "https://pkgs.example.com#b8dd80048b22c5bc0414c1986af6217e",
            ),
            (
                "https://made-up@pkgs.example.com:8443/made-up?t=made-up#x",
                "https://pkgs.example.com:8443#a03f1ac847dc0519b264a5fefdbb7650",
            ),
            (
                "https://github.com.example.com/made-up",
                "https://github.com.example.com#7ebea323267ec6c702f172f7a42a183a",
            ),
            (
                "made-up@git.example.com:made-up/r",
                "ssh://git.example.com#ed04c0335a737c4732fe62b8528d2851",
            ),
            (
                "git+ssh://git@git.example.com/made-up/r.git",
                "ssh://git.example.com#9e87fc270880291fc1dcabb15d39a64c",
            ),
            (
                "git.example.com/made-up/r",
                "https://git.example.com#f9de47e138fc7421c0dc15bbe46a85ff",
            ),
            (
                "made-up@host/made-up",
                "https://host#d9f3ed0a7f2b6dad2081776d24b1d2d1",
            ),
            ("https://made-up@host/?t=made-up", "https://host"),
            ("file:///srv/made-up", "file:///srv/made-up"),
            ("/srv/made-up", "/srv/made-up"),
            ("../r", "../r"),
            ("vendor/r.git", "vendor/r.git"),
            (r"C:\src\r", r"C:\src\r"),
        ] {
            assert_eq!(
                exact_address(reference).as_deref(),
                Some(printed),
                "{reference}"
            );
        }
        for unreadable in ["https://[::1]:80a/made-up", "https:///"] {
            assert_eq!(exact_address(unreadable), None, "{unreadable}");
        }
    }
}
