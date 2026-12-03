mod libc_wrapper {
    /// Wrapper around `libc::sched_getparam()` with `sched_priority = 0`.
    /// 
    /// ### Returns
    /// `Ok(priority)` or `Err(error_code)`.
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
    /// `Ok(())` or `Err(error_code)`.
    pub fn sched_setpriority(pid: libc::pid_t, priority: i32) -> Result<(), i32> {
        let param = libc::sched_param { sched_priority: priority };
        // SAFETY: `param` is a valid sched_param.
        let ret = unsafe { libc::sched_setscheduler(pid, libc::SCHED_FIFO, &param) };
        if ret < 0 { return Err(ret); }

        Ok(())
    }

    /// Wrapper around `libc::sched_setaffinity()`. Basically, lets you pin thread `pid` to CPU `cpu`. At least
    /// on Linux, `cpu` is a virtual thing and it is up to the OS to map that to an actual HW core (but we don't care
    /// about the specifics of that).
    /// 
    /// ### Returns
    /// `Ok(())` or `Err(error_code)`.
    pub fn sched_setaffinity_one(pid: libc::pid_t, cpu: usize) -> Result<(), i32> {
        // SAFETY: cpu_set_t is correctly sized for the writing CPU_SET will do.
        let ret = unsafe {
            let mut set: libc::cpu_set_t = std::mem::zeroed();
            libc::CPU_SET(cpu, &mut set);
            libc::sched_setaffinity(pid, size_of::<libc::cpu_set_t>(), &set)
        };
        if ret < 0 { return Err(ret); }
        Ok(())
    }

    /// Wrapper around `libc::clock_gettime()`. Lets you get the time associated with `clock`.
    /// 
    /// ### Returns
    /// `Ok(duration)` or `Err(error_code)`.
    pub fn clock_gettime(clock: libc::clockid_t) -> Result<core::time::Duration, i32> {
        let mut timespec = libc::timespec { tv_sec: 0, tv_nsec: 0 };
        // SAFETY: `timespec` is valid and writable.
        let ret = unsafe { libc::clock_gettime(clock, &mut timespec) };
        if ret < 0 { return Err(ret); }
        Ok(core::time::Duration::new(timespec.tv_sec as u64, timespec.tv_nsec as u32))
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

    /// Pins this thread to CPU `cpu`.
    pub fn pin_to_cpu(&self, cpu: usize) -> Result<(), std::io::Error> {
        libc_wrapper::sched_setaffinity_one(self.tid, cpu).map_err(|_| std::io::Error::last_os_error())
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
}

impl PartialEq for Thread {
    fn eq(&self, other: &Self) -> bool {
        self.tid == other.tid
    }
}
impl Eq for Thread {}

/// API for helpers that act on whatever the calling thread is.
pub struct CallingThread;
impl CallingThread {
    /// Blocks the calling thread.
    pub fn sleep() {
        std::thread::park()
    }

    pub fn set_priority(priority: i32) -> Result<(), std::io::Error> {
        Thread::from_calling().set_priority(priority)
    }

    /// Gets the active CPU time consumed by the calling thread.
    pub fn get_cpu_time() -> Result<std::time::Duration, std::io::Error> {
        match libc_wrapper::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID) {
            Ok(duration) => Ok(duration),
            Err(_) => { return Err(std::io::Error::last_os_error()); }
        }
    }

    /// Spins the current thread until it has use `amount` of CPU time. Any time spent pre-empted does not count.
    pub fn burn_cpu(amount: std::time::Duration) -> Result<(), std::io::Error> {
        let start = CallingThread::get_cpu_time()?;
        while (CallingThread::get_cpu_time()? - start) < amount {
            std::hint::spin_loop();
        }

        Ok(())
    }
}