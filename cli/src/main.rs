//! `deem` command-line tool.

mod ai;
mod limits;
mod synth;

#[global_allocator]
static ALLOC: limits::Counting = limits::Counting;

use deem_compiler as c;
use deem_compiler::diag::{json_str, Diag, SourceMap};
use deem_compiler::opt::OptConfig;
use deem_runtime::{Interp, Options};
use std::process::exit;
use std::time::Instant;

const HELP: &str = "Deem — AI-native programming language (v0.1)

usage: deem <command> [args]

  run <file.deem|file.deemb> [opts] [-- args]   run a program
  run -e \"<code>\"                             run code given on the command line
  check <file> [--json]                       parse + type-check, report errors
  inspect <file> <what> [opts]                show internals; what = --tokens --ast --types
                                              --ir --opt-ir --graph --dot --report --builtins
  format <file> [--pretty|--compact] [--write]
  compile <file.deem> [-o out.deemb]           compile to the Deem binary format
  build <file.deem> [-o out.exe] [--llvm]       native executable; picks LLVM (rustc) > Cranelift runner automatically; --llvm requires rustc
  doctor                                      which build backends are available (rustc, Cranelift, OS/arch)
  tokens <file>                               token statistics of the source

AI-agent tools (compiler answers questions about code):
  outline <file> [--json]                     one line per function: types, purity, effects, calls, size, hash
  query <file> def|callers|callees|uses|effects <name> [--json]
  slice <file> <fn>                           minimal source needed to understand <fn>
  grep '<pattern>' <files..>                  structural search, `_` = any expression
  view <file> [--budget=N]                    token-budgeted view (outline + most used bodies)
  index [dir]                                 incremental project index -> dir/.deem/index.json
  fix <file> [--write] [--json]               apply machine-applicable fixes until it checks
  patch <file> <ops.json> [--write] [--json]  structural edits: rename/replace_fn/add_fn/delete_fn
  test <file|dir>                             run executable examples (`//> expr`)
  check --prefix <file>                       is a partial program a valid prefix? (streaming)
  benchmark [args]                            run the benchmark suite (benchmarks/run.py)
  init [dir]                                  create a new project
  prompt [--full|--core|--cache-hint]         print the language pack to give a model (default --full); --cache-hint: caching note

options:
  -O0 -O1 -O2          optimisation level (default -O2)
  --opt=+pass,-pass    toggle passes (inline constfold strength cse licm unroll dce schedule)
  --jit                compile eligible functions to native code (Cranelift)
  --no-par             disable automatic parallelism
  --stats              print execution statistics to stderr
  --time               print compile/run timings to stderr
  --json               machine-readable diagnostics (JSON)
  --ai                 AI diagnostics: one line `CODE line:col slots => \"fix\"@span` (catalog: spec/errors.json); also DEEM_FORMAT=ai
  --sandbox            run: forbid all effects except print; --allow=fs,time,rand,args,input
  --untrusted          run: --sandbox + limits (10 s, 1024 MB, 1024 KB output) for model-written code
  --timeout=S --max-mem=MB --max-out=KB   run: resource limits (exit code 3 when exceeded)
  --allow-path=DIR     run: file builtins may only touch DIR (repeatable; enforced at run time)
  --manifest           check: print the effects manifest (effects, files read/written) as JSON; run: print it to stderr
  --profile            run: per-function calls/time as JSON on stderr (+ why not native)
";

struct Args {
    pos: Vec<String>,
    flags: Vec<String>,
    prog_args: Vec<String>,
    out: Option<String>,
    eval: Option<String>,
    /// module payload found appended to this executable (built by `deem build` without rustc)
    bundled: Option<Vec<u8>>,
}

fn parse_args() -> Args {
    let mut a = Args { pos: vec![], flags: vec![], prog_args: vec![], out: None, eval: None, bundled: None };
    let mut it = std::env::args().skip(1);
    while let Some(x) = it.next() {
        if x == "--" {
            a.prog_args.extend(it.by_ref());
            break;
        } else if x == "-o" {
            a.out = it.next();
        } else if x == "-e" {
            a.eval = it.next();
        } else if x == "--ai" {
            std::env::set_var("DEEM_FORMAT", "ai");
            a.flags.push(x);
        } else if x.starts_with('-') {
            a.flags.push(x);
        } else {
            a.pos.push(x);
        }
    }
    a
}

