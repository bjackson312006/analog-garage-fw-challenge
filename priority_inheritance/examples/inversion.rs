//! Priority inversion, with and without priority inheritance.
//!
//! Three SCHED_FIFO threads share CPU 0:
//!
//!   L (priority 10) takes the lock and does 100 ms of work while holding it.
//!   H (priority 30) arrives and blocks on the same lock.
//!   M (priority 20) arrives and does 300 ms of CPU work. It never touches the lock.
//!
//! With `std::sync::Mutex`, M outranks L, so L cannot finish and release the lock:
//! H, the most important thread, waits for M, which it outranks. That is priority inversion.
//!
//! With `priority_inheritance::Mutex`, H's arrival raises L to priority 30. L finishes
//! ahead of M and hands the lock to H, and M runs afterwards.
//!
//! Needs permission to use real-time priorities:
//!
//!     cargo build --example inversion
//!     sudo ./target/debug/examples/inversion

use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant};

const LOW: i32 = 10;
const MEDIUM: i32 = 20;
const HIGH: i32 = 30;

/// The CPU that L, M and H all share. Inversion only happens when they compete for one CPU.
const SHARED_CPU: usize = 0;

const L_WORK: Duration = Duration::from_millis(100);
const H_WORK: Duration = Duration::from_millis(5);
const M_WORK: Duration = Duration::from_millis(300);

// ---------------------------------------------------------------------------------------------
// The two locks being compared.
// ---------------------------------------------------------------------------------------------

trait DemoLock: Sync {
    const NAME: &'static str;
    fn with_lock(&self, critical_section: impl FnOnce());
}

impl DemoLock for std::sync::Mutex<()> {
    const NAME: &'static str = "std::sync::Mutex (no priority inheritance)";
    fn with_lock(&self, critical_section: impl FnOnce()) {
        let _guard = self.lock().unwrap();
        critical_section();
    }
}

impl DemoLock for priority_inheritance::Mutex<()> {
    const NAME: &'static str = "priority_inheritance::Mutex";
    fn with_lock(&self, critical_section: impl FnOnce()) {
        let _guard = self.lock().expect("priority_inheritance::Mutex::lock failed");
        critical_section();
    }
}

// ---------------------------------------------------------------------------------------------
// The scenario.
// ---------------------------------------------------------------------------------------------

/// Time of each event, in nanoseconds since the run started (0 = has not happened).
/// Plain atomics rather than println!: stdout has its own lock, which the threads would
/// share and which would add a second, unrelated source of blocking.
#[derive(Default)]
struct Timeline {
    l_locked: AtomicU64,
    h_requests: AtomicU64,
    m_starts: AtomicU64,
    l_unlocks: AtomicU64,
    h_acquired: AtomicU64,
    m_done: AtomicU64,
}

fn run<M: DemoLock>(lock: &M) {
    let start = Instant::now();
    let now = || start.elapsed().as_nanos() as u64;
    let t = Timeline::default();
    let l_holds_lock = AtomicBool::new(false);
    let l_tid = AtomicI32::new(0);

    let l_priority_while_h_waits = thread::scope(|s| {
        s.spawn(|| {
            become_realtime(LOW);
            l_tid.store(gettid(), Ordering::SeqCst);
            lock.with_lock(|| {
                t.l_locked.store(now(), Ordering::SeqCst);
                l_holds_lock.store(true, Ordering::SeqCst);
                burn_cpu(L_WORK);
                t.l_unlocks.store(now(), Ordering::SeqCst);
            });
        });

        while !l_holds_lock.load(Ordering::SeqCst) {
            thread::sleep(Duration::from_millis(1));
        }

        s.spawn(|| {
            become_realtime(HIGH);
            t.h_requests.store(now(), Ordering::SeqCst);
            lock.with_lock(|| {
                t.h_acquired.store(now(), Ordering::SeqCst);
                burn_cpu(H_WORK);
            });
        });

        // H preempts L and blocks on the lock almost at once; give it ample time to get there.
        thread::sleep(Duration::from_millis(20));
        let l_priority = priority_of(l_tid.load(Ordering::SeqCst));

        s.spawn(|| {
            become_realtime(MEDIUM);
            t.m_starts.store(now(), Ordering::SeqCst);
            burn_cpu(M_WORK);
            t.m_done.store(now(), Ordering::SeqCst);
        });

        l_priority
    });

    print_report::<M>(&t, l_priority_while_h_waits);
}

