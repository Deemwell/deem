//! Common subexpression elimination: dominator-tree scoped value numbering.
//! Pure operations (including calls of pure functions) computed twice are
//! computed once; the dominating occurrence is reused.

use super::cfg::Dom;
use super::effects::pure_op;
use crate::ir::*;
use std::collections::HashMap;

pub fn run(m: &mut Module) -> usize {
    let mut total = 0;
    for fi in 0..m.funcs.len() {
        // decide purity with an immutable view
        let pure_insts: Vec<Vec<bool>> = m.funcs[fi].blocks.iter().map(|b| b.insts.iter().map(|i| i.dst != NO_VALUE && pure_op(m, &i.op) && cse_able(&i.op)).collect()).collect();
        let f = &mut m.funcs[fi];
        let dom = Dom::new(f);
        let mut alias: HashMap<ValueId, ValueId> = HashMap::new();
        let mut table: Vec<HashMap<String, ValueId>> = vec![HashMap::new()];
        // iterative DFS over the dominator tree
        enum Step {
            Enter(BlockId),
            Leave,
        }
        let mut stack = vec![Step::Enter(0)];
        while let Some(s) = stack.pop() {
            match s {
                Step::Leave => {
                    table.pop();
                }
                Step::Enter(b) => {
                    table.push(HashMap::new());
                    for ii in 0..f.blocks[b as usize].insts.len() {
                        if !pure_insts[b as usize][ii] {
                            continue;
                        }
                        let mut op = f.blocks[b as usize].insts[ii].op.clone();
                        op.map_operands(&mut |v| *alias.get(&v).unwrap_or(&v));
                        if let Op::Bin(k, a, c) = &mut op {
                            if k.commutative() && *a > *c {
                                std::mem::swap(a, c);
                            }
                        }
                        let ty = &f.value_types[f.blocks[b as usize].insts[ii].dst as usize];
                        let key = format!("{:?}|{:?}", op, ty);
                        let found = table.iter().rev().find_map(|t| t.get(&key).copied());
                        let dst = f.blocks[b as usize].insts[ii].dst;
                        match found {
                            Some(v) => {
                                alias.insert(dst, v);
                                f.blocks[b as usize].insts[ii].op = Op::Undef;
                                total += 1;
                            }
                            None => {
                                table.last_mut().unwrap().insert(key, dst);
                            }
                        }
                    }
                    stack.push(Step::Leave);
                    for &c in dom.children[b as usize].iter().rev() {
                        stack.push(Step::Enter(c));
                    }
                }
            }
        }
        super::cfg::rewrite_uses(f, &alias);
    }
    total
}

fn cse_able(op: &Op) -> bool {
    !matches!(op, Op::Undef | Op::Array(_) | Op::MapLit(_) | Op::Struct(..) | Op::Closure(..) | Op::SetPath(..) | Op::ParCall(..))
}
