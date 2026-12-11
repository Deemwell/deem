//! `deem prompt` and repair-oriented diagnostics (the `= try:` line / JSON `repair` field).

use std::path::{Path, PathBuf};
use std::process::Command;

fn deem() -> Command {
    Command::new(env!("CARGO_BIN_EXE_deem"))
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").canonicalize().unwrap()
}

fn run(cmd: &mut Command) -> (i32, String, String) {
    let o = cmd.output().unwrap();
    (o.status.code().unwrap_or(-1), String::from_utf8_lossy(&o.stdout).replace("\r\n", "\n"), String::from_utf8_lossy(&o.stderr).replace("\r\n", "\n"))
}

fn run_e(code: &str, extra: &[&str]) -> (i32, String, String) {
    run(deem().arg("run").arg("-e").arg(code).args(extra))
}

#[test]
fn prompt_prints_the_embedded_packs() {
    let full = std::fs::read_to_string(root().join("spec/prompt_step9_gap.txt")).unwrap().replace("\r\n", "\n");
    let core = std::fs::read_to_string(root().join("spec/prompt_core300_gap.txt")).unwrap().replace("\r\n", "\n");
    let (c, out, _) = run(deem().arg("prompt"));
    assert_eq!((c, out.trim()), (0, full.trim()));
    let (_, out, _) = run(deem().args(["prompt", "--full"]));
    assert_eq!(out.trim(), full.trim());
    let (_, out, _) = run(deem().args(["prompt", "--core"]));
    assert_eq!(out.trim(), core.trim());
    let (c, out, _) = run(deem().args(["prompt", "--cache-hint"]));
    assert_eq!(c, 0);
    assert_eq!(out.trim().lines().count(), 1);
    assert!(out.contains("cache"));
}

#[test]
fn branch_type_mismatch_has_repair() {
    let (c, _, err) = run_e("x=5 y=x>1?[1]:[\"a\"] y", &[]);
    assert_eq!(c, 1);
    assert!(err.contains("= try: give both branches one type"), "{err}");
}

#[test]
fn unknown_name_suggests_concept_with_signature() {
    let (_, _, err) = run_e("xs=[1,2] y=frq(xs) y", &[]);
    assert!(err.contains("did you mean `freq`?") && err.contains("= try: write `freq(xs)`"), "{err}");
    let (_, _, err) = run_e("x=wrods(\"a b\") x", &[]);
    assert!(err.contains("= try: write `words(s:str)`"), "{err}");
    let (_, _, err) = run_e("xs=[1] x=lenn(xs)", &[]);
    assert!(err.contains("did you mean `len`?") && err.contains("= try: write `len("), "{err}");
}

#[test]
fn unknown_variable_explains_scope() {
    let (_, _, err) = run_e("f(a)={@i:1..3{w=i} w} f(1)", &[]);
    assert!(err.contains("= try: a name made inside a loop"), "{err}");
}

#[test]
fn arity_errors_show_the_signature() {
    let (_, _, err) = run_e("min(1,2,3)", &[]);
    assert!(err.contains("= try: pass an array: min([a,b,c])"), "{err}");
    let (_, _, err) = run_e("freq([1],2)", &[]);
    assert!(err.contains("= try: call it as freq(xs)"), "{err}");
}

#[test]
fn type_and_syntax_errors_have_repairs() {
    let (_, _, err) = run_e("\"a\"+1", &[]);
    assert!(err.contains("= try: write \"{a}{b}\""), "{err}");
    let (_, _, err) = run_e("f=len f", &[]);
    assert!(err.contains("= try: call `len(x)` or pass `\\x.len(x)`"), "{err}");
    let (_, _, err) = run_e("x=\"a\\d\" x", &[]);
    assert!(err.contains("= try: for a literal backslash write `\\\\d`"), "{err}");
    let (_, _, err) = run_e("f(a,b)=a+b f(1 ])", &[]);
    assert!(err.contains("= try: separate arguments with `,`"), "{err}");
}

#[test]
fn runtime_errors_have_repairs() {
    let (c, _, err) = run_e("int(\"1|2\")", &[]);
    assert_eq!(c, 2);
    assert!(err.contains("= try: to read numbers out of text") && err.contains("a,b=ints(s)"), "{err}");
    let (_, _, err) = run_e("[\"a\":1][\"b\"]", &[]);
    assert!(err.contains("= try: read with a default: `m[k]??0`"), "{err}");
}

#[test]
fn json_diagnostics_carry_repair_and_stay_stable() {
    let (c, out, _) = run(deem().args(["check", "-e", "xs=[1] y=lenn(xs)", "--json"]));
    assert_eq!(c, 1);
    for k in ["\"code\":\"E0401\"", "\"msg\":", "\"line\":1", "\"col\":", "\"hint\":", "\"fix\":{", "\"repair\":\"write `len("] {
        assert!(out.contains(k), "{k} in {out}");
    }
    let (_, out, _) = run_e("int(\"1|2\")", &["--json"]);
    assert!(out.contains("\"runtime_error\":{\"code\":\"R0201\"") && out.contains("\"repair\":\""), "{out}");
}

#[test]
fn stdin_byte_order_mark_is_not_input() {
    use std::io::Write;
    use std::process::Stdio;
    for extra in [&[][..], &["--jit"][..]] {
        let mut c = deem().arg("run").arg("-e").arg("ws|rev").args(extra).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        c.stdin.take().unwrap().write_all("\u{FEFF}ab cd\n".as_bytes()).unwrap();
        let o = c.wait_with_output().unwrap();
        assert_eq!(String::from_utf8_lossy(&o.stdout).trim(), "cd ab", "{:?}", extra);
    }
}

#[test]
fn version_flag_prints_the_version() {
    for f in ["--version", "-V", "version"] {
        let (code, out, _) = run(deem().arg(f));
        assert_eq!(code, 0);
        assert!(out.starts_with("deem 0.1.0"), "{}: {}", f, out);
    }
}
