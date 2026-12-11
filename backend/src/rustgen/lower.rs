//! Higher-order builtins for the LLVM path: `map` / `filter` / `sortby` / `fold` / `any` / `all`
//! with a closure literal (captures allowed) become plain loops that call the closure's function
//! directly (captured values first, as the interpreter passes them). Works on a copy of the module;
//! the interpreter keeps the original.
//!
//! A `map` whose closure is a heavy pure function of numbers over a range or a numeric array is
//! left as is: the code generator runs it on threads (as the interpreter does).

use deem_compiler::builtins::Builtin;
use deem_compiler::ir::{self, BinK, Block, Cmp, Const, Inst, Op, Term, UnK, NO_VALUE};
use deem_compiler::types::Type;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Map,
    Filter,
    Sortby,
    Fold,
    Any,
    All,
}

struct Site {
    block: usize,
    inst: usize,
    kind: Kind,
    callee: ir::FuncId,
    caps: Vec<ir::ValueId>,
    src: ir::ValueId,
    /// fold: the initial accumulator
    init: ir::ValueId,
}

pub(crate) fn def_of(f: &ir::Function, v: ir::ValueId) -> Option<&Inst> {
    f.blocks.iter().flat_map(|b| b.insts.iter()).find(|i| i.dst == v)
}

fn scalar(t: &Type) -> bool {
    matches!(t, Type::Int | Type::Float | Type::Bool | Type::Unit | Type::Never)
}

/// A function (and everything it calls) that only handles numbers: safe to run on another thread.
fn scalar_only(m: &ir::Module, fi: usize, seen: &mut Vec<bool>) -> bool {
    if seen[fi] {
        return true;
    }
    seen[fi] = true;
    let f = &m.funcs[fi];
    if !f.pure || f.uses_try || !f.value_types.iter().all(scalar) || !scalar(&f.ret) {
        return false;
    }
    f.blocks.iter().flat_map(|b| b.insts.iter()).all(|i| match &i.op {
        Op::Call(c, _) => scalar_only(m, *c as usize, seen),
        Op::ParCall(cs, _) => cs.iter().all(|c| scalar_only(m, c.0 as usize, seen)),
        Op::CallB(b, _) => !b.effectful(),
        Op::Closure(..) | Op::CallInd(..) | Op::SetGlobal(..) => false,
        _ => true,
    })
}

/// `map(src, closure)` that the code generator runs in parallel: a heavy pure numeric closure
/// (numeric captures) over a range or an `[int]` / `[float]` array, giving a numeric array.
pub(crate) fn par_map(m: &ir::Module, f: &ir::Function, i: &Inst) -> Option<(ir::FuncId, Vec<ir::ValueId>)> {
    let Op::CallB(Builtin::Map, args) = &i.op else { return None };
    if args.len() != 2 {
        return None;
    }
    let Some(Inst { op: Op::Closure(callee, caps), .. }) = def_of(f, args[1]) else { return None };
    let g = &m.funcs[*callee as usize];
    if !g.heavy || g.params.len() != caps.len() + 1 || !matches!(g.ret, Type::Int | Type::Float | Type::Bool) {
        return None;
    }
    let ty = |v: ir::ValueId| &f.value_types[v as usize];
    if !caps.iter().all(|&c| scalar(ty(c))) {
        return None;
    }
    let src_ok = match ty(args[0]) {
        Type::Range => true,
        Type::Array(e) => matches!(**e, Type::Int | Type::Float),
        _ => false,
    };
    if !src_ok || !scalar_only(m, *callee as usize, &mut vec![false; m.funcs.len()]) {
        return None;
    }
    Some((*callee, caps.clone()))
}

fn find_site(m: &ir::Module, fi: usize) -> Option<Site> {
    let f = &m.funcs[fi];
    if f.uses_try {
        return None;
    }
    for (bi, b) in f.blocks.iter().enumerate() {
        for (ii, i) in b.insts.iter().enumerate() {
            let Op::CallB(bt, args) = &i.op else { continue };
            let (kind, arity, fpos) = match bt {
                Builtin::Map => (Kind::Map, 1, 1),
                Builtin::Filter => (Kind::Filter, 1, 1),
                Builtin::Sortby => (Kind::Sortby, 1, 1),
                Builtin::Any => (Kind::Any, 1, 1),
                Builtin::All => (Kind::All, 1, 1),
                Builtin::Fold => (Kind::Fold, 2, 2),
                _ => continue,
            };
            if args.len() != fpos + 1 || !matches!(f.value_types[args[fpos] as usize], Type::Func(..)) {
                continue;
            }
            let Some(Inst { op: Op::Closure(callee, caps), .. }) = def_of(f, args[fpos]) else { continue };
            let g = &m.funcs[*callee as usize];
            if g.ncaptures != caps.len() || g.params.len() != caps.len() + arity {
                continue;
            }
            match &f.value_types[args[0] as usize] {
                Type::Range => {}
                Type::Array(_) => {}
                _ => continue,
            }
            if kind == Kind::Map && par_map(m, f, i).is_some() {
                continue;
            }
            return Some(Site { block: bi, inst: ii, kind, callee: *callee, caps: caps.clone(), src: args[0], init: if kind == Kind::Fold { args[1] } else { NO_VALUE } });
        }
    }
    None
}

