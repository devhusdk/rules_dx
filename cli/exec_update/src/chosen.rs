use dx_adopt::SourceTree;
use dx_adopt::dependency_sets::{self, Registry, ResolvedTarget, split_selectors};
use dx_audit::DEFAULT_SCOPE;
use dx_error::notice::NoticeCode;
use dx_exec_audit::{lock_lines, scope_gaps};
use dx_exec_core::common::{check_stdout_write, emit_built};
use dx_exec_core::failure::Failure;
use dx_exec_core::lock_scope::lock_scope;
use dx_output::{NoticeEvent, OutputMode, notice_event};
use dx_plan::args::Invocation;
use dx_plan::resolve::QueryRunner;
use std::io::Write;

#[derive(Debug, Default)]
pub(crate) struct Chosen {
    pub gaps: Option<String>,
    pub lock_lines: Vec<String>,
    pub targets: Vec<ResolvedTarget>,
}

impl Chosen {
    pub(crate) fn unchecked(message: String) -> Self {
        Self {
            gaps: Some(message),
            ..Self::default()
        }
    }

    pub(crate) fn emit_gaps(&self, output: OutputMode, out: &mut dyn Write) -> Result<(), i32> {
        let Some(ref gaps) = self.gaps else {
            return Ok(());
        };
        if output == OutputMode::Json {
            let notice = NoticeEvent::info(NoticeCode::UpdateUnchecked, gaps.clone());
            return emit_built(out, notice_event(&notice));
        }
        check_stdout_write(writeln!(out, "{gaps}"))
    }
}

pub(crate) fn choose(
    invocation: &Invocation,
    tree: &SourceTree,
    query_runner: &dyn QueryRunner,
    registry: &Registry,
    selectors: &[String],
) -> Result<Chosen, Failure> {
    let everything = [DEFAULT_SCOPE.to_owned()];
    let asked = if selectors.is_empty() {
        &everything
    } else {
        selectors
    };
    let split =
        split_selectors(registry, asked).map_err(|error| Failure::dependency_sets(&error))?;
    let scope = lock_scope(
        tree,
        query_runner,
        &invocation.bazel_startup_options,
        registry,
        split,
    )
    .map_err(|error| Failure::lock_scope(&error))?;
    Ok(Chosen {
        gaps: scope_gaps(&scope),
        lock_lines: lock_lines(&scope),
        targets: scope.selected,
    })
}

pub(crate) fn choose_beside_builtins(
    invocation: &Invocation,
    tree: &SourceTree,
    query_runner: &dyn QueryRunner,
    selectors: &[String],
) -> Result<Chosen, Failure> {
    if !invocation.targets.is_empty() && selectors.is_empty() {
        return Ok(Chosen::default());
    }
    match dependency_sets::load(tree.root()) {
        Ok(Some(registry)) => choose(invocation, tree, query_runner, &registry, selectors),
        Ok(None) if selectors.is_empty() => Ok(Chosen::default()),
        Ok(None) => Err(crate::update::no_sets(tree)),
        Err(error) => Err(Failure::dependency_sets(&error)),
    }
}
