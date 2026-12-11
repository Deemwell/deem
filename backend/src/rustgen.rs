//! LLVM backend through `rustc`: the program is written out as Rust source and compiled with
//! `rustc -O`, so it gets LLVM's optimizer without linking LLVM into the compiler. Used by
//! `deem build --llvm`.
//!
//! Subset (wider than the Cranelift AOT): numbers, strings, arrays of any depth, maps with
//! int/str/bool keys, ranges, top-level constants, and `map`/`filter`/`sortby`/`fold`/`any`/`all`
//! with closure literals (turned into loops by `lower`; heavy numeric `map`s run on threads).
//!
//! Every SSA value is a Rust variable; blocks become structured loops (or a `loop { match bb }`
//! state machine). Heap values are `Option<..>` (`S`, `Rc<Vec<T>>`, `Rc<AMap<K, V>>`) with
//! copy-on-write; an operand marked as dying by the moves pass is moved, otherwise cloned — the
//! same ownership rule the interpreter uses, so results are identical.

mod lower;
mod views;

use deem_compiler::builtins::Builtin;
use deem_compiler::ir::{self, BinK, Cmp, Const, Op, PathElem, Term, UnK, NO_VALUE};
use deem_compiler::types::Type;
use std::collections::{HashMap, HashSet};
use std::fmt::Write;

const PRELUDE: &str = include_str!("rustgen/rt.rs");

fn heap(t: &Type) -> bool {
    matches!(t, Type::Str | Type::Array(_) | Type::Map(..))
}

/// Rust type of a value inside a container (bools are bytes there).
fn inner(t: &Type) -> String {
    match t {
        Type::Int => "i64".into(),
        Type::Float => "f64".into(),
        Type::Bool => "u8".into(),
        Type::Str => "S".into(),
        Type::Range => "(i64, i64)".into(),
        Type::Array(e) => format!("Rc<Vec<{}>>", inner(e)),
        Type::Map(k, v) => format!("Rc<AMap<{}, {}>>", inner(k), inner(v)),
        _ => "()".into(),
    }
}

/// Rust type of a variable.
fn rty(t: &Type) -> String {
    match t {
        Type::Int => "i64".into(),
        Type::Float => "f64".into(),
        Type::Bool => "bool".into(),
        Type::Range => "(i64, i64)".into(),
        t if heap(t) => format!("Option<{}>", inner(t)),
        _ => "()".into(),
    }
}

fn ty_ok(t: &Type) -> bool {
    match t {
        Type::Int | Type::Float | Type::Bool | Type::Unit | Type::Never | Type::Str | Type::Range => true,
        Type::Array(e) => elem_ok(e),
        Type::Map(k, v) => matches!(**k, Type::Int | Type::Str | Type::Bool) && elem_ok(v),
        _ => false,
    }
}

fn elem_ok(t: &Type) -> bool {
    matches!(t, Type::Int | Type::Float | Type::Bool | Type::Str | Type::Array(_) | Type::Map(..)) && ty_ok(t)
}

fn elem_of(t: &Type) -> Type {
    match t {
        Type::Array(e) => (**e).clone(),
        _ => Type::Unit,
    }
}

/// Closure values that only feed parallel `map`s (they are not materialized).
fn par_closures(m: &ir::Module, f: &ir::Function) -> HashSet<ir::ValueId> {
    let mut uses: HashMap<ir::ValueId, usize> = HashMap::new();
    for b in &f.blocks {
        for i in &b.insts {
            for o in i.op.operands() {
                *uses.entry(o).or_default() += 1;
            }
        }
        for o in b.term.operands() {
            *uses.entry(o).or_default() += 1;
        }
    }
    let mut out = HashSet::new();
    for b in &f.blocks {
        for i in &b.insts {
            if lower::par_map(m, f, i).is_some() {
                if let Op::CallB(_, args) = &i.op {
                    if uses.get(&args[1]) == Some(&1) {
                        out.insert(args[1]);
                    }
                }
            }
        }
    }
    out
}

fn op_ok(m: &ir::Module, f: &ir::Function, inst: &ir::Inst, pc: &HashSet<ir::ValueId>) -> bool {
    let ty = |v: ir::ValueId| &f.value_types[v as usize];
    let gty = |g: u32| m.globals.get(g as usize).map(|x| &x.1);
    match &inst.op {
        Op::Const(_) | Op::Undef | Op::Call(..) | Op::ParCall(..) | Op::Range(..) => true,
        Op::Global(g) => gty(*g).map(ty_ok).unwrap_or(false),
        Op::SetGlobal(g, v) => gty(*g).map(|t| ty_ok(t) && t == ty(*v)).unwrap_or(false),
        Op::Bin(k, a, b) => {
            let (ta, tb) = (ty(*a), ty(*b));
            match k {
                BinK::IAdd | BinK::ISub | BinK::IMul | BinK::IDiv | BinK::IMod | BinK::IPow | BinK::IShr | BinK::IShl | BinK::IAnd | BinK::ICmp(_) => *ta == Type::Int && *tb == Type::Int,
                BinK::FAdd | BinK::FSub | BinK::FMul | BinK::FDiv | BinK::FMod | BinK::FPow | BinK::FCmp(_) => *ta == Type::Float && *tb == Type::Float,
                BinK::SCmp(_) | BinK::SAdd => *ta == Type::Str && *tb == Type::Str,
                BinK::AAdd => matches!(ta, Type::Array(_)) && ta == tb,
                BinK::Eq | BinK::Ne | BinK::Ord(_) => ta == tb,
            }
        }
        Op::Un(k, a) => match k {
            UnK::INeg | UnK::FNeg | UnK::Not | UnK::IToF | UnK::ToStr => true,
            UnK::IterArr => matches!(ty(*a), Type::Array(_) | Type::Str | Type::Map(..) | Type::Range) && matches!(ty(inst.dst), Type::Array(_)),
            UnK::RangeLo | UnK::RangeHi => *ty(*a) == Type::Range,
        },
        Op::Index(a, i) => match (ty(*a), ty(*i)) {
            (Type::Array(_) | Type::Str | Type::Range, Type::Int) => true,
            (Type::Array(_) | Type::Str, Type::Range) => true,
            (Type::Map(k, _), t) => **k == *t,
            _ => false,
        },
        Op::SetPath(r, path, v) => {
            let mut t = ty(*r).clone();
            for p in path {
                let PathElem::Index(i) = p else { return false };
                t = match (&t, ty(*i)) {
                    (Type::Array(e), Type::Int) => (**e).clone(),
                    (Type::Map(k, x), kt) if **k == *kt => (**x).clone(),
                    _ => return false,
                };
            }
            t == *ty(*v)
        }
        Op::Array(_) => matches!(ty(inst.dst), Type::Array(_)),
        Op::MapLit(_) => matches!(ty(inst.dst), Type::Map(..)),
        Op::Concat(xs) => xs.iter().all(|&x| *ty(x) == Type::Str),
        Op::Closure(..) => pc.contains(&inst.dst),
        Op::CallB(b, args) => builtin_ok(m, f, inst, *b, args),
        _ => false,
    }
}

