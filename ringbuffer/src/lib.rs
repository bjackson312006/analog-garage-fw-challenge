use core::mem::MaybeUninit;
use core::sync::atomic::{AtomicUsize, Ordering};
use core::cell::UnsafeCell;

pub type Index = AtomicUsize;

/// SPSC Queue.
/// 
/// ### Generics
/// * `N` - Queue capacity (i.e., number of elements that can be held in queue).
/// * `T` - Type of queue elements.
pub struct Queue<const N: usize, T> {
    data: [UnsafeCell<MaybeUninit<T>>; N],
    /// Number of elements currently inside the queue.
    size: AtomicUsize,
    /// Index for "back of the line".
    back: Index,
    /// Index for "front of the line".
    front: Index,
}
unsafe impl<const N: usize, T: Send> Send for Queue<N, T> {}
unsafe impl<const N: usize, T: Send> Sync for Queue<N, T> {}

/// Private helpers for incrementing the front/back indexes.
impl<const N: usize, T> Queue<N, T> {
    fn increment_(d: &Index) {
        let mut temp = d.load(Ordering::Acquire);
        temp = (temp + 1) % N;
        d.store(temp, Ordering::Release);
    }
    fn increment_back_(&self) { Self::increment_(&self.back) }
    fn increment_front_(&self) { Self::increment_(&self.front) }
}

impl<const N: usize, T> Drop for Queue<N, T> {
    fn drop(&mut self) {
        use GetResult::Success;
        while let Success(value) = self.get() {
            drop(value);
        }
    }
}

pub enum AddResult<T> {
    /// The queue was full, so the data was not successfully added.
    /// The inner `T` contains the original `data` passed in by the caller. This is so you can re-try later.
    QueueFull(T),
    /// `data` was successfully added to the back of the queue.
    Success,
}
impl<T> AddResult<T> {
    /// Consumes this `AddResult` and panics if it is not `AddResult::Success`.
    /// 
    /// ### Panics
    /// If `self` is not `AddResult::Success`.
    pub fn unwrap(self) { 
        match self {
            Self::QueueFull(_) => panic!("called `AddResult::unwrap()` on a `QueueFull` value"),
            Self::Success => (),
        }
    }
}

pub enum GetResult<T> {
    /// The queue was empty, so no data could be retrieved.
    QueueEmpty,
    /// The element at the front of the queue was successfully retrieved, and is stored in the inner `T`.
    Success(T),
}
impl<T> GetResult<T> {
    /// Consumes this `GetResult` and panics if it is not `GetResult::Success(T)`.
    /// 
    /// If this is `GetResult::Success(T)`, this will return `T`.
    /// 
    /// ### Panics
    /// If `self` is not `GetResult::Success(T)`.
    pub fn unwrap(self) -> T { 
        match self {
            Self::QueueEmpty => panic!("called `GetResult::unwrap()` on a `QueueEmpty` value"),
            Self::Success(t) => t,
        }
    }
}

/// Private `unsafe` impls.
impl<const N: usize, T> Queue<N, T> {
    /// Adds `data` to the back of the line.
    /// 
    /// ### Safety
    /// The caller must ensure this is never called concurrently from multiple threads.
    unsafe fn add_(&self, data: T) -> AddResult<T> {
        // Check for "queue full" case.
        if self.is_full() { return AddResult::QueueFull(data); }

        unsafe { self.data[self.back.load(Ordering::Acquire)].get().cast::<T>().write(data) };
        self.increment_back_();
        self.size.fetch_add(1, Ordering::Release);

        AddResult::Success
    }

    /// Gets element from the front of the line.
    /// 
    /// ### Safety
    /// The caller must ensure this is never called concurrently from multiple threads.
    unsafe fn get_(&self) -> GetResult<T> {
        // Check for "queue empty" case.
        if self.is_empty() { return GetResult::QueueEmpty; }

        let data = unsafe { self.data[self.front.load(Ordering::Acquire)].get().cast::<T>().read() };
        self.increment_front_();
        self.size.fetch_sub(1, Ordering::Release);

        GetResult::Success(data)
    }
}

impl<const N: usize, T> Queue<N, T> {
    pub const fn new() -> Self {
        Self {
            data: [const { UnsafeCell::new(MaybeUninit::uninit()) }; N],
            size: AtomicUsize::new(0),
            back: Index::new(0),
            front: Index::new(0),
        }
    }

    /// Checks if the queue is empty.
    pub fn is_empty(&self) -> bool { self.size.load(Ordering::Acquire) <= 0 }

    /// Checks if the queue is full.
    pub fn is_full(&self) -> bool { self.size.load(Ordering::Acquire) >= N }
    
    /// Adds `data` to the back of the line.
    pub fn add(&mut self, data: T) -> AddResult<T> {
        // SAFETY: This is not called concurrently from multiple threads
        unsafe { self.add_(data) }
    }

    /// Gets the data at the front of the line.
    pub fn get(&mut self) -> GetResult<T> {
        // SAFETY: This is not called concurrently from multiple threads because of `&mut self`.
        unsafe { self.get_() }
    }
}

impl<const N: usize, T> Queue<N, T> {
    /// Splits the Queue into separate Producer and Consumer halves.
    pub const fn split<'q>(&'q mut self) -> (Producer<'q, N, T>, Consumer<'q, N, T>) { (Producer{queue: self}, Consumer{queue: self}) }
}

impl<const N: usize, T: core::fmt::Display> Queue<N, T> {
    fn iter_(&mut self) -> impl Iterator<Item = &T> {
        let mut curr = self.front.load(Ordering::Relaxed);
        let end = self.back.load(Ordering::Relaxed);

        core::iter::from_fn(move || {
            if curr == end { return None; }
            let item = unsafe { &*self.data[curr].get().cast::<T>() };
            curr = (curr + 1) % N;
            Some(item)
        })
    }

