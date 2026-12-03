mod libc_wrapper {
    /// Wrapper around `libc::sched_getparam()` with `sched_priority = 0`.
    /// 
    /// ### Returns
    /// `Ok(priority)` or `Err(errno)`.
    pub fn sched_getpriority(pid: libc::pid_t) -> Result<i32, i32> {
        let mut param = libc::sched_param { sched_priority: 0 };
        // SAFETY: `param` is a valid and writable sched_param.
        let ret = unsafe { libc::sched_getparam(pid, &mut param) };
        if ret < 0 { return Err(ret); }

        Ok(param.sched_priority)
    }

    /// Wrapper around `libc::sched_setscheduler()` with `sched_priority = priority`.
    /// 
    /// ### Returns
    /// `Ok(())` or `Err(errno)`.
    pub fn sched_setpriority(pid: libc::pid_t, priority: i32) -> Result<(), i32> {
        let param = libc::sched_param { sched_priority: priority };
        // SAFETY: `param` is a valid sched_param.
        let ret = unsafe { libc::sched_setscheduler(pid, libc::SCHED_FIFO, &param) };
        if ret < 0 { return Err(ret); }

        Ok(())
    }
}

#[derive(Clone, Debug)]
pub struct Thread {
    tid: libc::pid_t,
    handle: std::thread::Thread,
}
impl Thread {
    /// Creates a new [`Thread`] based on whatever the current calling thread is.
    pub fn from_calling() -> Self {
        Self { 
            // SAFETY: gettid has no preconditions
            tid: unsafe { libc::gettid() },
            handle: std::thread::current(),
        }
    }

    pub fn get_priority(&self) -> Result<i32, std::io::Error> {
        match libc_wrapper::sched_getpriority(self.tid) {
            Ok(priority) => Ok(priority),
            Err(_) => Err(std::io::Error::last_os_error())
        }
    }

    pub fn set_priority(&self, priority: i32) -> Result<(), std::io::Error> {
        match libc_wrapper::sched_setpriority(self.tid, priority) {
            Ok(()) => Ok(()),
            Err(_) => Err(std::io::Error::last_os_error()),
        }
    }

    pub fn wake(&self) {
        self.handle.unpark();
    }

    /// Blocks the calling thread.
    pub fn sleep() {
        std::thread::park()
    }
}

impl PartialEq for Thread {
    fn eq(&self, other: &Self) -> bool {
        self.tid == other.tid
    }
}
impl Eq for Thread {}