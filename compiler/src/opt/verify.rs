//! IR verifier: single definitions, valid targets, argument arity, and
//! "definition dominates use" for every operand. Run after every pass in
//! debug builds and in tests.

use super::cfg::{def_sites, Def, Dom};
use crate::ir::*;

pub fn verify(m: &Module) -> Result<(), String> {
    for (fi, f) in m.funcs.iter().enumerate() {
        verify_fn(f).map_err(|e| format!("in @{} (#{}): {}", f.name, fi, e))?;
    }
    Ok(())
}

fn verify_fn(f: &Function) -> Result<(), String> {
    let nv = f.value_types.len();
    let mut defined = vec![false; nv];
    for b in &f.blocks {
        for &p in &b.params {
            if p as usize >= nv || std::mem::replace(&mut defined[p as usize], true) {
                return Err(format!("value v{} defined twice / out of range", p));
            }
        }
        for i in &b.insts {
            for d in i.defs() {
                if d as usize >= nv || std::mem::replace(&mut defined[d as usize], true) {
                    return Err(format!("value v{} defined twice / out of range", d));
                }
            }
        }
    }
    let dom = Dom::new(f);
    let defs = def_sites(f);
    let check = |v: ValueId, ub: BlockId, upos: usize| -> Result<(), String> {
        if v as usize >= nv {
            return Err(format!("use of out-of-range value v{}", v));
        }
        match defs[v as usize] {
            Def::None => Err(format!("use of undefined value v{} in b{}", v, ub)),
            Def::Param(db, _) => {
                if dom.dominates(db, ub) {
                    Ok(())
                } else {
                    Err(format!("v{} (param of b{}) does not dominate its use in b{}", v, db, ub))
                }
            }
            Def::Inst(db, di) => {
                if db == ub {
                    if di < upos {
                        Ok(())
                    } else {
                        Err(format!("v{} used before its definition in b{}", v, ub))
                    }
                } else if dom.dominates(db, ub) {
                    Ok(())
                } else {
                    Err(format!("v{} (defined in b{}) does not dominate its use in b{}", v, db, ub))
                }
            }
        }
    };
    for (bi, b) in f.blocks.iter().enumerate() {
        if !dom.reachable(bi as BlockId) {
            continue;
        }
        for (ii, i) in b.insts.iter().enumerate() {
            for v in i.op.operands() {
                check(v, bi as BlockId, ii)?;
            }
        }
        for v in b.term.operands() {
            check(v, bi as BlockId, b.insts.len())?;
        }
        for (k, s) in b.term.succs().iter().enumerate() {
            if *s as usize >= f.blocks.len() {
                return Err(format!("b{} jumps to missing block b{}", bi, s));
            }
            let want = f.blocks[*s as usize].params.len();
            let got = b.term.args_for(k).len();
            let is_try = matches!(b.term, Term::TryEnter(..));
            if !is_try && want != got {
                return Err(format!("b{} passes {} args to b{} which has {} params", bi, got, s, want));
            }
            if is_try && want != 0 {
                return Err(format!("try target b{} must not have params", s));
            }
        }
    }
    Ok(())
}