fn builtin_ok(m: &ir::Module, f: &ir::Function, inst: &ir::Inst, b: Builtin, args: &[ir::ValueId]) -> bool {
    let ty = |v: ir::ValueId| &f.value_types[v as usize];
    let t = |k: usize| args.get(k).map(|&x| ty(x).clone()).unwrap_or(Type::Never);
    let n = args.len();
    let num = |x: &Type| matches!(x, Type::Int | Type::Float);
    use Builtin as B;
    match b {
        B::Print => true,
        B::Str => n == 1,
        B::Int => n == 1 && matches!(t(0), Type::Int | Type::Float | Type::Bool | Type::Str),
        B::Float => n == 1 && matches!(t(0), Type::Int | Type::Float | Type::Str),
        B::Bool => n == 1 && matches!(t(0), Type::Int | Type::Bool | Type::Str),
        B::Len => n == 1 && matches!(t(0), Type::Array(_) | Type::Str | Type::Map(..) | Type::Range),
        B::Abs => n == 1 && num(&t(0)),
        B::Min | B::Max => (n == 2 && t(0) == t(1) && matches!(t(0), Type::Int | Type::Float | Type::Str)) || (n == 1 && matches!(t(0), Type::Array(_))),
        B::Sqrt | B::Sin | B::Cos | B::Tan | B::Exp | B::Log | B::Floor | B::Ceil | B::Round => n == 1 && t(0) == Type::Float,
        B::Rand => n == 0,
        B::Randint => n == 2 && t(0) == Type::Int && t(1) == Type::Int,
        B::Seed => n == 1 && t(0) == Type::Int,
        B::Sum => n == 1 && matches!(t(0), Type::Array(e) if matches!(*e, Type::Int | Type::Float | Type::Bool)),
        B::Sort | B::Pop => n == 1 && matches!(t(0), Type::Array(_)),
        B::Rev => n == 1 && matches!(t(0), Type::Array(_) | Type::Str),
        B::Sortby => n == 2 && matches!(t(0), Type::Array(_)) && matches!(t(1), Type::Array(_)),
        B::Push => n == 2 && matches!(t(0), Type::Array(_)) && elem_of(&t(0)) == t(1),
        B::Fill => n == 2 && t(0) == Type::Int && elem_of(ty(inst.dst)) == t(1),
        B::Map => lower::par_map(m, f, inst).is_some(),
        B::Find | B::Has | B::Contains => {
            n == 2
                && match (t(0), t(1)) {
                    (Type::Str, Type::Str) => true,
                    (Type::Map(k, _), x) => *k == x,
                    (Type::Array(e), x) => *e == x,
                    _ => false,
                }
        }
        B::Keys | B::Vals => n == 1 && matches!(t(0), Type::Map(..)),
        B::Del => n == 2 && matches!(t(0), Type::Map(k, _) if *k == t(1)),
        B::Getor => n == 3 && matches!(t(0), Type::Map(k, v) if *k == t(1) && *v == t(2)),
        B::Join => n == 2 && matches!(t(0), Type::Array(_)) && t(1) == Type::Str,
        B::Split | B::Starts | B::Ends => n == 2 && t(0) == Type::Str && t(1) == Type::Str,
        B::Chars | B::Trim | B::Upper | B::Lower | B::Ord | B::Isalpha | B::Isdigit | B::Isspace | B::Isupper | B::Islower => n == 1 && t(0) == Type::Str,
        B::Replace => n == 3 && (0..3).all(|k| t(k) == Type::Str),
        B::Chr => n == 1 && t(0) == Type::Int,
        B::Slice => n == 3 && matches!(t(0), Type::Array(_) | Type::Str) && t(1) == Type::Int && t(2) == Type::Int,
        B::Read | B::Lines | B::Exists => n == 1 && t(0) == Type::Str,
        B::Write | B::Append => n == 2 && t(0) == Type::Str && t(1) == Type::Str,
        B::Input | B::Args | B::Time => n == 0,
        _ => false,
    }
}

/// Which functions of the (lowered) module the LLVM path compiles (greatest fixpoint over calls).
fn eligible(m: &ir::Module) -> Vec<bool> {
    let mut ok: Vec<bool> = m
        .funcs
        .iter()
        .map(|f| {
            let pc = par_closures(m, f);
            !f.uses_try
                && f.value_types.iter().enumerate().all(|(v, t)| ty_ok(t) || pc.contains(&(v as u32)))
                && ty_ok(&f.ret)
                && f.params.iter().all(|&p| ty_ok(&f.value_types[p as usize]))
                && f.blocks.iter().all(|b| b.insts.iter().all(|i| op_ok(m, f, i, &pc)) && !matches!(b.term, Term::TryEnter(..)))
        })
        .collect();
    loop {
        let mut changed = false;
        for (fi, f) in m.funcs.iter().enumerate() {
            if !ok[fi] {
                continue;
            }
            let callees_ok = f.blocks.iter().flat_map(|b| b.insts.iter()).all(|i| match &i.op {
                Op::Call(c, _) => ok[*c as usize],
                Op::ParCall(cs, _) => cs.iter().all(|c| ok[c.0 as usize]),
                Op::CallB(Builtin::Map, _) => lower::par_map(m, f, i).map(|(c, _)| ok[c as usize]).unwrap_or(true),
                _ => true,
            });
            if !callees_ok {
                ok[fi] = false;
                changed = true;
            }
        }
        if !changed {
            return ok;
        }
    }
}

/// A short reason why function `fi` is outside the LLVM subset.
fn why_not(m: &ir::Module, ok: &[bool], fi: usize) -> String {
    let f = &m.funcs[fi];
    let sn = m.struct_names();
    if f.uses_try {
        return "uses `??`".into();
    }
    let pc = par_closures(m, f);
    if let Some((_, t)) = f.value_types.iter().enumerate().find(|(v, t)| !ty_ok(t) && !pc.contains(&(*v as u32))) {
        return format!("value of type {}", t.display(&sn));
    }
    for b in &f.blocks {
        for i in &b.insts {
            if !op_ok(m, f, i, &pc) {
                return format!("`{}`", m.print_op(&i.op).split_whitespace().take(2).collect::<Vec<_>>().join(" "));
            }
            if let Op::Call(c, _) = &i.op {
                if !ok[*c as usize] {
                    return format!("calls @{}", m.funcs[*c as usize].name);
                }
            }
        }
    }
    "not eligible".into()
}

/// Backward liveness of heap values (reference ownership on CFG edges).
fn heap_liveness(f: &ir::Function) -> (Vec<HashSet<ir::ValueId>>, Vec<HashSet<ir::ValueId>>) {
    let n = f.blocks.len();
    let is_heap = |v: &ir::ValueId| heap(&f.value_types[*v as usize]);
    let mut live_in = vec![HashSet::new(); n];
    let mut live_out = vec![HashSet::new(); n];
    let order: Vec<u32> = f.rpo().into_iter().rev().collect();
    loop {
        let mut changed = false;
        for &b in &order {
            let blk = &f.blocks[b as usize];
            let mut out: HashSet<ir::ValueId> = HashSet::new();
            for s in blk.term.succs() {
                out.extend(live_in[s as usize].iter().copied());
            }
            let mut live = out.clone();
            live.extend(blk.term.operands().into_iter().filter(is_heap));
            for i in blk.insts.iter().rev() {
                for d in i.defs() {
                    live.remove(&d);
                }
                live.extend(i.op.operands().into_iter().filter(is_heap));
            }
            for p in &blk.params {
                live.remove(p);
            }
            if out != live_out[b as usize] {
                live_out[b as usize] = out;
                changed = true;
            }
            if live != live_in[b as usize] {
                live_in[b as usize] = live;
                changed = true;
            }
        }
        if !changed {
            return (live_in, live_out);
        }
    }
}

struct Fg<'a> {
    m: &'a ir::Module,
    f: &'a ir::Function,
    s: String,
    /// heap values live at the start / end of each block (reference ownership on CFG edges)
    live_in: Vec<HashSet<ir::ValueId>>,
    live_out: Vec<HashSet<ir::ValueId>>,
    cur_fi: usize,
    /// operands of the instruction being emitted, and those moved out of their variables
    ops: Vec<ir::ValueId>,
    consumed: u64,
    /// `tostr(int)` values written straight into the `concat` that uses them
    fused: HashMap<ir::ValueId, ir::ValueId>,
    /// `split(s, sep)` results only indexed once in the same block: (text, separator)
    split_nth: HashMap<ir::ValueId, (ir::ValueId, ir::ValueId)>,
    cur_dst: ir::ValueId,
    /// arrays whose data pointer and length live in locals (`views`)
    webs: views::Webs,
    /// the loop copy being emitted without bounds checks (`Fast`), if any
    fast: Option<Fast>,
}

/// A counted loop `H: j < n` / `j <= n` whose body (the blocks dominated by its first block, no
/// inner loops, no exits) passes `j + step` back to `H`: emitted a second time in front of the
/// loop, running while `j < lim = min(bound, lengths of the web arrays indexed by j)` with
/// unchecked `a[j]`, an unchecked `j + step` and unchecked `+1` on counters; the ordinary loop
/// then finishes the remaining iterations (or stops with the same error at the same iteration).
#[derive(Clone)]
struct Fast {
    head: u32,
    body: u32,
    j: ir::ValueId,
    /// `j + step` and counter increments computed without the overflow check
    next: HashSet<ir::ValueId>,
    step: ir::ValueId,
    bound: ir::ValueId,
    le: bool,
    webs: Vec<usize>,
    counters: Vec<ir::ValueId>,
}

#[allow(dead_code)]
enum Frame {
    Loop(u32),
    Block(u32),
}

/// Dominator-tree facts for structured emission of a reducible CFG.
struct Reloop {
    /// reverse post-order number (usize::MAX = unreachable)
    num: Vec<usize>,
    /// dominator-tree children, in reverse post-order
    children: Vec<Vec<u32>>,
    header: Vec<bool>,
    /// two or more forward in-edges
    merge: Vec<bool>,
}

