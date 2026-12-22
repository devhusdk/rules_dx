use std::io::Write;
use std::path::Path;

use dx_error::DxError;
use dx_output::{NoticeEvent, OutputMode, notice_event};
use dx_setup::prune::apply::apply_plan;
use dx_setup::prune::live::collect_inventory_with_scan_from;

use dx_error::notice::NoticeCode;
use dx_exec_core::common::{emit_built, flush_out};

fn prune(workspace: &Path, proc_root: &Path, previous: Option<&str>) -> Result<(), DxError> {
    let inventory = collect_inventory_with_scan_from(workspace, proc_root, previous)
        .map_err(|error| DxError::infra(error.to_string()))?;
    let plan = inventory.plan();
    drop(
        apply_plan(workspace, &plan, inventory.claims)
            .map_err(|error| DxError::infra(error.to_string()))?,
    );
    Ok(())
}

pub(crate) fn prune_and_warn(
    workspace: &Path,
    proc_root: &Path,
    previous: Option<&str>,
    output: OutputMode,
    out: &mut dyn Write,
    err: &mut dyn Write,
) {
    let Err(message) = prune(workspace, proc_root, previous) else {
        return;
    };
    let message_2 = format!("could not prune old setups: {message}");
    if output == OutputMode::Json {
        let event = notice_event(&NoticeEvent::warning(NoticeCode::PruneFailed, &message_2));
        if emit_built(out, event).is_ok()
            && let Err(code) = flush_out(out)
        {
            tracing::info!(code, "cannot flush the warning event");
        }
    } else {
        dx_output::write_stderr(
            err,
            format_args!("dx: {}: {message_2}\n", NoticeCode::PruneFailed.name()),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::prune_and_warn;
    use dx_output::OutputMode;
    use dx_path::state;
    use dx_testing::cli::{event_kinds, json_events};

    #[test]
    fn a_failed_prune_warns_once_on_the_stream_of_the_mode() {
        let dir = dx_test_scratch::tempdir("dx-prune-");
        let setups = state::local_dir(dir.path()).join("setups");
        dx_testing::write(&setups, "in the way");
        let warn = |mode| {
            let (mut out, mut err) = (Vec::new(), Vec::new());
            prune_and_warn(
                dir.path(),
                &dir.path().join("no-such-proc"),
                None,
                mode,
                &mut out,
                &mut err,
            );
            (
                String::from_utf8(out).expect("stdout"),
                String::from_utf8(err).expect("stderr"),
            )
        };
        let named = |text: &str| {
            text.contains("could not prune old setups: ")
                && text.contains(&setups.display().to_string())
        };

        let (human_out, human_err) = warn(OutputMode::Text { quiet: false });
        assert_eq!(human_out, "");
        assert!(
            human_err.starts_with("dx: prune_failed: ") && named(&human_err),
            "{human_err}"
        );

        let (json_out, json_err) = warn(OutputMode::Json);
        assert_eq!(json_err, "");
        let events = json_events(&json_out);
        assert_eq!(event_kinds(&events), ["notice"]);
        assert_eq!(events[0]["code"], "prune_failed");
        assert_eq!(events[0]["severity"], "warning");
        assert!(
            events[0]["message"].as_str().is_some_and(named),
            "{json_out}"
        );
    }
}
