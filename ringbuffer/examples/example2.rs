use ringbuffer::{traits, Queue};
use static_cell::StaticCell;

static Q: StaticCell<Queue<10, u8>> = StaticCell::new();

#[tokio::main]
async fn main() {
    let q = Q.init(Queue::new());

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

    let (p, c) = q.split();
    tokio::spawn(producer(p)).await.unwrap();
    tokio::spawn(consumer(c)).await.unwrap();
}

async fn producer(mut p: impl traits::Producer) {
    p.add(1).unwrap();
}

async fn consumer(mut c: impl traits::Consumer) {
    c.get();
}