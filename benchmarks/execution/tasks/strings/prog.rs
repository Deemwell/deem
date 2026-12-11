use std::collections::HashMap;

fn main() {
    let words = ["alpha", "beta", "gamma", "delta", "epsilon", "zeta", "eta", "theta"];
    let n = 200000usize;
    let text = (0..n).map(|i| words[(i * i + 3 * i) % 8]).collect::<Vec<_>>().join("  ");
    let mut cnt: HashMap<String, i64> = HashMap::new();
    let mut order: Vec<String> = Vec::new();
    for w in text.split_whitespace() {
        let u = w.to_uppercase();
        let e = cnt.entry(u.clone()).or_insert_with(|| {
            order.push(u);
            0
        });
        *e += 1;
    }
    // stable sort by descending count, ties keep first-seen order (like Python's sorted on dict keys)
    let mut ks = order.clone();
    ks.sort_by_key(|k| -cnt[k]);
    let s: Vec<String> = ks.iter().map(|k| format!("{}={}", k, cnt[k])).collect();
    println!("{} {} {} {}", text.len(), ks[0], cnt[&ks[0]], s.join(","));
}
