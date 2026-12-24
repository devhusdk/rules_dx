#[cfg(unix)]
use rustix::termios;
use std::io;
#[cfg(unix)]
use std::os::fd::{AsFd as AsInput, BorrowedFd};
#[cfg(windows)]
use std::os::windows::io::{AsHandle as AsInput, AsRawHandle as _};
#[cfg(windows)]
use windows_sys::Win32::System::Console::{FlushConsoleInputBuffer, GetConsoleMode};

#[cfg(unix)]
#[inline]
pub fn is_keyboard<Input>(input: Input) -> bool
where
    Input: AsInput,
{
    termios::isatty(input)
}

// Why: a mintty window without ConPTY hands dx a pipe, which is_terminal accepts by its name but no console call can read keys from.
#[cfg(windows)]
#[inline]
pub fn is_keyboard<Input>(input: Input) -> bool
where
    Input: AsInput,
{
    let mut mode = 0u32;
    // SAFETY: the handle is borrowed open for the call and mode is a valid place for one u32.
    unsafe { GetConsoleMode(input.as_handle().as_raw_handle(), &raw mut mode) != 0i32 }
}

#[cfg(unix)]
#[inline]
pub fn discard_typed<Input>(input: Input) -> io::Result<()>
where
    Input: AsInput,
{
    termios::tcflush(input, termios::QueueSelector::IFlush)?;
    Ok(())
}

#[cfg(windows)]
#[inline]
pub fn discard_typed<Input>(input: Input) -> io::Result<()>
where
    Input: AsInput,
{
    // SAFETY: the handle is borrowed open for the call, which takes no other argument.
    if unsafe { FlushConsoleInputBuffer(input.as_handle().as_raw_handle()) } == 0i32 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(unix)]
#[derive(Debug)]
pub struct Raw<'input> {
    input: BorrowedFd<'input>,
    original: termios::Termios,
}

#[cfg(unix)]
impl<'input> Raw<'input> {
    #[inline]
    pub fn new(input: BorrowedFd<'input>) -> io::Result<Self> {
        let original = termios::tcgetattr(input)?;
        let mut raw = original.clone();
        raw.make_raw();
        raw.output_modes = original.output_modes;
        termios::tcsetattr(input, termios::OptionalActions::Drain, &raw)?;
        Ok(Self { input, original })
    }
}

#[cfg(unix)]
impl Drop for Raw<'_> {
    #[inline]
    fn drop(&mut self) {
        let _restored =
            termios::tcsetattr(self.input, termios::OptionalActions::Drain, &self.original);
    }
}
