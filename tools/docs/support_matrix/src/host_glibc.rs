use alloc::collections::BTreeMap;

use serde::Deserialize;

use crate::{Source, SupportMatrixError, read_json};

const MEASURED_PATH: &str = "tools/host_glibc/measured.json";

const PINS_PATH: &str = "tools/host_glibc/pins.json";

const QUALITY_PATH: &str = "core/quality/artifacts/lock.json";

pub(crate) type Version = Vec<u32>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Need {
    pub glibc: String,
    pub platform: String,
    pub tool: String,
}

#[derive(Deserialize)]
struct Pins {
    archives: BTreeMap<String, Archive>,
}

#[derive(Deserialize)]
struct Archive {
    platform: String,
    tools: Vec<String>,
}

#[derive(Deserialize)]
struct QualityTool {
    abi_floor: AbiFloor,
}

#[derive(Deserialize)]
struct AbiFloor {
    libc: Option<String>,
}

pub(crate) fn version(text: &str) -> Version {
    text.split('.')
        .filter_map(|part| part.parse().ok())
        .collect()
}

#[inline]
pub fn read_needs(source: &dyn Source) -> Result<Vec<Need>, SupportMatrixError> {
    let pins: Pins = read_json(source, PINS_PATH)?;
    let measured: BTreeMap<String, Option<String>> = read_json(source, MEASURED_PATH)?;
    let quality: BTreeMap<String, BTreeMap<String, QualityTool>> = read_json(source, QUALITY_PATH)?;
    let mut needs = Vec::new();
    for (sha256, archive) in pins.archives {
        let Some(glibc) = measured.get(&sha256).cloned().flatten() else {
            continue;
        };
        needs.extend(archive.tools.into_iter().map(|tool| Need {
            glibc: glibc.clone(),
            platform: archive.platform.clone(),
            tool,
        }));
    }
    for (tool, platforms) in quality {
        for (platform, entry) in platforms {
            if let Some(glibc) = entry.abi_floor.libc {
                needs.push(Need {
                    glibc,
                    platform,
                    tool: tool.clone(),
                });
            }
        }
    }
    Ok(needs)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Files;

    impl Source for Files {
        fn read(&self, path: &str) -> Result<String, SupportMatrixError> {
            Ok(match path {
                PINS_PATH => {
                    r#"{"floor": "2.35", "archives": {
                        "a": {"name": "lib", "platform": "linux_arm64", "tools": ["d", "erlang"], "url": ""},
                        "b": {"name": "static", "platform": "linux_arm64", "tools": ["gh"], "url": ""},
                        "c": {"name": "new", "platform": "linux_arm64", "tools": ["php"], "url": ""}
                    }}"#
                }
                MEASURED_PATH => r#"{"a": "2.35", "b": null}"#,
                QUALITY_PATH => {
                    r#"{"biome": {
                        "linux_x86_64": {"abi_floor": {"kernel": null, "libc": "2.30"}},
                        "macos_arm64": {"abi_floor": {"kernel": "11.0", "libc": null}}
                    }}"#
                }
                other => {
                    return Err(SupportMatrixError::NotInRunfiles {
                        path: other.to_owned(),
                    });
                }
            }
            .to_owned())
        }
    }

    #[test]
    fn joins_the_pins_with_what_they_need() {
        let needs = read_needs(&Files).expect("needs");
        let found: Vec<_> = needs
            .iter()
            .map(|need| {
                (
                    need.tool.as_str(),
                    need.platform.as_str(),
                    need.glibc.as_str(),
                )
            })
            .collect();
        assert_eq!(
            found,
            [
                ("d", "linux_arm64", "2.35"),
                ("erlang", "linux_arm64", "2.35"),
                ("biome", "linux_x86_64", "2.30"),
            ]
        );
    }

    #[test]
    fn versions_compare_by_number() {
        assert!(version("2.9") < version("2.28"));
        assert!(version("2.35") < version("2.35.1"));
    }
}
