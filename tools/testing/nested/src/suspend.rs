use crate::signal;

#[derive(Debug)]
pub struct Suspended {
    held: bool,
    pid: u32,
}

impl Suspended {
    #[inline]
    pub fn resume(&mut self) -> bool {
        let done = self.held && signal::resume(self.pid);
        self.held = false;
        done
    }
}

impl Drop for Suspended {
    #[inline]
    fn drop(&mut self) {
        let _resumed = self.resume();
    }
}

#[inline]
pub fn suspend(pid: u32) -> Result<Suspended, String> {
    if signal::suspend(pid) {
        Ok(Suspended { held: true, pid })
    } else {
        Err(format!("cannot suspend process {pid}"))
    }
}
