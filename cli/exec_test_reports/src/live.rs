use super::{
    Evidence, OutputMode, Path, REPORT_ARTIFACTS, Sources, TestOutcome, WorkflowVerb, Write,
    collect_lcov, collect_test_xml, emit_outcome, mark_superseded_attempts, summary_statuses,
};
use alloc::collections::BTreeSet;
use core::fmt::Write as _;
use core::mem;
use core::time::Duration;
use dx_bep::{
    BepError, Finished, OutputLocations, TestEventScan, complete_events, configured_test,
    finished_test,
};
use std::fs::File;
use std::io;
use std::io::{Seek as _, SeekFrom};
use std::time::Instant;

pub(crate) const PROGRESS_EVERY: Duration = Duration::from_secs(60);
const READ_EVERY: Duration = Duration::from_secs(1);
const LISTED_TESTS: usize = 20;

type OutcomeKey = (
    String,
    Option<String>,
    Option<u32>,
    Option<u32>,
    Option<u32>,
);

#[derive(Debug, Default)]
pub struct Streamed(BTreeSet<OutcomeKey>);

impl Streamed {
    pub(super) fn contains(&self, outcome: &TestOutcome) -> bool {
        self.0.contains(&outcome_key(outcome))
    }
}

#[derive(Debug)]
pub struct LiveTests<'input> {
    bep: &'input Path,
    // Bytes read past `offset` that do not yet form a whole event.
    buffer: Vec<u8>,
    closed: bool,
    failed: BTreeSet<String>,
    finished: BTreeSet<String>,
    flaky: BTreeSet<String>,
    number: u64,
    offset: u64,
    output: OutputMode,
    passed: BTreeSet<String>,
    progress_at: Instant,
    read_at: Option<Instant>,
    // None after a malformed test event: no more outcomes stream, as a
    // whole-stream scan would fail on that event too.
    scan: Option<TestEventScan>,
    started: Instant,
    streamed: Streamed,
    tests: BTreeSet<String>,
    unsent: BTreeSet<String>,
    verb: WorkflowVerb,
    workspace: &'input Path,
}

impl<'input> LiveTests<'input> {
    fn interrupted(&self, out: &mut dyn Write, err: &mut dyn Write, now: Instant) {
        dx_output::write_stderr(err, format_args!("{} (interrupted)\n", self.progress(now)));
        let running: Vec<&str> = self
            .tests
            .difference(&self.finished)
            .map(String::as_str)
            .collect();
        if !running.is_empty() {
            let mut line = running
                .iter()
                .take(LISTED_TESTS)
                .copied()
                .collect::<Vec<_>>()
                .join(", ");
            if running.len() > LISTED_TESTS {
                write!(line, " and {} more", running.len() - LISTED_TESTS).unwrap_or_default();
            }
            dx_output::write_stderr(
                err,
                format_args!("dx: {}: not finished: {line}\n", self.verb.name()),
            );
        }
        drop(out.flush());
        drop(err.flush());
    }

    #[must_use]
    #[inline]
    pub fn new(
        workspace: &'input Path,
        bep: &'input Path,
        verb: WorkflowVerb,
        output: OutputMode,
        now: Instant,
    ) -> Self {
        LiveTests {
            workspace,
            bep,
            verb,
            output,
            started: now,
            progress_at: now,
            read_at: None,
            buffer: Vec::new(),
            number: 0,
            offset: 0,
            scan: Some(TestEventScan::default()),
            tests: BTreeSet::new(),
            finished: BTreeSet::new(),
            failed: BTreeSet::new(),
            flaky: BTreeSet::new(),
            passed: BTreeSet::new(),
            unsent: BTreeSet::new(),
            streamed: Streamed::default(),
            closed: false,
        }
    }

    #[inline]
    pub fn poll(
        &mut self,
        out: &mut dyn Write,
        err: &mut dyn Write,
        now: Instant,
        interrupted: bool,
    ) {
        if self.closed {
            return;
        }
        if !interrupted
            && self
                .read_at
                .is_some_and(|at| now.duration_since(at) < READ_EVERY)
        {
            return;
        }
        self.read_at = Some(now);
        if let Err(error) = self.read() {
            self.closed = true;
            dx_output::write_stderr(
                err,
                format_args!(
                    "dx: {}: stopped streaming test results: {error}\n",
                    self.verb.name()
                ),
            );
            return;
        }
        if self.send(out, err).is_err() {
            self.closed = true;
            return;
        }
        if interrupted {
            self.closed = true;
            self.interrupted(out, err, now);
        } else if now.duration_since(self.progress_at) >= PROGRESS_EVERY {
            self.progress_at = now;
            dx_output::write_stderr(err, format_args!("{}\n", self.progress(now)));
        }
    }

