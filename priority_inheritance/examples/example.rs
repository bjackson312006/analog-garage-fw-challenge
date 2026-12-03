//! Test: There are three threads on one CPU.
//! 
//! Thread H (priority=30) is the main thread. H spawns L (priority=10) and M (priority=20).
//! Their roles are:
//! - L takes the lock.
//! - H attempts to acquire the lock.
//! - M does random CPU work that does not use the lock at all. Its purpose is to sit between L and H in
//! terms of priority so we can see if it gets pre-empted or not (since when priority inheritance is enabled,
//! L should temporarily become higher-priority than M).
//! 
//! With priority inheritance, the expected order is: L releases -> H gets lock -> M finishes
//! 
//! This demo can be run via
//! ```
//! cargo build --example example
//! sudo ./target/debug/examples/example
//! ```

// CHOOSE EITHER (one must always be commented out):
// with `priority_inheritance::Mutex`, we expect no priority inversion (because it implements inheritance)
// with standard `std::sync::Mutex`, we should expect priority inversion (because it does not implement inheritance)
use priority_inheritance::Mutex;
//use std::sync::Mutex;

use priority_inheritance::thread::{Thread, CallingThread};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

/// Each event takes the next step number, so comparing two numbers says which came first.
static STEP: AtomicUsize = AtomicUsize::new(0);
fn step() -> usize {
    STEP.fetch_add(1, Ordering::SeqCst)
}

fn main() {
    // The main thread is `h`. Threads spawned from here will inherit CPU 0.
    let h = Thread::from_calling();
    h.set_priority(30).expect("SCHED_FIFO needs root or CAP_SYS_NICE");
    h.pin_to_cpu(0).unwrap();

    let lock = Mutex::new(());
    let (l_has_lock_tx, l_has_lock_rx) = mpsc::channel();

    let (l_released, h_acquired, m_done) = thread::scope(|s| {
        let l = s.spawn(|| {
            CallingThread::set_priority(10).unwrap();
            let _guard = lock.lock().unwrap();
            l_has_lock_tx.send(()).unwrap(); // Wakes H, which preempts L right here.
            CallingThread::burn_cpu(Duration::from_millis(100)).unwrap();
            step()
        });

        l_has_lock_rx.recv().unwrap(); // L now holds the lock.

        let m = s.spawn(|| {
            CallingThread::set_priority(20).unwrap();
            CallingThread::burn_cpu(Duration::from_millis(300)).unwrap();
            step()
        });

        // H tries to wait on the lock. With priority inheritance, this raises L to 30 (so it can take importance over M and finish up
        // faster, after which it frees the lock for H to use). Without priority inheritance, L stays at the lowest priority and will take more
        // time to finish up before H can use the lock.
        let guard = lock.lock().unwrap();
        let h_acquired = step();
        drop(guard);

        (l.join().unwrap(), h_acquired, m.join().unwrap())
    });

    println!("L released: step {l_released}, H acquired: step {h_acquired}, M done: step {m_done}");
    assert!(l_released < h_acquired, "H got the lock before L released it");
    assert!(h_acquired < m_done, "priority inversion: H waited for M to finish");
    println!("No priority inversion.");
}