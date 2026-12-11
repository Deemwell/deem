//! Tests of the AI-agent tooling through the real `deem` binary.

use std::path::{Path, PathBuf};
use std::process::Command;

fn deem() -> Command {
    Command::new(env!("CARGO_BIN_EXE_deem"))
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").canonicalize().unwrap()
}

fn tmpdir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("deem_ai_tests_{}_{}", name, std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn run(cmd: &mut Command) -> (i32, String, String) {
    let o = cmd.output().unwrap();
    (o.status.code().unwrap_or(-1), String::from_utf8_lossy(&o.stdout).replace("\r\n", "\n"), String::from_utf8_lossy(&o.stderr).replace("\r\n", "\n"))
}

#[test]
fn outline_lists_functions_effects_and_calls() {
    let p = root().join("tests/programs/algorithms.deem");
    let (code, out, _) = run(deem().arg("outline").arg(&p));
    assert_eq!(code, 0);
    assert!(out.contains("queens(n) (int)->int  pure heavy") && out.contains("calls:place"), "{}", out);
    assert!(out.contains("collatz(n) (int)->int  pure heavy native"), "{}", out);
    assert!(out.contains("main: effects:io.print"), "{}", out);
    let (_, js, _) = run(deem().arg("outline").arg("--json").arg(&p));
    assert!(js.starts_with("{\"file\":") && js.contains("\"called_by\":[\"queens\"]"), "{}", js);
}

#[test]
fn query_slice_grep() {
    let p = root().join("tests/programs/algorithms.deem");
    let (_, callers, _) = run(deem().args(["query"]).arg(&p).args(["callers", "place"]));
    assert_eq!(callers.trim(), "queens");
    let (_, sl, _) = run(deem().arg("slice").arg(&p).arg("queens"));
    assert!(sl.contains("queens(n)=") && sl.contains("place(row,cols,n)=") && !sl.contains("sieve"), "{}", sl);
    // the slice is a self-contained program
    let d = tmpdir("slice");
    let f = d.join("s.deem");
    std::fs::write(&f, sl + "print(queens(6))\n").unwrap();
    let (c, o, e) = run(deem().arg("run").arg(&f));
    assert_eq!((c, o.trim()), (0, "4"), "{}", e);
    let (c, g, _) = run(deem().arg("grep").arg("xs[_]>xs[_]").arg(&p));
    assert_eq!(c, 0);
    assert!(g.contains("[bubble]  xs[j]>xs[j+1]"), "{}", g);
}

#[test]
fn fix_repairs_typical_model_mistakes_without_a_model() {
    let d = tmpdir("fix");
    let f = d.join("broken.deem");
    std::fs::write(&f, "x=len([1]) y=2.5\nprint(x+y, lne([1,2]), True)\nprint(3\u{d7}2)\n_w=[1,2\n").unwrap();
    let (c, _, e) = run(deem().arg("fix").arg("--write").arg(&f));
    assert_eq!(c, 0, "{}", e);
    // `x+y` (int+float) is valid since int/float mixing became float; 4 repairs remain
    assert!(e.matches("fixed").count() >= 4, "{}", e);
    let (c, o, _) = run(deem().arg("run").arg(&f));
    assert_eq!(c, 0);
    assert_eq!(o, "3.5 2 true\n6\n");
}

#[test]
fn typed_holes_report_type_and_candidates() {
    let (c, o, _) = run(deem().args(["check", "--json", "-e", "f(xs)={n=len(xs) s=$total s/n} print(f([1,2]))"]));
    assert_eq!(c, 1);
    assert!(o.contains("\"name\":\"total\"") && o.contains("\"expected\":\"int\"") && o.contains("n:int"), "{}", o);
}

#[test]
fn prefix_check_distinguishes_incomplete_from_invalid() {
    let d = tmpdir("prefix");
    let a = d.join("a.deem");
    std::fs::write(&a, "f(x)={y=x*").unwrap();
    let (_, o, _) = run(deem().args(["check", "--prefix"]).arg(&a));
    assert_eq!(o.trim(), "{\"ok\":true,\"complete\":false}");
    std::fs::write(&a, "f(x)={y=x*)").unwrap();
    let (c, o, _) = run(deem().args(["check", "--prefix"]).arg(&a));
    assert_eq!(c, 1);
    assert!(o.contains("\"ok\":false"));
}

#[test]
fn patch_examples_sandbox_profile() {
    let d = tmpdir("patch");
    let f = d.join("p.deem");
    std::fs::write(&f, "sq(x)=x*x\nprint(sq(3))\n").unwrap();
    let ops = d.join("ops.json");
    std::fs::write(&ops, r#"[{"op":"rename","from":"sq","to":"square"},{"op":"add_fn","code":"//> cube(2)==8\ncube(x)=x*x*x"}]"#).unwrap();
    let (c, _, e) = run(deem().arg("patch").arg(&f).arg(&ops).arg("--write"));
    assert_eq!(c, 0, "{}", e);
    let src = std::fs::read_to_string(&f).unwrap();
    assert!(src.contains("square(x)=x*x") && src.contains("print(square(3))") && src.contains("cube(x)"));
    let (c, o, _) = run(deem().arg("test").arg(&f));
    assert_eq!(c, 0, "{}", o);
    assert!(o.contains("1 passed, 0 failed"));
    // a broken patch is rejected and the file is left untouched
    std::fs::write(&ops, r#"[{"op":"replace_fn","name":"square","code":"square(x)=x+\"a\""}]"#).unwrap();
    let (c, _, _) = run(deem().arg("patch").arg(&f).arg(&ops).arg("--write"));
    assert_eq!(c, 1);
    assert_eq!(std::fs::read_to_string(&f).unwrap(), src);
    // sandbox
    let io = d.join("io.deem");
    std::fs::write(&io, "write(\"x.tmp\",\"1\") print(1)\n").unwrap();
    let (c, _, e) = run(deem().args(["run", "--sandbox"]).arg(&io));
    assert_eq!(c, 3);
    assert!(e.contains("E0700"));
    // profile
    let (c, _, e) = run(deem().args(["run", "-O0", "--profile"]).arg(&f));
    assert_eq!(c, 0);
    assert!(e.contains("{\"profile\":[") && e.contains("square"), "{}", e);
}

#[test]
fn cookbook_and_std_examples_pass() {
    for dir in ["examples/cookbook", "std", "examples/calc"] {
        let (c, o, e) = run(deem().arg("test").arg(root().join(dir)).current_dir(std::env::temp_dir()));
        assert_eq!(c, 0, "{}: {}{}", dir, o, e);
    }
}

#[test]
fn memoization_turns_exponential_recursion_linear() {
    // fib(90) without memoization would take centuries
    let src = "fib(n)=n<2?n:fib(n-1)+fib(n-2) print(fib(90))";
    for extra in [&[][..], &["--jit"][..]] {
        let (c, o, e) = run(deem().arg("run").args(extra).args(["-e", src]));
        assert_eq!(c, 0, "{}", e);
        assert_eq!(o.trim(), "2880067194370816120");
    }
    // the pass can be switched off and the program is still correct for small n
    let (_, o, _) = run(deem().args(["run", "--opt=all,-memo", "-e", "fib(n)=n<2?n:fib(n-1)+fib(n-2) print(fib(20))"]));
    assert_eq!(o.trim(), "6765");
}

#[test]
fn library_dates_match_calendar_1900_2100() {
    // reference: days-from-civil (Howard Hinnant); 1970-01-01 was a Thursday; Monday = 0
    fn days(y: i64, m: i64, d: i64) -> i64 {
        let y = if m <= 2 { y - 1 } else { y };
        let era = y.div_euclid(400);
        let yoe = y - era * 400;
        let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        era * 146097 + doe - 719468
    }
    let leap = |y: i64| y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    let mut exp = String::new();
    let names = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
    for y in 1900..=2100i64 {
        exp += &format!("{}\n", leap(y));
        for m in 1..=12i64 {
            let md = [31, if leap(y) { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31][(m - 1) as usize];
            let w1 = (days(y, m, 1) + 3).rem_euclid(7);
            exp += &format!("{} {}\n", md, w1);
            for d in [1, md] {
                let w = (days(y, m, d) + 3).rem_euclid(7);
                exp += &format!("{} {}\n", w, names[w as usize]);
            }
        }
    }
    let src = "@y:1900..2100{print(isleap(y)) @m:1..12{print(mdays(y,m), weekday(y,m,1)) @d:[1,mdays(y,m)]{print(weekday(y,m,d), dayname(y,m,d))}}}";
    let (c, o, e) = run(deem().arg("run").args(["-e", src]).current_dir(std::env::temp_dir()));
    assert_eq!(c, 0, "{}", e);
    assert_eq!(o, exp);
}
