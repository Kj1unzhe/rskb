# Rust 并发编程

Rust 通过类型系统提供了"无畏并发"（Fearless Concurrency）的能力。

## 线程

使用 `std::thread::spawn` 可以创建新线程。Rust 的所有权规则确保线程之间不会出现数据竞争。

## 消息传递

通过 `mpsc::channel` 实现线程间的消息传递。Channel 提供了安全的通信机制。

## 共享状态

使用 `Arc<Mutex<T>>` 可以实现多线程间的安全共享状态。
Mutex 提供了互斥访问，Arc 提供了多所有权的引用计数。

## Send 和 Sync trait

这两个 trait 是 Rust 并发安全的基石：
- `Send`：类型可以安全地在线程间转移所有权
- `Sync`：类型可以安全地在线程间共享引用