impl Args {
    fn has(&self, f: &str) -> bool {
        self.flags.iter().any(|x| x == f)
    }
    fn opt_config(&self) -> OptConfig {
        let mut lvl = 2;
        for f in &self.flags {
            match f.as_str() {
                "-O0" => lvl = 0,
                "-O1" => lvl = 1,
                "-O2" | "-O3" => lvl = 2,
                _ => {}
            }
        }
        let mut cfg = OptConfig::level(lvl);
        for f in &self.flags {
            if let Some(spec) = f.strip_prefix("--opt=") {
                cfg.apply(spec);
            }
        }
        if self.has("--verify") {
            cfg.verify = true;
        }
        cfg
    }
}

/// AI mode (`--ai` or env DEEM_FORMAT=ai): diagnostics as one compact line, no prose.
pub(crate) fn ai_mode() -> bool {
    std::env::var("DEEM_FORMAT").map(|v| v == "ai").unwrap_or(false)
}

fn report_diag(sm: &SourceMap, d: &Diag, json: bool) -> ! {
    if ai_mode() {
        println!("{}", c::errcat::ai_line(sm, d));
    } else if json {
        println!("{{\"ok\":false,\"errors\":[{}]}}", sm.to_json(d));
    } else {
        eprint!("{}", sm.render(d));
    }
    exit(1)
}

fn load(a: &Args, json: bool) -> c::Frontend {
    let r = if let Some(code) = &a.eval {
        c::load_source("<eval>", code.clone())
    } else {
        let Some(path) = a.pos.get(1) else {
            eprintln!("error: missing input file");
            exit(64)
        };
        c::load_file(path)
    };
    match r {
        Ok(fe) => fe,
        Err((sm, d)) => report_diag(&sm, &d, json),
    }
}

fn compile(a: &Args, fe: &c::Frontend, json: bool) -> (c::ir::Module, c::opt::Report) {
    match c::compile(&fe.program, &a.opt_config()) {
        Ok(r) => r,
        Err(d) => report_diag(&fe.sm, &d, json),
    }
}

