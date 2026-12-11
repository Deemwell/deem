//! Control-flow simplification: fewer blocks and jumps (each costs a dispatch in the
//! interpreter and a branch in machine code).
//!
//! * jump threading: an edge into an empty block that only jumps on goes straight to its target;
//! * block merging: a block whose only successor has no other predecessor absorbs it
//!   (the successor's parameters are replaced by the jump's arguments).
//!
//! Blocks of `??` regions (entered by `TryEnter`, or containing `TryExit`) are left alone.

use crate::ir::*;
use std::collections::{HashMap, HashSet};

fn run_fn(f: &mut Function) -> usize {
    let mut n = 0;
    loop {
        let mut changed = false;
        // blocks that are targets of TryEnter must keep their identity
        let mut pinned: HashSet<BlockId> = HashSet::new();
        for b in &f.blocks {
            if let Term::TryEnter(a, h) = b.term {
                pinned.insert(a);
                pinned.insert(h);
            }
        }
        // 1. thread jumps through empty forwarding blocks
        let fwd: HashMap<BlockId, (BlockId, Vec<ValueId>)> = f
            .blocks
            .iter()
            .enumerate()
            .filter_map(|(i, b)| match &b.term {
                Term::Jump(t, args) if b.insts.is_empty() && b.params.is_empty() && *t as usize != i && i != 0 && !pinned.contains(&(i as BlockId)) => Some((i as BlockId, (*t, args.clone()))),
                _ => None,
            })
            .collect();
        if !fwd.is_empty() {
            for b in f.blocks.iter_mut() {
                match &mut b.term {
                    Term::Jump(t, args) if args.is_empty() => {
                        if let Some((nt, na)) = fwd.get(t) {
                            *t = *nt;
                            *args = na.clone();
                            changed = true;
                        }
                    }
                    Term::Br(_, t, ta, e, ea) => {
                        if ta.is_empty() {
                            if let Some((nt, na)) = fwd.get(t) {
                                *t = *nt;
                                *ta = na.clone();
                                changed = true;
                            }
                        }
                        if ea.is_empty() {
                            if let Some((nt, na)) = fwd.get(e) {
                                *e = *nt;
                                *ea = na.clone();
                                changed = true;
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        // 2. merge a block into its only predecessor
        let preds = f.preds();
        let rpo: HashSet<BlockId> = f.rpo().into_iter().collect();
        for b in 0..f.blocks.len() {
            if !rpo.contains(&(b as BlockId)) {
                continue;
            }
            let Term::Jump(s, args) = f.blocks[b].term.clone() else { continue };
            let su = s as usize;
            let live_preds = preds[su].iter().filter(|p| rpo.contains(p)).count();
            if su == b || su == 0 || live_preds != 1 || pinned.contains(&s) || f.blocks[su].params.len() != args.len() {
                continue;
            }
            if f.blocks[su].insts.iter().any(|i| matches!(i.op, Op::TryExit)) || f.blocks[b].insts.iter().any(|i| matches!(i.op, Op::TryExit)) {
                continue;
            }
            // the successor's parameters are the jump's arguments
            let map: HashMap<ValueId, ValueId> = f.blocks[su].params.iter().copied().zip(args.iter().copied()).collect();
            let moved = std::mem::take(&mut f.blocks[su].insts);
            let term = std::mem::replace(&mut f.blocks[su].term, Term::Unreachable);
            f.blocks[su].params.clear();
            f.blocks[b].insts.extend(moved);
            f.blocks[b].term = term;
            if !map.is_empty() {
                let mut sub = |v: ValueId| *map.get(&v).unwrap_or(&v);
                for blk in f.blocks.iter_mut() {
                    for i in blk.insts.iter_mut() {
                        i.op.map_operands(&mut sub);
                    }
                    blk.term.map_operands(&mut sub);
                }
            }
            n += 1;
            changed = true;
            break; // predecessor lists are stale now
        }
        if !changed {
            break;
        }
        super::dce::remove_unreachable_fn(f);
    }
    n
}

pub fn run(m: &mut Module) -> usize {
    m.funcs.iter_mut().map(run_fn).sum()
}
