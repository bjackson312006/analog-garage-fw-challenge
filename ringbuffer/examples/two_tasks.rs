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