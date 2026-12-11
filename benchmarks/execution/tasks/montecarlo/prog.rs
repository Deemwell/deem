fn main() {
    let n = 5000000i64;
    let mut x: i64 = 12345;
    let mut hit = 0i64;
    for _ in 0..n {
        x = (x * 1103515245 + 12345) % 2147483648;
        let u = x as f64 / 2147483648.0;
        x = (x * 1103515245 + 12345) % 2147483648;
        let v = x as f64 / 2147483648.0;
        if u * u + v * v <= 1.0 {
            hit += 1;
        }
    }
    println!("{} {}", hit, 4.0 * hit as f64 / n as f64);
}