impl Reloop {
    /// None when the CFG is not reducible (the state machine is used instead).
    fn new(f: &ir::Function) -> Option<Reloop> {
        let n = f.blocks.len();
        let rpo = f.rpo();
        let mut num = vec![usize::MAX; n];
        for (k, &b) in rpo.iter().enumerate() {
            num[b as usize] = k;
        }
        let preds = f.preds();
        // immediate dominators (Cooper, Harvey, Kennedy)
        let mut idom = vec![usize::MAX; n];
        idom[0] = 0;
        let mut changed = true;
        while changed {
            changed = false;
            for &b in rpo.iter().skip(1) {
                let mut new = usize::MAX;
                for &p in &preds[b as usize] {
                    if num[p as usize] == usize::MAX || idom[p as usize] == usize::MAX {
                        continue;
                    }
                    new = if new == usize::MAX {
                        p as usize
                    } else {
                        let (mut x, mut y) = (p as usize, new);
                        while x != y {
                            while num[x] > num[y] {
                                x = idom[x];
                            }
                            while num[y] > num[x] {
                                y = idom[y];
                            }
                        }
                        x
                    };
                }
                if new != idom[b as usize] {
                    idom[b as usize] = new;
                    changed = true;
                }
            }
        }
        let dominates = |a: usize, mut b: usize| loop {
            if a == b {
                return true;
            }
            if b == 0 || idom[b] == usize::MAX {
                return false;
            }
            b = idom[b];
        };
        let mut header = vec![false; n];
        let mut fwd = vec![0usize; n];
        for &b in &rpo {
            for t in f.blocks[b as usize].term.succs() {
                if num[t as usize] <= num[b as usize] {
                    if !dominates(t as usize, b as usize) {
                        return None;
                    }
                    header[t as usize] = true;
                } else {
                    fwd[t as usize] += 1;
                }
            }
        }
        let mut children = vec![Vec::new(); n];
        for &b in rpo.iter().skip(1) {
            children[idom[b as usize]].push(b);
        }
        let merge = fwd.iter().map(|&c| c >= 2).collect();
        Some(Reloop { num, children, header, merge })
    }
}


fn cmp_op(c: &Cmp) -> &'static str {
    match c {
        Cmp::Eq => "==",
        Cmp::Ne => "!=",
        Cmp::Lt => "<",
        Cmp::Le => "<=",
        Cmp::Gt => ">",
        Cmp::Ge => ">=",
    }
}

