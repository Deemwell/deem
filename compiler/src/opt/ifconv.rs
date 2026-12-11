//! If-conversion of small integer diamonds: a conditional update of one or two integers
//! becomes arithmetic, so the loop has no data-dependent branch to mispredict.
//!
//!   br c, T(), E()                 t  = int(c)
//!   T: v = iadd a, k; jump J(v)    v' = iadd a, imul(k, t)     (k = 1: iadd a, t)
//!   E: jump J(a)                   jump J(v')
//!
//! Only counters are converted: `y + k*int(c)` overflows exactly when the original `y + k` does
//! (integers are checked), while a general select `y + (x - y)*int(c)` could fail in `x - y`.
//! Only blocks with at most two non-trapping integer instructions are speculated.

use crate::builtins::Builtin;
use crate::ir::*;
use crate::types::Type;

fn speculable(f: &Function, i: &Inst) -> bool {
    match &i.op {
        Op::Const(Const::Int(_)) => true,
        Op::Bin(k, a, b) => {
            matches!(k, BinK::IAdd | BinK::ISub | BinK::IMul | BinK::IAnd | BinK::IShl | BinK::IShr) && f.value_types[*a as usize] == Type::Int && f.value_types[*b as usize] == Type::Int
        }
        _ => false,
    }
}

pub fn run(m: &mut Module) -> usize {
    let mut n = 0;
    for f in m.funcs.iter_mut() {
        // in the interpreter a branch is cheaper than the two or three instructions that replace it:
        // only functions that can become machine code (scalars and plain arrays) are converted
        let native = |t: &Type| matches!(t, Type::Int | Type::Float | Type::Bool | Type::Unit) || matches!(t, Type::Array(e) if matches!(**e, Type::Int | Type::Float | Type::Bool));
        if f.uses_try || f.ncaptures > 0 || !f.value_types.iter().all(native) {
            continue;
        }
        loop {
            let preds = f.preds();
            let mut done = false;
            for b in 0..f.blocks.len() {
                let Term::Br(c, t, ta, e, ea) = f.blocks[b].term.clone() else { continue };
                if !ta.is_empty() || !ea.is_empty() || t == e {
                    continue;
                }
                // `when_true`: the block with the instructions runs when c holds
                for (tb, eb, when_true) in [(t, e, true), (e, t, false)] {
                    let (tblk, eblk) = (&f.blocks[tb as usize], &f.blocks[eb as usize]);
                    if preds[tb as usize].len() != 1 || preds[eb as usize].len() != 1 || !tblk.params.is_empty() || !eblk.params.is_empty() {
                        continue;
                    }
                    if !eblk.insts.is_empty() || tblk.insts.is_empty() || tblk.insts.len() > 2 || !tblk.insts.iter().all(|i| speculable(f, i)) {
                        continue;
                    }
                    let (Term::Jump(j1, at), Term::Jump(j2, ae)) = (tblk.term.clone(), eblk.term.clone()) else { continue };
                    if j1 != j2 || j1 as usize == b || at.len() != ae.len() {
                        continue;
                    }
                    let diffs: Vec<usize> = (0..at.len()).filter(|&i| at[i] != ae[i]).collect();
                    if diffs.is_empty() || diffs.len() > 2 || diffs.iter().any(|&i| f.value_types[at[i] as usize] != Type::Int || f.value_types[ae[i] as usize] != Type::Int) {
                        continue;
                    }
                    let is_counter = |x: ValueId, y: ValueId| {
                        tblk.insts.iter().any(|ins| ins.dst == x && matches!(&ins.op, Op::Bin(BinK::IAdd, p, q) if *p == y || *q == y))
                    };
                    if !when_true || !diffs.iter().all(|&i| is_counter(at[i], ae[i])) {
                        continue;
                    }
                    // speculate the instructions, then select by arithmetic
                    let moved = std::mem::take(&mut f.blocks[tb as usize].insts);
                    let ci = f.new_value(Type::Int);
                    let mut add: Vec<Inst> = moved.clone();
                    add.push(Inst { dst: ci, op: Op::CallB(Builtin::Int, vec![c]), kill: 0 });
                    let mut args = ae.clone();
                    for &i in &diffs {
                        let (x, y) = (at[i], ae[i]); // x: value on the T path, y: on the E path
                        // counter pattern on the T path: x = y + k
                        let step = moved.iter().find(|ins| ins.dst == x).and_then(|ins| match &ins.op {
                            Op::Bin(BinK::IAdd, p, q) if *p == y => Some(*q),
                            Op::Bin(BinK::IAdd, p, q) if *q == y => Some(*p),
                            _ => None,
                        });
                        let is_one = |k: ValueId| f.blocks.iter().flat_map(|b| b.insts.iter()).chain(moved.iter()).any(|ins| ins.dst == k && matches!(ins.op, Op::Const(Const::Int(1))));
                        let one = step.map(is_one).unwrap_or(false);
                        let s = f.new_value(Type::Int);
                        match (step, when_true) {
                            (Some(_), true) if one => add.push(Inst { dst: s, op: Op::Bin(BinK::IAdd, y, ci), kill: 0 }),
                            (Some(k), true) => {
                                let p = f.new_value(Type::Int);
                                add.push(Inst { dst: p, op: Op::Bin(BinK::IMul, k, ci), kill: 0 });
                                add.push(Inst { dst: s, op: Op::Bin(BinK::IAdd, y, p), kill: 0 });
                            }
                            _ => unreachable!("only counters are converted"),
                        }
                        args[i] = s;
                    }
                    f.blocks[b].insts.extend(add);
                    f.blocks[b].term = Term::Jump(j1, args);
                    n += 1;
                    done = true;
                    break;
                }
                if done {
                    break;
                }
            }
            if !done {
                break;
            }
        }
    }
    if n > 0 {
        super::dce::remove_unreachable(m);
    }
    n
}
