//! CFG utilities: dominators (Cooper–Harvey–Kennedy), dominator tree, natural loops,
//! value definition sites.

use crate::ir::*;
use std::collections::HashSet;

pub struct Dom {
    pub idom: Vec<Option<BlockId>>,
    pub rpo: Vec<BlockId>,
    pub rpo_index: Vec<usize>,
    pub children: Vec<Vec<BlockId>>,
}

impl Dom {
    pub fn new(f: &Function) -> Dom {
        let rpo = f.rpo();
        let n = f.blocks.len();
        let mut rpo_index = vec![usize::MAX; n];
        for (i, &b) in rpo.iter().enumerate() {
            rpo_index[b as usize] = i;
        }
        let preds = f.preds();
        let mut idom: Vec<Option<BlockId>> = vec![None; n];
        idom[0] = Some(0);
        let mut changed = true;
        while changed {
            changed = false;
            for &b in rpo.iter().skip(1) {
                let mut new: Option<BlockId> = None;
                for &p in &preds[b as usize] {
                    if idom[p as usize].is_none() {
                        continue;
                    }
                    new = Some(match new {
                        None => p,
                        Some(cur) => {
                            let (mut x, mut y) = (p, cur);
                            while x != y {
                                while rpo_index[x as usize] > rpo_index[y as usize] {
                                    x = idom[x as usize].unwrap();
                                }
                                while rpo_index[y as usize] > rpo_index[x as usize] {
                                    y = idom[y as usize].unwrap();
                                }
                            }
                            x
                        }
                    });
                }
                if new.is_some() && idom[b as usize] != new {
                    idom[b as usize] = new;
                    changed = true;
                }
            }
        }
        let mut children = vec![vec![]; n];
        for &b in &rpo {
            if b != 0 {
                if let Some(d) = idom[b as usize] {
                    children[d as usize].push(b);
                }
            }
        }
        Dom { idom, rpo, rpo_index, children }
    }
    pub fn reachable(&self, b: BlockId) -> bool {
        self.idom[b as usize].is_some()
    }
    pub fn dominates(&self, a: BlockId, mut b: BlockId) -> bool {
        if !self.reachable(b) {
            return true;
        }
        loop {
            if a == b {
                return true;
            }
            if b == 0 {
                return false;
            }
            b = self.idom[b as usize].unwrap();
        }
    }
}

pub struct Loop {
    pub header: BlockId,
    pub blocks: HashSet<BlockId>,
    pub latches: Vec<BlockId>,
}

pub fn loops(f: &Function, dom: &Dom) -> Vec<Loop> {
    let preds = f.preds();
    let mut out: Vec<Loop> = Vec::new();
    for &b in &dom.rpo {
        for s in f.blocks[b as usize].term.succs() {
            if dom.dominates(s, b) {
                // back edge b -> s
                if let Some(l) = out.iter_mut().find(|l| l.header == s) {
                    l.latches.push(b);
                } else {
                    out.push(Loop { header: s, blocks: HashSet::new(), latches: vec![b] });
                }
            }
        }
    }
    for l in out.iter_mut() {
        l.blocks.insert(l.header);
        let mut stack: Vec<BlockId> = l.latches.clone();
        while let Some(x) = stack.pop() {
            if l.blocks.insert(x) {
                for &p in &preds[x as usize] {
                    if dom.reachable(p) {
                        stack.push(p);
                    }
                }
            }
        }
    }
    // inner loops first
    out.sort_by_key(|l| l.blocks.len());
    out
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Def {
    Param(BlockId, usize),
    Inst(BlockId, usize),
    None,
}

pub fn def_sites(f: &Function) -> Vec<Def> {
    let mut d = vec![Def::None; f.value_types.len()];
    for (bi, b) in f.blocks.iter().enumerate() {
        for (k, &p) in b.params.iter().enumerate() {
            d[p as usize] = Def::Param(bi as BlockId, k);
        }
        for (k, i) in b.insts.iter().enumerate() {
            for v in i.defs() {
                d[v as usize] = Def::Inst(bi as BlockId, k);
            }
        }
    }
    d
}

pub fn def_block(d: Def) -> Option<BlockId> {
    match d {
        Def::Param(b, _) | Def::Inst(b, _) => Some(b),
        Def::None => None,
    }
}

/// Mutable access to the argument list of edge `k` of a terminator.
pub fn edge_args_mut(t: &mut Term, k: usize) -> Option<&mut Vec<ValueId>> {
    match (t, k) {
        (Term::Jump(_, a), 0) => Some(a),
        (Term::Br(_, _, a, _, _), 0) => Some(a),
        (Term::Br(_, _, _, _, b), 1) => Some(b),
        _ => None,
    }
}

/// Replace all uses of values according to `map` (applied transitively).
pub fn rewrite_uses(f: &mut Function, map: &std::collections::HashMap<ValueId, ValueId>) {
    if map.is_empty() {
        return;
    }
    let res = |mut v: ValueId| {
        let mut n = 0;
        while let Some(&a) = map.get(&v) {
            v = a;
            n += 1;
            if n > 1000 {
                break;
            }
        }
        v
    };
    for b in f.blocks.iter_mut() {
        for i in b.insts.iter_mut() {
            i.op.map_operands(&mut |v| res(v));
        }
        b.term.map_operands(&mut |v| res(v));
    }
}

pub fn const_of(f: &Function, defs: &[Def], v: ValueId) -> Option<Const> {
    match defs.get(v as usize)? {
        Def::Inst(b, i) => match &f.blocks[*b as usize].insts[*i].op {
            Op::Const(c) => Some(c.clone()),
            _ => None,
        },
        _ => None,
    }
}
