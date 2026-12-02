This is a FIFO single-producer single-consumer queue written in Rust. It uses an `UnsafeCell` internally to allow the queue to support any type `T`, but the `front` and `back` indexes are handled via atomics to ensure the UnsafeCell data will not be accessed simultaneously by both the producer and consumer. As such, the public API is fully safe and guarantees that the producer/consumer will not be racing one another.

The `examples/` directory contains some test programs used to verify the `Queue` implementation.

For example, `basic.rs` tests that the basic ringbuffer logic works correctly (without necessarily testing the multi-thread stuff):
```rust
use ringbuffer::Queue;

pub fn main() {
    let mut q: Queue<10, u8> = Queue::new();

    q.add(1).unwrap();
    q.print();
    q.add(2).unwrap();
    q.print();
    q.add(3).unwrap();
    q.print();

    let first = q.get().unwrap();
    q.print();
    let second = q.get().unwrap();
    q.print();

    println!("first={first}");
    println!("second={second}");

    q.add(4).unwrap();
    q.print();
    q.add(5).unwrap();
    q.print();
}
```

The resulting output is:
```
1,
1,2,
1,2,3,
2,3,
3,
first=1
second=2
3,4,
3,4,5,
```

The queue state is printed after every operation, and you can see that it correctly works as a FIFO.

Additionally, the `two_tasks.rs` file tests holding the `Queue` in a static and splitting it between two `tokio` tasks:
```rust
use ringbuffer::{traits, Queue};
use static_cell::StaticCell;
use core::time::Duration;

static Q: StaticCell<Queue<10, u8>> = StaticCell::new();

#[tokio::main]
async fn main() {
    let q = Q.init(Queue::new());

    let (p, c) = q.split();
    let producer_task = tokio::spawn(producer(p));
    let consumer_task = tokio::spawn(consumer(c));

    tokio::try_join!(producer_task, consumer_task).unwrap();
}

async fn producer(mut p: impl traits::Producer) {
    use ringbuffer::AddResult::Success;

    let mut value: u8 = 0;

    loop {
        while let Success = p.add(value) {
            value += 1;
        }

        tokio::time::sleep(Duration::from_millis(692)).await;
    }
}

async fn consumer(mut c: impl traits::Consumer) {
    use ringbuffer::{GetResult::Success};

    loop {
        while let Success(value) = c.get() {
            print!("{value}, ");
        }
        print!("\n");

        tokio::time::sleep(Duration::from_secs(3)).await;
    }
}
```

After running it for a bit, the output looks like:
```
0, 1, 2, 3, 4, 5, 6, 7, 8, 9,
10, 11, 12, 13, 14, 15, 16, 17, 18, 19,
20, 21, 22, 23, 24, 25, 26, 27, 28, 29,
30, 31, 32, 33, 34, 35, 36, 37, 38, 39,
40, 41, 42, 43, 44, 45, 46, 47, 48, 49,
50, 51, 52, 53, 54, 55, 56, 57, 58, 59,
60, 61, 62, 63, 64, 65, 66, 67, 68, 69,
70, 71, 72, 73, 74, 75, 76, 77, 78, 79,
80, 81, 82, 83, 84, 85, 86, 87, 88, 89,
90, 91, 92, 93, 94, 95, 96, 97, 98, 99,
100, 101, 102, 103, 104, 105, 106, 107, 108, 109,
110, 111, 112, 113, 114, 115, 116, 117, 118, 119,
120, 121, 122, 123, 124, 125, 126, 127, 128, 129,
130, 131, 132, 133, 134, 135, 136, 137, 138, 139,
```

This mainly just tests that the `Queue` can indeed be held in a static, and that the API for splitting works correctly. However, it doesn't necessarily test the `Queue` functionality between two actual OS threads or CPU cores. I did not make such a test because I haven't extensively used Rust in a non-no_std environment at the time of writing this, but `Queue` would be able to work there as well.