//! Effect analysis (always on): computes for every function whether it is
//! *pure* (no observable side effects), *heavy* (contains loops/recursion —
//! worth parallelising) and whether it *may trap*. Greatest/least fixpoints
//! over the call graph handle recursion.

use super::cfg::{def_sites, Def};
use crate::builtins::{is_higher_order, Builtin};
use crate::ir::*;

/// Is a single (non-call) operation removable when unused, i.e. pure and non-trapping?
pub fn op_trivially_pure(op: &Op) -> bool {
    match op {
        Op::Const(_) | Op::Undef | Op::Closure(..) | Op::Array(_) | Op::MapLit(_) | Op::Struct(..) | Op::Range(..) | Op::Field(..) | Op::Concat(_) => true,
        Op::Bin(k, _, _) => !k.traps(),
        Op::Un(k, _) => !matches!(k, UnK::IterArr | UnK::RangeLo | UnK::RangeHi),
        _ => false,
    }
}

fn closure_target(f: &Function, defs: &[Def], v: ValueId) -> Option<FuncId> {
    match defs.get(v as usize)? {
        Def::Inst(b, i) => match &f.blocks[*b as usize].insts[*i].op {
            Op::Closure(fid, _) => Some(*fid),
            _ => None,
        },
        _ => None,
    }
}

pub fn run(m: &mut Module) {
    let n = m.funcs.len();
    let mut pure = vec![true; n];
    let mut heavy = vec![false; n];
    let mut trap = vec![false; n];
    // local facts
    struct Local {
        impure: bool,
        has_loop: bool,
        traps: bool,
        callees: Vec<FuncId>,
        hof_callees: Vec<FuncId>,
        heavy_builtin: bool,
    }
    let mut locals = Vec::with_capacity(n);
    for f in &m.funcs {
        let defs = def_sites(f);
        let mut l = Local { impure: false, has_loop: false, traps: false, callees: vec![], hof_callees: vec![], heavy_builtin: false };
        let dom = super::cfg::Dom::new(f);
        for &b in &dom.rpo {
            let blk = &f.blocks[b as usize];
            for s in blk.term.succs() {
                if dom.dominates(s, b) {
                    l.has_loop = true;
                }
            }
            if matches!(blk.term, Term::Unreachable) {
                l.traps = true;
            }
            for i in &blk.insts {
                match &i.op {
                    Op::Call(fid, _) => l.callees.push(*fid),
                    Op::ParCall(calls, _) => l.callees.extend(calls.iter().map(|c| c.0)),
                    Op::CallInd(..) => {
                        l.impure = true;
                        l.traps = true;
                    }
                    Op::CallB(b, args) => {
                        if b.effectful() {
                            l.impure = true;
                        }
                        if b.traps() {
                            l.traps = true;
                        }
                        if is_higher_order(*b) {
                            l.heavy_builtin = true;
                            match args.last().and_then(|&c| closure_target(f, &defs, c)) {
                                Some(fid) => l.hof_callees.push(fid),
                                None => l.impure = true,
                            }
                        }
                        if matches!(b, Builtin::Sort | Builtin::Matmul | Builtin::Sum | Builtin::Prod | Builtin::Dot | Builtin::Find | Builtin::Join | Builtin::Split) {
                            l.heavy_builtin = true;
                        }
                    }
                    Op::SetGlobal(..) => l.impure = true,
                    Op::Bin(k, _, _) if k.traps() => l.traps = true,
                    Op::Index(..) | Op::SetPath(..) | Op::Global(_) | Op::Un(UnK::IterArr, _) | Op::MapLit(_) => l.traps = true,
                    _ => {}
                }
            }
        }
        locals.push(l);
    }
    // fixpoints
    loop {
        let mut changed = false;
        for i in 0..n {
            let l = &locals[i];
            let p = !l.impure && l.callees.iter().chain(l.hof_callees.iter()).all(|&c| pure[c as usize]);
            if p != pure[i] {
                pure[i] = p;
                changed = true;
            }
            let t = l.traps || l.callees.iter().chain(l.hof_callees.iter()).any(|&c| trap[c as usize]);
            if t != trap[i] {
                trap[i] = t;
                changed = true;
            }
            let h = l.has_loop || l.heavy_builtin || l.callees.iter().any(|&c| heavy[c as usize] || c as usize == i);
            if h != heavy[i] {
                heavy[i] = h;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    // recursion through longer cycles ⇒ heavy: detect via reachability
    for i in 0..n {
        if heavy[i] {
            continue;
        }
        let mut seen = vec![false; n];
        let mut stack: Vec<FuncId> = locals[i].callees.clone();
        while let Some(c) = stack.pop() {
            if c as usize == i {
                heavy[i] = true;
                break;
            }
            if !seen[c as usize] {
                seen[c as usize] = true;
                stack.extend(locals[c as usize].callees.iter().copied());
            }
        }
    }
    for (i, f) in m.funcs.iter_mut().enumerate() {
        f.pure = pure[i];
        f.heavy = heavy[i];
        f.may_trap = trap[i];
    }
}

/// May this instruction be removed when its result is unused?
pub fn removable(m: &Module, op: &Op) -> bool {
    match op {
        Op::Call(fid, _) => {
            let f = &m.funcs[*fid as usize];
            f.pure && !f.may_trap
        }
        Op::CallB(b, _) => !b.effectful() && !b.traps(),
        o => op_trivially_pure(o),
    }
}

/// May this instruction be moved/deduplicated (no side effects; traps allowed when dominance is respected)?
pub fn pure_op(m: &Module, op: &Op) -> bool {
    match op {
        Op::Call(fid, _) => m.funcs[*fid as usize].pure,
        Op::CallB(b, _) => !b.effectful() && !is_higher_order(*b),
        Op::Bin(..) | Op::Un(..) | Op::Index(..) | Op::Global(_) => true,
        o => op_trivially_pure(o),
    }
}
