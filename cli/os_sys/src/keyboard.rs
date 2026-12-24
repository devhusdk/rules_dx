#[cfg(unix)]
use rustix::termios;
use std::io;
#[cfg(unix)]
use std::os::fd::AsFd as AsInput;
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
