use super::identity::{pages_identity_error, pages_intent};
use super::scan::pages_scan_site;
use std::fs;
use std::io::{self, Write as _};
use std::path::Path;

#[must_use]
#[inline]
pub fn cloudflare_pages_verify_main(argv: &[String]) -> i32 {
    let [
        _,
        ref account,
        ref project,
        ref branch,
        ref production,
        ref site,
        ref out,
    ] = *argv
    else {
        return crate::bin_usage(
            "cloudflare_verify",
            "<account_id> <project> <branch> <production_branch> <site> <out>",
        );
    };
    if let Some(message) = pages_identity_error(account, project, branch, production) {
        drop(writeln!(io::stderr(), "cloudflare_pages_deploy: {message}"));
        return 1;
    }
    let files = match pages_scan_site(Path::new(site)) {
        Ok(files) => files,
        Err(error) => {
            drop(writeln!(io::stderr(), "cloudflare_pages_deploy: {error}"));
            return 1;
        }
    };
    let manifest = serde_json::json!({
        "account_id": account,
        "project": project,
        "branch": branch,
        "intent": pages_intent(branch, production),
        "files": files
            .iter()
            .map(|file| serde_json::json!({"path": file.path, "size": file.size}))
            .collect::<Vec<_>>(),
    });
    let text = format!("{manifest}\n");
    match fs::write(out, text) {
        Ok(()) => 0,
        Err(error) => crate::bin_cannot("cloudflare_verify", "write", Path::new(out), error),
    }
}
