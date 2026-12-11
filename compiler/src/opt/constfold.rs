//! Constant folding + propagation + algebraic identities + branch folding.
//! Only transformations that are exact under Deem semantics are applied
//! (wrapping int arithmetic, floor division; floats are folded only for
//! operations whose IEEE result is unambiguous).

use super::cfg::{const_of, def_sites};
use crate::ir::*;
use std::collections::HashMap;
use std::sync::Arc;

fn fold_bin(k: BinK, a: &Const, b: &Const) -> Option<Const> {
    use Const::*;
    Some(match (k, a, b) {
        (BinK::IAdd, Int(x), Int(y)) => Int(x.checked_add(*y)?),
        (BinK::ISub, Int(x), Int(y)) => Int(x.checked_sub(*y)?),
        (BinK::IMul, Int(x), Int(y)) => Int(x.checked_mul(*y)?),
        (BinK::IDiv, Int(x), Int(y)) if *y != 0 && !(*x == i64::MIN && *y == -1) => {
            let q = x.wrapping_div(*y);
            Int(if (x.wrapping_rem(*y) != 0) && ((*x < 0) != (*y < 0)) { q - 1 } else { q })
        }
        (BinK::IMod, Int(x), Int(y)) if *y != 0 => {
            let r = x.wrapping_rem(*y);
            Int(if r != 0 && ((r < 0) != (*y < 0)) { r + y } else { r })
        }
        (BinK::IPow, Int(x), Int(y)) if *y >= 0 && *y < 64 => Int(x.checked_pow(*y as u32)?),
        (BinK::IShl, Int(x), Int(y)) if (0..64).contains(y) && (x << y) >> y == *x => Int(x << y),
        (BinK::IShr, Int(x), Int(y)) if (0..64).contains(y) => Int(x >> y),
        (BinK::IAnd, Int(x), Int(y)) => Int(x & y),
        (BinK::FAdd, Float(x), Float(y)) => Float(x + y),
        (BinK::FSub, Float(x), Float(y)) => Float(x - y),
        (BinK::FMul, Float(x), Float(y)) => Float(x * y),
        (BinK::FDiv, Float(x), Float(y)) if *y != 0.0 => Float(x / y),
        (BinK::ICmp(c), Int(x), Int(y)) => Bool(cmp(c, x.cmp(y))),
        (BinK::FCmp(c), Float(x), Float(y)) => Bool(match c {
            Cmp::Eq => x == y,
            Cmp::Ne => x != y,
            Cmp::Lt => x < y,
            Cmp::Le => x <= y,
            Cmp::Gt => x > y,
            Cmp::Ge => x >= y,
        }),
        (BinK::SCmp(c), Str(x), Str(y)) => Bool(cmp(c, x.cmp(y))),
        (BinK::Eq, Bool(x), Bool(y)) => Bool(x == y),
        (BinK::Ne, Bool(x), Bool(y)) => Bool(x != y),
        (BinK::SAdd, Str(x), Str(y)) => Str(Arc::from(format!("{}{}", x, y))),
        _ => return None,
    })
}

fn cmp(c: Cmp, o: std::cmp::Ordering) -> bool {
    use std::cmp::Ordering::*;
    match c {
        Cmp::Eq => o == Equal,
        Cmp::Ne => o != Equal,
        Cmp::Lt => o == Less,
        Cmp::Le => o != Greater,
        Cmp::Gt => o == Greater,
        Cmp::Ge => o != Less,
    }
}

enum Rw {
    Const(Const),
    Alias(ValueId),
}

pub fn run(m: &mut Module) -> usize {
    let mut total = 0;
    for f in m.funcs.iter_mut() {
        for _ in 0..8 {
            let c = run_fn(f);
            total += c;
            if c == 0 {
                break;
            }
        }
    }
    total
}

