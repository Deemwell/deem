fn fmt(f: f64) -> String {
    let s = format!("{}", f);
    if s.contains('.') { s } else { s + ".0" }
}

fn main() {
    let n = 120usize;
    let a: Vec<Vec<f64>> = (0..n).map(|i| (0..n).map(|j| ((i * j) % 7 + 1) as f64).collect()).collect();
    let b: Vec<Vec<f64>> = (0..n).map(|i| (0..n).map(|j| ((i + j) % 5 + 1) as f64).collect()).collect();
    let mut c = vec![vec![0.0f64; n]; n];
    for i in 0..n {
        let mut row = vec![0.0f64; n];
        for k in 0..n {
            let aik = a[i][k];
            let bk = &b[k];
            for j in 0..n {
                row[j] += aik * bk[j];
            }
        }
        c[i] = row;
    }
    let mut t = 0.0;
    for i in 0..n {
        t += c[i][i];
    }
    println!("{} {}", fmt(t), fmt(c[7][11]));
}
