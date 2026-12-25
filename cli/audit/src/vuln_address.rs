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

const UNREADABLE: &str = "an unreadable address";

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

#[must_use]
pub(crate) fn printed_address(reference: &str) -> String {
    let plain = reference.trim();
    if is_local(plain) {
        return plain.to_owned();
    }
    let Some(url) = remote(plain) else {
        return UNREADABLE.to_owned();
    };
    let Some(host) = url.host_str().filter(|host| !host.is_empty()) else {
        return UNREADABLE.to_owned();
    };
    let port = url
        .port()
        .map_or_else(String::new, |port| format!(":{port}"));
    let path = if is_public(&url) {
        url.path().trim_end_matches('/')
    } else {
        ""
    };
    format!("{}://{host}{port}{path}", url.scheme())
}

#[cfg(test)]
mod tests {
    use super::printed_address;

    #[test]
    fn only_a_known_public_host_is_printed_with_its_path() {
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
                "https://github.com:8443",
            ),
            (
                "https://pkgs.example.com/made-up/simple/",
                "https://pkgs.example.com",
            ),
            (
                "https://made-up@pkgs.example.com:8443/made-up?t=made-up#x",
                "https://pkgs.example.com:8443",
            ),
            (
                "https://github.com.example.com/made-up",
                "https://github.com.example.com",
            ),
            ("made-up@git.example.com:made-up/r", "ssh://git.example.com"),
            (
                "git+ssh://git@git.example.com/made-up/r.git",
                "ssh://git.example.com",
            ),
            ("git.example.com/made-up/r", "https://git.example.com"),
            ("made-up@host/made-up", "https://host"),
            ("https://[::1]:80a/made-up", "an unreadable address"),
            ("https:///", "an unreadable address"),
            ("file:///srv/made-up", "file:///srv/made-up"),
            ("/srv/made-up", "/srv/made-up"),
            ("../r", "../r"),
            ("vendor/r.git", "vendor/r.git"),
            (r"C:\src\r", r"C:\src\r"),
        ] {
            assert_eq!(printed_address(reference), printed, "{reference}");
        }
    }
}