fn new_val(f: &mut ir::Function, t: Type) -> ir::ValueId {
    f.value_types.push(t);
    (f.value_types.len() - 1) as ir::ValueId
}

fn push(b: &mut Block, f: &mut ir::Function, op: Op, t: Type, kill: u64) -> ir::ValueId {
    let d = new_val(f, t);
    b.insts.push(Inst { dst: d, op, kill });
    d
}

fn lower_site(m: &mut ir::Module, fi: usize, s: &Site) {
    let ret_t = m.funcs[s.callee as usize].ret.clone();
    let f = &mut m.funcs[fi];
    let orig = f.blocks[s.block].clone();
    let oi = orig.insts[s.inst].clone();
    let dst = oi.dst;
    let res_t = f.value_types[dst as usize].clone();
    let base = f.blocks.len() as u32;
    let (l, body, exit) = (base, base + 1, base + 2);
    let blank = |term: Term| Block { params: vec![], insts: vec![], term, term_kill: 0 };
    let ncap = s.caps.len();

    // head: everything before the builtin
    let mut head = blank(Term::Unreachable);
    head.params = orig.params.clone();
    head.insts = orig.insts[..s.inst].to_vec();
    let src_t = f.value_types[s.src as usize].clone();
    let (lo, hi) = match &src_t {
        Type::Range => {
            let range_def = f.blocks.iter().flat_map(|b| b.insts.iter()).find(|i| i.dst == s.src).map(|i| i.op.clone());
            match range_def {
                Some(Op::Range(a, b)) => (a, b),
                _ => {
                    let a = push(&mut head, f, Op::Un(UnK::RangeLo, s.src), Type::Int, 0);
                    let b = push(&mut head, f, Op::Un(UnK::RangeHi, s.src), Type::Int, 0);
                    (a, b)
                }
            }
        }
        _ => {
            let z = push(&mut head, f, Op::Const(Const::Int(0)), Type::Int, 0);
            let n = push(&mut head, f, Op::CallB(Builtin::Len, vec![s.src]), Type::Int, 0);
            (z, n)
        }
    };
    let elem_t = match &src_t {
        Type::Array(e) => (**e).clone(),
        _ => Type::Int,
    };
    // the loop-carried value: the result array, the keys (sortby) or the accumulator (fold)
    let (acc, acc_t) = match s.kind {
        Kind::Sortby => {
            let t = Type::Array(Box::new(ret_t.clone()));
            (new_val(f, t.clone()), t)
        }
        Kind::Any | Kind::All => (NO_VALUE, Type::Unit),
        _ => (dst, res_t.clone()),
    };
    let init = match s.kind {
        Kind::Fold => s.init,
        Kind::Any | Kind::All => NO_VALUE,
        _ => push(&mut head, f, Op::Array(vec![]), acc_t.clone(), 0),
    };
    let (tconst, fconst) = if matches!(s.kind, Kind::Any | Kind::All) {
        (push(&mut head, f, Op::Const(Const::Bool(true)), Type::Bool, 0), push(&mut head, f, Op::Const(Const::Bool(false)), Type::Bool, 0))
    } else {
        (NO_VALUE, NO_VALUE)
    };

    // loop header
    let i = new_val(f, Type::Int);
    let mut lb = blank(Term::Unreachable);
    let carried = acc != NO_VALUE;
    lb.params = if carried { vec![i, acc] } else { vec![i] };
    head.term = Term::Jump(l, if carried { vec![lo, init] } else { vec![lo] });
    let c = push(&mut lb, f, Op::Bin(BinK::ICmp(Cmp::Lt), i, hi), Type::Bool, 0);
    let done_args = match s.kind {
        Kind::Any => vec![fconst],
        Kind::All => vec![tconst],
        _ => vec![],
    };
    lb.term = Term::Br(c, body, vec![], exit, done_args);

    // body
    let mut bb = blank(Term::Unreachable);
    let elem = if matches!(src_t, Type::Range) { i } else { push(&mut bb, f, Op::Index(s.src, i), elem_t.clone(), 0) };
    let one = push(&mut bb, f, Op::Const(Const::Int(1)), Type::Int, 0);
    let i2 = push(&mut bb, f, Op::Bin(BinK::IAdd, i, one), Type::Int, 0);
    let mut cargs = s.caps.clone();
    let mut ckill = 0u64;
    if s.kind == Kind::Fold {
        cargs.push(acc);
        ckill |= 1 << ncap;
    }
    cargs.push(elem);
    let elem_pos = cargs.len() - 1;
    // the element dies at the call unless the loop still needs it (filter / sortby keep it)
    if matches!(s.kind, Kind::Map | Kind::Fold | Kind::Any | Kind::All) && elem != i {
        ckill |= 1 << elem_pos;
    }
    let x = push(&mut bb, f, Op::Call(s.callee, cargs), ret_t.clone(), ckill);
    let mut extra: Vec<Block> = vec![];
    let mut exit_params = vec![];
    match s.kind {
        Kind::Filter => {
            let (keep, skip) = (exit + 1, exit + 2);
            bb.term = Term::Br(x, keep, vec![], skip, vec![]);
            let mut kb = blank(Term::Unreachable);
            let acc2 = push(&mut kb, f, Op::CallB(Builtin::Push, vec![acc, elem]), acc_t.clone(), 0b11);
            kb.term = Term::Jump(l, vec![i2, acc2]);
            extra.push(kb);
            extra.push(blank(Term::Jump(l, vec![i2, acc])));
        }
        Kind::Map | Kind::Sortby => {
            let acc2 = push(&mut bb, f, Op::CallB(Builtin::Push, vec![acc, x]), acc_t.clone(), 0b11);
            bb.term = Term::Jump(l, vec![i2, acc2]);
        }
        Kind::Fold => {
            bb.term = Term::Jump(l, vec![i2, x]);
        }
        Kind::Any | Kind::All => {
            let cont = exit + 1;
            bb.term = if s.kind == Kind::Any { Term::Br(x, exit, vec![tconst], cont, vec![]) } else { Term::Br(x, cont, vec![], exit, vec![fconst]) };
            extra.push(blank(Term::Jump(l, vec![i2])));
            exit_params = vec![dst];
        }
    }

    // exit: the rest of the original block
    let mut eb = blank(orig.term.clone());
    eb.params = exit_params;
    eb.term_kill = orig.term_kill;
    if s.kind == Kind::Sortby {
        // stable sort of the source by the computed keys
        eb.insts.push(Inst { dst, op: Op::CallB(Builtin::Sortby, vec![s.src, acc]), kill: (oi.kill & 1) | 2 });
    }
    eb.insts.extend(orig.insts[s.inst + 1..].iter().cloned());

    f.blocks[s.block] = head;
    f.blocks.push(lb);
    f.blocks.push(bb);
    f.blocks.push(eb);
    f.blocks.extend(extra);
}

