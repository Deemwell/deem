//! CLI commands for AI agents: outline, query, slice, grep, view, index, fix,
//! patch, test (executable examples), and the sandbox / profile helpers of `run`.

use super::{load, report_diag, Args};
use deem_compiler as c;
use deem_compiler::aitools;
use deem_compiler::diag::json_str;
use deem_runtime::{Interp, Options, Value};
use std::collections::HashMap;
use std::process::exit;

fn file_arg(a: &Args, k: usize) -> String {
    a.pos.get(k).cloned().unwrap_or_else(|| {
        eprintln!("error: missing argument");
        exit(64)
    })
}

fn outline_of(fe: &c::Frontend, json: bool) -> (aitools::Outline, c::ir::Module) {
    let (mut o, _tp, m) = aitools::outline(fe).unwrap_or_else(|d| report_diag(&fe.sm, &d, json));
    let ok = deem_backend::eligible(&m);
    for f in o.functions.iter_mut() {
        let ir: Vec<usize> = m.funcs.iter().enumerate().filter(|(_, g)| g.name == f.name || g.name.starts_with(&format!("{}<", f.name))).map(|(i, _)| i).collect();
        if !ir.is_empty() {
            f.native = Some(ir.iter().all(|&i| ok[i]));
        }
    }
    (o, m)
}

pub fn outline(a: Args) {
    let json = a.has("--json");
    let fe = load(&a, json);
    let (o, _) = outline_of(&fe, json);
    if json {
        println!("{}", o.json());
    } else {
        print!("{}", o.text());
    }
}

/// deem query <file> <def|callers|callees|uses|effects> <name>
pub fn query(a: Args) {
    let json = a.has("--json");
    let fe = load(&a, json);
    let what = file_arg(&a, 2);
    let name = file_arg(&a, 3);
    let (o, _) = outline_of(&fe, json);
    let f = o.functions.iter().find(|f| f.name == name);
    let pos = |sp: c::diag::Span| {
        let (l, col) = fe.sm.line_col(sp.file, sp.lo);
        format!("{}:{}:{}", fe.sm.path(sp.file), l, col)
    };
    match what.as_str() {
        "def" => match f {
            Some(f) => {
                let t = &fe.sm.files[f.span.file as usize].text[f.span.lo as usize..f.span.hi as usize];
                if json {
                    println!("{{\"name\":{},\"at\":{},\"signatures\":[{}],\"pure\":{},\"effects\":[{}],\"source\":{}}}", json_str(&f.name), json_str(&pos(f.span)), f.signatures.iter().map(|s| json_str(s)).collect::<Vec<_>>().join(","), f.pure, f.effects.iter().map(|s| json_str(s)).collect::<Vec<_>>().join(","), json_str(t));
                } else {
                    println!("// {}  {}  {}\n{}", pos(f.span), f.signatures.join(" | "), if f.pure { "pure" } else { "effectful" }, t);
                }
            }
            None => {
                eprintln!("no function `{}`", name);
                exit(1)
            }
        },
        "callers" | "callees" | "effects" => {
            let Some(f) = f else {
                eprintln!("no function `{}`", name);
                exit(1)
            };
            let v = match what.as_str() {
                "callers" => &f.called_by,
                "callees" => &f.calls,
                _ => &f.effects,
            };
            if json {
                println!("[{}]", v.iter().map(|s| json_str(s)).collect::<Vec<_>>().join(","));
            } else {
                println!("{}", v.join("\n"));
            }
        }
        "uses" => {
            let us = aitools::uses(&fe, &name);
            if json {
                println!("[{}]", us.iter().map(|(sp, k)| format!("{{\"at\":{},\"kind\":\"{}\"}}", json_str(&pos(*sp)), k)).collect::<Vec<_>>().join(","));
            } else {
                for (sp, k) in us {
                    println!("{}  {}", pos(sp), k);
                }
            }
        }
        _ => {
            eprintln!("query kinds: def callers callees uses effects");
            exit(64)
        }
    }
}