fn cmd_run(mut a: Args) {
    let json = a.has("--json");
    let t0 = Instant::now();
    let module = if let Some(data) = a.bundled.take() {
        c::binfmt::decode(&data).unwrap_or_else(|e| {
            eprintln!("error: {}", e);
            exit(1)
        })
    } else if a.eval.is_none() && a.pos.get(1).map(|p| p.ends_with(".deemb")).unwrap_or(false) {
        let data = std::fs::read(&a.pos[1]).unwrap_or_else(|e| {
            eprintln!("error: {}", e);
            exit(1)
        });
        c::binfmt::decode(&data).unwrap_or_else(|e| {
            eprintln!("error: {}", e);
            exit(1)
        })
    } else {
        let tl = Instant::now();
        let fe = load(&a, json);
        let tl = tl.elapsed();
        let tc = Instant::now();
        let (tp, mut m) = match c::to_ir(&fe.program) { Ok(r) => r, Err(d) => report_diag(&fe.sm, &d, json) };
        let tir = tc.elapsed();
        let _ = tp;
        let to = Instant::now();
        c::opt::run(&mut m, &a.opt_config());
        if std::env::var("DEEM_PHASES").is_ok() { eprintln!("load {:.2} ir {:.2} opt {:.2} funcs {}", tl.as_secs_f64()*1e3, tir.as_secs_f64()*1e3, to.elapsed().as_secs_f64()*1e3, m.funcs.len()); }
        m
    };
    let t_compile = t0.elapsed();
    if a.has("--manifest") {
        eprintln!("manifest: {}", ai::manifest(&module));
    }
    ai::sandbox_check(&a, &module);
    ai::install_allowed_paths(&a);
    limits::Limits::from_flags(&a.flags).install();
    let profile = a.has("--profile");
    let opts = Options { parallel: !a.has("--no-par"), profile, args: a.prog_args.clone(), ..Default::default() };
    let use_jit = a.has("--jit");
    let stats = a.has("--stats");
    let timing = a.has("--time");
    let code = deem_runtime::with_big_stack(move || {
        let module = module;
        let mut it = Interp::new(&module, opts);
        let mut jit_info = String::new();
        let mut _jit_keep = None;
        if use_jit {
            let t = Instant::now();
            match deem_backend::jit(&module) {
                Ok(j) => {
                    let n = j.entries.iter().filter(|e| e.is_some()).count();
                    it.native = j.entries.clone();
                    jit_info = format!("jit: {} of {} functions native ({:.2} ms)", n, module.funcs.len(), t.elapsed().as_secs_f64() * 1e3);
                    _jit_keep = Some(j);
                }
                Err(e) => jit_info = format!("jit unavailable: {}", e),
            }
        }
        let t1 = Instant::now();
        // native code holds ints in registers: on overflow the run is replayed in the interpreter
        let r = if _jit_keep.is_some() {
            let (r, replayed) = it.run_main_jit();
            if replayed {
                jit_info.push_str(" (an int outgrew 64 bits: replayed in the interpreter)");
            }
            r
        } else {
            it.run_main()
        };
        let t_run = t1.elapsed();
        if profile {
            ai::print_profile(&it, &module);
        }
        if timing || stats {
            if !jit_info.is_empty() {
                eprintln!("{}", jit_info);
            }
        }
        if timing {
            eprintln!("time: compile {:.2} ms, run {:.2} ms", t_compile.as_secs_f64() * 1e3, t_run.as_secs_f64() * 1e3);
        }
        if stats {
            use std::sync::atomic::Ordering::Relaxed;
            eprintln!(
                "stats: parallel maps {}, parallel call groups {}",
                it.stats.par_maps.load(Relaxed),
                it.stats.par_calls.load(Relaxed)
            );
        }
        match r {
            Ok(_) => 0,
            Err(e) => {
                it.flush();
                let repair = c::errcat::runtime_repair(e.code, &e.msg);
                if json {
                    let mut j = e.to_json();
                    if let Some(r) = &repair {
                        j.pop();
                        j += &format!(",\"repair\":{}}}", json_str(r));
                    }
                    println!("{{\"ok\":false,\"runtime_error\":{}}}", j);
                } else {
                    if ai_mode() {
                        println!("{}", e.ai_line());
                    } else {
                        eprint!("{}", e.render());
                        if let Some(r) = &repair {
                            eprintln!("   = try: {}", r);
                        }
                    }
                }
                2
            }
        }
    });
    exit(code)
}

fn cmd_check(a: Args) {
    let json = a.has("--json");
    if a.has("--prefix") {
        return ai::prefix(&a);
    }
    let fe = load(&a, json);
    if json {
        if let Some(h) = ai::holes_json(&fe) {
            println!("{}", h);
            exit(1);
        }
    }
    match c::to_ir(&fe.program) {
        Ok((tp, m)) => {
            let fns = tp.func_names.len();
            if a.has("--manifest") {
                println!("{}", ai::manifest(&m));
                return;
            }
            if json {
                println!("{{\"ok\":true,\"functions\":{},\"instances\":{},\"tokens\":{}}}", fns, m.funcs.len(), fe.token_count);
            } else {
                println!("ok: {} function(s), {} IR function instance(s), {} tokens", fns, m.funcs.len(), fe.token_count);
            }
        }
        Err(d) => report_diag(&fe.sm, &d, json),
    }
}

