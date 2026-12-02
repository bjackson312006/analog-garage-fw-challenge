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