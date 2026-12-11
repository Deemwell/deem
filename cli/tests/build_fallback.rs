//! `deem build` without a Rust toolchain: DEEM_RUSTC points to a nonexistent file, so the
//! build must fall back to the Cranelift runner, say so, and the result must run correctly.
//! `--llvm` must fail with a clear message. `deem doctor` reports the backends.

use std::process::Command;

fn deem() -> Command {
    Command::new(env!("CARGO_BIN_EXE_deem"))
}

fn tmp(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("deem_fb_{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d.join(name)
}

#[test]
fn build_without_rustc_falls_back_and_runs() {
    let src = tmp("fb.deem");
    std::fs::write(&src, "sq(x)=x*x\nxs=1..10|:sq(_)\nprint(\"sum: {xs|sum}\")\n").unwrap();
    let exe = tmp("fb.exe");
    let o = deem().env("DEEM_RUSTC", tmp("no_such_rustc")).arg("build").arg(&src).arg("-o").arg(&exe).output().unwrap();
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(o.status.success(), "build failed: {}", err);
    assert!(err.contains("rustc not found: built with Cranelift"), "stderr: {}", err);
    let r = Command::new(&exe).output().unwrap();
    assert!(r.status.success());
    assert_eq!(String::from_utf8_lossy(&r.stdout).replace("\r\n", "\n"), "sum: 385\n");
}

#[test]
fn llvm_without_rustc_is_a_clear_error() {
    let src = tmp("fb2.deem");
    std::fs::write(&src, "print(1)\n").unwrap();
    let o = deem().env("DEEM_RUSTC", tmp("no_such_rustc")).arg("build").arg(&src).arg("--llvm").arg("-o").arg(tmp("fb2.exe")).output().unwrap();
    assert!(!o.status.success());
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(err.contains("--llvm needs `rustc`") && err.contains("rustup.rs"), "stderr: {}", err);
}

#[test]
fn doctor_lists_backends() {
    let o = deem().env("DEEM_RUSTC", tmp("no_such_rustc")).arg("doctor").output().unwrap();
    let out = String::from_utf8_lossy(&o.stdout);
    assert!(o.status.success());
    assert!(out.contains(std::env::consts::OS) && out.contains(std::env::consts::ARCH), "{}", out);
    assert!(out.contains("rustc: not found") && out.contains("llvm") && out.contains("cranelift"), "{}", out);
    let o = deem().arg("doctor").output().unwrap();
    assert!(String::from_utf8_lossy(&o.stdout).contains("backend cranelift"));
}