fn sexpr_items(items: &[c::ast::Item]) -> String {
    use c::ast::*;
    fn e(x: &Expr) -> String {
        use ExprKind::*;
        match &x.kind {
            Int(v) => v.to_string(),
            Float(v) => format!("{:?}", v),
            Bool(b) => b.to_string(),
            Str(_) => format!("(str {})", x.children().iter().map(|c| e(c)).collect::<Vec<_>>().join(" ")),
            Name(n) => n.clone(),
            Hole => "_".into(),
            Binary(op, a, b) => format!("({} {} {})", op.text(), e(a), e(b)),
            Unary(op, a) => format!("({} {})", if *op == UnOp::Neg { "neg" } else { "not" }, e(a)),
            Call { callee, args, .. } => format!("(call {} {})", e(callee), args.iter().map(e).collect::<Vec<_>>().join(" ")),
            Field(a, f) => format!("(. {} {})", e(a), f),
            Lambda(ps, b) => format!("(lambda ({}) {})", ps.iter().map(|p| p.name.clone()).collect::<Vec<_>>().join(" "), e(b)),
            For { idx, var, iter, body } => format!("(for {}{} {} {})", idx.as_ref().map(|i| format!("{} ", i)).unwrap_or_default(), var, e(iter), e(body)),
            Block(stmts) => format!(
                "(block {})",
                stmts
                    .iter()
                    .map(|s| match s {
                        Stmt::Expr(x) => e(x),
                        Stmt::Assign { target, op, value, .. } => format!("({} {} {})", op.text(), e(target), e(value)),
                    })
                    .collect::<Vec<_>>()
                    .join(" ")
            ),
            k => {
                let name = format!("{:?}", k);
                let name = name.split(|c: char| !c.is_alphanumeric()).next().unwrap_or("?").to_lowercase();
                let ch = x.children();
                if ch.is_empty() {
                    name
                } else {
                    format!("({} {})", name, ch.iter().map(|c| e(c)).collect::<Vec<_>>().join(" "))
                }
            }
        }
    }
    let mut out = String::new();
    for it in items {
        out += &match it {
            Item::Import(n, _) => format!("(import {})", n),
            Item::Struct(s) => format!("(struct {} {})", s.name, s.fields.iter().map(|f| format!("({} {})", f.0, c::format::type_str(&f.1))).collect::<Vec<_>>().join(" ")),
            Item::Func(f) => format!("(fn {} ({}) {})", f.name, f.params.iter().map(|p| p.name.clone()).collect::<Vec<_>>().join(" "), e(&f.body)),
            Item::Stmt(Stmt::Expr(x)) => e(x),
            Item::Stmt(Stmt::Assign { target, op, value, .. }) => format!("({} {} {})", op.text(), e(target), e(value)),
        };
        out.push('\n');
    }
    out
}

fn cmd_inspect(a: Args) {
    let json = a.has("--json");
    if a.has("--builtins") {
        for b in c::builtins::ALL {
            println!("{:<9} {:<6} {}{}{}", b.name(), b.module(), b.signature(), if b.effectful() { "  [effect]" } else { "" }, if b.traps() { "  [may fail]" } else { "" });
        }
        return;
    }
    let fe = load(&a, json);
    if a.has("--tokens") {
        let src = &fe.sm.files[0].text;
        let toks = c::lexer::lex(src, 0).unwrap_or_else(|d| report_diag(&fe.sm, &d, json));
        for t in &toks {
            println!("{:>5}..{:<5} {:<3} {}", t.span.lo, t.span.hi, t.tok.kind_id(), match &t.tok {
                c::lexer::Tok::Str(_) => format!("STR {}", &src[t.span.lo as usize..t.span.hi as usize]),
                tk => format!("{:?}", tk),
            });
        }
        let bin = c::binfmt::encode_tokens(&toks);
        println!("-- {} tokens; text {} bytes; binary token stream {} bytes", toks.len() - 1, src.len(), bin.len());
        return;
    }
    if a.has("--ast") {
        print!("{}", sexpr_items(&fe.program.items));
        return;
    }
    if a.has("--types") {
        match c::typeck::check(&fe.program) {
            Ok(tp) => {
                let sn = tp.struct_names();
                for inst in &tp.insts {
                    if inst.canonical as usize != tp.insts.iter().position(|i| std::ptr::eq(i, inst)).unwrap() as usize {
                        continue;
                    }
                    let ps: Vec<String> = inst.params.iter().map(|&p| format!("{}:{}", inst.vars[p as usize].name, inst.vars[p as usize].ty.display(&sn))).collect();
                    println!("{}({}) -> {}", inst.name, ps.join(", "), inst.ret.display(&sn));
                    for v in &inst.vars {
                        if !inst.params.iter().any(|&p| inst.vars[p as usize].name == v.name) {
                            println!("    {} : {}{}", v.name, v.ty.display(&sn), if v.captured { "  (captured)" } else { "" });
                        }
                    }
                }
            }
            Err(d) => report_diag(&fe.sm, &d, json),
        }
        return;
    }
    if a.has("--ir") {
        match c::to_ir(&fe.program) {
            Ok((_, mut m)) => {
                c::opt::effects::run(&mut m);
                print!("{}", m.print())
            }
            Err(d) => report_diag(&fe.sm, &d, json),
        }
        return;
    }
    let (m, rep) = if a.has("--graph") || a.has("--dot") {
        // the graph is shown for unoptimised IR unless -O is given explicitly
        let explicit = a.flags.iter().any(|f| f.starts_with("-O") || f.starts_with("--opt"));
        let cfg = if explicit { a.opt_config() } else { OptConfig::level(0) };
        match c::compile(&fe.program, &cfg) {
            Ok(r) => r,
            Err(d) => report_diag(&fe.sm, &d, json),
        }
    } else {
        compile(&a, &fe, json)
    };
    if a.has("--opt-ir") {
        print!("{}", m.print());
    } else if a.has("--graph") {
        for fi in 0..m.funcs.len() {
            print!("{}", c::graph::text(&m, fi as u32));
        }
    } else if a.has("--dot") {
        let fi = m.funcs.iter().position(|f| a.flags.iter().any(|x| x == &format!("--fn={}", f.name))).unwrap_or(m.entry as usize);
        print!("{}", c::graph::dot(&m, fi as u32));
    } else {
        // --report (default)
        println!("instructions: {} -> {} ({:+.1}%)", rep.insts_before, rep.insts_after, (rep.insts_after as f64 / rep.insts_before.max(1) as f64 - 1.0) * 100.0);
        for p in &rep.passes {
            println!("  {:<10} changes={:<5} {:>7} µs  insts={}", p.name, p.changes, p.micros, p.insts_after);
        }
        for f in &m.funcs {
            println!("  fn {:<30} {:>4} insts  {}{}", f.name, f.inst_count(), if f.pure { "pure" } else { "effectful" }, if f.heavy { " heavy" } else { "" });
        }
    }
}

