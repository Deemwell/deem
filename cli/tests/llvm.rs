//! The LLVM path (`deem build --llvm`: Rust source compiled by `rustc -O`) must print exactly
//! what the interpreter prints. `tests/programs/llvm_*.deem` must compile on this path; every
//! other program in tests/programs is checked when it compiles. Skipped when `rustc` is missing.

use deem_compiler as c;
use deem_compiler::opt::OptConfig;
use std::path::{Path, PathBuf};
use std::process::Command;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").canonicalize().unwrap()
}

fn have_rustc() -> bool {
    Command::new(std::env::var("RUSTC").unwrap_or_else(|_| "rustc".into())).arg("--version").output().map(|o| o.status.success()).unwrap_or(false)
}

struct Run {
    built: bool,
    code: i32,
    out: String,
    err: String,
}

fn build_and_run(src_name: &str, src: &str, lvl: u8, tag: &str) -> Run {
    let fe = c::load_source(src_name, src.to_string()).unwrap_or_else(|(sm, d)| panic!("{}", sm.render(&d)));
    let (m, _) = c::compile(&fe.program, &OptConfig::level(lvl)).unwrap();
    let dir = std::env::temp_dir().join(format!("deem_llvm_test_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let exe = dir.join(format!("{}.exe", tag));
    if deem_backend::aot_llvm(&m, exe.to_str().unwrap()).is_err() {
        return Run { built: false, code: -1, out: String::new(), err: String::new() };
    }
    let o = Command::new(&exe).current_dir(root().join("tests/programs")).output().unwrap();
    let _ = std::fs::remove_file(&exe);
    Run { built: true, code: o.status.code().unwrap_or(-1), out: String::from_utf8_lossy(&o.stdout).replace("\r\n", "\n"), err: String::from_utf8_lossy(&o.stderr).into_owned() }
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

#[test]
fn llvm_programs_match_interpreter() {
    if !have_rustc() {
        eprintln!("rustc not found: LLVM path tests skipped");
        return;
    }
    let progs = programs();
    // one job per program (its levels run one after another: programs write files)
    let jobs: Vec<(PathBuf, bool)> = progs.iter().map(|p| (p.clone(), p.file_name().unwrap().to_string_lossy().starts_with("llvm_"))).collect();
    let threads = std::thread::available_parallelism().map(|t| t.get()).unwrap_or(4).clamp(1, 6);
    let next = std::sync::atomic::AtomicUsize::new(0);
    let fails = std::sync::Mutex::new(Vec::<String>::new());
    let compiled = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| loop {
                let k = next.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let Some((p, must)) = jobs.get(k) else { break };
                for lvl in if *must { vec![2u8, 0] } else { vec![2u8] } {
                let lvl = &lvl;
                let want = std::fs::read_to_string(p.with_extension("out")).unwrap().replace("\r\n", "\n");
                let src = std::fs::read_to_string(p).unwrap();
                let tag = format!("{}_O{}", p.file_stem().unwrap().to_string_lossy(), lvl);
                let r = build_and_run(p.to_str().unwrap(), &src, *lvl, &tag);
                let name = format!("{} -O{}", p.display(), lvl);
                if !r.built {
                    if *must {
                        fails.lock().unwrap().push(format!("{}: does not compile on the LLVM path", name));
                    }
                    break;
                }
                compiled.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                // a trap (64-bit overflow, error) is allowed only after a prefix of the expected output
                let ok = if r.code == 0 { r.out == want } else { r.code == 2 && want.starts_with(&r.out) && r.err.contains("runtime error[") && !*must };
                if !ok {
                    fails.lock().unwrap().push(format!("{} (exit {})\n--- expected\n{}--- got\n{}--- stderr\n{}", name, r.code, want, r.out, r.err));
                }
                }
            });
        }
    });
    let fails = fails.into_inner().unwrap();
    assert!(fails.is_empty(), "{} failure(s):\n{}", fails.len(), fails.join("\n"));
    assert!(compiled.load(std::sync::atomic::Ordering::SeqCst) >= 12, "too few programs compiled on the LLVM path");
}

#[test]
fn llvm_traps_keep_output_and_report_the_error() {
    if !have_rustc() {
        return;
    }
    let r = build_and_run("trap_key.deem", "m=[\"a\":1]\nprint(\"before\", m[\"a\"])\nprint(m[\"zz\"])\n", 2, "trap_key");
    assert!(r.built);
    assert_eq!((r.code, r.out.as_str()), (2, "before 1\n"));
    assert!(r.err.contains("R0102"), "{}", r.err);
    let r = build_and_run("trap_ovf.deem", "x=9223372036854775000\n@i:0..<10{x+=i*100}\nprint(x)\n", 2, "trap_ovf");
    assert!(r.built);
    assert_eq!(r.code, 2);
    assert!(r.err.contains("R0112"), "{}", r.err);
    let r = build_and_run("trap_par.deem", "w(x)={s=0 @i:0..<2000{s+=i/(x-37)} s}\nprint(\"p\")\nr=0..<100|:w(_)\nprint(r|sum)\n", 2, "trap_par");
    assert!(r.built);
    assert_eq!((r.code, r.out.as_str()), (2, "p\n"));
    assert!(r.err.contains("R0103"), "{}", r.err);
    // array views: the unchecked copy of a counted loop stops at the array length, the checked
    // loop then fails at the same iteration, after the same output (R0101)
    let r = build_and_run("trap_view.deem", "f(a,n)={@j:0..<n{print(j) a[j]=j*2} a}\nprint(f(fill(3,0),3))\nprint(f(fill(2,0),4))\n", 2, "trap_view");
    assert!(r.built);
    assert_eq!((r.code, r.out.as_str()), (2, "0\n1\n2\n[0, 2, 4]\n0\n1\n2\n"));
    assert!(r.err.contains("R0101"), "{}", r.err);
    let r = build_and_run("trap_view_le.deem", "a=fill(5,0) j=1 @j<=5{a[j]=a[j-1]+1 j+=2}\nprint(a)\n", 2, "trap_view_le");
    assert!(r.built);
    assert_eq!((r.code, r.out.as_str()), (2, ""));
    assert!(r.err.contains("R0101"), "{}", r.err);
    let r = build_and_run("trap_view_rd.deem", "s(a,b)={t=0 @j:0..<len(a){t+=a[j]*b[j]} t}\nprint(s([1,2],[3,4,5]))\nprint(s([1,2,3],[3,4]))\n", 2, "trap_view_rd");
    assert!(r.built);
    assert_eq!((r.code, r.out.as_str()), (2, "11\n"));
    assert!(r.err.contains("R0101"), "{}", r.err);
    let r = build_and_run("trap_view_ovf.deem", "c=9223372036854775806 p=fill(5,true) @k:0..<5{p[k]?{c+=1}}\nprint(c)\n", 2, "trap_view_ovf");
    assert!(r.built);
    assert_eq!(r.code, 2);
    assert!(r.err.contains("R0112"), "{}", r.err);
    let r = build_and_run("trap_int.deem", "print(int(\"12\"))\nprint(int(\"x1\"))\n", 2, "trap_int");
    assert!(r.built);
    assert_eq!((r.code, r.out.as_str()), (2, "12\n"));
    assert!(r.err.contains("R0201"), "{}", r.err);
}