pub fn slice(a: Args) {
    let fe = load(&a, false);
    let name = file_arg(&a, 2);
    match aitools::slice(&fe, &name) {
        Some(s) => print!("{}", s),
        None => {
            eprintln!("no function `{}`", name);
            exit(1)
        }
    }
}

/// deem grep '<pattern>' <files...>
pub fn grep(a: Args) {
    let pat = file_arg(&a, 1);
    let mut n = 0;
    for path in &a.pos[2..] {
        let fe = match c::load_file(path) {
            Ok(fe) => fe,
            Err((sm, d)) => {
                eprint!("{}", sm.render(&d));
                continue;
            }
        };
        match aitools::grep(&fe, &pat) {
            Ok(hits) => {
                for (sp, text, owner) in hits {
                    if sp.file != 0 {
                        continue;
                    }
                    let (l, col) = fe.sm.line_col(sp.file, sp.lo);
                    println!("{}:{}:{}  [{}]  {}", path, l, col, owner, text.replace('\n', " "));
                    n += 1;
                }
            }
            Err(d) => {
                eprintln!("invalid pattern: {}", d.msg);
                exit(64)
            }
        }
    }
    if n == 0 {
        exit(1)
    }
}

pub fn view(a: Args) {
    let fe = load(&a, false);
    let budget = a.flags.iter().find_map(|f| f.strip_prefix("--budget=")).and_then(|b| b.parse().ok()).unwrap_or(1500);
    let (o, _) = outline_of(&fe, false);
    print!("{}", aitools::view(&fe, &o, budget));
}

/// deem index [dir] — incremental project index in <dir>/.deem/index.json
pub fn index(a: Args) {
    let dir = a.pos.get(1).cloned().unwrap_or_else(|| ".".into());
    let out_dir = std::path::Path::new(&dir).join(".deem");
    let out = out_dir.join("index.json");
    let old: HashMap<String, (String, String)> = std::fs::read_to_string(&out)
        .ok()
        .and_then(|t| deem_runtime::json::parse(&t).ok())
        .map(|v| {
            let mut m = HashMap::new();
            if let Value::Map(root) = v {
                if let Some(Value::Arr(files)) = root.get(&deem_runtime::value::Key::Str(deem_runtime::text::Text::new("files"))) {
                    for f in files.iter() {
                        if let Value::Map(fm) = f {
                            let g = |k: &str| match fm.get(&deem_runtime::value::Key::Str(deem_runtime::text::Text::new(k))) {
                                Some(Value::Str(s)) => s.to_string(),
                                _ => String::new(),
                            };
                            let mut s = String::new();
                            deem_runtime::json::write(&mut s, fm.get(&deem_runtime::value::Key::Str(deem_runtime::text::Text::new("outline"))).unwrap_or(&Value::Unit), &[]);
                            m.insert(g("path"), (g("hash"), s));
                        }
                    }
                }
            }
            m
        })
        .unwrap_or_default();
    let mut files = Vec::new();
    let mut stack = vec![std::path::PathBuf::from(&dir)];
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            let name = p.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            if p.is_dir() {
                if !name.starts_with('.') && name != "target" {
                    stack.push(p);
                }
            } else if name.ends_with(".deem") {
                files.push(p);
            }
        }
    }
    files.sort();
    let (mut reused, mut built, mut failed) = (0, 0, 0);
    let mut entries = Vec::new();
    for p in files {
        let path = p.to_string_lossy().replace('\\', "/");
        let text = std::fs::read_to_string(&p).unwrap_or_default();
        let h = aitools::fnv_hex(&text);
        if let Some((oh, ol)) = old.get(&path) {
            if *oh == h {
                entries.push(format!("{{\"path\":{},\"hash\":\"{}\",\"outline\":{}}}", json_str(&path), h, ol));
                reused += 1;
                continue;
            }
        }
        match c::load_source(&path, text) {
            Ok(fe) => match aitools::outline(&fe) {
                Ok((o, _, _)) => {
                    entries.push(format!("{{\"path\":{},\"hash\":\"{}\",\"outline\":{}}}", json_str(&path), h, o.json()));
                    built += 1;
                }
                Err(d) => {
                    entries.push(format!("{{\"path\":{},\"hash\":\"{}\",\"error\":{}}}", json_str(&path), h, fe.sm.to_json(&d)));
                    failed += 1;
                }
            },
            Err((sm, d)) => {
                entries.push(format!("{{\"path\":{},\"hash\":\"{}\",\"error\":{}}}", json_str(&path), h, sm.to_json(&d)));
                failed += 1;
            }
        }
    }
    let _ = std::fs::create_dir_all(&out_dir);
    std::fs::write(&out, format!("{{\"version\":1,\"files\":[{}]}}", entries.join(",\n"))).expect("write index");
    println!("indexed {} files ({} rebuilt, {} unchanged, {} with errors) -> {}", built + reused + failed, built, reused, failed, out.display());
}

