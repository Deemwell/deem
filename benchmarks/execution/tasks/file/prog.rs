use std::io::{BufRead, Write};

fn main() {
    let p = "rs_bench_file.tmp";
    let n = 200000;
    {
        let mut w = std::io::BufWriter::new(std::fs::File::create(p).unwrap());
        for i in 0..n {
            writeln!(w, "{},item{},{}", i, i, i * 7 % 1000).unwrap();
        }
    }
    let (mut total, mut cnt) = (0i64, 0i64);
    for line in std::io::BufReader::new(std::fs::File::open(p).unwrap()).lines() {
        let line = line.unwrap();
        let v: i64 = line.split(',').nth(2).unwrap().parse().unwrap();
        if v > 500 {
            total += v;
            cnt += 1;
        }
    }
    println!("{} {}", cnt, total);
}