/// Drop `range` / closure values that no instruction uses any more; values left without a
/// definition get the unit type.
fn drop_dead(f: &mut ir::Function) {
    loop {
        let mut used = vec![false; f.value_types.len()];
        for b in &f.blocks {
            for i in &b.insts {
                for o in i.op.operands() {
                    used[o as usize] = true;
                }
            }
            for o in b.term.operands() {
                used[o as usize] = true;
            }
        }
        let mut changed = false;
        for b in f.blocks.iter_mut() {
            let before = b.insts.len();
            b.insts.retain(|i| !(i.dst != NO_VALUE && !used[i.dst as usize] && matches!(i.op, Op::Range(..) | Op::Closure(..))));
            changed |= before != b.insts.len();
        }
        if !changed {
            break;
        }
    }
    let mut defined = vec![false; f.value_types.len()];
    for b in &f.blocks {
        for &p in &b.params {
            defined[p as usize] = true;
        }
        for i in &b.insts {
            for d in i.defs() {
                defined[d as usize] = true;
            }
        }
    }
    for &p in &f.params {
        defined[p as usize] = true;
    }
    for (v, d) in defined.iter().enumerate() {
        if !d {
            f.value_types[v] = Type::Unit;
        }
    }
}

/// The module with higher-order pipelines turned into loops.
pub fn lower(m: &ir::Module) -> ir::Module {
    let mut out = m.clone();
    for fi in 0..out.funcs.len() {
        let mut changed = false;
        while let Some(s) = find_site(&out, fi) {
            lower_site(&mut out, fi, &s);
            changed = true;
        }
        if changed {
            drop_dead(&mut out.funcs[fi]);
        }
    }
    out
}
