use core::time::Duration;
use dx_http::{Body, Client, Method, Response, Settings};
use std::env;

const TIMEOUT: Duration = Duration::from_secs(2);
const ANSWER_LIMIT: u64 = 1 << 16u32;
const METHOD: &str = "build.bazel.remote.execution.v2.ContentAddressableStorage/FindMissingBlobs";
const UNAUTHENTICATED: &str = "16";
const PERMISSION_DENIED: &str = "7";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum KeyAnswer {
    Accepted,
    Rejected,
    Untested,
}

impl KeyAnswer {
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Accepted => "accepted",
            Self::Rejected => "rejected",
            Self::Untested => "untested",
        }
    }

    pub(crate) fn named(name: &str) -> Option<Self> {
        [Self::Accepted, Self::Rejected, Self::Untested]
            .into_iter()
            .find(|answer| answer.name() == name)
    }

    fn of(response: &Response) -> Self {
        let grpc = response
            .header("content-type")
            .is_some_and(|kind| kind.starts_with("application/grpc"));
        match (response.status, response.header("grpc-status")) {
            (401, _) | (200, Some(UNAUTHENTICATED | PERMISSION_DENIED)) => Self::Rejected,
            (200, None | Some("0")) if grpc => Self::Accepted,
            _ => Self::Untested,
        }
    }
}

pub(crate) fn ask(url: &str, header: &str, key: &str) -> KeyAnswer {
    let (scheme, authority) = match url.split_once("://") {
        None => ("https", url),
        Some(("grpcs", rest)) => ("https", rest),
        Some(("grpc", rest)) => ("http", rest),
        Some(_) => return KeyAnswer::Untested,
    };
    let host = authority.split('/').next().unwrap_or_default();
    let settings = Settings {
        attempts: 1,
        connect_timeout: TIMEOUT,
        follow_redirects: false,
        https_only: false,
        idle_timeout: TIMEOUT,
        ..Settings::default()
    };
    Client::with_env(settings, |name| env::var(name).ok())
        .and_then(|client| {
            client.send(
                Method::Post,
                &format!("{scheme}://{host}/{METHOD}"),
                &[
                    ("content-type", "application/grpc"),
                    ("te", "trailers"),
                    (header, key),
                ],
                Body::Bytes(one_digest_request().as_bytes()),
                ANSWER_LIMIT,
            )
        })
        .map_or(KeyAnswer::Untested, |response| KeyAnswer::of(&response))
}

fn one_digest_request() -> String {
    format!("\0\0\0\0\x44\x12\x42\x0a\x40{:064}", 0)
}