    fn progress(&self, now: Instant) -> String {
        let total = self.tests.len().max(self.finished.len());
        format!(
            "dx: {}: {}/{total} tests finished, {} failed, {}",
            self.verb.name(),
            self.finished.len(),
            self.failed.len(),
            elapsed(now.duration_since(self.started))
        )
    }

    fn read(&mut self) -> Result<(), BepError> {
        let Ok(mut file) = File::open(self.bep) else {
            return Ok(());
        };
        if file
            .metadata()
            .is_ok_and(|meta| meta.len() < self.read_end())
        {
            self.buffer.clear();
            self.offset = 0;
            self.number = 0;
            self.scan = Some(TestEventScan::default());
            self.tests.clear();
            self.finished.clear();
            self.failed.clear();
            self.flaky.clear();
            self.passed.clear();
            self.unsent.clear();
        }
        if file.seek(SeekFrom::Start(self.read_end())).is_err()
            || io::Read::read_to_end(&mut file, &mut self.buffer).is_err()
        {
            return Ok(());
        }
        let offset = self.offset;
        let (events, scanned) = complete_events(&self.buffer, 0).map_err(|error| match error {
            BepError::BadFrameLength { offset: at } => BepError::BadFrameLength {
                offset: usize::try_from(offset)
                    .unwrap_or(usize::MAX)
                    .saturating_add(at),
            },
            other => other,
        })?;
        // Only the unscanned tail stays in memory; the events already seen
        // live on in `scan`.
        drop(self.buffer.drain(..scanned));
        self.offset = offset.saturating_add(u64::try_from(scanned).unwrap_or(u64::MAX));
        for event in events {
            if let Some(label) = configured_test(&event) {
                let _new_test = self.tests.insert(label.to_owned());
            }
            if let Some((label, finished)) = finished_test(&event) {
                let verdicts = match finished {
                    Finished::Failed => &mut self.failed,
                    Finished::Flaky => &mut self.flaky,
                    Finished::Passed => &mut self.passed,
                };
                let _new_verdict = verdicts.insert(label.to_owned());
                let _new_finish = self.finished.insert(label.to_owned());
                let _new_unsent = self.unsent.insert(label.to_owned());
            }
            self.number = self.number.saturating_add(1);
            if let Some(ref mut scan) = self.scan
                && scan.observe(event, self.number).is_err()
            {
                self.scan = None;
            }
        }
        Ok(())
    }

    fn read_end(&self) -> u64 {
        self.offset
            .saturating_add(u64::try_from(self.buffer.len()).unwrap_or(u64::MAX))
    }

    fn send(&mut self, out: &mut dyn Write, err: &mut dyn Write) -> Result<(), i32> {
        if self.unsent.is_empty() {
            return Ok(());
        }
        let unsent = mem::take(&mut self.unsent);
        let Some(Ok(mut events)) = self
            .scan
            .as_ref()
            .map(|scan| scan.events_for(&unsent, || Some(OutputLocations::new(self.workspace))))
        else {
            return Ok(());
        };
        events.ended = true;
        let summaries = summary_statuses(&events);
        let mut reported = if self.verb == WorkflowVerb::Coverage {
            collect_lcov(
                &events,
                &summaries,
                &REPORT_ARTIFACTS,
                Evidence::default(),
                Sources::default(),
            )
            .reported
        } else {
            collect_test_xml(
                &events,
                &summaries,
                &REPORT_ARTIFACTS,
                Evidence::default(),
                &mut io::sink(),
            )
            .reported
        };
        mark_superseded_attempts(&mut reported);
        for outcome in reported.iter().filter(|outcome| outcome.evidence_complete) {
            if self.streamed.0.insert(outcome_key(outcome)) {
                emit_outcome(self.output, out, err, outcome)?;
            }
        }
        out.flush()
            .map_err(|error| dx_process::stdout_io_code(&error))
    }

    #[must_use]
    #[inline]
    pub fn streamed(self) -> Streamed {
        self.streamed
    }

    #[inline]
    pub fn settle(&mut self) {
        drop(self.read());
    }

    #[must_use]
    #[inline]
    pub fn passed(&self) -> BTreeSet<String> {
        self.passed
            .iter()
            .filter(|label| !self.failed.contains(*label) && !self.flaky.contains(*label))
            .cloned()
            .collect()
    }
}

fn outcome_key(outcome: &TestOutcome) -> OutcomeKey {
    (
        outcome.target.clone(),
        outcome.configuration.clone(),
        outcome.run,
        outcome.shard,
        outcome.attempt,
    )
}

fn elapsed(duration: Duration) -> String {
    let seconds = duration.as_secs();
    format!("{}m{:02}s", seconds / 60, seconds % 60)
}
