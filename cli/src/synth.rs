//! `deem synth prog.deem --examples=ex.json`: the model writes *what* is needed, the system
//! searches *how*. Two modes, both checked against example inputs and outputs:
//! - holes: every `$` / `$name` in the program is filled with candidates of the expected type
//!   (variables in scope, small constants, library functions applied to them);
//! - repair: a program that fails to compile or prints the wrong answer is changed by small
//!   edits (an operator, a comparison, `..` / `..<`, an integer constant +-1, a function for
//!   another of the same arity, a variable for another) — one edit, then two.
//! The first program (fewest edits, cheapest kinds first) that passes every example wins.
//! Output: one JSON line `{"ok":..,"program":..,"edits":[..],"tried":n,"ms":t}`.

use super::Args;
use deem_compiler as c;
use deem_compiler::diag::json_str;
use deem_runtime::interp::{Replay, STOP};
use deem_runtime::{Interp, Options};
use std::collections::HashSet;
use std::process::exit;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

#[derive(Clone)]
struct Example {
    input: String,
    output: String,
}

#[derive(PartialEq, Debug)]
enum Verdict {
    NoCompile,
    Wrong,
    Pass,
}

/// deadline of the candidate being run, in ms since START (0: none)
static DEADLINE: AtomicU64 = AtomicU64::new(0);

fn norm(s: &str) -> String {
    s.replace("\r\n", "\n").replace('\'', "\"").trim().to_string()
}

fn compile(src: &str) -> Option<c::ir::Module> {
    let fe = c::load_source("<synth>", src.to_string()).ok()?;
    c::compile(&fe.program, &c::opt::OptConfig::level(1)).ok().map(|(m, _)| m)
}

fn run(m: &c::ir::Module, ex: &Example, start: Instant, limit_ms: u64) -> Option<String> {
    let mut it = Interp::new(m, Options { parallel: false, ..Default::default() }).capture();
    let feed: std::collections::VecDeque<String> = ex.input.lines().map(|l| format!("{}\n", l)).collect();
    it.replay = Some(std::sync::Mutex::new(Replay { feed, closed: true, ..Default::default() }));
    STOP.store(false, Ordering::Relaxed);
    DEADLINE.store(start.elapsed().as_millis() as u64 + limit_ms, Ordering::Relaxed);
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| it.run_main()));
    DEADLINE.store(0, Ordering::Relaxed);
    match r {
        Ok(Ok(_)) => Some(it.output()),
        _ => None,
    }
}

fn verdict(src: &str, exs: &[Example], start: Instant) -> Verdict {
    let Some(m) = compile(src) else { return Verdict::NoCompile };
    for ex in exs {
        match run(&m, ex, start, 300) {
            Some(out) if norm(&out) == norm(&ex.output) => {}
            _ => return Verdict::Wrong,
        }
    }
    Verdict::Pass
}

/// Arity of a built-in from its signature `name(A,B)->R` (commas at depth 1).
fn arity(sig: &str) -> usize {
    let Some(open) = sig.find('(') else { return 0 };
    let mut depth = 0;
    let mut n = 0;
    let mut any = false;
    for ch in sig[open..].chars() {
        match ch {
            '(' | '[' => {
                depth += 1;
                if depth == 1 {
                    continue;
                }
            }
            ')' | ']' => {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            ',' if depth == 1 => n += 1,
            _ => {}
        }
        if depth >= 1 {
            any = true;
        }
    }
    if any {
        n + 1
    } else {
        0
    }
}

/// Functions a call may be swapped for: pure built-ins and the library concepts, by arity.
fn function_table() -> Vec<(String, usize)> {
    let mut v: Vec<(String, usize)> = c::builtins::ALL
        .iter()
        .filter(|b| !b.effectful() && !b.name().starts_with("deem__"))
        // one entry per alternative signature: `(T,T)->T | ([T])->T`
        .flat_map(|b| b.signature().split(" | ").map(move |sg| (b.name().to_string(), arity(sg))).collect::<Vec<_>>())
        .collect();
    if let Some(text) = c::std_dir().map(|d| d.join("concepts.deem")).and_then(|p| std::fs::read_to_string(p).ok()) {
        for line in text.lines() {
            // `name(a,b)=...` at the start of a line
            let Some(p) = line.find('(') else { continue };
            let name = &line[..p];
            if name.is_empty() || !name.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '_') || !name.chars().next().unwrap().is_ascii_alphabetic() {
                continue;
            }
            let Some(q) = line[p..].find(')') else { continue };
            if !line[p + q..].starts_with(")=") {
                continue;
            }
            let params = &line[p + 1..p + q];
            let n = if params.trim().is_empty() { 0 } else { params.split(',').count() };
            v.push((name.to_string(), n));
        }
    }
    v.sort();
    v.dedup();
    // common functions first: a short example is matched by many programs, the usual one is
    // the likely intent (`sum`, not `maxsub`, for "1 5 3 -> 9")
    v.sort_by_key(|f| (rank(&f.0), f.0.clone()));
    v
}