impl Fg<'_> {
    fn ty(&self, v: ir::ValueId) -> &Type {
        &self.f.value_types[v as usize]
    }
    /// An owned use of operand `x` at operand position `pos` (heap values: moved if it dies here).
    fn own(&mut self, x: ir::ValueId, pos: usize, kill: u64) -> String {
        if !heap(self.ty(x)) {
            return format!("v{}", x);
        }
        let repeated = self.ops.iter().enumerate().any(|(k, &o)| o == x && k != pos);
        if pos < 64 && (kill >> pos) & 1 == 1 && !repeated {
            self.consumed |= 1 << pos;
            format!("v{}.take()", x)
        } else {
            format!("v{}.clone()", x)
        }
    }
    /// Operand `x` as a container element (owned).
    fn to_el(&mut self, x: ir::ValueId, pos: usize, kill: u64) -> String {
        match self.ty(x) {
            Type::Bool => format!("(v{} as u8)", x),
            t if heap(t) => format!("ax_u({})", self.own(x, pos, kill)),
            _ => format!("v{}", x),
        }
    }
    /// A reference to operand `x` as a container element (map keys, `find`).
    fn el_ref(&self, x: ir::ValueId) -> String {
        match self.ty(x) {
            Type::Bool => format!("&(v{} as u8)", x),
            t if heap(t) => format!("ax_r(&v{})", x),
            _ => format!("&v{}", x),
        }
    }
    fn from_el(t: &Type, e: String) -> String {
        match t {
            Type::Bool => format!("({} != 0)", e),
            t if heap(t) => format!("Some({})", e),
            _ => e,
        }
    }
    fn set(&mut self, dst: ir::ValueId, e: String) {
        if dst == NO_VALUE || matches!(self.ty(dst), Type::Unit | Type::Never | Type::Func(..)) {
            let _ = writeln!(self.s, "                let _ = {};", e);
        } else {
            let _ = writeln!(self.s, "                v{} = {};", dst, e);
        }
    }
    /// Release heap operands that die at this instruction but were only read.
    fn release_rest(&mut self, kill: u64) {
        let ops = self.ops.clone();
        let mut done: Vec<ir::ValueId> = Vec::new();
        for (pos, &x) in ops.iter().enumerate() {
            if pos < 64 && (kill >> pos) & 1 == 1 && (self.consumed >> pos) & 1 == 0 && heap(self.ty(x)) && !done.contains(&x) {
                // a value repeated at a position that was moved is already gone
                if ops.iter().enumerate().any(|(k, &o)| o == x && (self.consumed >> k) & 1 == 1) {
                    continue;
                }
                done.push(x);
                let _ = writeln!(self.s, "                v{} = None;", x);
            }
        }
    }

    fn inst(&mut self, i: &ir::Inst) {
        self.inst_body(i);
        if !(self.fused.contains_key(&i.dst) || self.split_nth.contains_key(&i.dst)) {
            for d in i.defs() {
                self.prep(d);
            }
        }
    }

    fn fast_at(&self, k: usize, ix: ir::ValueId) -> bool {
        matches!(&self.fast, Some(fp) if fp.j == ix && fp.webs.contains(&k))
    }

    /// The bounds-check-free copy of loop `h`, if it has the counted shape (see `Fast`).
    fn fast_plan(&self, rl: &Reloop, h: u32) -> Option<Fast> {
        if std::env::var("DEEM_NOSPLIT").is_ok() {
            return None;
        }
        let f = self.f;
        let hb = &f.blocks[h as usize];
        let [ci] = &hb.insts[..] else { return None };
        let Op::Bin(BinK::ICmp(c), j, n) = &ci.op else { return None };
        let le = match c {
            Cmp::Lt => false,
            Cmp::Le => true,
            _ => return None,
        };
        let pj = hb.params.iter().position(|p| p == j)?;
        let Term::Br(cv, body, ba, _, _) = &hb.term else { return None };
        let preds = f.preds();
        if cv != &ci.dst || !ba.is_empty() || *body == h || preds[*body as usize].len() != 1 {
            return None;
        }
        // the body: blocks dominated by its first block, in reverse post-order; no inner loops,
        // every edge stays inside or goes back to the header
        let mut region: Vec<u32> = vec![*body];
        let mut k = 0;
        while k < region.len() {
            let b = region[k];
            region.extend(rl.children[b as usize].iter().copied());
            k += 1;
        }
        region.sort_by_key(|&b| rl.num[b as usize]);
        if region.len() > 8 {
            return None;
        }
        // only light numeric bodies: copying a body with string/map work or calls only grows the
        // code (strings task 5% slower), the saved bounds checks are noise there
        let light = |op: &Op| match op {
            Op::Const(_) | Op::Index(..) | Op::SetPath(..) => true,
            Op::Bin(k, ..) => !matches!(k, BinK::SAdd | BinK::AAdd | BinK::SCmp(_) | BinK::Ord(_) | BinK::Eq | BinK::Ne),
            Op::Un(k, _) => matches!(k, UnK::INeg | UnK::FNeg | UnK::Not | UnK::IToF),
            Op::CallB(b, _) => matches!(b, Builtin::Len | Builtin::Abs | Builtin::Min | Builtin::Max | Builtin::Sqrt | Builtin::Floor | Builtin::Ceil | Builtin::Float),
            _ => false,
        };
        let ninst: usize = region.iter().map(|&b| f.blocks[b as usize].insts.len()).sum();
        let scalar = |i: &ir::Inst| matches!(i.op, Op::SetPath(..)) || f.value_types.get(i.dst as usize).map(|t| !heap(t)).unwrap_or(true);
        if ninst > 48 || !region.iter().all(|&b| f.blocks[b as usize].insts.iter().all(|i| light(&i.op) && scalar(i))) {
            return None;
        }
        let mut back: Vec<&[ir::ValueId]> = Vec::new();
        for &b in &region {
            if rl.header[b as usize] {
                return None;
            }
            match &f.blocks[b as usize].term {
                Term::Jump(..) | Term::Br(..) => {}
                _ => return None,
            }
            for (t, args) in views::edges(&f.blocks[b as usize].term) {
                if t == h {
                    back.push(args);
                } else if !region.contains(&t) {
                    return None;
                }
            }
        }
        if back.is_empty() {
            return None;
        }
        let defs_in = |v: ir::ValueId| region.iter().any(|&b| f.blocks[b as usize].params.contains(&v) || f.blocks[b as usize].insts.iter().any(|i| i.defs().contains(&v)));
        let inside = |v: ir::ValueId| hb.params.contains(&v) || hb.insts.iter().any(|i| i.defs().contains(&v)) || defs_in(v);
        if inside(*n) || *f.value_types.get(*n as usize)? != Type::Int {
            return None;
        }
        let def = |v: ir::ValueId| region.iter().flat_map(|&b| f.blocks[b as usize].insts.iter()).find(|i| i.dst == v);
        // every back edge passes j + step (same step, defined outside the loop)
        let mut step = None;
        let mut next = HashSet::new();
        for args in &back {
            let a = *args.get(pj)?;
            let s = match &def(a)?.op {
                Op::Bin(BinK::IAdd, x, y) if x == j => *y,
                Op::Bin(BinK::IAdd, x, y) if y == j => *x,
                _ => return None,
            };
            if step.is_some() && step != Some(s) {
                return None;
            }
            step = Some(s);
            next.insert(a);
        }
        let step = step?;
        if inside(step) {
            return None;
        }
        // counters: int parameters of the header that grow by at most 1 per iteration
        // (`c += 1` on some paths); with `c <= j` checked on entry and step >= 1, c stays <= j,
        // so `c + 1` cannot overflow
        let is_one = |v: ir::ValueId| matches!(lower::def_of(f, v).map(|i| &i.op), Some(Op::Const(ir::Const::Int(1))));
        let mut counters = Vec::new();
        for (pc, &c) in hb.params.iter().enumerate() {
            if c == *j || f.value_types[c as usize] != Type::Int {
                continue;
            }
            // bound[v]: v <= c (0) or v <= c + 1 (1)
            let mut bound: HashMap<ir::ValueId, u8> = HashMap::new();
            bound.insert(c, 0);
            let mut adds = Vec::new();
            for &b in &region {
                let blk = &f.blocks[b as usize];
                for (qi, &q) in blk.params.iter().enumerate() {
                    let mut m = Some(0u8);
                    for &p in &preds[b as usize] {
                        for (t, args) in views::edges(&f.blocks[p as usize].term) {
                            if t == b {
                                m = match (m, args.get(qi).and_then(|a| bound.get(a))) {
                                    (Some(x), Some(&y)) => Some(x.max(y)),
                                    _ => None,
                                };
                            }
                        }
                    }
                    if let Some(m) = m {
                        bound.insert(q, m);
                    }
                }
                for i in &blk.insts {
                    if let Op::Bin(BinK::IAdd, x, y) = &i.op {
                        let (x, one) = if is_one(*y) { (*x, true) } else if is_one(*x) { (*y, true) } else { (*x, false) };
                        if one && bound.get(&x) == Some(&0) {
                            bound.insert(i.dst, 1);
                            adds.push(i.dst);
                        }
                    }
                }
            }
            if back.iter().all(|args| args.get(pc).and_then(|a| bound.get(a)).is_some()) && !adds.is_empty() {
                counters.push(c);
                next.extend(adds);
            }
        }
        let mut webs: Vec<usize> = Vec::new();
        for &b in &region {
            for i in &f.blocks[b as usize].insts {
                let k = match &i.op {
                    Op::Index(a, ix) if ix == j => self.wv(*a),
                    Op::SetPath(r, path, _) if path.len() == 1 && self.webs.store.contains(&i.dst) && matches!(path[0], PathElem::Index(x) if x == *j) => self.wv(*r),
                    _ => None,
                };
                if let Some(k) = k {
                    if !webs.contains(&k) {
                        webs.push(k);
                    }
                }
            }
        }
        // the length must not change inside the body (no new array enters the web there)
        webs.retain(|&k| !region.iter().flat_map(|&b| f.blocks[b as usize].insts.iter()).any(|i| i.defs().iter().any(|d| self.webs.entry.contains(d) && self.webs.web[*d as usize] == k)));
        if webs.is_empty() {
            return None;
        }
        Some(Fast { head: h, body: *body, j: *j, next, step, bound: *n, le, webs, counters })
    }

    fn emit_fast(&mut self, rl: &Reloop, h: u32, fp: Fast, ctx: &mut Vec<Frame>, memo: &Option<Vec<String>>) {
        let mut lim = if fp.le { format!("v{}.saturating_add(1)", fp.bound) } else { format!("v{}", fp.bound) };
        for &k in &fp.webs {
            lim = format!("{}.min(wn{} as i64)", lim, k);
        }
        let mut cond = format!("v{} >= 0 && v{} >= {} && v{} < (1i64 << 40)", fp.j, fp.step, if fp.counters.is_empty() { 0 } else { 1 }, fp.step);
        for c in &fp.counters {
            let _ = write!(cond, " && v{} <= v{}", c, fp.j);
        }
        let _ = writeln!(self.s, "                {{ let lim: i64 = {}; if {} {{ 'F{}: loop {{ if v{} >= lim {{ break; }}", lim, cond, h, fp.j);
        let body = fp.body;
        self.fast = Some(fp);
        self.tree(rl, body, ctx, memo);
        self.fast = None;
        let _ = writeln!(self.s, "                }} }} }}");
    }

    /// Web id of an array value whose pointer/length are kept in locals.
    fn wv(&self, v: ir::ValueId) -> Option<usize> {
        match self.webs.web.get(v as usize) {
            Some(&k) if k != views::NONE => Some(k),
            _ => None,
        }
    }

    /// Load the pointer/length of `v` after its definition when it enters a web.
    fn prep(&mut self, v: ir::ValueId) {
        if !self.webs.entry.contains(&v) {
            return;
        }
        let k = self.webs.web[v as usize];
        let f = if self.webs.writable[k] { "ax_wprep(&mut " } else { "ax_rprep(&" };
        let _ = writeln!(self.s, "                (wp{}, wn{}) = {}v{});", k, k, f, v);
    }

    fn inst_body(&mut self, i: &ir::Inst) {
        self.ops = i.op.operands();
        self.consumed = 0;
        if self.fused.contains_key(&i.dst) || self.split_nth.contains_key(&i.dst) {
            return;
        }
        let (d, km) = (i.dst, i.kill);
        if let Some(fp) = &self.fast {
            if fp.next.contains(&d) {
                // j < lim <= array length, 0 <= step < 2^40, counters <= j: no overflow
                let Op::Bin(BinK::IAdd, x, y) = &i.op else { unreachable!() };
                let e = format!("v{}.wrapping_add(v{})", x, y);
                self.set(d, e);
                return;
            }
        }
        let e: String = match &i.op {
            Op::Const(c) => match c {
                Const::Int(v) => format!("{}i64", v),
                Const::Float(v) => format!("f64::from_bits({}u64)", v.to_bits()),
                Const::Bool(v) => format!("{}", v),
                Const::Str(s) => format!("Some(S::lit({:?}, {}))", &**s, s.is_ascii()),
                Const::Unit => "()".into(),
            },
            Op::Undef => {
                if d != NO_VALUE && heap(self.ty(d)) {
                    "Some(Empty::empty())".into()
                } else {
                    "Default::default()".into()
                }
            }
            Op::Bin(k, a, b) => self.bin(*k, *a, *b, km),
            Op::Un(k, a) => {
                let x = format!("v{}", a);
                match k {
                    UnK::INeg => format!("{}.checked_neg().unwrap_or_else(|| ax_trap(8))", x),
                    UnK::FNeg => format!("(-{})", x),
                    UnK::Not => format!("(!{})", x),
                    UnK::IToF => format!("({} as f64)", x),
                    UnK::ToStr => match self.ty(*a) {
                        Type::Str => self.own(*a, 0, km),
                        Type::Int => format!("ax_itos({})", x),
                        _ => format!("ax_tostr(&{})", x),
                    },
                    UnK::IterArr => match self.ty(*a) {
                        Type::Array(_) => self.own(*a, 0, km),
                        Type::Str => format!("ax_chars(&{})", x),
                        Type::Map(..) => format!("ax_keys(&{})", x),
                        _ => format!("ax_range_arr({})", x),
                    },
                    UnK::RangeLo => format!("{}.0", x),
                    UnK::RangeHi => format!("{}.1", x),
                }
            }
            Op::Index(a, ix) => {
                let (ta, ti) = (self.ty(*a).clone(), self.ty(*ix).clone());
                match (&ta, &ti) {
                    (Type::Array(_), Type::Int) if self.split_nth.contains_key(a) => {
                        let (t, sep) = self.split_nth[a];
                        format!("ax_split_nth(&v{}, &v{}, v{})", t, sep, ix)
                    }
                    (Type::Array(e), Type::Int) => match self.wv(*a) {
                        Some(k) if self.fast_at(k, *ix) => Self::from_el(e, format!("unsafe {{ (*wp{}.add(v{} as usize)).clone() }}", k, ix)),
                        Some(k) => Self::from_el(e, format!("unsafe {{ ax_wget(wp{}, wn{}, v{}) }}", k, k, ix)),
                        None => Self::from_el(e, format!("ax_idx(&v{}, v{})", a, ix)),
                    },
                    (Type::Array(_), _) => format!("ax_arr_slice(&v{}, v{}.0, v{}.1)", a, ix, ix),
                    (Type::Str, Type::Int) => format!("ax_str_at(&v{}, v{})", a, ix),
                    (Type::Str, _) => format!("ax_str_slice(&v{}, v{}.0, v{}.1)", a, ix, ix),
                    (Type::Map(_, v), _) => Self::from_el(v, format!("ax_mget(&v{}, {})", a, self.el_ref(*ix))),
                    _ => format!("ax_range_at(v{}, v{})", a, ix),
                }
            }
            Op::SetPath(r, path, val) => {
                self.cur_dst = d;
                self.setpath(*r, path, *val, km)
            }
            Op::Array(xs) => {
                let items: Vec<String> = xs.iter().enumerate().map(|(p, &x)| self.to_el(x, p, km)).collect();
                if items.is_empty() {
                    "Some(Rc::new(Vec::new()))".into()
                } else {
                    format!("Some(Rc::new(vec![{}]))", items.join(", "))
                }
            }
            Op::MapLit(xs) => {
                let mut s = String::from("{ let mut m = AMap::new(); ");
                for k in (0..xs.len()).step_by(2) {
                    let key = self.to_el(xs[k], k, km);
                    let v = self.to_el(xs[k + 1], k + 1, km);
                    let _ = write!(s, "m.set({}, {}); ", key, v);
                }
                s.push_str("Some(Rc::new(m)) }");
                s
            }
            Op::Range(a, b) => format!("(v{}, v{})", a, b),
            Op::Concat(xs) => {
                let mut cap = Vec::new();
                let mut body = String::new();
                let mut asc = Vec::new();
                for &x in xs {
                    if let Some(&n) = self.fused.get(&x) {
                        cap.push("20".to_string());
                        let _ = write!(body, "ax_itoa(&mut o, v{}); ", n);
                    } else {
                        cap.push(format!("ax_r(&v{}).n as usize", x));
                        asc.push(format!("ax_r(&v{}).ascii()", x));
                        let _ = write!(body, "o.push_str(ax_r(&v{}).s()); ", x);
                    }
                }
                let a = if asc.is_empty() { "true".to_string() } else { asc.join(" && ") };
                format!("{{ let mut o = String::with_capacity({}); {}Some(S::own_a(o, {})) }}", cap.join(" + "), body, a)
            }
            Op::Global(g) => format!("unsafe {{ G{}.clone() }}", g),
            Op::SetGlobal(g, v) => {
                let x = self.own(*v, 0, km);
                format!("unsafe {{ G{} = {}; }}", g, x)
            }
            Op::Closure(..) => "()".into(),
            Op::Call(c, args) => {
                let a: Vec<String> = args.iter().enumerate().map(|(p, &x)| self.own(x, p, km)).collect();
                format!("f{}({})", c, a.join(", "))
            }
            Op::ParCall(calls, dsts) => {
                let mut pos = 0;
                for ((c, args), dd) in calls.iter().zip(dsts) {
                    let a: Vec<String> = args.iter().enumerate().map(|(p, &x)| self.own(x, pos + p, km)).collect();
                    pos += args.len();
                    self.set(*dd, format!("f{}({})", c, a.join(", ")));
                }
                self.release_rest(km);
                return;
            }
            Op::CallB(bi, args) => match self.builtin(i, *bi, args, km) {
                Some(e) => e,
                None => {
                    self.release_rest(km);
                    return;
                }
            },
            _ => unreachable!("unsupported op in the LLVM path"),
        };
        self.set(d, e);
        self.release_rest(km);
    }

    fn bin(&mut self, k: BinK, a: ir::ValueId, b: ir::ValueId, km: u64) -> String {
        let (x, y) = (format!("v{}", a), format!("v{}", b));
        match k {
            BinK::IAdd => format!("{}.checked_add({}).unwrap_or_else(|| ax_trap(8))", x, y),
            BinK::ISub => format!("{}.checked_sub({}).unwrap_or_else(|| ax_trap(8))", x, y),
            BinK::IMul => format!("{}.checked_mul({}).unwrap_or_else(|| ax_trap(8))", x, y),
            BinK::IDiv => format!("ax_div({}, {})", x, y),
            BinK::IMod => format!("ax_mod({}, {})", x, y),
            BinK::IPow => format!("{{ let mut e = 0u32; let r = deem_ipow({}, {}, &mut e); ax_chk(e); r }}", x, y),
            BinK::IShr => format!("{}.wrapping_shr({} as u32)", x, y),
            BinK::IShl => format!("{}.wrapping_shl({} as u32)", x, y),
            BinK::IAnd => format!("({} & {})", x, y),
            BinK::FAdd => format!("({} + {})", x, y),
            BinK::FSub => format!("({} - {})", x, y),
            BinK::FMul => format!("({} * {})", x, y),
            BinK::FDiv => format!("ax_fdiv({}, {})", x, y),
            BinK::FMod => format!("{{ let mut e = 0u32; let r = deem_fmod({}, {}, &mut e); ax_chk(e); r }}", x, y),
            BinK::FPow => format!("deem_fpow({}, {})", x, y),
            BinK::ICmp(c) | BinK::FCmp(c) => format!("({} {} {})", x, cmp_op(&c), y),
            BinK::SCmp(c) => format!("(ax_scmp(&{}, &{}) {} Ordering::Equal)", x, y, cmp_op(&c)),
            BinK::Ord(c) => format!("({}.cmpv(&{}) {} Ordering::Equal)", x, y, cmp_op(&c)),
            BinK::Eq | BinK::Ne => {
                let t = self.ty(a).clone();
                let eq = k == BinK::Eq;
                if t == Type::Unit || t == Type::Never {
                    format!("{}", eq)
                } else if heap(&t) {
                    format!("({}{}.eqv(&{}))", if eq { "" } else { "!" }, x, y)
                } else {
                    format!("({} {} {})", x, if eq { "==" } else { "!=" }, y)
                }
            }
            BinK::SAdd => {
                let l = self.own(a, 0, km);
                format!("ax_sadd({}, &{})", l, y)
            }
            BinK::AAdd => {
                let l = self.own(a, 0, km);
                format!("ax_cat({}, &{})", l, y)
            }
        }
    }

    fn setpath(&mut self, r: ir::ValueId, path: &[PathElem], val: ir::ValueId, km: u64) -> String {
        let idx: Vec<ir::ValueId> = path.iter().map(|p| if let PathElem::Index(i) = p { *i } else { unreachable!() }).collect();
        let vpos = idx.len() + 1;
        let rt = self.ty(r).clone();
        if idx.len() == 1 && self.webs.store.contains(&self.cur_dst) {
            // in place through the web's pointer (the root dies here and is the only owner)
            let k = self.webs.web[r as usize];
            let x = self.to_el(val, vpos, km);
            self.consumed |= 1;
            if self.fast_at(k, idx[0]) {
                return format!("{{ unsafe {{ *wp{}.add(v{} as usize) = {} }}; v{}.take() }}", k, idx[0], x, r);
            }
            return format!("{{ unsafe {{ ax_wput(wp{}, wn{}, v{}, {}) }}; v{}.take() }}", k, k, idx[0], x, r);
        }
        if idx.len() == 1 {
            let root = self.own(r, 0, km);
            let x = self.to_el(val, vpos, km);
            return match &rt {
                Type::Array(_) => format!("ax_set({}, v{}, {})", root, idx[0], x),
                _ => {
                    let key = self.key_owned(idx[0]);
                    format!("ax_mset({}, {}, {})", root, key, x)
                }
            };
        }
        let x = self.to_el(val, vpos, km);
        let root = self.own(r, 0, km);
        let mut s = format!("{{ let x = {}; let mut r = ax_u({}); {{ let c0: &mut _ = &mut r; ", x, root);
        let mut t = rt;
        for (lvl, &ix) in idx.iter().enumerate() {
            let last = lvl + 1 == idx.len();
            match &t {
                Type::Array(e) => {
                    if last {
                        let _ = write!(s, "*ax_aslot(c{}, v{}) = x; ", lvl, ix);
                    } else {
                        let _ = write!(s, "let c{} = ax_aslot(c{}, v{}); ", lvl + 1, lvl, ix);
                    }
                    t = (**e).clone();
                }
                Type::Map(_, v) => {
                    if last {
                        let key = self.key_owned(ix);
                        let _ = write!(s, "Rc::make_mut(c{}).set({}, x); ", lvl, key);
                    } else {
                        let _ = write!(s, "let c{} = ax_mslot(c{}, {}); ", lvl + 1, lvl, self.el_ref(ix));
                    }
                    t = (**v).clone();
                }
                _ => unreachable!(),
            }
        }
        s.push_str("} Some(r) }");
        s
    }

    fn key_owned(&self, x: ir::ValueId) -> String {
        match self.ty(x) {
            Type::Bool => format!("(v{} as u8)", x),
            t if heap(t) => format!("ax_r(&v{}).clone()", x),
            _ => format!("v{}", x),
        }
    }

    /// Code of a builtin call; None when it was emitted as statements already.
    fn builtin(&mut self, i: &ir::Inst, bi: Builtin, args: &[ir::ValueId], km: u64) -> Option<String> {
        use Builtin as B;
        let a: Vec<String> = args.iter().map(|x| format!("v{}", x)).collect();
        let t0 = args.first().map(|&x| self.ty(x).clone()).unwrap_or(Type::Unit);
        let d = i.dst;
        Some(match bi {
            B::Print => {
                let mut s = String::from("{ let mut o = String::new(); ");
                for x in &a {
                    let _ = write!(s, "{}.show(&mut o, false); o.push(' '); ", x);
                }
                s.push_str("ax_show_line(&mut o); }");
                let _ = writeln!(self.s, "                {}", s);
                return None;
            }
            B::Str => match &t0 {
                Type::Str => self.own(args[0], 0, km),
                Type::Int => format!("ax_itos({})", a[0]),
                _ => format!("ax_tostr(&{})", a[0]),
            },
            B::Len => match &t0 {
                Type::Array(_) => match self.wv(args[0]) {
                    Some(k) => format!("(wn{} as i64)", k),
                    None => format!("(ax_ref(&{}).len() as i64)", a[0]),
                },
                Type::Str => format!("ax_str_len(ax_r(&{}))", a[0]),
                Type::Map(..) => format!("(ax_r(&{}).e.len() as i64)", a[0]),
                _ => format!("({}.1 - {}.0).max(0)", a[0], a[0]),
            },
            B::Sum => match elem_of(&t0) {
                Type::Float => format!("ax_ref(&{}).iter().fold(0.0f64, |s, &x| s + x)", a[0]),
                Type::Bool => format!("ax_ref(&{}).iter().fold(0i64, |s, &x| s + x as i64)", a[0]),
                _ => format!("ax_ref(&{}).iter().try_fold(0i64, |s, &x| s.checked_add(x)).unwrap_or_else(|| ax_trap(8))", a[0]),
            },
            B::Sort => {
                let x = self.own(args[0], 0, km);
                if elem_of(&t0) == Type::Int {
                    format!("ax_sort_i({})", x)
                } else {
                    format!("ax_sort({})", x)
                }
            }
            B::Sortby => {
                let x = self.own(args[0], 0, km);
                let k = self.own(args[1], 1, km);
                format!("ax_sortby({}, {})", x, k)
            }
            B::Rev => match &t0 {
                Type::Str => format!("ax_str_rev({})", self.own(args[0], 0, km)),
                _ => format!("ax_rev({})", self.own(args[0], 0, km)),
            },
            B::Push => {
                let x = self.own(args[0], 0, km);
                let e = self.to_el(args[1], 1, km);
                format!("ax_push({}, {})", x, e)
            }
            B::Pop => format!("ax_pop({})", self.own(args[0], 0, km)),
            B::Fill => {
                let e = self.to_el(args[1], 1, km);
                format!("ax_fill({}, {})", a[0], e)
            }
            B::Map => {
                let (callee, caps) = lower::par_map(self.m, self.f, i).expect("parallel map");
                let ret = self.m.funcs[callee as usize].ret.clone();
                let mut cargs: Vec<String> = caps.iter().map(|c| format!("v{}", c)).collect();
                cargs.push("x".into());
                let call = format!("f{}({})", callee, cargs.join(", "));
                let call = if ret == Type::Bool { format!("({} as u8)", call) } else { call };
                let (src, xt) = match &t0 {
                    Type::Range => (format!("({}.0..{}.1).collect::<Vec<i64>>()", a[0], a[0]), "i64".to_string()),
                    t => (format!("ax_ref(&{}).to_vec()", a[0]), inner(&elem_of(t))),
                };
                format!("ax_par_map({}, move |x: {}| {})", src, xt, call)
            }
            B::Find | B::Has | B::Contains => {
                let found = match &t0 {
                    Type::Str => format!("ax_str_find(&{}, &{})", a[0], a[1]),
                    Type::Map(..) => format!("(if ax_has(&{}, {}) {{ 0i64 }} else {{ -1i64 }})", a[0], self.el_ref(args[1])),
                    _ => format!("ax_find(&{}, {})", a[0], self.el_ref(args[1])),
                };
                if bi == B::Find {
                    found
                } else {
                    format!("({} >= 0)", found)
                }
            }
            B::Keys => format!("ax_keys(&{})", a[0]),
            B::Vals => format!("ax_vals(&{})", a[0]),
            B::Del => {
                let key = self.el_ref(args[1]);
                format!("ax_mdel({}, {})", self.own(args[0], 0, km), key)
            }
            B::Getor => {
                let Type::Map(_, vt) = &t0 else { unreachable!() };
                let dflt = self.to_el(args[2], 2, km);
                Self::from_el(vt, format!("ax_getor(&{}, {}, {})", a[0], self.el_ref(args[1]), dflt))
            }
            B::Join => {
                if elem_of(&t0) == Type::Str {
                    format!("ax_join_s(&{}, &{})", a[0], a[1])
                } else {
                    format!("ax_join(&{}, &{})", a[0], a[1])
                }
            }
            B::Split => format!("ax_split(&{}, &{})", a[0], a[1]),
            B::Chars => format!("ax_chars(&{})", a[0]),
            B::Trim => format!("ax_trim(&{})", a[0]),
            B::Upper => format!("ax_upper({})", self.own(args[0], 0, km)),
            B::Lower => format!("ax_lower({})", self.own(args[0], 0, km)),
            B::Replace => format!("ax_replace(&{}, &{}, &{})", a[0], a[1], a[2]),
            B::Starts => format!("ax_starts(&{}, &{})", a[0], a[1]),
            B::Ends => format!("ax_ends(&{}, &{})", a[0], a[1]),
            B::Ord => format!("ax_ord(&{})", a[0]),
            B::Chr => format!("ax_chr({})", a[0]),
            B::Isalpha => format!("ax_class(&{}, 0)", a[0]),
            B::Isdigit => format!("ax_class(&{}, 1)", a[0]),
            B::Isspace => format!("ax_class(&{}, 2)", a[0]),
            B::Isupper => format!("ax_class(&{}, 3)", a[0]),
            B::Islower => format!("ax_class(&{}, 4)", a[0]),
            B::Slice => match &t0 {
                Type::Str => format!("ax_str_slice(&{}, {}, {})", a[0], a[1], a[2]),
                _ => format!("ax_arr_slice(&{}, {}, {})", a[0], a[1], a[2]),
            },
            B::Read => format!("ax_read(&{})", a[0]),
            B::Lines => format!("ax_lines(&{})", a[0]),
            B::Exists => format!("ax_exists(&{})", a[0]),
            B::Write => format!("ax_write(&{}, &{}, false)", a[0], a[1]),
            B::Append => format!("ax_write(&{}, &{}, true)", a[0], a[1]),
            B::Input => "ax_input()".into(),
            B::Args => "ax_args()".into(),
            B::Time => "ax_time()".into(),
            B::Sqrt => format!("{}.sqrt()", a[0]),
            B::Sin => format!("deem_sin({})", a[0]),
            B::Cos => format!("deem_cos({})", a[0]),
            B::Tan => format!("deem_tan({})", a[0]),
            B::Exp => format!("deem_exp({})", a[0]),
            B::Log => format!("{{ let mut e = 0u32; let r = deem_log({}, &mut e); ax_chk(e); r }}", a[0]),
            B::Floor => format!("({}.floor() as i64)", a[0]),
            B::Ceil => format!("({}.ceil() as i64)", a[0]),
            B::Round => format!("deem_round({})", a[0]),
            B::Abs => match t0 {
                Type::Float => format!("{}.abs()", a[0]),
                _ => format!("{}.checked_abs().unwrap_or_else(|| ax_trap(8))", a[0]),
            },
            B::Min | B::Max => {
                let max = bi == B::Max;
                if args.len() == 1 {
                    Self::from_el(&elem_of(&t0), format!("ax_minmax(&{}, {})", a[0], max))
                } else {
                    match t0 {
                        Type::Float => format!("(if {} {} {} {{ {} }} else {{ {} }})", a[1], if max { ">" } else { "<" }, a[0], a[1], a[0]),
                        Type::Int => format!("{}.{}({})", a[0], if max { "max" } else { "min" }, a[1]),
                        _ => {
                            let (x, y) = (self.own(args[0], 0, km), self.own(args[1], 1, km));
                            format!("(if {}.cmpv(&{}) == Ordering::{} {{ {} }} else {{ {} }})", a[1], a[0], if max { "Greater" } else { "Less" }, y, x)
                        }
                    }
                }
            }
            B::Int => match t0 {
                Type::Float => format!("{{ let mut e = 0u32; let r = deem_f2i({}, &mut e); ax_chk(e); r }}", a[0]),
                Type::Bool => format!("({} as i64)", a[0]),
                Type::Str => format!("ax_parse_int(&{})", a[0]),
                _ => a[0].clone(),
            },
            B::Float => match t0 {
                Type::Int => format!("({} as f64)", a[0]),
                Type::Str => format!("ax_parse_float(&{})", a[0]),
                _ => a[0].clone(),
            },
            B::Bool => match t0 {
                Type::Int => format!("({} != 0)", a[0]),
                Type::Str => format!("ax_str_bool(&{})", a[0]),
                _ => a[0].clone(),
            },
            B::Rand => "deem_rand_f()".into(),
            B::Randint => format!("deem_randint_i({}, {})", a[0], a[1]),
            B::Seed => format!("deem_seed_i({})", a[0]),
            _ => unreachable!("unsupported builtin in the LLVM path: {:?} -> {}", bi, d),
        })
    }

    /// Jump from block `from` to `t` passing `args`. A heap argument is moved when the target
    /// does not use the value itself and no later argument repeats it; heap values that die on
    /// this edge are released, so the next in-place update finds a single owner.
    fn jump(&mut self, from: usize, t: u32, args: &[ir::ValueId]) {
        self.jump_moves(from, t, args);
        let _ = writeln!(self.s, "                bb = {};", t);
        let _ = writeln!(self.s, "                continue;");
    }

    /// The assignments of `jump` (block parameters, releases) without the transfer itself.
    fn jump_moves(&mut self, from: usize, t: u32, args: &[ir::ValueId]) {
        let params = &self.f.blocks[t as usize].params;
        let live_to = &self.live_in[t as usize];
        let mut moved: Vec<ir::ValueId> = Vec::new();
        for (n, &a) in args.iter().enumerate() {
            let e = if !heap(self.ty(a)) {
                format!("v{}", a)
            } else if !live_to.contains(&a) && !args[n + 1..].contains(&a) && !moved.contains(&a) {
                moved.push(a);
                format!("v{}.take()", a)
            } else {
                format!("v{}.clone()", a)
            };
            let _ = writeln!(self.s, "                let t{} = {};", n, e);
        }
        let mut dying: Vec<ir::ValueId> = self.live_out[from].iter().copied().filter(|x| !live_to.contains(x) && !moved.contains(x)).collect();
        dying.sort();
        for x in dying {
            let _ = writeln!(self.s, "                v{} = None;", x);
        }
        for (n, &p) in params.iter().enumerate().take(args.len()) {
            if matches!(self.ty(p), Type::Unit | Type::Never | Type::Func(..)) {
                continue;
            }
            let _ = writeln!(self.s, "                v{} = t{};", p, n);
        }
    }

    /// `ret` / unreachable terminators (the same in both control-flow layouts).
    fn leaf_term(&mut self, bi: usize, fi: usize, memo: &Option<Vec<String>>) {
        let b = &self.f.blocks[bi];
        match &b.term {
            Term::Ret(v) => {
                self.ops = vec![*v];
                self.consumed = 0;
                let e = if matches!(self.f.ret, Type::Unit | Type::Never) { "()".to_string() } else { self.own(*v, 0, b.term_kill) };
                if let Some(k) = memo {
                    let bits = match self.f.ret {
                        Type::Float => "r.to_bits() as i64",
                        Type::Bool => "r as i64",
                        _ => "r",
                    };
                    let _ = writeln!(self.s, "                let r = {};\n                deem_memo_put({}, {}, {});\n                return r;", e, fi, k.join(", "), bits);
                } else {
                    let _ = writeln!(self.s, "                return {};", e);
                }
            }
            Term::Unreachable => {
                let _ = writeln!(self.s, "                ax_trap(3);");
            }
            _ => unreachable!(),
        }
    }

    /// Code for block `x` and everything it dominates (Ramsey, "Beyond Relooper").
    fn tree(&mut self, rl: &Reloop, x: u32, ctx: &mut Vec<Frame>, memo: &Option<Vec<String>>) {
        let ys: Vec<u32> = rl.children[x as usize].iter().copied().filter(|&c| rl.merge[c as usize]).collect();
        if rl.header[x as usize] {
            if self.fast.is_none() {
                if let Some(fp) = self.fast_plan(rl, x) {
                    self.emit_fast(rl, x, fp, ctx, memo);
                }
            }
            let _ = writeln!(self.s, "'L{}: loop {{", x);
            ctx.push(Frame::Loop(x));
            self.within(rl, x, &ys, ctx, memo);
            ctx.pop();
            let _ = writeln!(self.s, "}}");
        } else {
            self.within(rl, x, &ys, ctx, memo);
        }
    }

    fn within(&mut self, rl: &Reloop, x: u32, ys: &[u32], ctx: &mut Vec<Frame>, memo: &Option<Vec<String>>) {
        if let Some((&y, rest)) = ys.split_last() {
            let _ = writeln!(self.s, "'B{}: {{", y);
            ctx.push(Frame::Block(y));
            self.within(rl, x, rest, ctx, memo);
            ctx.pop();
            let _ = writeln!(self.s, "}}");
            self.tree(rl, y, ctx, memo);
            return;
        }
        let bi = x as usize;
        let f = self.f;
        for i in &f.blocks[bi].insts {
            self.inst(i);
        }
        match &f.blocks[bi].term {
            Term::Jump(t, args) => self.edge(rl, bi, *t, args, ctx, memo),
            Term::Br(c, t, ta, e, ea) => {
                let _ = writeln!(self.s, "                if v{} {{", c);
                self.edge(rl, bi, *t, ta, ctx, memo);
                let _ = writeln!(self.s, "                }} else {{");
                self.edge(rl, bi, *e, ea, ctx, memo);
                let _ = writeln!(self.s, "                }}");
            }
            _ => self.leaf_term(bi, self.cur_fi, memo),
        }
    }

    fn edge(&mut self, rl: &Reloop, from: usize, t: u32, args: &[ir::ValueId], ctx: &mut Vec<Frame>, memo: &Option<Vec<String>>) {
        self.jump_moves(from, t, args);
        if rl.num[t as usize] <= rl.num[from] {
            let fast = matches!(&self.fast, Some(fp) if fp.head == t);
            let _ = writeln!(self.s, "continue '{}{};", if fast { "F" } else { "L" }, t);
        } else if rl.merge[t as usize] {
            let _ = writeln!(self.s, "break 'B{};", t);
        } else {
            self.tree(rl, t, ctx, memo);
        }
    }
}

