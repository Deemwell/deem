fn main() {
    let n = 300000usize;
    let mut x: i64 = 42;
    let mut xs = Vec::with_capacity(n);
    for _ in 0..n {
        x = (x * 1103515245 + 12345) % 2147483648;
        xs.push(x % 1000000);
    }
    xs.sort_unstable();
    println!("{} {} {} {}", xs[0], xs[n / 2], xs[n - 1], xs.len());
}