fn cmd_format(a: Args) {
    let fe = load(&a, false);
    let own_items: Vec<c::ast::Item> = {
        // format only the items of the main file (imports were inlined by the loader): re-parse the main file
        let src = &fe.sm.files[0].text;
        let toks = c::lexer::lex(src, 0).unwrap_or_else(|d| report_diag(&fe.sm, &d, false));
        let mut id = 0;
        c::parser::parse_file(&toks, &mut id).unwrap_or_else(|d| report_diag(&fe.sm, &d, false))
    };
    let out = if a.has("--pretty") { c::format::pretty(&own_items) } else { c::format::compact(&own_items) + "\n" };
    if a.has("--write") {
        std::fs::write(&a.pos[1], &out).expect("write");
    } else {
        print!("{}", out);
    }
}

fn cmd_compile(a: Args) {
    let fe = load(&a, false);
    let (m, _) = compile(&a, &fe, false);
    let bin = c::binfmt::encode(&m, true);
    let out = a.out.clone().unwrap_or_else(|| a.pos[1].trim_end_matches(".deem").to_string() + ".deemb");
    std::fs::write(&out, &bin).expect("write");
    let src_len: usize = fe.sm.files.iter().map(|f| f.text.len()).sum();
    println!("wrote {} ({} bytes; source {} bytes; {} functions)", out, bin.len(), src_len, m.funcs.len());
}

const BUNDLE_MAGIC: &[u8; 8] = b"DEEMBND1";

/// Payload (binary IR) appended to this executable by a rustc-less `deem build`, if any.
fn bundled_payload() -> Option<Vec<u8>> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(std::env::current_exe().ok()?).ok()?;
    let len = f.seek(SeekFrom::End(0)).ok()?;
    if len < 16 {
        return None;
    }
    f.seek(SeekFrom::End(-16)).ok()?;
    let mut t = [0u8; 16];
    f.read_exact(&mut t).ok()?;
    if &t[8..] != BUNDLE_MAGIC {
        return None;
    }
    let n = u64::from_le_bytes(t[..8].try_into().ok()?);
    if n + 16 > len {
        return None;
    }
    f.seek(SeekFrom::Start(len - 16 - n)).ok()?;
    let mut data = vec![0u8; n as usize];
    f.read_exact(&mut data).ok()?;
    Some(data)
}

fn rustc_works(p: &std::path::Path) -> Option<String> {
    let o = std::process::Command::new(p).arg("--version").output().ok()?;
    if o.status.success() { Some(String::from_utf8_lossy(&o.stdout).trim().to_string()) } else { None }
}

