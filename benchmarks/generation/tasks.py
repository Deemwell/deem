# Equivalent programs for Benchmark A (generation efficiency).
# Python and Rust are written the way models usually write them (idiomatic,
# normal formatting); Deem in its canonical compact form. Every triple is
# verified to print the same output before tokens are counted.
TASKS = {}

TASKS["fizzbuzz"] = dict(
py='''for i in range(1, 31):
    if i % 15 == 0:
        print("FizzBuzz")
    elif i % 3 == 0:
        print("Fizz")
    elif i % 5 == 0:
        print("Buzz")
    else:
        print(i)
''',
rs='''fn main() {
    for i in 1..31 {
        if i % 15 == 0 {
            println!("FizzBuzz");
        } else if i % 3 == 0 {
            println!("Fizz");
        } else if i % 5 == 0 {
            println!("Buzz");
        } else {
            println!("{}", i);
        }
    }
}
''',
deem='''@i:1..30{print(i%15==0?"FizzBuzz":i%3==0?"Fizz":i%5==0?"Buzz":i)}
''')

TASKS["reverse_words"] = dict(
py='''def reverse_words(s):
    return " ".join(reversed(s.split()))

print(reverse_words("the quick brown fox jumps"))
''',
rs='''fn reverse_words(s: &str) -> String {
    s.split_whitespace().rev().collect::<Vec<_>>().join(" ")
}

fn main() {
    println!("{}", reverse_words("the quick brown fox jumps"));
}
''',
deem='''rw(s)=split(s,"")|rev|join(" ")
print(rw("the quick brown fox jumps"))
''')

TASKS["palindromes"] = dict(
py='''def is_palindrome(s):
    t = "".join(c.lower() for c in s if c.isalnum())
    return t == t[::-1]

words = ["Racecar", "hello", "A man a plan a canal Panama", "abcba", "xyz"]
print([w for w in words if is_palindrome(w)])
''',
rs='''fn is_palindrome(s: &str) -> bool {
    let t: Vec<char> = s.chars().filter(|c| c.is_alphanumeric()).map(|c| c.to_ascii_lowercase()).collect();
    t.iter().eq(t.iter().rev())
}

fn main() {
    let words = ["Racecar", "hello", "A man a plan a canal Panama", "abcba", "xyz"];
    let p: Vec<&str> = words.iter().filter(|w| is_palindrome(w)).cloned().collect();
    println!("{:?}", p);
}
''',
deem='''pal(s)={t=s|lower|replace(" ","") t==rev(t)}
print(["Racecar","hello","A man a plan a canal Panama","abcba","xyz"]|?pal(_))
''')

TASKS["word_freq"] = dict(
py='''text = "the cat and the hat and the bat sat on the mat"
counts = {}
for w in text.split():
    counts[w] = counts.get(w, 0) + 1
top = sorted(counts.items(), key=lambda kv: -kv[1])[:3]
for w, c in top:
    print(w, c)
''',
rs='''use std::collections::HashMap;

fn main() {
    let text = "the cat and the hat and the bat sat on the mat";
    let mut counts: HashMap<&str, usize> = HashMap::new();
    let mut order = Vec::new();
    for w in text.split_whitespace() {
        if !counts.contains_key(w) {
            order.push(w);
        }
        *counts.entry(w).or_insert(0) += 1;
    }
    order.sort_by_key(|w| std::cmp::Reverse(counts[w]));
    for w in order.iter().take(3) {
        println!("{} {}", w, counts[w]);
    }
}
''',
deem='''c=[:] @w:split("the cat and the hat and the bat sat on the mat",""){c[w]=(c[w]??0)+1}
@w:sortby(keys(c),\\k.-c[k])[0..2]{print(w,c[w])}
''')

TASKS["two_sum"] = dict(
py='''def two_sum(nums, target):
    seen = {}
    for i, x in enumerate(nums):
        if target - x in seen:
            return [seen[target - x], i]
        seen[x] = i
    return []

print(two_sum([2, 7, 11, 15], 9))
print(two_sum([3, 2, 4], 6))
''',
rs='''use std::collections::HashMap;

fn two_sum(nums: &[i64], target: i64) -> Vec<usize> {
    let mut seen = HashMap::new();
    for (i, &x) in nums.iter().enumerate() {
        if let Some(&j) = seen.get(&(target - x)) {
            return vec![j, i];
        }
        seen.insert(x, i);
    }
    vec![]
}

fn main() {
    println!("{:?}", two_sum(&[2, 7, 11, 15], 9));
    println!("{:?}", two_sum(&[3, 2, 4], 6));
}
''',
deem='''ts(xs,t)={s=[:] @i,x:xs{has(s,t-x)?^[s[t-x],i]; s[x]=i} []}
print(ts([2,7,11,15],9)) print(ts([3,2,4],6))
''')