    pub fn print(&mut self) {
        for element in self.iter_() {
            print!("{e},", e = *element);
        }
        print!("\n");
    }
}

/// "Producer" part of a [`Queue`]. Can be obtained using [`Queue::split`].
/// 
/// ### Notes
/// Unlike [`Queue`], this implements [`core::marker::Send`]. This means it can be shared across
/// tasks/threads.
pub struct Producer<'q, const N: usize, T> { queue: &'q Queue<N, T> }
impl<'q, const N: usize, T> Producer<'q, N, T> {
    /// Adds `data` to the back of the line.
    pub fn add(&mut self, data: T) -> AddResult<T> {
        // SAFETY: This is not called concurrently from multiple threads, for the following reasons:
        // - This call uses `&mut self`, so it is protected against concurrent calls from the same `Producer` instance.
        // - Access to the parent `Queue` instance is not allowed while this `Producer` instance exists, because `Queue::split()` uses `&mut self`.
        // - Additional `Producer` instances cannot exist for the same `Queue` at this instant, because `Queue::split()` only creates one `Producer` (this instance). As we
        //   have established above, `Queue::split()` uses `&mut self`, meaning it cannot be called multiple times while this instance still exists.
        // - This is the only public point of access for `queue.add_()` at this point. The only other way to access `queue` while this instance exists is the sibling `Consumer`. `Consumer`
        //   does not call `queue.add_()`.
        unsafe { self.queue.add_(data) } 
    }

    /// Checks if the queue is empty.
    pub fn is_empty(&self) -> bool { self.queue.is_empty() }

    /// Checks if the queue is full.
    pub fn is_full(&self) -> bool { self.queue.is_full() }
}
unsafe impl<'q, const N: usize, T: Send> Send for Producer<'q, N, T> {}

/// "Consumer" part of a [`Queue`]. Can be obtained using [`Queue::split`].
/// 
/// ### Notes
/// Unlike [`Queue`], this implements [`core::marker::Send`]. This means it can be shared across
/// tasks/threads.
pub struct Consumer<'q, const N: usize, T> { queue: &'q Queue<N, T> }
impl<'q, const N: usize, T> Consumer<'q, N, T> {
    /// Gets the data at the front of the line.
    pub fn get(&mut self) -> GetResult<T> { 
        // SAFETY: This is not called concurrently from multiple threads, for the following reasons:
        // - This call uses `&mut self`, so it is protected against concurrent calls from the same `Consumer` instance.
        // - Access to the parent `Queue` instance is not allowed while this `Consumer` instance exists, because `Queue::split()` uses `&mut self`.
        // - Additional `Consumer` instances cannot exist for the same `Queue` at this instant, because `Queue::split()` only creates one `Consumer` (this instance). As we
        //   have established above, `Queue::split()` uses `&mut self`, meaning it cannot be called multiple times while this instance still exists.
        // - This is the only public point of access for `queue.get_()` at this point. The only other way to access `queue` while this instance exists is the sibling `Producer`. `Producer`
        //   does not call `queue.get_()`.
        unsafe { self.queue.get_() } 
    }

    /// Checks if the queue is empty.
    pub fn is_empty(&self) -> bool { self.queue.is_empty() }

    /// Checks if the queue is full.
    pub fn is_full(&self) -> bool { self.queue.is_full() }
}
unsafe impl<'q, const N: usize, T: Send> Send for Consumer<'q, N, T> {}

pub mod traits {
    use super::Producer as P;
    use super::Consumer as C;
    use super::Queue as Q;
    use super::{AddResult, GetResult};

    pub trait SizeCheckable {
        /// Checks if the queue is empty.
        fn is_empty(&self) -> bool;
        /// Checks if the queue is full.
        fn is_full(&self) -> bool;
    }

    pub trait Producer<T = u8> : SizeCheckable {
        /// Adds `data` to the back of the line.
        fn add(&mut self, data: T) -> AddResult<T>;
    }
    impl <'q, const N: usize, T> SizeCheckable for P<'q, N, T> {
        fn is_empty(&self) -> bool { P::is_empty(self) }
        fn is_full(&self) -> bool { P::is_full(self) }
    }
    impl<'q, const N: usize, T: Send> Producer<T> for P<'q, N, T> {
        fn add(&mut self, data: T) -> AddResult<T> { P::add(self, data) }
    }

    pub trait Consumer<T = u8> : SizeCheckable {
        /// Gets the data at the front of the line.
        fn get(&mut self) -> GetResult<T>;
    }
    impl <'q, const N: usize, T> SizeCheckable for C<'q, N, T> {
        fn is_empty(&self) -> bool { C::is_empty(self) }
        fn is_full(&self) -> bool { C::is_full(self) }
    }
    impl<'q, const N: usize, T: Send> Consumer<T> for C<'q, N, T> {
        fn get(&mut self) -> GetResult<T> { C::get(self) }
    }

    impl<const N: usize, T: Send> Producer<T> for Q<N, T> {
        fn add(&mut self, data: T) -> AddResult<T> { Q::add(self, data) }
    }
    impl<const N: usize, T: Send> Consumer<T> for Q<N, T> {
        fn get(&mut self) -> GetResult<T> { Q::get(self) }
    }
    impl <const N: usize, T> SizeCheckable for Q<N, T> {
        fn is_empty(&self) -> bool { Q::is_empty(self) }
        fn is_full(&self) -> bool { Q::is_full(self) }
    }
}