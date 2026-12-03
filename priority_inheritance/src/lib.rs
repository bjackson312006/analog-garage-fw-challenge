pub mod thread;

use std::{
    cell::UnsafeCell,
    marker::PhantomData,
    ops::{Deref, DerefMut},
};
use thread::{Thread, CallingThread};

/// Thread currently holding mutex lock.
struct LockHolder {
    /// Thread that currently holds the mutex lock.
    thread: Thread,
    /// Priority to restore on unlock.
    priority_to_restore: i32,
}

/// A thread waiting to acquire the mutex lock.
struct Waiter {
    /// Waiting thread.
    thread: Thread,
    /// Priority of `thread`.
    priority: i32,
}

struct State {
    lock_holder: Option<LockHolder>,
    waiters: Vec<Waiter>,
}

pub struct Mutex<T> {
    state: std::sync::Mutex<State>,
    data: UnsafeCell<T>,
}

// SAFETY: Access to `data` is structured by the ownership system from `State`.
unsafe impl<T: Send> Send for Mutex<T> {}
unsafe impl <T: Send> Sync for Mutex<T> {}

impl<T> Mutex<T> {
    pub const fn new(value: T) -> Self {
        Self {
            state: std::sync::Mutex::new(State { lock_holder: None, waiters: Vec::new() }),
            data: UnsafeCell::new(value),
        }
    }

    // Locks the state. We are able to ignore poison here because no code in this module
    // can panic in the middle of a `State` modification.
    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Allows the current thread to attempt to acquire the mutex lock. This thread will sleep until the lock is acquired.
    /// 
    /// ### Panics
    /// If this thread already holds the mutex lock. Re-entrancy is not allowed.
    pub fn lock(&self) -> Result<MutexGaurd<'_, T>, std::io::Error> {
        let me = Thread::from_calling();
        let my_priority = me.get_priority()?;

        // Thing for gaurd
        {
            // PANIC SAFETY: `State` cannot be accessed outside of this module, and we guarantee that state is not locked by this thread via the rest of the module code.
            let mut state = self.state();
            match &state.lock_holder {
                // Nobody is waiting so we can take the lock.
                None => {
                    state.lock_holder = Some(LockHolder { thread: me, priority_to_restore: my_priority });
                    return Ok(MutexGaurd::new(self));
                }
                // Someone does own the lock so we need to check if we can promote them.
                Some(lock_holder) => {
                    // Make sure we are not re-entrant.
                    if lock_holder.thread == me { panic!("Mutex is reentrant. That is not allowed!"); }
                    
                    // Do the priority inheritance.
                    // If we are higher-priority than the current lock holder, we are allowed to raise their priority up
                    // to our priority so they can finish up quickly, and then give us the mutex.
                    if my_priority > lock_holder.thread.get_priority()? { lock_holder.thread.set_priority(my_priority)?; }

                    state.waiters.push(Waiter { thread: me.clone(), priority: my_priority });
                }
            }
        }

        // Sleep thread until we get ownership.
        loop {
            CallingThread::sleep();
            let state = self.state();
            if state.lock_holder.as_ref().is_some_and(|other| other.thread == me) {
                return Ok(MutexGaurd::new(self))
            }
        }
    }

    /// Unlocks this mutex.
    /// 
    /// This fn is private because it is only meant to be invoked by `Drop` on the mutexgaurd.
    fn unlock(&self) {
        let (previous_lock_holder, thread_to_wake) = {
            let mut state = self.state();
            let previous_owner = state.lock_holder.take().expect("Attempt to unlock a mutex when it does not have an owner.");

            // Find the waiter with the highest priority.
            let next = state.waiters.iter().enumerate().max_by_key(|&(i, w)| (w.priority, std::cmp::Reverse(i))).map(|(i, _)| i);

            let thread_to_wake = match next {
                // If next is Some (meaning there is a thread waiting), remove it from the waiters vec and make it the new lock holder
                Some(index_of_thread_to_wake) => {
                    let w = state.waiters.remove(index_of_thread_to_wake);
                    state.lock_holder = Some(LockHolder { thread: w.thread.clone(), priority_to_restore: w.priority });
                    Some(w.thread)
                },
                None => None,
            };
            (previous_owner, thread_to_wake)
        };

        if let Some(thread) = thread_to_wake { thread.wake(); }

        let _ = previous_lock_holder.thread.set_priority(previous_lock_holder.priority_to_restore);
    }
}

pub struct MutexGaurd<'mutex, T> {
    mutex: &'mutex Mutex<T>,
    _not_send: PhantomData<*const ()>,
}

impl<'mutex, T> MutexGaurd<'mutex, T> {
    fn new(mutex: &'mutex Mutex<T>) -> Self {
        Self { mutex, _not_send: PhantomData }
    }
}

impl<T> Deref for MutexGaurd<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        // SAFETY: This MutexGaurd existing means that this thread owns the mutex.
        unsafe { &*self.mutex.data.get() }
    }
}

impl<T> DerefMut for MutexGaurd<'_, T> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        // SAFETY: This MutexGaurd existing means that this thread owns the mutex. And, `&mut self` guarantees that this borrow is unique.
        unsafe { &mut *self.mutex.data.get() }
    }
}

impl<T> Drop for MutexGaurd<'_, T> {
    fn drop(&mut self) {
        self.mutex.unlock();
    }
}