TASKS["binary_search"] = dict(
py='''def binary_search(arr, target):
    lo, hi = 0, len(arr) - 1
    while lo <= hi:
        mid = (lo + hi) // 2
        if arr[mid] == target:
            return mid
        elif arr[mid] < target:
            lo = mid + 1
        else:
            hi = mid - 1
    return -1

data = [1, 3, 5, 7, 9, 11, 13]
print(binary_search(data, 9), binary_search(data, 4))
''',
rs='''fn binary_search(arr: &[i64], target: i64) -> i64 {
    let (mut lo, mut hi) = (0i64, arr.len() as i64 - 1);
    while lo <= hi {
        let mid = (lo + hi) / 2;
        if arr[mid as usize] == target {
            return mid;
        } else if arr[mid as usize] < target {
            lo = mid + 1;
        } else {
            hi = mid - 1;
        }
    }
    -1
}

fn main() {
    let data = [1, 3, 5, 7, 9, 11, 13];
    println!("{} {}", binary_search(&data, 9), binary_search(&data, 4));
}
''',
deem='''bs(a,t)={lo=0 hi=len(a)-1 @lo<=hi{m=(lo+hi)/2 a[m]==t?^m; a[m]<t?lo=m+1:hi=m-1} -1}
d=[1,3,5,7,9,11,13] print(bs(d,9),bs(d,4))
''')

TASKS["gcd_lcm"] = dict(
py='''def gcd(a, b):
    while b:
        a, b = b, a % b
    return a

def lcm(a, b):
    return a // gcd(a, b) * b

print(gcd(48, 18), lcm(4, 6), lcm(21, 6))
''',
rs='''fn gcd(mut a: i64, mut b: i64) -> i64 {
    while b != 0 {
        let t = b;
        b = a % b;
        a = t;
    }
    a
}

fn lcm(a: i64, b: i64) -> i64 {
    a / gcd(a, b) * b
}

fn main() {
    println!("{} {} {}", gcd(48, 18), lcm(4, 6), lcm(21, 6));
}
''',
deem='''gcd(a,b)=b==0?a:gcd(b,a%b)
lcm(a,b)=a/gcd(a,b)*b
print(gcd(48,18),lcm(4,6),lcm(21,6))
''')

TASKS["transpose"] = dict(
py='''m = [[1, 2, 3], [4, 5, 6]]
t = [[m[i][j] for i in range(len(m))] for j in range(len(m[0]))]
print(t)
''',
rs='''fn main() {
    let m = vec![vec![1, 2, 3], vec![4, 5, 6]];
    let t: Vec<Vec<i32>> = (0..m[0].len()).map(|j| (0..m.len()).map(|i| m[i][j]).collect()).collect();
    println!("{:?}", t);
}
''',
deem='''m=[[1,2,3],[4,5,6]]
print(0..<len(m[0])|:{j=_ 0..<len(m)|:m[_][j]})
''')

TASKS["temperature_table"] = dict(
py='''for c in range(0, 101, 20):
    f = c * 9 / 5 + 32
    print(f"{c}C = {f}F")
''',
rs='''fn main() {
    for c in (0..=100).step_by(20) {
        let f = c as f64 * 9.0 / 5.0 + 32.0;
        println!("{}C = {:?}F", c, f);
    }
}
''',
deem='''@i:0..5{c=i*20 print("{c}C = {float(c)*9.0/5.0+32.0}F")}
''')

TASKS["count_vowels"] = dict(
py='''def count_vowels(s):
    return sum(1 for ch in s.lower() if ch in "aeiou")

for s in ["Hello World", "Deem language", "rhythm"]:
    print(s, count_vowels(s))
''',
rs='''fn count_vowels(s: &str) -> usize {
    s.to_lowercase().chars().filter(|c| "aeiou".contains(*c)).count()
}

fn main() {
    for s in ["Hello World", "Deem language", "rhythm"] {
        println!("{} {}", s, count_vowels(s));
    }
}
''',
deem='''cv(s)=len(chars(lower(s))|?contains("aeiou",_))
@s:["Hello World","Deem language","rhythm"]{print(s,cv(s))}
''')

TASKS["moving_average"] = dict(
py='''def moving_average(xs, k):
    return [sum(xs[i:i + k]) / k for i in range(len(xs) - k + 1)]

print(moving_average([1.0, 2.0, 3.0, 4.0, 5.0, 6.0], 3))
''',
rs='''fn moving_average(xs: &[f64], k: usize) -> Vec<f64> {
    (0..=xs.len() - k).map(|i| xs[i..i + k].iter().sum::<f64>() / k as f64).collect()
}

fn main() {
    println!("{:?}", moving_average(&[1.0, 2.0, 3.0, 4.0, 5.0, 6.0], 3));
}
''',
deem='''ma(xs,k)=0..len(xs)-k|:sum(xs[_..<_+k])/float(k)
print(ma([1.0,2.0,3.0,4.0,5.0,6.0],3))
''')

