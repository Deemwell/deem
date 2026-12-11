// Parallel with std threads only (no external crates), chunked like a work-sharing pool.
fn work(x: i64) -> i64 {
    let mut s = 0;
    for i in 0..20000i64 {
        s += (x * i + i / 3) % 7;
    }
    s
}

fn main() {
    let n = 1000usize;
    let threads = std::thread::available_parallelism().map(|t| t.get()).unwrap_or(4);
    let mut r = vec![0i64; n];
    std::thread::scope(|sc| {
        for (ci, chunk) in r.chunks_mut((n + threads - 1) / threads).enumerate() {
            let base = ci * ((n + threads - 1) / threads);
            sc.spawn(move || {
                for (k, v) in chunk.iter_mut().enumerate() {
                    *v = work((base + k) as i64);
                }
            });
        }
    });
    println!("{} {}", r.iter().sum::<i64>(), r[999]);
}