/// Frequency rank of a function in Deem code unrelated to the benchmark tasks (tests/programs,
/// execution benchmarks): `synth_prior.txt`, most used first.
fn rank(name: &str) -> usize {
    static PRIOR: &str = include_str!("synth_prior.txt");
    PRIOR.split_whitespace().position(|n| n == name).unwrap_or(10_000)
}

struct Tok {
    lo: usize,
    hi: usize,
    text: String,
}

fn tokens(src: &str) -> Vec<Tok> {
    let Ok(toks) = c::lexer::lex(src, 0) else { return vec![] };
    toks.iter()
        .filter(|t| t.span.hi > t.span.lo && (t.span.hi as usize) <= src.len())
        .map(|t| Tok { lo: t.span.lo as usize, hi: t.span.hi as usize, text: src[t.span.lo as usize..t.span.hi as usize].to_string() })
        .collect()
}

const GROUPS: &[&[&str]] = &[
    &["<", "<=", ">", ">=", "==", "!="],
    &["+", "-", "*", "/", "%"],
    &["..", "..<"],
    &["&&", "||"],
    &["|:", "|?"],
    &["+=", "-=", "*="],
];

/// One edit: (token index, replacement, kind cost)
type Edit = (usize, String, u8);

fn edits(src: &str, toks: &[Tok], funcs: &[(String, usize)]) -> Vec<Edit> {
    let fnames: HashSet<&str> = funcs.iter().map(|f| f.0.as_str()).collect();
    // variables: identifiers that are not functions and are bound somewhere (`x=`, `@x:`, params)
    let mut vars: Vec<String> = vec![];
    for (i, t) in toks.iter().enumerate() {
        let next = toks.get(i + 1).map(|n| n.text.as_str()).unwrap_or("");
        let is_ident = t.text.chars().next().map(|ch| ch.is_ascii_alphabetic() || ch == '_').unwrap_or(false) && t.text.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '_');
        if is_ident && !fnames.contains(t.text.as_str()) && (next == "=" || next == ":" || next == ",") && !vars.contains(&t.text) {
            vars.push(t.text.clone());
        }
    }
    for implicit in ["line", "nums", "ws"] {
        if toks.iter().any(|t| t.text == implicit) && !vars.iter().any(|v| v == implicit) {
            vars.push(implicit.to_string());
        }
    }
    let mut out: Vec<Edit> = vec![];
    for (i, t) in toks.iter().enumerate() {
        let txt = t.text.as_str();
        for g in GROUPS {
            if g.contains(&txt) {
                for alt in g.iter().filter(|a| **a != txt) {
                    out.push((i, alt.to_string(), 0));
                }
            }
        }
        if let Ok(v) = txt.parse::<i64>() {
            let mut alts = vec![v + 1, v - 1, 0, 1, 2];
            alts.retain(|a| *a != v && *a >= 0);
            alts.dedup();
            for a in alts {
                out.push((i, a.to_string(), 1));
            }
        }
        let next = toks.get(i + 1);
        let called = next.map(|n| n.text == "(" && n.lo == t.hi).unwrap_or(false);
        let piped = i > 0 && matches!(toks[i - 1].text.as_str(), "|" | "|:" | "|?" | ".");
        let ars: Vec<usize> = funcs.iter().filter(|f| f.0 == txt).map(|f| f.1).collect();
        if !ars.is_empty() {
            if called || piped {
                let mut seen = HashSet::new();
                for (g, gar) in funcs {
                    if ars.contains(gar) && g != txt && seen.insert(g.clone()) {
                        out.push((i, g.clone(), 3));
                    }
                }
            }
        } else if vars.iter().any(|v| v == txt) && !(next.map(|n| n.text == "=").unwrap_or(false)) {
            for v in &vars {
                if v != txt {
                    out.push((i, v.clone(), 2));
                }
            }
        }
    }
    let _ = src;
    out.sort_by_key(|e| e.2);
    out
}

