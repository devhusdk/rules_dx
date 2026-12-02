use std::collections::BTreeMap;
use std::io::Read;

fn package(label: &str) -> Option<&str> {
    let path = label.trim().strip_prefix("//")?;
    Some(path.split_once(':').map_or(path, |(package, _)| package))
}

fn child<'a>(prefix: &str, package: &'a str) -> Option<&'a str> {
    let rest = if prefix.is_empty() {
        package
    } else {
        package.strip_prefix(prefix)?.strip_prefix('/')?
    };
    let name = rest.split('/').next().unwrap_or_default();
    (!name.is_empty()).then(|| package.get(..package.len() - rest.len() + name.len()))?
}

fn pattern(prefix: &str, own_package: bool) -> String {
    match (prefix, own_package) {
        ("", _) => "//:*".to_owned(),
        (prefix, true) => format!("//{prefix}:*"),
        (prefix, false) => format!("//{prefix}/..."),
    }
}

fn groups<'a>(prefix: &str, packages: &[&'a str], limit: usize, out: &mut Vec<(String, usize)>) {
    let mut children: BTreeMap<&'a str, Vec<&'a str>> = BTreeMap::new();
    let mut own = 0;
    for package in packages {
        match child(prefix, package) {
            Some(name) => children.entry(name).or_default().push(package),
            None => own += 1,
        }
    }
    if own > 0 {
        out.push((pattern(prefix, true), own));
    }
    for (name, members) in children {
        if members.len() > limit {
            groups(name, &members, limit, out);
        } else {
            out.push((pattern(name, false), members.len()));
        }
    }
}

pub fn shards(count: usize, labels: &str) -> Vec<Vec<String>> {
    let packages: Vec<&str> = labels.lines().filter_map(package).collect();
    let count = count.max(1);
    let mut sized = Vec::new();
    groups(
        "",
        &packages,
        packages.len().div_ceil(count).max(1),
        &mut sized,
    );
    sized.sort_by(|left, right| right.1.cmp(&left.1).then_with(|| left.0.cmp(&right.0)));
    let mut bins: Vec<(usize, Vec<String>)> = vec![(0, Vec::new()); count];
    for (pattern, size) in sized {
        if let Some(bin) = bins.iter_mut().min_by_key(|bin| bin.0) {
            bin.0 += size;
            bin.1.push(pattern);
        }
    }
    bins.into_iter()
        .map(|(_, mut patterns)| {
            patterns.sort();
            patterns
        })
        .filter(|patterns| !patterns.is_empty())
        .collect()
}

pub fn print(args: &[String]) -> Result<(), String> {
    let usage = || "usage: producers_bin --coverage-shards COUNT < test labels".to_owned();
    let [count] = args else {
        return Err(usage());
    };
    let count: usize = count
        .parse()
        .map_err(|error| format!("{}: {error}", usage()))?;
    let mut labels = String::new();
    std::io::stdin()
        .read_to_string(&mut labels)
        .map_err(|error| error.to_string())?;
    let shards: Vec<serde_json::Value> = shards(count, &labels)
        .into_iter()
        .enumerate()
        .map(|(index, patterns)| {
            serde_json::json!({"shard": index + 1, "patterns": patterns.join(" ")})
        })
        .collect();
    if shards.is_empty() {
        return Err("no test labels on stdin".to_owned());
    }
    println!("{}", serde_json::Value::Array(shards));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::shards;

    #[test]
    fn tests_group_by_top_level_package() {
        let labels = "//cli/process:a_test\n//cli/plan:b_test\n//:root_test\n//cc:c_test\n";
        assert_eq!(
            shards(1, labels),
            vec![vec!["//:*", "//cc/...", "//cli/..."]]
        );
    }

    #[test]
    fn the_largest_groups_spread_across_shards() {
        let labels = "//a:1\n//a:2\n//a:3\n//b:1\n//b:2\n//c:1\n//d:1\n";
        assert_eq!(
            shards(2, labels),
            vec![vec!["//a/...", "//d/..."], vec!["//b/...", "//c/..."]]
        );
    }

    #[test]
    fn a_tree_larger_than_a_share_splits_into_subtrees() {
        let labels = "//big:t\n//big/x:1\n//big/x:2\n//big/x/y:3\n//big/z:4\n//s:1\n";
        assert_eq!(
            shards(2, labels),
            vec![
                vec!["//big/x/..."],
                vec!["//big/z/...", "//big:*", "//s/..."]
            ]
        );
    }

    fn matches(pattern: &str, label: &str) -> bool {
        let package = super::package(label).unwrap_or_default();
        match (pattern.strip_suffix(":*"), pattern.strip_suffix("/...")) {
            (Some(own), _) => own.strip_prefix("//") == Some(package),
            (_, Some(tree)) => {
                let tree = tree.strip_prefix("//").unwrap_or_default();
                package == tree || package.starts_with(&format!("{tree}/"))
            }
            _ => false,
        }
    }

    #[test]
    fn every_test_lands_in_exactly_one_shard() {
        let labels: Vec<String> = (0..60)
            .map(|index| match index % 5 {
                0 => format!("//:t{index}"),
                1 => format!("//p{}:t{index}", index % 3),
                2 => format!("//p{}/x:t{index}", index % 3),
                3 => format!("//p0/x/y{}:t{index}", index % 4),
                _ => format!("//q{}/z:t{index}", index % 7),
            })
            .collect();
        for count in [1, 3, 6, 20] {
            let patterns: Vec<String> = shards(count, &labels.join("\n"))
                .into_iter()
                .flatten()
                .collect();
            for label in &labels {
                let owners: Vec<&String> = patterns
                    .iter()
                    .filter(|pattern| matches(pattern, label))
                    .collect();
                assert_eq!(owners.len(), 1, "{count} shards, {label}: {owners:?}");
            }
        }
    }

    #[test]
    fn spare_shards_are_dropped_and_noise_is_ignored() {
        assert_eq!(
            shards(5, "//a:t\n\nLoading: 3 packages\n"),
            vec![vec!["//a/..."]]
        );
        assert!(shards(3, "").is_empty());
    }
}
