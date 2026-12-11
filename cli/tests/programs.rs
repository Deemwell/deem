//! End-to-end correctness tests: every program in tests/programs is run under
//! many optimiser configurations and must produce exactly the expected output.
//! The formatter and the binary format must round-trip without changing behaviour.

use deem_compiler as c;
use deem_compiler::opt::{OptConfig, PASSES};
use deem_runtime::{Interp, Options};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

static CWD: Mutex<()> = Mutex::new(());

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").canonicalize().unwrap()
}

fn run_module(m: &c::ir::Module, jit: bool, par: bool) -> String {
    let m = m.clone();
    deem_runtime::with_big_stack(move || {
        let mut it = Interp::new(&m, Options { parallel: par, ..Default::default() }).capture();
        let mut _keep = None;
        if jit {
            if let Ok(j) = deem_backend::jit(&m) {
                it.native = j.entries.clone();
                _keep = Some(j);
            }
        }
        let r = if _keep.is_some() { it.run_main_jit().0 } else { it.run_main() };
        let mut out = it.output();
        if let Err(e) = r {
            out += &e.render();
        }
        out
    })
}

fn programs() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(root().join("tests/programs"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().map(|e| e == "deem").unwrap_or(false) && p.with_extension("out").exists())
        .collect();
    v.sort();
    v
}

fn expected(p: &Path) -> String {
    std::fs::read_to_string(p.with_extension("out")).unwrap().replace("\r\n", "\n")
}

fn configs() -> Vec<(String, OptConfig)> {
    let mut v = vec![("O0".to_string(), OptConfig::level(0)), ("O1".into(), OptConfig::level(1)), ("O2".into(), OptConfig::level(2))];
    for (p, _) in PASSES {
        let mut only = OptConfig::level(0);
        only.apply(p);
        v.push((format!("only:{}", p), only));
        let mut without = OptConfig::level(2);
        without.apply(&format!("-{}", p));
        v.push((format!("without:{}", p), without));
    }
    for (_, c) in v.iter_mut() {
        c.verify = true;
    }
    v
}

#[test]
fn programs_produce_expected_output_under_all_optimisation_configs() {
    let _g = CWD.lock().unwrap();
    std::env::set_current_dir(root().join("tests/programs")).unwrap();
    let mut failures = Vec::new();
    let mut checked = 0;
    for p in programs() {
        let want = expected(&p);
        let fe = c::load_file(p.to_str().unwrap()).unwrap_or_else(|(sm, d)| panic!("{}", sm.render(&d)));
        for (name, cfg) in configs() {
            let (m, _) = c::compile(&fe.program, &cfg).unwrap_or_else(|d| panic!("{}: {}", p.display(), fe.sm.render(&d)));
            for par in [true, false] {
                let got = run_module(&m, false, par);
                checked += 1;
                if got != want {
                    failures.push(format!("{} [{} par={}]\n--- expected\n{}--- got\n{}", p.display(), name, par, want, got));
                }
            }
        }
    }
    assert!(failures.is_empty(), "{} failure(s):\n{}", failures.len(), failures.join("\n"));
    assert!(checked > 100, "only {} runs", checked);
}

#[test]
fn jit_matches_interpreter() {
    let _g = CWD.lock().unwrap();
    std::env::set_current_dir(root().join("tests/programs")).unwrap();
    for p in programs() {
        let fe = c::load_file(p.to_str().unwrap()).unwrap();
        for lvl in [0, 2] {
            let (m, _) = c::compile(&fe.program, &OptConfig::level(lvl)).unwrap();
            assert_eq!(run_module(&m, true, true), expected(&p), "JIT output differs for {} at -O{}", p.display(), lvl);
        }
    }
}

