use super::wiring::Wiring;
use dx_exec_core::common::Env;
use dx_exec_reports::lock_tools;
use dx_plan::args::GenerateRequest;

pub(super) fn run_targets(request: &GenerateRequest, env: &mut Env<'_>, wiring: &mut Wiring<'_>) {
    let targets = match dx_config::load(env.workspace) {
        Ok(config) => config.map_or_else(Vec::new, |config| config.generate.targets),
        Err(error) => {
            wiring.failed(env.err, format!("[generate] targets not run: {error}"));
            return;
        }
    };
    let head = lock_tools::keep_analysis_state(request.bazel_head());
    for target in targets {
        let mut argv = head.argv("run");
        argv.push(target.clone());
        match env.runner.run(&argv, env.workspace, &[]) {
            Ok(status) if status.code == Some(0i32) => wiring.wrote(),
            Ok(status) => wiring.failed(
                env.err,
                format!(
                    "[generate] target {target} exited {}",
                    lock_tools::exit_text(status.code)
                ),
            ),
            Err(error) => {
                wiring.failed(env.err, format!("[generate] target {target}: {error}"));
            }
        }
    }
}
