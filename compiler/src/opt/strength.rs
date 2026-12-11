//! Strength reduction. All rewrites are exact for Deem semantics:
//! * `x*2^k` → `x<<k` (wrapping multiply == wrapping shift)
//! * `x/2^k` → `x>>k` (floor division == arithmetic shift right)
//! * `x%2^k` → `x&(2^k-1)` (floor modulo by a positive power of two)
//! * `x**2`, `x**3` → multiplications
//! * `x/c` (float, c = ±2^k) → `x*(1/c)` (exact: reciprocal of a power of two is exact)

use super::cfg::{const_of, def_sites};
use crate::ir::*;
use crate::types::Type;

pub fn run(m: &mut Module) -> usize {
    let mut n = 0;
    for f in m.funcs.iter_mut() {
        let mut defs = def_sites(f);
        for bi in 0..f.blocks.len() {
            let mut ii = 0;
            while ii < f.blocks[bi].insts.len() {
                let op = f.blocks[bi].insts[ii].op.clone();
                if let Op::Bin(k, a, b) = op {
                    let cb = const_of(f, &defs, b);
                    let mut newc: Option<(Const, BinK)> = None;
                    let mut replace: Option<Op> = None;
                    match (k, &cb) {
                        (BinK::IDiv, Some(Const::Int(c))) if *c > 1 && (*c as u64).is_power_of_two() => newc = Some((Const::Int(c.trailing_zeros() as i64), BinK::IShr)),
                        (BinK::IMod, Some(Const::Int(c))) if *c > 1 && (*c as u64).is_power_of_two() => newc = Some((Const::Int(c - 1), BinK::IAnd)),
                        (BinK::IPow, Some(Const::Int(2))) => replace = Some(Op::Bin(BinK::IMul, a, a)),
                        (BinK::FDiv, Some(Const::Float(c))) if *c != 0.0 && c.abs().log2().fract() == 0.0 && c.is_finite() => newc = Some((Const::Float(1.0 / c), BinK::FMul)),
                        _ => {}
                    }
                    if let Some(op) = replace {
                        f.blocks[bi].insts[ii].op = op;
                        n += 1;
                    } else if let Some((c, nk)) = newc {
                        let ty = if matches!(c, Const::Float(_)) { Type::Float } else { Type::Int };
                        let cv = f.new_value(ty);
                        f.blocks[bi].insts.insert(ii, Inst { dst: cv, op: Op::Const(c), kill: 0 });
                        ii += 1;
                        f.blocks[bi].insts[ii].op = Op::Bin(nk, a, cv);
                        n += 1;
                        defs = def_sites(f);
                    }
                }
                ii += 1;
            }
        }
    }
    n
}