/// deem fix <file> [--write] [--json]: apply machine-applicable fixes until the program checks.
pub fn fix(a: Args) {
    let json = a.has("--json");
    let path = file_arg(&a, 1);
    let mut text = std::fs::read_to_string(&path).unwrap_or_else(|e| {
        eprintln!("{}", e);
        exit(1)
    });
    let mut applied: Vec<String> = Vec::new();
    let mut remaining: Option<String> = None;
    for _ in 0..25 {
        let res = match c::load_source(&path, text.clone()) {
            Err((sm, d)) => Some((sm, d)),
            Ok(fe) => match c::to_ir(&fe.program) {
                Ok(_) => None,
                Err(d) => Some((fe.sm, d)),
            },
        };
        let Some((sm, d)) = res else { break };
        match (&d.fix, sm.apply_fix(&d)) {
            (Some(f), Some((0, new))) => {
                let (l, col) = sm.line_col(f.span.file, f.span.lo);
                applied.push(format!("{}:{} {} — {}", l, col, d.code, f.label));
                text = new;
            }
            _ => {
                remaining = Some(if json { sm.to_json(&d) } else { sm.render(&d) });
                break;
            }
        }
    }
    if a.has("--write") && !applied.is_empty() {
        std::fs::write(&path, &text).expect("write");
    }
    if json {
        println!("{{\"ok\":{},\"applied\":[{}],\"remaining\":{},\"source\":{}}}", remaining.is_none(), applied.iter().map(|s| json_str(s)).collect::<Vec<_>>().join(","), remaining.clone().unwrap_or("null".into()), json_str(&text));
    } else {
        for s in &applied {
            eprintln!("fixed {}", s);
        }
        if !a.has("--write") {
            print!("{}", text);
        }
        if let Some(r) = &remaining {
            eprint!("{}", r);
        }
    }
    exit(if remaining.is_none() { 0 } else { 1 })
}

fn jget<'v>(m: &'v Value, k: &str) -> Option<&'v Value> {
    match m {
        Value::Map(mm) => mm.get(&deem_runtime::value::Key::Str(deem_runtime::text::Text::new(k))),
        _ => None,
    }
}
fn jstr(m: &Value, k: &str) -> Option<String> {
    match jget(m, k) {
        Some(Value::Str(s)) => Some(s.to_string()),
        _ => None,
    }
}

