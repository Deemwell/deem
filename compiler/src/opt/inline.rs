//! Function inlining: direct calls to small, non-recursive callees without
//! `??` regions are replaced by a copy of the callee body.

use crate::ir::*;
use std::collections::HashMap;

const MAX_CALLEE: usize = 40;
const MAX_GROWTH: usize = 2000;

fn recursive_set(m: &Module) -> Vec<bool> {
    let n = m.funcs.len();
    let callees: Vec<Vec<FuncId>> = m
        .funcs
        .iter()
        .map(|f| {
            f.blocks
                .iter()
                .flat_map(|b| b.insts.iter())
                .flat_map(|i| match &i.op {
                    Op::Call(c, _) => vec![*c],
                    Op::Closure(c, _) => vec![*c],
                    Op::ParCall(cs, _) => cs.iter().map(|c| c.0).collect(),
                    _ => vec![],
                })
                .collect()
        })
        .collect();
    (0..n)
        .map(|i| {
            let mut seen = vec![false; n];
            let mut st = callees[i].clone();
            while let Some(c) = st.pop() {
                if c as usize == i {
                    return true;
                }
                if !seen[c as usize] {
                    seen[c as usize] = true;
                    st.extend(callees[c as usize].iter().copied());
                }
            }
            false
        })
        .collect()
}

/// Only scalar and scalar-array values: the function can become machine code.
fn natively_typed(f: &Function) -> bool {
    use crate::types::Type;
    let ok = |t: &Type| match t {
        Type::Int | Type::Float | Type::Bool | Type::Unit | Type::Never => true,
        Type::Array(e) => matches!(**e, Type::Int | Type::Float | Type::Bool),
        _ => false,
    };
    f.ncaptures == 0 && !f.uses_try && f.value_types.iter().all(ok) && !f.blocks.iter().flat_map(|b| b.insts.iter()).any(|i| matches!(i.op, Op::SetGlobal(..)))
}

fn has_loop(f: &Function) -> bool {
    f.blocks.iter().enumerate().any(|(bi, b)| b.term.succs().iter().any(|&s| (s as usize) <= bi))
}

pub fn run(m: &mut Module) -> usize {
    let rec = recursive_set(m);
    // a hot loop that can run as machine code is kept out of callers that cannot
    let island: Vec<bool> = m.funcs.iter().map(|f| has_loop(f) && natively_typed(f)).collect();
    let native_caller: Vec<bool> = m.funcs.iter().map(natively_typed).collect();
    let mut total = 0;
    for fi in 0..m.funcs.len() {
        let start = m.funcs[fi].inst_count();
        loop {
            if m.funcs[fi].inst_count() > start + MAX_GROWTH {
                break;
            }
            // find a candidate call
            let mut cand: Option<(usize, usize, FuncId)> = None;
            'search: for (bi, b) in m.funcs[fi].blocks.iter().enumerate() {
                for (ii, i) in b.insts.iter().enumerate() {
                    if let Op::Call(c, _) = &i.op {
                        let callee = &m.funcs[*c as usize];
                        if *c as usize != fi && !rec[*c as usize] && !callee.uses_try && !(island[*c as usize] && !native_caller[fi]) && callee.inst_count() <= MAX_CALLEE && callee.blocks.iter().all(|b| !b.term.succs().contains(&0)) {
                            cand = Some((bi, ii, *c));
                            break 'search;
                        }
                    }
                }
            }
            let Some((bi, ii, c)) = cand else { break };
            let callee = m.funcs[c as usize].clone();
            inline_at(&mut m.funcs[fi], bi, ii, &callee);
            total += 1;
        }
    }
    total
}

fn inline_at(f: &mut Function, bi: usize, ii: usize, callee: &Function) {
    let call = f.blocks[bi].insts[ii].clone();
    let Op::Call(_, args) = &call.op else { return };
    // split block: head keeps insts[..ii], tail gets insts[ii+1..] and the terminator
    let tail_insts = f.blocks[bi].insts.split_off(ii + 1);
    f.blocks[bi].insts.pop(); // the call itself
    let tail_term = std::mem::replace(&mut f.blocks[bi].term, Term::Unreachable);
    let tail_kill = f.blocks[bi].term_kill;
    let tail = f.blocks.len() as BlockId;
    f.blocks.push(Block { params: vec![call.dst], insts: tail_insts, term: tail_term, term_kill: tail_kill });
    // value mapping
    let mut vmap: HashMap<ValueId, ValueId> = HashMap::new();
    for (k, &p) in callee.params.iter().enumerate() {
        vmap.insert(p, args[k]);
    }
    for v in 0..callee.value_types.len() as ValueId {
        if !vmap.contains_key(&v) {
            let nv = f.new_value(callee.value_types[v as usize].clone());
            vmap.insert(v, nv);
        }
    }
    let base = f.blocks.len() as BlockId;
    for cb in &callee.blocks {
        let mut nb = cb.clone();
        nb.params = nb.params.iter().map(|p| vmap[p]).collect();
        for i in nb.insts.iter_mut() {
            if i.dst != NO_VALUE {
                i.dst = vmap[&i.dst];
            }
            i.op.map_operands(&mut |v| vmap[&v]);
            i.kill = 0;
        }
        nb.term.map_operands(&mut |v| vmap[&v]);
        nb.term.map_targets(&mut |t| t + base);
        nb.term_kill = 0;
        if let Term::Ret(v) = nb.term {
            nb.term = Term::Jump(tail, vec![v]);
        }
        f.blocks.push(nb);
    }
    // entry block of the callee has its params substituted by args already
    f.blocks[base as usize].params.clear();
    f.blocks[bi].term = Term::Jump(base, vec![]);
}
