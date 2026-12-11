fn main() {
    let ev: Vec<i64> = (0..2000000i64).filter(|x| x % 2 == 0).collect();
    let sq: Vec<i64> = ev.iter().map(|x| x * x % 1000).collect();
    println!("{} {} {} {}", ev.len(), sq.iter().sum::<i64>(), sq.iter().max().unwrap(), sq[12345]);
}
