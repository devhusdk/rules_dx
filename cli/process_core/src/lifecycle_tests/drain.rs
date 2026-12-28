use crate::lifecycle::{Drain, await_drained, collect, drain_pipe};
use alloc::sync::Arc;
use std::io;
use std::sync::mpsc;
use std::time::Instant;

struct FlakyPipe {
    reads: u8,
}

impl io::Read for FlakyPipe {
    fn by_ref(&mut self) -> &mut Self
    where
        Self: Sized,
    {
        self
    }

    fn bytes(self) -> io::Bytes<Self>
    where
        Self: Sized,
    {
        panic!("the flaky pipe is read through `read` only")
    }

    fn chain<R>(self, _next: R) -> io::Chain<Self, R>
    where
        R: io::Read,
        Self: Sized,
    {
        panic!("the flaky pipe is read through `read` only")
    }

    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.reads = self.reads.saturating_add(1);
        match self.reads {
            1 => Err(io::ErrorKind::Interrupted.into()),
            2 => {
                buf[..2].copy_from_slice(b"ok");
                Ok(2)
            }
            _ => Err(io::ErrorKind::BrokenPipe.into()),
        }
    }

    fn read_exact(&mut self, buf: &mut [u8]) -> io::Result<()> {
        let count = self.read(buf)?;
        if count == buf.len() {
            Ok(())
        } else {
            Err(io::ErrorKind::UnexpectedEof.into())
        }
    }

    fn read_to_end(&mut self, buf: &mut Vec<u8>) -> io::Result<usize> {
        let mut chunk = [0u8; 16];
        let count = self.read(&mut chunk)?;
        buf.extend(chunk.iter().take(count));
        Ok(count)
    }

    fn read_to_string(&mut self, buf: &mut String) -> io::Result<usize> {
        let mut bytes = Vec::new();
        let count = self.read_to_end(&mut bytes)?;
        buf.push_str(&String::from_utf8(bytes).map_err(io::Error::other)?);
        Ok(count)
    }

    fn read_vectored(&mut self, bufs: &mut [io::IoSliceMut<'_>]) -> io::Result<usize> {
        bufs.iter_mut()
            .find(|buf| !buf.is_empty())
            .map_or(Ok(0), |buf| self.read(buf))
    }

    fn take(self, _limit: u64) -> io::Take<Self>
    where
        Self: Sized,
    {
        panic!("the flaky pipe is read through `read` only")
    }
}

#[test]
fn waiting_drops_the_finished_pipes_and_keeps_the_open_ones() {
    let (finished, finished_rx) = mpsc::channel();
    let (_open, open_rx) = mpsc::channel();
    finished.send(()).expect("receiver");
    let mut pending = vec![finished_rx, open_rx];
    await_drained(&mut pending, Instant::now());
    assert_eq!(pending.len(), 1);
}

#[test]
fn a_missing_pipe_drains_to_nothing() {
    let rx = drain_pipe(None::<io::Empty>, 16, Arc::default());
    assert!(matches!(
        collect(&rx, Instant::now() + dx_test_wait::time_left()),
        Drain::Ready(buf) if buf.is_empty()
    ));
}

#[test]
fn a_drain_retries_interrupts_and_keeps_what_it_read_after_an_error() {
    let rx = drain_pipe(Some(FlakyPipe { reads: 0 }), 16, Arc::default());
    assert!(matches!(
        collect(&rx, Instant::now() + dx_test_wait::time_left()),
        Drain::Ready(buf) if buf == b"ok"
    ));
}

#[test]
fn a_pipe_still_open_at_the_deadline_keeps_what_was_read() {
    let (open, rx) = mpsc::channel();
    open.send(b"so far".to_vec()).expect("receiver");
    assert!(matches!(
        collect(&rx, Instant::now()),
        Drain::Late(buf) if buf == b"so far"
    ));
}