fn run_fn(f: &mut Function) -> usize {
    let defs = def_sites(f);
    let mut changes = 0;
    let mut alias: HashMap<ValueId, ValueId> = HashMap::new();
    for bi in 0..f.blocks.len() {
        for ii in 0..f.blocks[bi].insts.len() {
            let op = f.blocks[bi].insts[ii].op.clone();
            let rw = match &op {
                Op::Bin(k, a, b) => {
                    let (ca, cb) = (const_of(f, &defs, *a), const_of(f, &defs, *b));
                    match (&ca, &cb) {
                        (Some(x), Some(y)) => fold_bin(*k, x, y).map(Rw::Const),
                        _ => {
                            // algebraic identities (exact)
                            use Const::Int;
                            match (k, &ca, &cb) {
                                (BinK::IAdd, _, Some(Int(0))) | (BinK::ISub, _, Some(Int(0))) | (BinK::IMul, _, Some(Int(1))) | (BinK::IDiv, _, Some(Int(1))) | (BinK::IShl, _, Some(Int(0))) | (BinK::IShr, _, Some(Int(0))) => Some(Rw::Alias(*a)),
                                (BinK::IAdd, Some(Int(0)), _) | (BinK::IMul, Some(Int(1)), _) => Some(Rw::Alias(*b)),
                                (BinK::IMul, _, Some(Int(0))) | (BinK::IMul, Some(Int(0)), _) => Some(Rw::Const(Int(0))),
                                (BinK::IMod, _, Some(Int(1))) => Some(Rw::Const(Int(0))),
                                (BinK::FMul, _, Some(Const::Float(x))) if *x == 1.0 => Some(Rw::Alias(*a)),
                                (BinK::ISub, _, _) if a == b => Some(Rw::Const(Int(0))),
                                (BinK::ICmp(Cmp::Eq | Cmp::Le | Cmp::Ge), _, _) if a == b => Some(Rw::Const(Const::Bool(true))),
                                (BinK::ICmp(Cmp::Ne | Cmp::Lt | Cmp::Gt), _, _) if a == b => Some(Rw::Const(Const::Bool(false))),
                                _ => None,
                            }
                        }
                    }
                }
                Op::Un(k, a) => match (k, const_of(f, &defs, *a)) {
                    (UnK::INeg, Some(Const::Int(x))) => x.checked_neg().map(|v| Rw::Const(Const::Int(v))),
                    (UnK::FNeg, Some(Const::Float(x))) => Some(Rw::Const(Const::Float(-x))),
                    (UnK::Not, Some(Const::Bool(x))) => Some(Rw::Const(Const::Bool(!x))),
                    (UnK::IToF, Some(Const::Int(x))) => Some(Rw::Const(Const::Float(x as f64))),
                    (UnK::ToStr, Some(Const::Int(x))) => Some(Rw::Const(Const::Str(Arc::from(x.to_string())))),
                    (UnK::ToStr, Some(Const::Str(s))) => Some(Rw::Const(Const::Str(s))),
                    (UnK::ToStr, Some(Const::Bool(b))) => Some(Rw::Const(Const::Str(Arc::from(if b { "true" } else { "false" })))),
                    _ => None,
                },
                Op::Concat(xs) => {
                    let cs: Option<Vec<Const>> = xs.iter().map(|&x| const_of(f, &defs, x)).collect();
                    match cs {
                        Some(cs) if cs.iter().all(|c| matches!(c, Const::Str(_))) => {
                            let s: String = cs.iter().map(|c| if let Const::Str(s) = c { s.to_string() } else { String::new() }).collect();
                            Some(Rw::Const(Const::Str(Arc::from(s))))
                        }
                        _ => None,
                    }
                }
                _ => None,
            };
            match rw {
                Some(Rw::Const(c)) => {
                    f.blocks[bi].insts[ii].op = Op::Const(c);
                    changes += 1;
                }
                Some(Rw::Alias(v)) => {
                    let d = f.blocks[bi].insts[ii].dst;
                    alias.insert(d, v);
                    f.blocks[bi].insts[ii].op = Op::Undef;
                    changes += 1;
                }
                None => {}
            }
        }
        // branch folding
        if let Term::Br(c, t, ta, e, ea) = f.blocks[bi].term.clone() {
            if let Some(Const::Bool(b)) = const_of(f, &defs, c) {
                f.blocks[bi].term = if b { Term::Jump(t, ta) } else { Term::Jump(e, ea) };
                changes += 1;
            } else if t == e && ta == ea {
                f.blocks[bi].term = Term::Jump(t, ta);
                changes += 1;
            }
        }
    }
    super::cfg::rewrite_uses(f, &alias);
    // the instructions turned into Undef are dead now; uses were rewritten
    // block-parameter propagation: all incoming args equal (ignoring self)
    let preds = f.preds();
    let defs = def_sites(f);
    let reach = super::cfg::Dom::new(f);
    let mut alias: HashMap<ValueId, ValueId> = HashMap::new();
    let mut actions: Vec<(usize, usize, Result<ValueId, Const>)> = Vec::new();
    for bi in 1..f.blocks.len() {
        if !reach.reachable(bi as BlockId) {
            continue;
        }
        for k in 0..f.blocks[bi].params.len() {
            let p = f.blocks[bi].params[k];
            let mut same: Option<ValueId> = None;
            let mut same_const: Option<Const> = None;
            let mut ok = true;
            let mut any = false;
            for &pr in &preds[bi] {
                if !reach.reachable(pr) {
                    continue;
                }
                let t = &f.blocks[pr as usize].term;
                for (e, s) in t.succs().iter().enumerate() {
                    if *s as usize != bi {
                        continue;
                    }
                    let Some(&a) = t.args_for(e).get(k) else {
                        ok = false;
                        continue;
                    };
                    if a == p {
                        continue;
                    }
                    any = true;
                    let c = const_of(f, &defs, a);
                    match (&same, &c) {
                        (None, _) => {
                            same = Some(a);
                            same_const = c;
                        }
                        (Some(s0), _) if *s0 == a => {}
                        (Some(_), Some(cv)) if same_const.as_ref() == Some(cv) && !matches!(cv, Const::Float(_)) => {}
                        _ => ok = false,
                    }
                }
            }
            if ok && any {
                if let Some(s0) = same {
                    if let Some(c) = same_const {
                        actions.push((bi, k, Err(c)));
                    } else if super::cfg::def_block(defs[s0 as usize]).map(|db| reach.dominates(db, bi as BlockId) && db as usize != bi).unwrap_or(false) {
                        actions.push((bi, k, Ok(s0)));
                    }
                }
            }
        }
    }
    // apply (analysis above must not observe partial updates): params in reverse order
    actions.sort_by(|a, b| (b.0, b.1).cmp(&(a.0, a.1)));
    for (bi, k, target) in actions {
        let p = f.blocks[bi].params[k];
        let v = match target {
            Ok(v) => v,
            Err(c) => {
                let nv = f.new_value(f.value_types[p as usize].clone());
                f.blocks[bi].insts.insert(0, Inst { dst: nv, op: Op::Const(c), kill: 0 });
                nv
            }
        };
        alias.insert(p, v);
        f.blocks[bi].params.remove(k);
        for &pr in &preds[bi] {
            let t = &mut f.blocks[pr as usize].term;
            let succs = t.succs();
            for (e, s) in succs.iter().enumerate() {
                if *s as usize == bi {
                    if let Some(a) = super::cfg::edge_args_mut(t, e) {
                        a.remove(k);
                    }
                }
            }
        }
    }
    if !alias.is_empty() {
        changes += alias.len();
        super::cfg::rewrite_uses(f, &alias);
    }
    changes
}