TASKS["points_struct"] = dict(
py='''from dataclasses import dataclass
import math

@dataclass
class Point:
    x: float
    y: float

def dist(p):
    return math.sqrt(p.x * p.x + p.y * p.y)

pts = [Point(3.0, 4.0), Point(1.0, 1.0), Point(0.0, 2.0)]
for p in sorted(pts, key=dist):
    print(p.x, p.y, dist(p))
''',
rs='''#[derive(Debug, Clone, Copy)]
struct Point {
    x: f64,
    y: f64,
}

fn dist(p: &Point) -> f64 {
    (p.x * p.x + p.y * p.y).sqrt()
}

fn main() {
    let mut pts = vec![Point { x: 3.0, y: 4.0 }, Point { x: 1.0, y: 1.0 }, Point { x: 0.0, y: 2.0 }];
    pts.sort_by(|a, b| dist(a).partial_cmp(&dist(b)).unwrap());
    for p in &pts {
        println!("{:?} {:?} {:?}", p.x, p.y, dist(p));
    }
}
''',
deem='''P{x:float,y:float}
d(p)=sqrt(p.x*p.x+p.y*p.y)
@p:sortby([P(3,4),P(1,1),P(0,2)],d){print(p.x,p.y,d(p))}
''')

TASKS["json_users"] = dict(
py='''import json

data = json.loads('[{"name": "Ann", "age": 31}, {"name": "Bob", "age": 25}, {"name": "Cid", "age": 40}]')
ages = [u["age"] for u in data]
print(len(data), sum(ages) / len(ages), max(data, key=lambda u: u["age"])["name"])
''',
rs=None,
deem='''d=json('[{"name": "Ann", "age": 31}, {"name": "Bob", "age": 25}, {"name": "Cid", "age": 40}]')
a=d|:int(_.age) print(len(d),float(sum(a))/float(len(a)),str(sortby(d,\\u.-int(u.age))[0].name))
''')

TASKS["merge_sorted"] = dict(
py='''def merge(a, b):
    i = j = 0
    out = []
    while i < len(a) and j < len(b):
        if a[i] <= b[j]:
            out.append(a[i])
            i += 1
        else:
            out.append(b[j])
            j += 1
    return out + a[i:] + b[j:]

print(merge([1, 4, 9], [2, 3, 10, 12]))
''',
rs='''fn merge(a: &[i64], b: &[i64]) -> Vec<i64> {
    let (mut i, mut j) = (0, 0);
    let mut out = Vec::new();
    while i < a.len() && j < b.len() {
        if a[i] <= b[j] {
            out.push(a[i]);
            i += 1;
        } else {
            out.push(b[j]);
            j += 1;
        }
    }
    out.extend_from_slice(&a[i..]);
    out.extend_from_slice(&b[j..]);
    out
}

fn main() {
    println!("{:?}", merge(&[1, 4, 9], &[2, 3, 10, 12]));
}
''',
deem='''mg(a,b)={i=0 j=0 o=[] @i<len(a)&&j<len(b){a[i]<=b[j]?{o+=[a[i]] i+=1}:{o+=[b[j]] j+=1}} o+a[i..<len(a)]+b[j..<len(b)]}
print(mg([1,4,9],[2,3,10,12]))
''')

TASKS["dedupe"] = dict(
py='''def dedupe(xs):
    seen = set()
    out = []
    for x in xs:
        if x not in seen:
            seen.add(x)
            out.append(x)
    return out

print(dedupe([3, 1, 3, 2, 1, 5, 2]))
''',
rs='''use std::collections::HashSet;

fn dedupe(xs: &[i64]) -> Vec<i64> {
    let mut seen = HashSet::new();
    xs.iter().filter(|x| seen.insert(**x)).cloned().collect()
}

fn main() {
    println!("{:?}", dedupe(&[3, 1, 3, 2, 1, 5, 2]));
}
''',
deem='''dd(xs)={s=[:] o=[] @x:xs{!has(s,x)?{s[x]=true o+=[x]}} o}
print(dd([3,1,3,2,1,5,2]))
''')

TASKS["caesar"] = dict(
py='''def caesar(s, k):
    out = []
    for ch in s:
        if "a" <= ch <= "z":
            out.append(chr((ord(ch) - 97 + k) % 26 + 97))
        else:
            out.append(ch)
    return "".join(out)

enc = caesar("hello world", 3)
print(enc, caesar(enc, -3))
''',
rs='''fn caesar(s: &str, k: i32) -> String {
    s.chars()
        .map(|c| if c.is_ascii_lowercase() { (((c as i32 - 97 + k).rem_euclid(26)) + 97) as u8 as char } else { c })
        .collect()
}

fn main() {
    let enc = caesar("hello world", 3);
    println!("{} {}", enc, caesar(&enc, -3));
}
''',
deem='''cs(s,k)=chars(s)|:(_>="a"&&_<="z"?chr((ord(_)-97+k)%26+97):_)|join("")
e=cs("hello world",3) print(e,cs(e,-3))
''')

# --- the 10 execution-benchmark programs are added from benchmarks/execution/tasks/*