fn print_report<M: DemoLock>(t: &Timeline, l_priority_while_h_waits: i32) {
    let ms = |a: &AtomicU64| a.load(Ordering::SeqCst) as f64 / 1e6;

    let mut events = [
        (ms(&t.l_locked), "L (10) takes the lock"),
        (ms(&t.h_requests), "H (30) asks for the lock and blocks"),
        (ms(&t.m_starts), "M (20) starts its CPU work"),
        (ms(&t.l_unlocks), "L releases the lock"),
        (ms(&t.h_acquired), "H gets the lock"),
        (ms(&t.m_done), "M finishes its CPU work"),
    ];
    events.sort_by(|a, b| a.0.total_cmp(&b.0));

    println!("=== {} ===", M::NAME);
    println!("L's priority while H waits: {l_priority_while_h_waits}");
    for (time, what) in events {
        println!("  {time:8.1} ms  {what}");
    }

    let h_waited = ms(&t.h_acquired) - ms(&t.h_requests);
    if ms(&t.h_acquired) < ms(&t.m_done) {
        println!("Result: H waited {h_waited:.1} ms and ran before M. No inversion.");
    } else {
        println!(
            "Result: H waited {h_waited:.1} ms, until after M finished. \
             Priority inversion: H was held up by M, a lower-priority thread."
        );
    }
    println!();
}

fn main() {
    if !realtime_allowed() {
        eprintln!(
            "This demo needs real-time scheduling (SCHED_FIFO), which needs root or CAP_SYS_NICE.\n\
             Run it as: cargo build --example inversion && sudo ./target/debug/examples/inversion"
        );
        std::process::exit(1);
    }

    // Keep the coordinating main thread off the shared CPU so it is never starved by L, M or H.
    pin_to_any_cpu_except(SHARED_CPU);

    run(&std::sync::Mutex::new(()));

    // Linux limits real-time threads to 950 ms of each second by default
    // (/proc/sys/kernel/sched_rt_runtime_us). Start the second run in a fresh period.
    thread::sleep(Duration::from_secs(1));

    run(&priority_inheritance::Mutex::new(()));
}

// ---------------------------------------------------------------------------------------------
// Small libc helpers for scheduling, affinity and timing.
// ---------------------------------------------------------------------------------------------

/// Make the calling thread a SCHED_FIFO thread at `priority`, then move it to SHARED_CPU.
///
/// Order matters: a normal (SCHED_OTHER) thread moved onto a CPU that is busy with a
/// real-time thread would never be scheduled, so the priority must be raised first.
fn become_realtime(priority: i32) {
    let param = libc::sched_param { sched_priority: priority };
    // SAFETY: `param` is a valid sched_param; pid 0 means the calling thread.
    let rc = unsafe { libc::sched_setscheduler(0, libc::SCHED_FIFO, &param) };
    assert_eq!(rc, 0, "sched_setscheduler: {}", std::io::Error::last_os_error());
    pin_to_cpu(SHARED_CPU);
}

fn pin_to_cpu(cpu: usize) {
    // SAFETY: cpu_set_t is plain data; CPU_ZERO/CPU_SET only write within it.
    unsafe {
        let mut set: libc::cpu_set_t = std::mem::zeroed();
        libc::CPU_ZERO(&mut set);
        libc::CPU_SET(cpu, &mut set);
        let rc = libc::sched_setaffinity(0, size_of::<libc::cpu_set_t>(), &set);
        assert_eq!(rc, 0, "sched_setaffinity: {}", std::io::Error::last_os_error());
    }
}

fn pin_to_any_cpu_except(cpu: usize) {
    let cpus = thread::available_parallelism().map_or(1, |n| n.get());
    if cpus < 2 {
        return; // Nowhere else to go; the demo still works, just with less margin.
    }
    // SAFETY: as in pin_to_cpu.
    unsafe {
        let mut set: libc::cpu_set_t = std::mem::zeroed();
        libc::CPU_ZERO(&mut set);
        for other in (0..cpus).filter(|&c| c != cpu) {
            libc::CPU_SET(other, &mut set);
        }
        libc::sched_setaffinity(0, size_of::<libc::cpu_set_t>(), &set);
    }
}

fn priority_of(tid: libc::pid_t) -> i32 {
    let mut param = libc::sched_param { sched_priority: 0 };
    // SAFETY: `param` is valid and writable; the kernel validates `tid`.
    let rc = unsafe { libc::sched_getparam(tid, &mut param) };
    assert_eq!(rc, 0, "sched_getparam: {}", std::io::Error::last_os_error());
    param.sched_priority
}

fn gettid() -> libc::pid_t {
    // SAFETY: no preconditions.
    unsafe { libc::gettid() }
}

/// Whether this process may use SCHED_FIFO. Checked on a throwaway thread.
fn realtime_allowed() -> bool {
    thread::spawn(|| {
        let param = libc::sched_param { sched_priority: 1 };
        // SAFETY: `param` is a valid sched_param; pid 0 means the calling thread.
        unsafe { libc::sched_setscheduler(0, libc::SCHED_FIFO, &param) == 0 }
    })
    .join()
    .unwrap()
}

/// Spin until this thread has used `amount` of CPU time.
///
/// Counts CPU time rather than wall-clock time, so time spent preempted doesn't count as work:
/// a thread that is starved finishes late instead of finishing early.
fn burn_cpu(amount: Duration) {
    let start = thread_cpu_time();
    while thread_cpu_time() - start < amount {
        std::hint::spin_loop();
    }
}

fn thread_cpu_time() -> Duration {
    let mut ts = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: `ts` is valid and writable.
    unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut ts) };
    Duration::new(ts.tv_sec as u64, ts.tv_nsec as u32)
}
