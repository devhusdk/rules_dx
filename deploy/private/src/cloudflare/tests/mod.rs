use super::{PagesEnv, PagesLaunch};

mod deploy;
mod identity;
mod invoke;
mod scan;
#[cfg(unix)]
mod unix;
mod verify;
mod wrangler;

const ACCOUNT: &str = "0123456789abcdef0123456789abcdef";
const TOKEN: &str = "cf-secret-token-123";

const SITE: [(&str, &str); 3] = [
    ("index.html", "<html></html>"),
    ("assets/data.txt", "data"),
    ("app/app_bg.wasm", "wasm"),
];

fn launch(branch: &str) -> PagesLaunch<'_> {
    PagesLaunch {
        deploy_name: "pages_demo",
        account_id: ACCOUNT,
        project: "my-site",
        branch,
        production_branch: "main",
        site_rloc: "",
        wrangler_rloc: "",
    }
}

fn site(files: &[(&str, &str)]) -> dx_test_scratch::TempDir {
    let dir = dx_test_scratch::tempdir("dx-deploy-");
    for &(rel, body) in files {
        let _file = dx_testing::write_at(dir.path(), rel, body);
    }
    dir
}

fn env(token: &str) -> PagesEnv {
    PagesEnv {
        token: token.to_owned(),
        account_id: None,
        passthrough: vec![("PATH".to_owned(), String::new())],
        build_mode: "release".to_owned(),
    }
}
