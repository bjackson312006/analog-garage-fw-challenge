This is a priority-inheritance-enabled Mutex written in Rust.

Priority inversion is something that can happen in an OS with thread preemption enabled. Imagine you have three threads: A low-priority thread, a medium-priority thread, and a high-priority thread. The low-priority and high-priority threads occasionally access shared data via a mutex. The medium-priority thread is off doing some unrelated thing. Usually, in a system like this, you expect the high-priority thread to always preempt the medium-priority thread, and for the medium-priority thread to always preempt the low-priority thread. However, imagine a situation where the low-priority thread holds the mutex lock, and then the high-priority thread tries to acquire the lock. Because the low-priority thread holds the lock, the high-priority thread must sleep until the low-priority thread finishes what it's doing and releases the lock. This is not usually that bad on its own. But, because there is a medium-priority thread in-between the low- and high-priority threads, whenever the low-priority thread gets preempted by the medium-priority thread, it indirectly blocks the high-priority thread as well. This is not good, because now the medium-priority thread has effectively become the highest-priorty thread, which defeats the point of the priority model.

Priority inheritance is meant to fix this by allowing a higher-priority thread to temporarily raise the priority of a lower-priority thread if that thread is holding a mutex lock that the higher-priority thread needs. This clears the path for the lower-priority thread to finish its task (and release the lock) without any middle-priority threads blocking it. As such, the higher-priority thread will be able to acquire the lock and resume its duties faster. Once the lower-priority thread gives up the lock, it is demoted back to its original priority.

This crate publishes the `priority_inheritance::Mutex` type, which implements priority inheritance. It uses an `UnsafeCell` to store the mutexed data. There is also a `state` field, which is behind a `std::sync::Mutex`. I figured that wasn't "cheating" because `std::sync::Mutex` is a primitive that doesn't implement priority inheritance. It also only manages the `state` field (not the actual `data` lock that we are implementing priority inheritance for). Anyway, the `state` field tracks the lock holder and list of waiters so the temporary thread promotion stuff can be synchronized.

The example in `examples/example.rs` shows how the priority inheritance works. Note that the code in this library uses some `libc` stuff that may only work on Linux or WSL. But, if you are on Linux/WSL, you can build and run the code like:
```
cargo build --example example
sudo ./target/debug/examples/example
```

The example can be configured via these two lines near the top:
```rust
// CHOOSE EITHER (one must always be commented out):
// with `priority_inheritance::Mutex`, we expect no priority inversion (because it implements inheritance)
// with standard `std::sync::Mutex`, we should expect priority inversion (because it does not implement inheritance)
use priority_inheritance::Mutex;
//use std::sync::Mutex;
```

If you comment out `use priority_inheritance::Mutex;`, the example will run with a normal `std::sync::Mutex`, which does not implement priority inheritance. As such, the example will print:
```
L released: step 1, H acquired: step 2, M done: step 0

thread 'main' (44289) panicked at examples/example.rs:75:5:
priority inversion: H waited for M to finish
note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace
```
`H waited for M to finish` means that priority inheritance was not observed, as expected (since the standard Mutex doesn't implement it). In other words, priority inversion occurred.

On the contrary, if you comment out `use std::sync::Mutex`, the example will run with the custom `priority_inheritance::Mutex`, which does implement priority inheritance. As such, the example will print:
```
L released: step 0, H acquired: step 1, M done: step 2
No priority inversion.
```
(with `No priority inversion` meaning "priority inheritance observed").