use dx_error::DxError;
use dx_http::Method;
use dx_http::github::{GitHub as Api, encode, encode_path};
use std::path::{Path, PathBuf};

const PAGE: usize = 100;
const MAX_PAGES: usize = 10;
const CHECK_RULES: [&str; 2] = [
    "/parameters/required_status_checks",
    "/parameters/workflows",
];

const ENABLE_AUTO_MERGE: &str = "mutation($id: ID!) { enablePullRequestAutoMerge(input: {pullRequestId: $id, mergeMethod: SQUASH}) { clientMutationId } }";

const DISABLE_AUTO_MERGE: &str = "mutation($id: ID!) { disablePullRequestAutoMerge(input: {pullRequestId: $id}) { clientMutationId } }";

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct OpenPr {
    pub body: String,
    pub cross_repository: bool,
    pub head: String,
    pub number: u64,
    pub title: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Created {
    pub number: u64,
    pub url: String,
}

pub(super) trait Forge {
    fn close(&self, number: u64, head: &str, comment: &str) -> Result<(), DxError>;
    fn create(&self, base: &str, head: &str, title: &str, body: &str) -> Result<Created, DxError>;
    fn edit(&self, number: u64, title: &str, body: &str) -> Result<(), DxError>;
    fn list_open(&self, base: &str) -> Result<Vec<OpenPr>, DxError>;
    fn requires_check(&self, branch: &str) -> Result<bool, DxError>;
    fn set_auto_merge(&self, number: u64, on: bool) -> Result<(), DxError>;
    fn tag_listing(&self, repo: &str) -> Result<String, DxError>;
}

pub(super) struct GitHub {
    api: Api,
    git: PathBuf,
    root: PathBuf,
}
impl GitHub {
    fn call(
        &self,
        method: Method,
        url: &str,
        body: Option<&serde_json::Value>,
    ) -> Result<serde_json::Value, DxError> {
        let text = body.map(serde_json::Value::to_string);
        let response = self
            .api
            .send(method, url, text.as_deref())
            .map_err(|error| DxError::infra(error.to_string()))?;
        let value: serde_json::Value =
            serde_json::from_slice(&response.body).unwrap_or(serde_json::Value::Null);
        if (200..300).contains(&response.status) {
            return Ok(value);
        }
        let message = value
            .get("message")
            .and_then(serde_json::Value::as_str)
            .map_or_else(|| response.text().into_owned(), str::to_owned);
        Err(DxError::failure(format!(
            "GitHub {method:?} {url} answered {}: {message}",
            response.status
        )))
    }

    pub(super) fn from_env(root: &Path, git: &Path) -> Self {
        Self {
            api: Api::from_env(dx_process::github_token(), root, git),
            git: git.to_path_buf(),
            root: root.to_path_buf(),
        }
    }

    fn graphql(&self, query: &str, id: &str) -> Result<(), DxError> {
        let request = serde_json::json!({ "query": query, "variables": { "id": id } });
        let reply = self.call(Method::Post, self.api.graphql_endpoint(), Some(&request))?;
        match reply.get("errors").and_then(|errors| errors.get(0)) {
            Some(error) => Err(DxError::failure(
                error
                    .get("message")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("GraphQL request failed")
                    .to_owned(),
            )),
            None => Ok(()),
        }
    }

    fn repo_url(&self, path: &str) -> Result<String, DxError> {
        self.api
            .repo_url(path)
            .map_err(|error| DxError::failure(error.to_string()))
    }
}

impl Forge for GitHub {
    fn close(&self, number: u64, head: &str, comment: &str) -> Result<(), DxError> {
        let _unused1 = self.call(
            Method::Post,
            &self.repo_url(&format!("/issues/{number}/comments"))?,
            Some(&serde_json::json!({ "body": comment })),
        )?;
        let _unused2 = self.call(
            Method::Patch,
            &self.repo_url(&format!("/pulls/{number}"))?,
            Some(&serde_json::json!({ "state": "closed" })),
        )?;
        self.call(
            Method::Delete,
            &self.repo_url(&format!("/git/refs/heads/{}", encode_path(head)))?,
            None,
        )
        .map(drop)
    }

    fn create(&self, base: &str, head: &str, title: &str, body: &str) -> Result<Created, DxError> {
        let request =
            serde_json::json!({ "base": base, "head": head, "title": title, "body": body });
        let reply = self.call(Method::Post, &self.repo_url("/pulls")?, Some(&request))?;
        let number = reply.get("number").and_then(serde_json::Value::as_u64);
        let url = reply.get("html_url").and_then(serde_json::Value::as_str);
        match (number, url) {
            (Some(number_next), Some(url_next)) => Ok(Created {
                number: number_next,
                url: url_next.to_owned(),
            }),
            _ => Err(DxError::failure(
                "GitHub created a pull request but did not return its number",
            )),
        }
    }

    fn edit(&self, number: u64, title: &str, body: &str) -> Result<(), DxError> {
        let request = serde_json::json!({ "title": title, "body": body });
        self.call(
            Method::Patch,
            &self.repo_url(&format!("/pulls/{number}"))?,
            Some(&request),
        )
        .map(drop)
    }

    fn list_open(&self, base: &str) -> Result<Vec<OpenPr>, DxError> {
        let repo = self
            .api
            .repo()
            .map_err(|error| DxError::failure(error.to_string()))?
            .to_owned();
        let mut found = Vec::new();
        for page in 1..=MAX_PAGES {
            let url = self.repo_url(&format!(
                "/pulls?state=open&base={}&per_page={PAGE}&page={page}",
                encode(base)
            ))?;
            let reply = self.call(Method::Get, &url, None)?;
            let items = reply.as_array().map_or(&[][..], Vec::as_slice);
            found.extend(items.iter().filter_map(|pr| open_pr(pr, &repo)));
            if items.len() < PAGE {
                break;
            }
        }
        Ok(found)
    }

    fn requires_check(&self, branch: &str) -> Result<bool, DxError> {
        let name = encode_path(branch);
        let details = self.call(
            Method::Get,
            &self.repo_url(&format!("/branches/{name}"))?,
            None,
        )?;
        if has_entries(details.pointer("/protection/required_status_checks/checks")) {
            return Ok(true);
        }
        let rules = self.call(
            Method::Get,
            &self.repo_url(&format!("/rules/branches/{name}?per_page={PAGE}"))?,
            None,
        )?;
        Ok(rules.as_array().into_iter().flatten().any(|rule| {
            CHECK_RULES
                .iter()
                .any(|parameter| has_entries(rule.pointer(parameter)))
        }))
    }

    fn set_auto_merge(&self, number: u64, on: bool) -> Result<(), DxError> {
        let pull = self.call(
            Method::Get,
            &self.repo_url(&format!("/pulls/{number}"))?,
            None,
        )?;
        if !on
            && pull
                .get("auto_merge")
                .is_some_and(serde_json::Value::is_null)
        {
            return Ok(());
        }
        let id = pull
            .get("node_id")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| DxError::failure(format!("pull request #{number} has no node id")))?;
        self.graphql(
            if on {
                ENABLE_AUTO_MERGE
            } else {
                DISABLE_AUTO_MERGE
            },
            id,
        )
    }

    fn tag_listing(&self, repo: &str) -> Result<String, DxError> {
        let url = format!("https://github.com/{repo}");
        super::update_pr::program(
            &self.git,
            &self.root,
            &["ls-remote", "--tags", "--refs", &url],
        )
    }
}

fn has_entries(list: Option<&serde_json::Value>) -> bool {
    list.and_then(serde_json::Value::as_array)
        .is_some_and(|entries| !entries.is_empty())
}

fn open_pr(pr: &serde_json::Value, repo: &str) -> Option<OpenPr> {
    let head = pr.get("head")?;
    let source = head
        .get("repo")
        .and_then(|source| source.get("full_name"))
        .and_then(serde_json::Value::as_str);
    let text = |key: &str| Some(pr.get(key)?.as_str()?.to_owned());
    Some(OpenPr {
        body: text("body").unwrap_or_default(),
        cross_repository: !source.is_some_and(|name| name.eq_ignore_ascii_case(repo)),
        head: head.get("ref")?.as_str()?.to_owned(),
        number: pr.get("number")?.as_u64()?,
        title: text("title")?,
    })
}

#[cfg(test)]
#[path = "github_tests.rs"]
mod github_tests;
