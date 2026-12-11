//! Loop-invariant code motion: pure, non-trapping instructions whose operands
//! are defined outside the loop are hoisted into the loop preheader.

use super::cfg::{def_block, def_sites, loops, Dom};
use super::effects::removable;
use crate::ir::*;
use std::collections::HashSet;

pub fn run(m: &mut Module) -> usize {
    let mut total = 0;
    for fi in 0..m.funcs.len() {
        for _ in 0..4 {
            let c = run_fn(m, fi);
            total += c;
            if c == 0 {
                break;
            }
        }
    }
    total
}

fn run_fn(m: &mut Module, fi: usize) -> usize {
    let hoistable: Vec<Vec<bool>> = m.funcs[fi].blocks.iter().map(|b| b.insts.iter().map(|i| i.dst != NO_VALUE && (removable(m, &i.op) || matches!(i.op, Op::Global(_))) && !matches!(i.op, Op::Undef)).collect()).collect();
    let f = &mut m.funcs[fi];
    let dom = Dom::new(f);
    let ls = loops(f, &dom);
    let preds = f.preds();
    let mut moved = 0;
    for l in ls {
        // unique outside predecessor with a plain jump
        let outside: Vec<BlockId> = preds[l.header as usize].iter().copied().filter(|p| !l.blocks.contains(p) && dom.reachable(*p)).collect();
        if outside.len() != 1 {
            continue;
        }
        let pre = outside[0];
        if !matches!(f.blocks[pre as usize].term, Term::Jump(..)) {
            continue;
        }
        let defs = def_sites(f);
        let mut invariant_vals: HashSet<ValueId> = HashSet::new();
        let mut to_move: Vec<(BlockId, usize)> = Vec::new();
        // iterate blocks in RPO so that chains of invariants are found in one sweep
        let order: Vec<BlockId> = dom.rpo.iter().copied().filter(|b| l.blocks.contains(b)).collect();
        let mut progress = true;
        while progress {
            progress = false;
            for &b in &order {
                for (ii, inst) in f.blocks[b as usize].insts.iter().enumerate() {
                    if !hoistable.get(b as usize).and_then(|v| v.get(ii)).copied().unwrap_or(false) || invariant_vals.contains(&inst.dst) {
                        continue;
                    }
                    let ok = inst.op.operands().iter().all(|&v| invariant_vals.contains(&v) || def_block(defs[v as usize]).map(|db| !l.blocks.contains(&db)).unwrap_or(false));
                    if ok {
                        invariant_vals.insert(inst.dst);
                        to_move.push((b, ii));
                        progress = true;
                    }
                }
            }
        }
        if to_move.is_empty() {
            continue;
        }
        // extract in discovery order (operands before users), then delete from source blocks
        let mut extracted: Vec<Inst> = to_move.iter().map(|&(b, i)| f.blocks[b as usize].insts[i].clone()).collect();
        let mut by_block: Vec<(BlockId, usize)> = to_move.clone();
        by_block.sort_by(|a, b| b.cmp(a));
        for (b, i) in by_block {
            f.blocks[b as usize].insts.remove(i);
        }
        moved += extracted.len();
        f.blocks[pre as usize].insts.append(&mut extracted);
        // only one loop per round: CFG facts (defs) are stale now
        return moved;
    }
    moved
}
