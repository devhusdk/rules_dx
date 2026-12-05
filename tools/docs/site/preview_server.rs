use dx_testing::env_file;
use std::path::PathBuf;

use dx_docs_serve::{Handle, Site};
use dx_site_browser::{Browser, wait_for};

const FIREFOX: &str = "DX_FIREFOX";
const USER_SITE: &str = "DX_USER_SITE";

pub(crate) struct Server {
    _site: Handle,
    port: u16,
}

impl Server {
    pub(crate) fn start(root: PathBuf, base: &str) -> Self {
        let site = Site::bind("127.0.0.1", 0, root, base).expect("bind a loopback port");
        let port = site.local_addr().expect("local addr").port();
        Self {
            _site: site.spawn().expect("spawn"),
            port,
        }
    }

    pub(crate) fn url(&self, path: &str) -> String {
        format!("http://127.0.0.1:{}{path}", self.port)
    }
}

pub(crate) fn firefox_binary() -> PathBuf {
    let path = env_file(FIREFOX);
    assert!(path.is_file(), "not a file: {}", path.display());
    path
}

pub(crate) fn user_site() -> PathBuf {
    let path = env_file(USER_SITE);
    assert!(path.is_dir(), "not a directory: {}", path.display());
    path
}

pub(crate) fn search_query(browser: &mut Browser, term: &str) {
    browser.press("s").expect("focus the search bar");
    for character in term.chars() {
        browser
            .press(&character.to_string())
            .unwrap_or_else(|error| panic!("type {character:?}: {error}"));
    }
    assert!(
        wait_for(
            browser,
            "return document.querySelectorAll('#mdbook-searchresults li').length > 0",
            30
        )
        .unwrap_or_else(|error| panic!("poll the search results: {error}")),
        "searching for {term:?} returned no result"
    );
}
