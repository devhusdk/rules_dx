#[cfg(test)]
mod tests {
    use dx_testing_action_replay::{
        Outputs, Surroundings, different, keep_pair, list, replay, run_each, same_output,
        short_base, staged_outputs, text,
    };
    use serde_json::Value;
    use std::env;
    use std::fs;
    use std::io::{self, Write as _};
    use std::path::{Path, PathBuf};
    use std::thread;

    type Compared = Result<[Outputs; 2], String>;

    const PARTS: usize = 4;

    // Why: Bazel links a repository file to the place the repository cache holds it, and a tool that resolves its own path can write that place into an output.
    fn replay_twice(action: &Value, manifest: &Value, root: &Path) -> Compared {
        let (linked, moved) = thread::scope(|scope| {
            let linked = scope.spawn(|| {
                replay(
                    action,
                    manifest,
                    &root.join("linked"),
                    &Surroundings::AsBuilt,
                )
            });
            let repositories = root.join("repositories");
            let moved = replay(
                action,
                manifest,
                &root.join("moved"),
                &Surroundings::MovedRepositories(&repositories),
            );
            (linked.join().unwrap(), moved)
        });
        Ok([linked?, moved?])
    }

    fn compared(action: &Value, manifest: &Value, root: &Path) -> Compared {
        if relocated(manifest) {
            return replay_twice(action, manifest, root);
        }
        let replayed = replay(action, manifest, root, &Surroundings::AsBuilt)?;
        Ok([staged_outputs(action, manifest)?, replayed])
    }

    fn relocated(manifest: &Value) -> bool {
        manifest["relocated"].as_bool().unwrap_or_default()
    }

    fn part_of(manifest: &Value, key: &str, part: usize) -> Vec<Value> {
        list(&manifest[key])
            .iter()
            .skip(part)
            .step_by(PARTS)
            .cloned()
            .collect()
    }

    fn replay_part(part: usize) {
        let key = dx_testing::rlocation_key(&env::var("DX_REPLAY_MANIFEST").unwrap());
        let manifest: Value =
            serde_json::from_slice(&fs::read(dx_testing::rlocation(&key).unwrap()).unwrap())
                .unwrap();
        assert!(
            !list(&manifest["actions"]).is_empty(),
            "the manifest holds no action to replay"
        );
        let skipped = part_of(&manifest, "skipped", part);
        for item in &skipped {
            writeln!(
                io::stdout(),
                "not replayed: {} {} {}: {}",
                text(&item["label"]),
                text(&item["mnemonic"]),
                text(&item["output"]),
                text(&item["reason"])
            )
            .unwrap();
        }
        let replay_scratch = dx_test_scratch::tempdir("replay");
        let base = short_base(replay_scratch.path(), part).unwrap();
        let actions = part_of(&manifest, "actions", part);
        let done = run_each(actions.len(), |job| {
            compared(
                &actions[job],
                &manifest,
                &base.path().join(job.to_string()),
            )
        });
        let kept = env::var_os("TEST_UNDECLARED_OUTPUTS_DIR").map(PathBuf::from);
        let mut problems = Vec::new();
        let expected = if relocated(&manifest) {
            "the output of the same action with its repositories elsewhere"
        } else {
            "the output Bazel wrote"
        };
        for (index, (action, result)) in actions.iter().zip(done).enumerate() {
            let name = format!("{} {}", text(&action["label"]), text(&action["mnemonic"]));
            let outputs = match result {
                Ok(outputs) => outputs,
                Err(err) => {
                    problems.push(format!("{name}: {err}"));
                    continue;
                }
            };
            for path in different(&outputs, same_output) {
                problems.push(format!("{name}: {path} differs from {expected}"));
                if let Some(dir) = &kept {
                    let number = index * PARTS + part;
                    keep_pair(
                        &dir.join(number.to_string()),
                        path,
                        ["expected", "replayed"],
                        &outputs,
                    )
                    .unwrap();
                }
            }
        }
        writeln!(
            io::stdout(),
            "replayed {} actions, {} not replayed",
            actions.len(),
            skipped.len()
        )
        .unwrap();
        assert!(problems.is_empty(), "{}", problems.join("\n"));
    }

    #[test]
    fn the_first_part_writes_the_bytes_bazel_wrote() {
        replay_part(0);
    }

    #[test]
    fn the_second_part_writes_the_bytes_bazel_wrote() {
        replay_part(1);
    }

    #[test]
    fn the_third_part_writes_the_bytes_bazel_wrote() {
        replay_part(2);
    }

    #[test]
    fn the_fourth_part_writes_the_bytes_bazel_wrote() {
        replay_part(3);
    }
}