/// `tostr(int)` results whose only uses are one `concat` of the same block: the digits are
/// written straight into the concatenation.
fn fused_tostr(f: &ir::Function) -> HashMap<ir::ValueId, ir::ValueId> {
    let mut uses: HashMap<ir::ValueId, usize> = HashMap::new();
    for b in &f.blocks {
        for i in &b.insts {
            for o in i.op.operands() {
                *uses.entry(o).or_default() += 1;
            }
        }
        for o in b.term.operands() {
            *uses.entry(o).or_default() += 1;
        }
    }
    let mut out = HashMap::new();
    for b in &f.blocks {
        let mut cand: HashMap<ir::ValueId, ir::ValueId> = HashMap::new();
        for i in &b.insts {
            if let Op::Un(UnK::ToStr, x) = &i.op {
                if f.value_types[*x as usize] == Type::Int {
                    cand.insert(i.dst, *x);
                }
            }
            if let Op::Concat(xs) = &i.op {
                for &x in xs {
                    if let Some(&n) = cand.get(&x) {
                        if uses.get(&x).copied().unwrap_or(0) == xs.iter().filter(|&&y| y == x).count() {
                            out.insert(x, n);
                        }
                    }
                }
            }
        }
    }
    out
}

/// `split(s, sep)` whose only use is one `index` later in the same block (`split(l, ",")[2]`):
/// the piece is found without building the array.
fn split_nth(f: &ir::Function) -> HashMap<ir::ValueId, (ir::ValueId, ir::ValueId)> {
    let mut uses: HashMap<ir::ValueId, usize> = HashMap::new();
    for b in &f.blocks {
        for i in &b.insts {
            for o in i.op.operands() {
                *uses.entry(o).or_default() += 1;
            }
        }
        for o in b.term.operands() {
            *uses.entry(o).or_default() += 1;
        }
    }
    let mut out = HashMap::new();
    for b in &f.blocks {
        let mut cand: HashMap<ir::ValueId, (ir::ValueId, ir::ValueId)> = HashMap::new();
        for i in &b.insts {
            if let Op::CallB(Builtin::Split, a) = &i.op {
                if a.len() == 2 && uses.get(&i.dst) == Some(&1) {
                    cand.insert(i.dst, (a[0], a[1]));
                }
            }
            if let Op::Index(x, k) = &i.op {
                if let Some(&c) = cand.get(x) {
                    if f.value_types[*k as usize] == Type::Int {
                        out.insert(*x, c);
                    }
                }
            }
        }
    }
    out
}