/// deem patch <file> <ops.json> — structural edits: rename, replace_fn, add_fn, delete_fn.
pub fn patch(a: Args) {
    let json = a.has("--json");
    let path = file_arg(&a, 1);
    let ops_src = std::fs::read_to_string(file_arg(&a, 2)).unwrap_or_else(|e| {
        eprintln!("{}", e);
        exit(1)
    });
    let ops = deem_runtime::json::parse(&ops_src).unwrap_or_else(|e| {
        eprintln!("ops: {}", e.msg);
        exit(64)
    });
    let ops: Vec<Value> = match ops {
        Value::Arr(v) => (*v).clone(),
        m @ Value::Map(_) => vec![m],
        _ => vec![],
    };
    let mut text = std::fs::read_to_string(&path).expect("read");
    let mut log = Vec::new();
    for op in &ops {
        let kind = jstr(op, "op").unwrap_or_default();
        let toks = c::lexer::lex(&text, 0).unwrap_or_else(|d| {
            eprintln!("cannot patch a file that does not lex: {}", d.msg);
            exit(1)
        });
        let mut id = 0;
        let items = c::parser::parse_file(&toks, &mut id).ok();
        let find_fn = |name: &str| -> Option<(usize, usize)> {
            items.as_ref()?.iter().find_map(|it| match it {
                c::ast::Item::Func(f) if f.name == name => Some((f.span.lo as usize, f.span.hi as usize)),
                _ => None,
            })
        };
        match kind.as_str() {
            "rename" => {
                let (from, to) = (jstr(op, "from").unwrap_or_default(), jstr(op, "to").unwrap_or_default());
                let mut out = String::new();
                let mut last = 0;
                let mut n = 0;
                for t in &toks {
                    if let c::lexer::Tok::Ident(s) = &t.tok {
                        if *s == from {
                            out += &text[last..t.span.lo as usize];
                            out += &to;
                            last = t.span.hi as usize;
                            n += 1;
                        }
                    }
                }
                out += &text[last..];
                text = out;
                log.push(format!("rename {} -> {} ({} occurrences)", from, to, n));
            }
            "replace_fn" | "delete_fn" => {
                let name = jstr(op, "name").unwrap_or_default();
                let Some((lo, hi)) = find_fn(&name) else {
                    eprintln!("no function `{}`", name);
                    exit(1)
                };
                let code = if kind == "delete_fn" { String::new() } else { jstr(op, "code").unwrap_or_default() };
                text = format!("{}{}{}", &text[..lo], code.trim_end(), &text[hi..]);
                log.push(format!("{} {}", kind, name));
            }
            "add_fn" => {
                let code = jstr(op, "code").unwrap_or_default();
                text = format!("{}{}\n", if text.ends_with('\n') { text.clone() } else { text.clone() + "\n" }, code.trim_end());
                log.push("add_fn".into());
            }
            o => {
                eprintln!("unknown op `{}` (rename, replace_fn, add_fn, delete_fn)", o);
                exit(64)
            }
        }
    }
    let check = match c::load_source(&path, text.clone()) {
        Err((sm, d)) => Some(if json { sm.to_json(&d) } else { sm.render(&d) }),
        Ok(fe) => match c::to_ir(&fe.program) {
            Ok(_) => None,
            Err(d) => Some(if json { fe.sm.to_json(&d) } else { fe.sm.render(&d) }),
        },
    };
    if a.has("--write") && check.is_none() {
        std::fs::write(&path, &text).expect("write");
    }
    if json {
        println!("{{\"ok\":{},\"applied\":[{}],\"error\":{},\"source\":{}}}", check.is_none(), log.iter().map(|s| json_str(s)).collect::<Vec<_>>().join(","), check.clone().unwrap_or("null".into()), json_str(&text));
    } else {
        for l in &log {
            eprintln!("{}", l);
        }
        if let Some(e) = &check {
            eprint!("patched program does not check (file not written):\n{}", e);
        } else if !a.has("--write") {
            print!("{}", text);
        }
    }
    exit(if check.is_none() { 0 } else { 1 })
}