fn apply(src: &str, toks: &[Tok], es: &[&Edit]) -> String {
    let mut es: Vec<&&Edit> = es.iter().collect();
    es.sort_by_key(|e| std::cmp::Reverse(toks[e.0].lo));
    let mut s = src.to_string();
    for e in es {
        let t = &toks[e.0];
        s.replace_range(t.lo..t.hi, &e.1);
    }
    s
}

/// Candidates for one hole: variables in scope, small constants, functions applied to them.
fn hole_fillers(h: &c::typeck::HoleInfo, funcs: &[(String, usize)]) -> Vec<String> {
    let mut v: Vec<String> = h.locals.clone();
    let int_like = h.expected == "int" || h.expected.starts_with("any");
    if int_like {
        v.extend(["0", "1", "2"].iter().map(|s| s.to_string()));
        for l in &h.locals {
            v.push(format!("{}+1", l));
            v.push(format!("{}-1", l));
        }
    }
    if h.expected == "bool" {
        v.extend(["true".to_string(), "false".to_string()]);
    }
    let mut names: Vec<String> = h.functions.iter().map(|f| f.split('(').next().unwrap_or("").to_string()).collect();
    if names.is_empty() || h.expected.starts_with("any") {
        // result type unknown: every pure function (type-checking drops the misfits)
        names = funcs.iter().map(|f| f.0.clone()).collect();
    }
    names.dedup();
    let unary: Vec<&String> = names.iter().filter(|f| funcs.iter().any(|g| &g.0 == *f && g.1 == 1)).collect();
    let args = h.locals_all();
    for f in &unary {
        for l in &args {
            v.push(format!("{}|{}", l, f));
        }
    }
    // two-step pipelines `x|f|g`
    for f in &unary {
        for g in &unary {
            for l in &args {
                v.push(format!("{}|{}|{}", l, f, g));
            }
        }
    }
    for f in names.iter().filter(|f| funcs.iter().any(|g| &g.0 == *f && g.1 == 2)) {
        for a in &args {
            for b in args.iter().map(|x| x.as_str()).chain(["0", "1", "2"]) {
                v.push(format!("{}({},{})", f, a, b));
            }
        }
    }
    let mut seen = HashSet::new();
    v.retain(|x| seen.insert(x.clone()));
    v
}

trait AllLocals {
    fn locals_all(&self) -> Vec<String>;
}
impl AllLocals for c::typeck::HoleInfo {
    fn locals_all(&self) -> Vec<String> {
        // the hole lists the variables of its own type; for function arguments any will do
        let mut v = self.locals.clone();
        for n in ["line", "nums", "ws"] {
            if !v.iter().any(|x| x == n) {
                v.push(n.to_string());
            }
        }
        v
    }
}

fn report(ok: bool, program: &str, what: &[String], tried: usize, start: Instant) -> ! {
    println!(
        "{{\"ok\":{},\"program\":{},\"edits\":[{}],\"tried\":{},\"ms\":{}}}",
        ok,
        json_str(program),
        what.iter().map(|s| json_str(s)).collect::<Vec<_>>().join(","),
        tried,
        start.elapsed().as_millis()
    );
    exit(if ok { 0 } else { 1 })
}