#[test]
fn binary_format_round_trip() {
    let _g = CWD.lock().unwrap();
    std::env::set_current_dir(root().join("tests/programs")).unwrap();
    for p in programs() {
        let fe = c::load_file(p.to_str().unwrap()).unwrap();
        let (m, _) = c::compile(&fe.program, &OptConfig::level(2)).unwrap();
        let bytes = c::binfmt::encode(&m, true);
        let m2 = c::binfmt::decode(&bytes).unwrap_or_else(|e| panic!("{}: {}", p.display(), e));
        assert_eq!(c::binfmt::encode(&m2, true), bytes, "re-encoding differs for {}", p.display());
        assert_eq!(run_module(&m2, false, true), expected(&p), "binary round trip changed output of {}", p.display());
    }
    let fe = c::load_source("x.deem", "print(1)".into()).ok().unwrap();
    let (m, _) = c::compile(&fe.program, &OptConfig::level(2)).unwrap();
    let mut b = c::binfmt::encode(&m, true);
    let n = b.len();
    b[n - 2] ^= 0xff;
    assert!(c::binfmt::decode(&b).unwrap_err().contains("checksum"));
    let mut v = c::binfmt::encode(&m, true);
    v[4] = 99;
    assert!(c::binfmt::decode(&v).unwrap_err().contains("version"));
}

#[test]
fn formatter_round_trip_preserves_behaviour() {
    let _g = CWD.lock().unwrap();
    std::env::set_current_dir(root().join("tests/programs")).unwrap();
    for p in programs() {
        let src = std::fs::read_to_string(&p).unwrap();
        for pretty in [false, true] {
            let toks = c::lexer::lex(&src, 0).unwrap();
            let mut id = 0;
            let items = c::parser::parse_file(&toks, &mut id).unwrap();
            let text = if pretty { c::format::pretty(&items) } else { c::format::compact(&items) };
            let toks2 = c::lexer::lex(&text, 0).unwrap_or_else(|d| panic!("{} formatted text does not lex: {}\n{}", p.display(), d.msg, text));
            let mut id2 = 0;
            let items2 = c::parser::parse_file(&toks2, &mut id2).unwrap_or_else(|d| panic!("{} formatted text does not parse: {} at {}\n{}", p.display(), d.msg, d.span.lo, text));
            let text2 = if pretty { c::format::pretty(&items2) } else { c::format::compact(&items2) };
            assert_eq!(text, text2, "formatter not idempotent for {}", p.display());
            let fe = c::load_source(p.to_str().unwrap(), text.clone()).unwrap_or_else(|(sm, d)| panic!("{}", sm.render(&d)));
            let (m, _) = c::compile(&fe.program, &OptConfig::level(2)).unwrap();
            assert_eq!(run_module(&m, false, true), expected(&p), "formatted ({}) program behaves differently: {}\n{}", if pretty { "pretty" } else { "compact" }, p.display(), text);
        }
    }
}

#[test]
fn compile_errors_have_expected_codes() {
    let dir = root().join("tests/errors");
    let mut n = 0;
    for e in std::fs::read_dir(&dir).unwrap() {
        let p = e.unwrap().path();
        if p.extension().map(|e| e != "deem").unwrap_or(true) {
            continue;
        }
        let src = std::fs::read_to_string(&p).unwrap();
        let want = src.lines().next().unwrap().trim_start_matches("// expect:").trim().to_string();
        let got = match c::load_source(p.to_str().unwrap(), src.clone()) {
            Err((_, d)) => d.code.to_string(),
            Ok(fe) => match c::to_ir(&fe.program) {
                Err(d) => d.code.to_string(),
                Ok(_) => "OK".into(),
            },
        };
        assert_eq!(got, want, "{}", p.display());
        n += 1;
    }
    assert!(n >= 10);
}

#[test]
fn every_diagnostic_is_valid_json() {
    let dir = root().join("tests/errors");
    for e in std::fs::read_dir(&dir).unwrap() {
        let p = e.unwrap().path();
        if p.extension().map(|e| e != "deem").unwrap_or(true) {
            continue;
        }
        let src = std::fs::read_to_string(&p).unwrap();
        let (sm, d) = match c::load_source(p.to_str().unwrap(), src) {
            Err(x) => x,
            Ok(fe) => match c::to_ir(&fe.program) {
                Err(d) => (fe.sm, d),
                Ok(_) => continue,
            },
        };
        let j = sm.to_json(&d);
        assert!(j.starts_with('{') && j.ends_with('}') && j.contains("\"line\":"), "{}", j);
    }
}