/// deem test <file|dir>: run executable examples `//> expr` (must be true).
pub fn test(a: Args) {
    let target = a.pos.get(1).cloned().unwrap_or_else(|| ".".into());
    let mut paths = Vec::new();
    let p = std::path::Path::new(&target);
    if p.is_dir() {
        let mut st = vec![p.to_path_buf()];
        while let Some(d) = st.pop() {
            for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
                let q = e.path();
                if q.is_dir() {
                    if !q.file_name().unwrap().to_string_lossy().starts_with('.') {
                        st.push(q)
                    }
                } else if q.extension().map(|x| x == "deem").unwrap_or(false) {
                    paths.push(q);
                }
            }
        }
    } else {
        paths.push(p.to_path_buf());
    }
    paths.sort();
    let (mut pass, mut fail) = (0, 0);
    for p in paths {
        let src = std::fs::read_to_string(&p).unwrap_or_default();
        let examples: Vec<(usize, String)> = src.lines().enumerate().filter_map(|(i, l)| l.trim_start().strip_prefix("//>").map(|e| (i + 1, e.trim().to_string()))).filter(|(_, e)| !e.is_empty()).collect();
        if examples.is_empty() {
            continue;
        }
        let mut prog = src.clone();
        prog.push('\n');
        for (k, (_, e)) in examples.iter().enumerate() {
            prog += &format!(";print(\"\\u0001EX{} \"+str(({})??false))\n", k, e).replace("\\u0001", "@@");
        }
        let name = p.to_string_lossy().to_string();
        let fe = match c::load_source(&name, prog) {
            Ok(fe) => fe,
            Err((sm, d)) => {
                eprint!("{}", sm.render(&d));
                fail += examples.len();
                continue;
            }
        };
        let m = match c::compile(&fe.program, &c::opt::OptConfig::level(2)) {
            Ok((m, _)) => m,
            Err(d) => {
                eprint!("{}", fe.sm.render(&d));
                fail += examples.len();
                continue;
            }
        };
        let out = deem_runtime::with_big_stack(move || {
            let it = Interp::new(&m, Options::default()).capture();
            let r = it.run_main();
            (it.output(), r.err().map(|e| e.render()))
        });
        let results: HashMap<usize, String> = out.0.lines().filter_map(|l| l.strip_prefix("@@EX")).filter_map(|r| r.split_once(' ')).filter_map(|(k, v)| k.parse().ok().map(|k: usize| (k, v.to_string()))).collect();
        for (k, (line, e)) in examples.iter().enumerate() {
            match results.get(&k).map(|s| s.as_str()) {
                Some("true") => pass += 1,
                r => {
                    fail += 1;
                    println!("FAIL {}:{}  //> {}  ({})", p.display(), line, e, r.map(|r| format!("got {}", r)).or(out.1.clone()).unwrap_or("not reached".into()).trim());
                }
            }
        }
    }
    println!("examples: {} passed, {} failed", pass, fail);
    exit(if fail == 0 { 0 } else { 1 })
}