pub fn cmd_synth(a: Args) {
    let path = a.pos.get(1).cloned().unwrap_or_else(|| {
        eprintln!("usage: deem synth prog.deem --examples=ex.json [--budget=ms]");
        exit(64)
    });
    let src = std::fs::read_to_string(&path).unwrap_or_else(|e| {
        eprintln!("cannot read {}: {}", path, e);
        exit(66)
    });
    let flag = |k: &str| a.flags.iter().find_map(|f| f.strip_prefix(&format!("--{}=", k)).map(|s| s.to_string()));
    let exs: Vec<Example> = {
        let p = flag("examples").unwrap_or_else(|| {
            eprintln!("--examples=ex.json is required: [[input, output], ...]");
            exit(64)
        });
        let text = std::fs::read_to_string(&p).unwrap_or_default();
        match deem_runtime::json::parse(&text) {
            Ok(v) => v
                .to_vec()
                .iter()
                .filter_map(|p| {
                    let p = p.to_vec();
                    match (p.first(), p.get(1)) {
                        (Some(deem_runtime::Value::Str(i)), Some(deem_runtime::Value::Str(o))) => Some(Example { input: i.to_string(), output: o.to_string() }),
                        _ => None,
                    }
                })
                .collect(),
            Err(_) => vec![],
        }
    };
    if exs.is_empty() {
        eprintln!("no examples in --examples");
        exit(64)
    }
    // candidates are untrusted variations of a program: no file access at all
    *deem_runtime::builtins::ALLOWED_PATHS.lock().unwrap() = Some(vec![]);
    let budget: u64 = flag("budget").and_then(|s| s.parse().ok()).unwrap_or(20_000);
    let start = Instant::now();
    // watchdog: stops a candidate that runs past its deadline (loops, deep recursion)
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_millis(5));
        let d = DEADLINE.load(Ordering::Relaxed);
        if d != 0 && start.elapsed().as_millis() as u64 > d {
            STOP.store(true, Ordering::Relaxed);
        }
    });
    let funcs = function_table();
    let mut tried = 0usize;
    let over = |start: Instant| start.elapsed().as_millis() as u64 > budget;

    // holes mode
    if src.contains('$') {
        let holes = c::load_source("<synth>", src.clone()).ok().and_then(|fe| c::to_ir_with_holes(&fe.program).ok().map(|(tp, _)| tp.holes));
        let Some(holes) = holes.filter(|h| !h.is_empty()) else { report(false, &src, &["the holes do not type-check".into()], 0, start) };
        let fills: Vec<Vec<String>> = holes.iter().map(|h| hole_fillers(h, &funcs)).collect();
        let mut idx = vec![0usize; holes.len()];
        loop {
            // replace from the last hole backwards (spans stay valid)
            let mut s = src.clone();
            let mut order: Vec<usize> = (0..holes.len()).collect();
            order.sort_by_key(|&k| std::cmp::Reverse(holes[k].span.lo));
            let mut what = vec![];
            for k in order {
                let Some(f) = fills[k].get(idx[k]) else { report(false, &src, &["no candidate fits a hole".into()], tried, start) };
                s.replace_range(holes[k].span.lo as usize..holes[k].span.hi as usize, f);
                what.push(format!("{} -> {}", holes[k].name.clone().map(|n| format!("${}", n)).unwrap_or("$".into()), f));
            }
            tried += 1;
            if verdict(&s, &exs, start) == Verdict::Pass {
                report(true, &s, &what, tried, start);
            }
            // next combination (odometer)
            let mut k = 0;
            loop {
                if k == idx.len() {
                    report(false, &src, &["no combination of hole candidates passes the examples".into()], tried, start);
                }
                idx[k] += 1;
                if idx[k] < fills[k].len() {
                    break;
                }
                idx[k] = 0;
                k += 1;
            }
            if over(start) {
                report(false, &src, &["search budget exhausted".into()], tried, start);
            }
        }
    }

    // repair mode
    if verdict(&src, &exs, start) == Verdict::Pass {
        report(true, &src, &[], 1, start);
    }
    let toks = tokens(&src);
    let es = edits(&src, &toks, &funcs);
    let describe = |e: &Edit| format!("{} -> {}", toks[e.0].text, e.1);
    for e in &es {
        if over(start) {
            report(false, &src, &["search budget exhausted".into()], tried, start);
        }
        let s = apply(&src, &toks, &[e]);
        tried += 1;
        if verdict(&s, &exs, start) == Verdict::Pass {
            report(true, &s, &[describe(e)], tried, start);
        }
    }
    // two edits: cheap kinds only (operators, constants, ranges)
    let cheap: Vec<&Edit> = es.iter().filter(|e| e.2 <= 1).collect();
    for (x, e1) in cheap.iter().enumerate() {
        for e2 in cheap.iter().skip(x + 1) {
            if e1.0 == e2.0 {
                continue;
            }
            if over(start) {
                report(false, &src, &["search budget exhausted".into()], tried, start);
            }
            let s = apply(&src, &toks, &[e1, e2]);
            tried += 1;
            if verdict(&s, &exs, start) == Verdict::Pass {
                report(true, &s, &[describe(e1), describe(e2)], tried, start);
            }
        }
    }
    report(false, &src, &["no edit of one or two tokens passes the examples".into()], tried, start)
}
