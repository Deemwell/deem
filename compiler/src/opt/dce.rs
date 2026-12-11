//! Dead code elimination: unreachable blocks, dead instructions, dead block
//! parameters (mark–sweep from roots: effects, traps, branches, returns).

use super::cfg::{def_sites, Def};
use super::effects::removable;
use crate::ir::*;
use std::collections::HashMap;

pub fn remove_unreachable(m: &mut Module) -> usize {
    let mut n = 0;
    for f in m.funcs.iter_mut() {
        n += remove_unreachable_fn(f);
    }
    n
}

pub fn remove_unreachable_fn(f: &mut Function) -> usize {
    let rpo = f.rpo();
    if rpo.len() == f.blocks.len() {
        return 0;
    }
    let mut keep = vec![false; f.blocks.len()];
    for &b in &rpo {
        keep[b as usize] = true;
    }
    let mut remap: HashMap<BlockId, BlockId> = HashMap::new();
    let mut nb = Vec::new();
    for (i, b) in std::mem::take(&mut f.blocks).into_iter().enumerate() {
        if keep[i] {
            remap.insert(i as BlockId, nb.len() as BlockId);
            nb.push(b);
        }
    }
    let removed = keep.iter().filter(|k| !**k).count();
    for b in nb.iter_mut() {
        b.term.map_targets(&mut |t| remap[&t]);
    }
    f.blocks = nb;
    removed
}

pub fn run(m: &mut Module) -> usize {
    let mut total = remove_unreachable(m);
    for fi in 0..m.funcs.len() {
        total += run_fn(m, fi);
    }
    total
}

fn run_fn(m: &mut Module, fi: usize) -> usize {
    let f = &m.funcs[fi];
    let defs = def_sites(f);
    let nv = f.value_types.len();
    let mut live = vec![false; nv];
    let mut work: Vec<ValueId> = Vec::new();
    let mut inst_live: Vec<Vec<bool>> = f.blocks.iter().map(|b| vec![false; b.insts.len()]).collect();
    let mark = |v: ValueId, live: &mut Vec<bool>, work: &mut Vec<ValueId>| {
        if (v as usize) < live.len() && !live[v as usize] {
            live[v as usize] = true;
            work.push(v);
        }
    };
    // roots
    for (bi, b) in f.blocks.iter().enumerate() {
        for (ii, i) in b.insts.iter().enumerate() {
            if !removable(m, &i.op) || i.dst == NO_VALUE {
                inst_live[bi][ii] = true;
                for v in i.op.operands() {
                    mark(v, &mut live, &mut work);
                }
                if i.dst != NO_VALUE {
                    mark(i.dst, &mut live, &mut work);
                }
            }
        }
        match &b.term {
            Term::Br(c, ..) => mark(*c, &mut live, &mut work),
            Term::Ret(v) => mark(*v, &mut live, &mut work),
            _ => {}
        }
    }
    let preds = f.preds();
    while let Some(v) = work.pop() {
        match defs[v as usize] {
            Def::Inst(b, i) => {
                if !inst_live[b as usize][i] {
                    inst_live[b as usize][i] = true;
                }
                for o in f.blocks[b as usize].insts[i].op.operands() {
                    mark(o, &mut live, &mut work);
                }
            }
            Def::Param(b, k) => {
                for &p in &preds[b as usize] {
                    let t = &f.blocks[p as usize].term;
                    for (e, s) in t.succs().iter().enumerate() {
                        if *s == b {
                            if let Some(&a) = t.args_for(e).get(k) {
                                mark(a, &mut live, &mut work);
                            }
                        }
                    }
                }
            }
            Def::None => {}
        }
    }
    // sweep
    let mut removed = 0;
    let f = &mut m.funcs[fi];
    for bi in 0..f.blocks.len() {
        let old = std::mem::take(&mut f.blocks[bi].insts);
        let mut kept = Vec::with_capacity(old.len());
        for (ii, i) in old.into_iter().enumerate() {
            if inst_live[bi][ii] {
                kept.push(i);
            } else {
                removed += 1;
            }
        }
        f.blocks[bi].insts = kept;
    }
    // dead params (never in entry block: those are function parameters)
    let preds = f.preds();
    for bi in 1..f.blocks.len() {
        let mut k = f.blocks[bi].params.len();
        while k > 0 {
            k -= 1;
            let p = f.blocks[bi].params[k];
            if live[p as usize] {
                continue;
            }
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
            removed += 1;
        }
    }
    removed
}