/// Effects manifest (`deem check --manifest`, `deem run --manifest`): what the program may do,
/// computed from the IR before running it. File paths are listed when they are constants.
pub fn manifest(m: &c::ir::Module) -> String {
    use c::ir::{Const, Op};
    use std::collections::BTreeSet;
    let (mut effects, mut reads, mut writes) = (BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
    let mut dynamic = false;
    for f in &m.funcs {
        let konst: std::collections::HashMap<u32, String> = f
            .blocks
            .iter()
            .flat_map(|b| b.insts.iter())
            .filter_map(|i| match &i.op {
                Op::Const(Const::Str(s)) => Some((i.dst, s.to_string())),
                _ => None,
            })
            .collect();
        for i in f.blocks.iter().flat_map(|b| b.insts.iter()) {
            if let Op::CallB(bi, args) = &i.op {
                if let Some(cat) = aitools::effect_category(*bi) {
                    effects.insert(cat);
                    use c::builtins::Builtin as B;
                    let set = match bi {
                        B::Read | B::Lines | B::Exists => Some(&mut reads),
                        B::Write | B::Append => Some(&mut writes),
                        _ => None,
                    };
                    if let Some(set) = set {
                        match args.first().and_then(|a| konst.get(a)) {
                            Some(p) => {
                                set.insert(p.clone());
                            }
                            None => dynamic = true,
                        }
                    }
                }
            }
        }
    }
    let list = |s: &BTreeSet<String>| s.iter().map(|x| json_str(x)).collect::<Vec<_>>().join(",");
    let eff: Vec<String> = effects.iter().map(|e| json_str(e)).collect();
    format!(
        "{{\"effects\":[{}],\"reads\":[{}],\"writes\":[{}],\"dynamic_paths\":{},\"pure\":{}}}",
        eff.join(","),
        list(&reads),
        list(&writes),
        dynamic,
        effects.iter().all(|e| *e == "io.print")
    )
}

/// `--allow-path=DIR` (repeatable): file builtins may only touch these directories.
pub fn install_allowed_paths(a: &Args) {
    let dirs: Vec<std::path::PathBuf> = a.flags.iter().filter_map(|f| f.strip_prefix("--allow-path=")).map(|d| std::path::Path::new(d).canonicalize().unwrap_or_else(|_| d.into())).collect();
    if !dirs.is_empty() {
        *deem_runtime::builtins::ALLOWED_PATHS.lock().unwrap() = Some(dirs);
    }
}

/// Static sandbox check for `run --sandbox` / `--allow=fs,time,rand,args,input`.
pub fn sandbox_check(a: &Args, m: &c::ir::Module) {
    let allow_flag = a.flags.iter().find_map(|f| f.strip_prefix("--allow="));
    if !a.has("--sandbox") && !a.has("--untrusted") && allow_flag.is_none() {
        return;
    }
    let mut allowed: Vec<&str> = vec!["io.print"];
    if let Some(l) = allow_flag {
        allowed.extend(l.split(','));
    }
    for f in &m.funcs {
        for b in &f.blocks {
            for i in &b.insts {
                if let c::ir::Op::CallB(bi, _) = &i.op {
                    if let Some(cat) = aitools::effect_category(*bi) {
                        if !allowed.contains(&cat) {
                            eprintln!("error[E0700]: sandbox: `{}` (effect `{}`) in @{} is not allowed\n   = hint: allow it with --allow={}", bi.name(), cat, f.name, cat);
                            exit(3);
                        }
                    }
                }
            }
        }
    }
}

pub fn print_profile(it: &Interp, m: &c::ir::Module) {
    use std::sync::atomic::Ordering::Relaxed;
    let mut rows: Vec<(usize, u64, u64)> = it.prof.iter().enumerate().map(|(i, (c, t))| (i, c.load(Relaxed), t.load(Relaxed))).filter(|r| r.1 > 0).collect();
    rows.sort_by_key(|r| std::cmp::Reverse(r.2));
    let items: Vec<String> = rows
        .iter()
        .take(25)
        .map(|(i, calls, ns)| {
            let why = deem_backend::why_not_native(m, *i);
            format!(
                "{{\"fn\":{},\"calls\":{},\"inclusive_ms\":{:.3},\"native\":{},\"not_native_because\":{}}}",
                json_str(&m.funcs[*i].name),
                calls,
                *ns as f64 / 1e6,
                it.native[*i].is_some(),
                why.map(|w| json_str(&w)).unwrap_or("null".into())
            )
        })
        .collect();
    eprintln!("{{\"profile\":[{}]}}", items.join(","));
}

/// `check --prefix`: is the (possibly incomplete) text a valid prefix of a Deem program?
pub fn prefix(a: &Args) {
    let path = file_arg(a, 1);
    let src = std::fs::read_to_string(&path).unwrap_or_default();
    match aitools::prefix_check(&src) {
        Ok(complete) => println!("{{\"ok\":true,\"complete\":{}}}", complete),
        Err(d) => {
            let mut sm = c::diag::SourceMap::default();
            sm.add(&path, src);
            println!("{{\"ok\":false,\"error\":{}}}", sm.to_json(&d));
            exit(1)
        }
    }
}

/// `check --json` with typed holes: report all holes.
pub fn holes_json(fe: &c::Frontend) -> Option<String> {
    let (tp, _) = c::to_ir_with_holes(&fe.program).ok()?;
    if tp.holes.is_empty() {
        return None;
    }
    let hs: Vec<String> = tp
        .holes
        .iter()
        .map(|h| {
            let (l, col) = fe.sm.line_col(h.span.file, h.span.lo);
            format!(
                "{{\"name\":{},\"line\":{},\"col\":{},\"expected\":{},\"locals\":[{}],\"functions\":[{}]}}",
                json_str(&h.name.clone().unwrap_or_default()),
                l,
                col,
                json_str(&h.expected),
                h.locals.iter().map(|s| json_str(s)).collect::<Vec<_>>().join(","),
                h.functions.iter().map(|s| json_str(s)).collect::<Vec<_>>().join(",")
            )
        })
        .collect();
    Some(format!("{{\"ok\":false,\"holes\":[{}]}}", hs.join(",")))
}
