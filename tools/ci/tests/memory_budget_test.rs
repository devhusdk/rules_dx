#[cfg(test)]
mod tests {
    use dx_testing::CommandExt as _;
    use std::fs;
    use std::process::Command;

    const RESERVE_MB: u64 = 1536;

    struct Host {
        arch: &'static str,
        heap_mb: u64,
        os: &'static str,
        spawn_mb: u64,
        total_kb: u64,
        worker_mb: Option<u64>,
    }

    const HOSTS: [Host; 7] = [
        Host {
            os: "Linux",
            arch: "X64",
            total_kb: 16_373_760,
            spawn_mb: 5276,
            heap_mb: 5996,
            worker_mb: None,
        },
        Host {
            os: "Linux",
            arch: "ARM64",
            total_kb: 16_373_760,
            spawn_mb: 5276,
            heap_mb: 5996,
            worker_mb: None,
        },
        Host {
            os: "Linux",
            arch: "X64",
            total_kb: 8_388_608,
            spawn_mb: 2703,
            heap_mb: 3072,
            worker_mb: Some(881),
        },
        Host {
            os: "Linux",
            arch: "X64",
            total_kb: 16_373_760,
            spawn_mb: 5276,
            heap_mb: 5996,
            worker_mb: Some(3182),
        },
        Host {
            os: "Windows",
            arch: "X64",
            total_kb: 16_776_192,
            spawn_mb: 5406,
            heap_mb: 9441,
            worker_mb: None,
        },
        Host {
            os: "macOS",
            arch: "X64",
            total_kb: 14_680_064,
            spawn_mb: 3584,
            heap_mb: 9216,
            worker_mb: None,
        },
        Host {
            os: "macOS",
            arch: "ARM64",
            total_kb: 7_340_032,
            spawn_mb: 1433,
            heap_mb: 4096,
            worker_mb: None,
        },
    ];

    fn run(host: &Host) -> (String, String) {
        let scratch = dx_test_scratch::tempdir("memory_budget");
        let work = scratch.path();
        let bin = work.join("bin");
        fs::create_dir_all(&bin).expect("bin dir");
        dx_testing::executable_script(
            &bin.join("sysctl"),
            &format!(
                "#!/bin/sh\n[ \"$*\" = '-n hw.memsize' ] && echo {}\n",
                host.total_kb * 1024
            ),
        );
        let meminfo = work.join("meminfo");
        fs::write(
            &meminfo,
            format!(
                "MemTotal:       {} kB\nMemFree:          524288 kB\n",
                host.total_kb
            ),
        )
        .expect("meminfo");
        let rc = work.join("user.bazelrc");
        let env_file = work.join("github_env");
        fs::write(&rc, "common --color=yes\n").expect("rc");
        fs::write(&env_file, "").expect("env file");
        let done = Command::new("bash")
            .arg(dx_testing::env_file("DX_MEMORY_BUDGET_SH"))
            .current_dir(work)
            .env_clear()
            .env("PATH", dx_testing::path_with_system_tools(&bin))
            .env("RUNNER_OS", host.os)
            .env("RUNNER_ARCH", host.arch)
            .env("DX_CAP_WORKERS", host.worker_mb.is_some().to_string())
            .env("DX_MEMINFO", &meminfo)
            .env("GITHUB_ENV", &env_file)
            .run_output()
            .expect("run script");
        dx_testing::assert_success(&done);
        (
            fs::read_to_string(&rc).expect("rc"),
            fs::read_to_string(&env_file).expect("env file"),
        )
    }

    #[test]
    fn the_server_heap_workers_and_local_actions_fit_in_runner_memory_with_room_to_spare() {
        for host in HOSTS {
            let label = format!("{} {}", host.os, host.arch);
            let (rc, env) = run(&host);
            let small_mac = host.os == "macOS" && host.arch == "ARM64";
            let mut lines = vec!["common --color=yes".to_owned()];
            if small_mac {
                lines.extend(
                    [
                        "common --notrack_incremental_state",
                        "common --nokeep_state_after_build",
                        "cquery --track_incremental_state",
                        "aquery --track_incremental_state",
                    ]
                    .map(str::to_owned),
                );
            }
            if host.os == "Linux" {
                lines.push("startup --host_jvm_args=-XX:+UseParallelGC".to_owned());
            }
            if let Some(worker_mb) = host.worker_mb {
                lines.push(format!(
                    "build --experimental_total_worker_memory_limit_mb={worker_mb}"
                ));
            }
            lines.push(format!("common --local_resources=memory={}", host.spawn_mb));
            assert_eq!(rc.lines().collect::<Vec<_>>(), lines, "{label}");
            assert_eq!(env, format!("DX_BAZEL_HEAP={}m\n", host.heap_mb), "{label}");
            assert!(
                host.heap_mb + host.spawn_mb + host.worker_mb.unwrap_or(0) + RESERVE_MB
                    <= host.total_kb >> 10,
                "{label} overcommits"
            );
        }
    }
}