/// Finds a usable `rustc`: env DEEM_RUSTC (explicit, no fallback when it is wrong), then
/// RUSTC, then PATH, then ~/.cargo/bin. Returns (path, version line).
fn find_rustc() -> Option<(std::path::PathBuf, String)> {
    if let Ok(p) = std::env::var("DEEM_RUSTC") {
        let p = std::path::PathBuf::from(p);
        return rustc_works(&p).map(|v| (p, v));
    }
    let mut cands: Vec<std::path::PathBuf> = vec![];
    if let Ok(p) = std::env::var("RUSTC") {
        cands.push(p.into());
    }
    cands.push("rustc".into());
    if let Some(h) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) {
        let b = std::path::Path::new(&h).join(".cargo").join("bin");
        cands.push(b.join("rustc.exe"));
        cands.push(b.join("rustc"));
    }
    cands.into_iter().find_map(|p| rustc_works(&p).map(|v| (p, v)))
}

/// Self-contained executable without a Rust toolchain: a copy of this binary with the
/// compiled module appended; at start-up it finds the payload and runs it (JIT).
fn bundle(m: &c::ir::Module, out: &str) -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut bytes = std::fs::read(&exe).map_err(|e| e.to_string())?;
    if bytes.len() >= 16 && &bytes[bytes.len() - 8..] == BUNDLE_MAGIC {
        return Err("this executable is itself a built program".into());
    }
    let payload = c::binfmt::encode(m, true);
    bytes.extend_from_slice(&payload);
    bytes.extend_from_slice(&(payload.len() as u64).to_le_bytes());
    bytes.extend_from_slice(BUNDLE_MAGIC);
    std::fs::write(out, &bytes).map_err(|e| format!("cannot write {}: {}", out, e))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(out, std::fs::Permissions::from_mode(0o755));
    }
    Ok(format!("wrote {} (runner: deem + {} bytes of program, Cranelift JIT at start-up)", out, payload.len()))
}

fn cmd_build(a: Args) {
    let fe = load(&a, false);
    let (m, _) = compile(&a, &fe, false);
    let out = a.out.clone().unwrap_or_else(|| a.pos[1].trim_end_matches(".deem").to_string() + ".exe");
    let rustc = find_rustc();
    if let Some((p, _)) = &rustc {
        std::env::set_var("RUSTC", p);
    }
    let built = if a.has("--llvm") {
        if rustc.is_none() {
            eprintln!("error: --llvm needs `rustc` (not found on PATH, in ~/.cargo/bin or via DEEM_RUSTC). Install Rust: https://rustup.rs, or build without --llvm");
            exit(1)
        }
        deem_backend::aot_llvm(&m, &out)
    } else if rustc.is_some() {
        deem_backend::aot_llvm(&m, &out).or_else(|e1| deem_backend::aot(&m, &out).map_err(|e2| format!("{}\n(Cranelift path: {})", e1, e2))).or_else(|e| bundle(&m, &out).map_err(|_| e))
    } else {
        eprintln!("note: rustc not found: built with Cranelift; install Rust for maximum speed: https://rustup.rs");
        bundle(&m, &out)
    };
    match built {
        Ok(info) => println!("{}", info),
        Err(e) => {
            eprintln!("error: {}", e);
            exit(1)
        }
    }
}

/// `deem doctor`: which build backends work on this machine.
fn cmd_doctor() {
    println!("deem 0.1.0 on {} {}", std::env::consts::OS, std::env::consts::ARCH);
    match find_rustc() {
        Some((p, v)) => {
            println!("rustc: {} ({})", v, p.display());
            println!("backend llvm (deem build --llvm): available");
        }
        None => {
            println!("rustc: not found (looked at DEEM_RUSTC, RUSTC, PATH, ~/.cargo/bin)");
            println!("backend llvm (deem build --llvm): unavailable; install Rust for maximum speed: https://rustup.rs");
        }
    }
    println!("backend cranelift (deem build, deem run --jit): {}", if deem_backend::JIT_SUPPORTED { "available" } else { "not on this platform yet (programs run in the interpreter)" });
    println!("build default: {}", if find_rustc().is_some() { "llvm, then cranelift" } else { "cranelift runner (no Rust toolchain needed)" });
}

