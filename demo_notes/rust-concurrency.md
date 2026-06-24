# 并发编程对比：Python vs Rust

Python 的多线程受限于 GIL（全局解释器锁），真正的并行计算
需要使用 multiprocessing 模块，这会带来额外的进程间通信开销。

Rust 则通过类型系统在编译时保证线程安全。
`Send` 和 `Sync` trait 是并发安全的基石。

## Rust 的并发原语

- `std::thread::spawn` 创建线程
- `mpsc::channel` 消息传递
- `Arc<Mutex<T>>` 共享状态
- `Arc<RwLock<T>>` 读写锁

## 一个简单的并发示例

```rust
use std::thread;
use std::sync::{Arc, Mutex};

let counter = Arc::new(Mutex::new(0));
let mut handles = vec![];

for _ in 0..10 {
    let counter = Arc::clone(&counter);
    let handle = thread::spawn(move || {
        let mut num = counter.lock().unwrap();
        *num += 1;
    });
    handles.push(handle);
}

for handle in handles {
    handle.join().unwrap();
}
```

## 消息传递

"Do not communicate by sharing memory; instead, share memory by communicating."

这就是 Go 和 Rust 推崇的 CSP 并发模型。