fn function(m: &ir::Module, fi: usize) -> String {
    let f = &m.funcs[fi];
    let (live_in, live_out) = heap_liveness(f);
    let fused = fused_tostr(f);
    let sn = split_nth(f);
    let skip: HashSet<ir::ValueId> = fused.keys().chain(sn.keys()).copied().collect();
    let webs = if std::env::var("DEEM_NOVIEWS").is_ok() { views::webs(f, &live_in, &live_out, &(0..f.value_types.len() as u32).collect()) } else { views::webs(f, &live_in, &live_out, &skip) };
    let mut g = Fg { m, f, s: String::new(), live_in, live_out, cur_fi: fi, ops: vec![], consumed: 0, fused, split_nth: sn, cur_dst: NO_VALUE, webs, fast: None };
    let ps: Vec<String> = f.params.iter().map(|&p| format!("p{}: {}", p, rty(&f.value_types[p as usize]))).collect();
    let _ = writeln!(g.s, "#[allow(unused_mut, unused_variables, unused_assignments, unreachable_code, unused_labels, clippy::all)]\nfn f{}({}) -> {} {{", fi, ps.join(", "), rty(&f.ret));
    for (v, t) in f.value_types.iter().enumerate() {
        if f.params.contains(&(v as u32)) {
            let _ = writeln!(g.s, "    let mut v{}: {} = p{};", v, rty(t), v);
        } else {
            let _ = writeln!(g.s, "    let mut v{}: {} = Default::default();", v, rty(t));
        }
    }
    for k in 0..g.webs.writable.len() {
        let _ = writeln!(g.s, "    let mut wp{}: *mut {} = std::ptr::null_mut();
    let mut wn{}: usize = 0;", k, inner(&g.webs.elem[k]), k);
    }
    for &p in &f.params {
        g.prep(p);
    }
    // automatic memoization (pure functions of up to four integer arguments)
    let memo: Option<Vec<String>> = if f.memo {
        let mut k: Vec<String> = f.params.iter().map(|&p| if *g.ty(p) == Type::Bool { format!("(p{} as i64)", p) } else { format!("p{}", p) }).collect();
        while k.len() < 4 {
            k.push("0".into());
        }
        Some(k)
    } else {
        None
    };
    if let Some(k) = &memo {
        let back = match f.ret {
            Type::Float => "f64::from_bits(o as u64)",
            Type::Bool => "(o != 0)",
            _ => "o",
        };
        let _ = writeln!(g.s, "    {{ let mut o = 0i64; if deem_memo_get({}, {}, &mut o) != 0 {{ return {}; }} }}", fi, k.join(", "), back);
    }
    if let Some(rl) = Reloop::new(f) {
        // structured control flow: real `loop`s and labeled blocks, which LLVM optimizes as loops
        g.tree(&rl, 0, &mut Vec::new(), &memo);
        let _ = writeln!(g.s, "    ax_trap(3)\n}}");
        return g.s;
    }
    let _ = writeln!(g.s, "    let mut bb: u32 = 0;\n    loop {{\n        match bb {{");
    for (bi, b) in f.blocks.iter().enumerate() {
        let _ = writeln!(g.s, "            {} => {{", bi);
        for i in &b.insts {
            g.inst(i);
        }
        match &b.term {
            Term::Jump(t, args) => g.jump(bi, *t, args),
            Term::Br(c, t, ta, e, ea) => {
                let _ = writeln!(g.s, "                if v{} {{", c);
                g.jump(bi, *t, ta);
                let _ = writeln!(g.s, "                }} else {{");
                g.jump(bi, *e, ea);
                let _ = writeln!(g.s, "                }}");
            }
            _ => g.leaf_term(bi, fi, &memo),
        }
        let _ = writeln!(g.s, "            }}");
    }
    let _ = writeln!(g.s, "            _ => ax_trap(3),\n        }}\n    }}\n}}");
    g.s
}

/// Rust source of the whole program: the runtime stub with the generated functions.
fn source(m: &ir::Module, ok: &[bool], stub: &str) -> String {
    // the stub calls an object-file entry; here the entry is the generated Rust function
    let mut s = stub.replace("\r\n", "\n").replace("extern \"C\" {\n    fn deem_entry_raw(err: *mut u32) -> i64;\n}", "unsafe fn deem_entry_raw(_err: *mut u32) -> i64 {\n    deem_gen_entry();\n    0\n}");
    s.push_str(PRELUDE);
    s.push_str(views::RT);
    for (g, (_, t)) in m.globals.iter().enumerate() {
        if !ty_ok(t) {
            continue;
        }
        let init = match t {
            Type::Int => "0",
            Type::Float => "0.0",
            Type::Bool => "false",
            Type::Range => "(0, 0)",
            t if heap(t) => "None",
            _ => "()",
        };
        let _ = writeln!(s, "static mut G{}: {} = {};", g, rty(t), init);
    }
    for fi in 0..m.funcs.len() {
        if ok[fi] {
            s.push_str(&function(m, fi));
        }
    }
    let _ = writeln!(s, "fn deem_gen_entry() {{\n    let _ = f{}();\n}}", m.entry);
    s
}

/// Ahead-of-time compilation through LLVM: the program is written out as Rust source and
/// compiled by `rustc -O` (about a second to build; fast code).
pub fn aot_llvm(m: &ir::Module, out: &str, stub: &str) -> Result<String, String> {
    let m = &lower::lower(m);
    let ok = eligible(m);
    if !ok[m.entry as usize] {
        let bad: Vec<String> = m.funcs.iter().enumerate().filter(|(i, _)| !ok[*i]).map(|(i, f)| format!("{} ({})", f.name, why_not(m, &ok, i))).collect();
        return Err(format!(
            "the LLVM path supports numbers, strings, arrays, maps with int/str/bool keys, loops, recursion and closures in map/filter/sortby/fold/any/all.\n  not native: {}",
            bad.join(", ")
        ));
    }
    let t0 = std::time::Instant::now();
    let src = source(m, &ok, stub);
    let gen_ms = t0.elapsed().as_secs_f64() * 1e3;
    static BUILDS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let tmp = std::env::temp_dir().join(format!("deem_llvm_{}_{}", std::process::id(), BUILDS.fetch_add(1, std::sync::atomic::Ordering::SeqCst)));
    std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
    let rs = tmp.join("program.rs");
    std::fs::write(&rs, &src).map_err(|e| e.to_string())?;
    if let Ok(keep) = std::env::var("DEEM_KEEP_RS") {
        let _ = std::fs::write(&keep, &src);
    }
    let rustc = std::env::var("RUSTC").unwrap_or_else(|_| "rustc".into());
    let t1 = std::time::Instant::now();
    let st = std::process::Command::new(&rustc)
        .arg(&rs)
        // one codegen unit: with the default 16 the hot loops land in a different partition
        // from the helpers they call and lose inlining/layout (primes sieve 1.4x slower)
        .args(["-C", "opt-level=3", "-C", "codegen-units=1", "-C", "panic=abort", "-C", "target-cpu=native", "--edition", "2021", "-A", "warnings", "-o", out])
        .output()
        .map_err(|e| format!("cannot run `{}`: {} (the LLVM path needs a Rust toolchain at build time)", rustc, e))?;
    if !st.status.success() {
        return Err(format!("rustc failed:\n{}", String::from_utf8_lossy(&st.stderr).lines().take(30).collect::<Vec<_>>().join("\n")));
    }
    let _ = std::fs::remove_dir_all(&tmp);
    Ok(format!("wrote {} (LLVM path: {} bytes of Rust, generation {:.1} ms, rustc {:.0} ms, {} native functions)", out, src.len(), gen_ms, t1.elapsed().as_secs_f64() * 1e3, ok.iter().filter(|x| **x).count()))
}