fn cmd_tokens(a: Args) {
    let fe = load(&a, false);
    let src = &fe.sm.files[0].text;
    let toks = c::lexer::lex(src, 0).unwrap_or_else(|d| report_diag(&fe.sm, &d, false));
    let compact = c::format::compact(&fe.program.items);
    println!("{{\"file\":{},\"bytes\":{},\"chars\":{},\"deem_tokens\":{},\"compact_bytes\":{}}}", json_str(&a.pos[1]), src.len(), src.chars().count(), toks.len() - 1, compact.len());
}

fn cmd_init(a: Args) {
    let dir = a.pos.get(1).cloned().unwrap_or_else(|| ".".into());
    let _ = std::fs::create_dir_all(&dir);
    let main = std::path::Path::new(&dir).join("main.deem");
    if main.exists() {
        eprintln!("{} already exists", main.display());
        exit(1);
    }
    std::fs::write(&main, "// Deem program — run with: deem run main.deem\nsq(x)=x*x\nxs=1..10|:sq(_)\nprint(\"sum of squares: {xs|sum}\")\n").expect("write");
    println!("created {}", main.display());
}

const PROMPT_FULL: &str = include_str!("../../spec/prompt_step9_gap.txt");
const PROMPT_CORE: &str = include_str!("../../spec/prompt_core300_gap.txt");
const CACHE_HINT: &str = "Put this text first in the system prompt and keep it byte-identical between requests, with the task only in the user message, so the provider's prompt cache (cache_control on Anthropic, automatic prefix caching elsewhere) serves it at about 0.1x input price.";

/// `deem prompt [--full|--core|--cache-hint]`: the recommended language pack for a model.
fn cmd_prompt(a: Args) {
    if a.has("--cache-hint") {
        println!("{}", CACHE_HINT);
    } else if a.has("--core") {
        println!("{}", PROMPT_CORE.trim());
    } else {
        println!("{}", PROMPT_FULL.trim());
    }
}

fn main() {
    let mut a = parse_args();
    if let Some(data) = bundled_payload() {
        // a program built by `deem build` without rustc: run the appended module
        a.bundled = Some(data);
        a.pos = vec!["run".into()];
        a.flags = vec!["--jit".into()];
        a.prog_args = std::env::args().skip(1).collect();
        return cmd_run(a);
    }
    let raw: Vec<String> = std::env::args().skip(1).collect();
    if raw.len() == 1 && matches!(raw[0].as_str(), "--version" | "-V") {
        return println!("deem {} (binary format v{})", env!("CARGO_PKG_VERSION"), c::binfmt::FORMAT_VERSION);
    }
    let cmd = a.pos.first().cloned().unwrap_or_default();
    if a.eval.is_some() && cmd.is_empty() {
        return cmd_run(a);
    }
    match cmd.as_str() {
        "run" => cmd_run(a),
        "check" => cmd_check(a),
        "synth" => deem_runtime::with_big_stack(move || synth::cmd_synth(a)),
        "inspect" => cmd_inspect(a),
        "format" | "fmt" => cmd_format(a),
        "compile" => cmd_compile(a),
        "build" => cmd_build(a),
        "doctor" => cmd_doctor(),
        "tokens" => cmd_tokens(a),
        "init" => cmd_init(a),
        "prompt" => cmd_prompt(a),
        "outline" => ai::outline(a),
        "query" => ai::query(a),
        "slice" => ai::slice(a),
        "grep" => ai::grep(a),
        "view" => ai::view(a),
        "index" => ai::index(a),
        "fix" => ai::fix(a),
        "patch" => ai::patch(a),
        "test" => ai::test(a),
        "benchmark" | "bench" => {
            let st = std::process::Command::new("py").args(["-3.12", "benchmarks/run.py"]).args(&a.pos[1..]).status();
            match st {
                Ok(s) => exit(s.code().unwrap_or(1)),
                Err(e) => {
                    eprintln!("cannot start the benchmark runner (Python 3): {}", e);
                    exit(1)
                }
            }
        }
        "" | "help" | "--help" | "-h" => print!("{}", HELP),
        "version" | "--version" => println!("deem {} (binary format v{})", env!("CARGO_PKG_VERSION"), c::binfmt::FORMAT_VERSION),
        o => {
            eprintln!("unknown command `{}`\n\n{}", o, HELP);
            exit(64)
        }
    }
}
