//! Selects presubmit targets and flags for the host platform.

/// Presubmit platform names that run on a host with this OS and architecture.
#[must_use]
#[inline]
pub fn platforms_for(os: &str, arch: &str) -> &'static [&'static str] {
    match (os, arch) {
        ("linux", "x86_64") => &["debian11", "ubuntu2204"],
        ("linux", "aarch64") => &["ubuntu2204_arm64"],
        ("macos", "aarch64") => &["macos_arm64"],
        ("macos", "x86_64") => &["macos"],
        ("windows", _) => &["windows"],
        _ => &[],
    }
}

/// Presubmit platform names that run on this host.
#[must_use]
#[inline]
pub fn host_platforms() -> &'static [&'static str] {
    platforms_for(std::env::consts::OS, std::env::consts::ARCH)
}

/// Presubmit run, test and build targets for the host.
#[must_use]
#[inline]
pub fn host_targets(presubmit: &str, host: &[&str]) -> Vec<(String, String)> {
    let parsed = parse_tasks(presubmit);
    let mut pairs: Vec<(String, String)> = Vec::new();
    for task in selected(&parsed, host) {
        for (list, verb) in [
            ("run_targets", "run"),
            ("test_targets", "test"),
            ("build_targets", "build"),
        ] {
            for (name, items) in &task.lists {
                if name != list {
                    continue;
                }
                for item in items {
                    let pair = (verb.to_owned(), item.clone());
                    if !pairs.contains(&pair) {
                        pairs.push(pair);
                    }
                }
            }
        }
    }
    pairs
}

/// Presubmit run flags for the host.
#[must_use]
#[inline]
pub fn host_run_flags(presubmit: &str, host: &[&str]) -> Vec<String> {
    let parsed = parse_tasks(presubmit);
    let mut flags: Vec<String> = Vec::new();
    for task in selected(&parsed, host) {
        for (name, items) in &task.lists {
            if name == "run_flags" {
                flags.extend(items.iter().cloned());
            }
        }
    }
    flags
}

/// Presubmit build flags for the host builds of one target.
#[must_use]
#[inline]
pub fn host_build_flags(presubmit: &str, host: &[&str], target: &str) -> Vec<String> {
    let parsed = parse_tasks(presubmit);
    let mut flags: Vec<String> = Vec::new();
    for task in selected(&parsed, host) {
        let builds = task.lists.iter().any(|(name, items)| {
            name == "build_targets" && items.iter().any(|item| item == target)
        });
        if !builds {
            continue;
        }
        for (name, items) in &task.lists {
            if name == "build_flags" {
                for item in items {
                    if !flags.contains(item) {
                        flags.push(item.clone());
                    }
                }
            }
        }
    }
    flags
}

struct Task {
    lists: Vec<(String, Vec<String>)>,
    platform: String,
}

fn parse_tasks(presubmit: &str) -> Vec<Task> {
    let mut parsed: Vec<Task> = Vec::new();
    let mut in_tasks = false;
    let mut key = String::new();
    for line in presubmit.lines() {
        let trimmed = line.trim();
        let indent = line.len().saturating_sub(line.trim_start().len());
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if indent == 2usize {
            in_tasks = trimmed == "tasks:";
            continue;
        }
        if !in_tasks {
            continue;
        }
        if indent == 4usize {
            parsed.push(Task {
                lists: Vec::new(),
                platform: String::new(),
            });
            continue;
        }
        if let Some(task) = parsed.last_mut() {
            apply_line(task, &mut key, trimmed);
        }
    }
    parsed
}

fn apply_line(task: &mut Task, key: &mut String, trimmed: &str) {
    if let Some(item) = trimmed.strip_prefix("- ") {
        if let Some(&mut (_, ref mut items)) = task
            .lists
            .iter_mut()
            .find(|&&mut (ref name, _)| name == key)
        {
            items.push(item.trim_matches('"').to_owned());
        }
        return;
    }
    if let Some(value) = trimmed.strip_prefix("platform:") {
        value.trim().clone_into(&mut task.platform);
        return;
    }
    if let Some(name) = trimmed.strip_suffix(':') {
        name.clone_into(key);
        task.lists.push((key.clone(), Vec::new()));
    }
}

fn selected<'task>(tasks: &'task [Task], host: &'task [&str]) -> impl Iterator<Item = &'task Task> {
    tasks.iter().filter(move |task| {
        task.platform == "${{ platform }}" || host.contains(&task.platform.as_str())
    })
}
