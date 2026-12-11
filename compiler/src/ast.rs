//! Abstract syntax tree. Every expression has a unique `id` used by the type
//! checker's side tables (types are stored per function instance, not in the AST).

use crate::diag::Span;

pub type ExprId = u32;

#[derive(Clone, Debug)]
pub struct Expr {
    pub id: ExprId,
    pub kind: ExprKind,
    pub span: Span,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Pow,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
}

impl BinOp {
    pub fn text(self) -> &'static str {
        use BinOp::*;
        match self {
            Add => "+",
            Sub => "-",
            Mul => "*",
            Div => "/",
            Mod => "%",
            Pow => "**",
            Eq => "==",
            Ne => "!=",
            Lt => "<",
            Le => "<=",
            Gt => ">",
            Ge => ">=",
            And => "&&",
            Or => "||",
        }
    }
    pub fn is_cmp(self) -> bool {
        matches!(self, BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnOp {
    Neg,
    Not,
}

#[derive(Clone, Debug)]
pub enum StrSeg {
    Lit(String),
    Expr(Expr),
}

#[derive(Clone, Debug)]
pub enum ExprKind {
    Int(i64),
    Float(f64),
    Bool(bool),
    Str(Vec<StrSeg>),
    Name(String),
    /// `_` — element placeholder inside `|:` / `|?`.
    Hole,
    /// `$` / `$name` — typed hole: the compiler reports the expected type and candidates.
    TypedHole(Option<String>),
    Array(Vec<Expr>),
    Map(Vec<(Expr, Expr)>),
    Unary(UnOp, Box<Expr>),
    Binary(BinOp, Box<Expr>, Box<Expr>),
    Range(Box<Expr>, Box<Expr>),
    Cond(Box<Expr>, Box<Expr>, Option<Box<Expr>>),
    Fallback(Box<Expr>, Box<Expr>),
    /// `piped` remembers the `a|f(b)` surface form for the formatter.
    Call { callee: Box<Expr>, args: Vec<Expr>, piped: bool },
    Index(Box<Expr>, Box<Expr>),
    Field(Box<Expr>, String),
    Lambda(Vec<Param>, Box<Expr>),
    /// `xs|:body` (map) — `_` is bound to the element inside `body`.
    MapPipe(Box<Expr>, Box<Expr>),
    /// `xs|?body` (filter)
    FilterPipe(Box<Expr>, Box<Expr>),
    Block(Vec<Stmt>),
    /// `@cond{..}` / `@{..}` (cond = None)
    While(Option<Box<Expr>>, Box<Expr>),
    /// `@i,x:iter{..}`
    For { idx: Option<String>, var: String, iter: Box<Expr>, body: Box<Expr> },
    Break,
    Continue,
    Return(Option<Box<Expr>>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssignOp {
    Set,
    Add,
    Sub,
    Mul,
    Div,
    Mod,
}

impl AssignOp {
    pub fn text(self) -> &'static str {
        match self {
            AssignOp::Set => "=",
            AssignOp::Add => "+=",
            AssignOp::Sub => "-=",
            AssignOp::Mul => "*=",
            AssignOp::Div => "/=",
            AssignOp::Mod => "%=",
        }
    }
    pub fn bin(self) -> Option<BinOp> {
        match self {
            AssignOp::Set => None,
            AssignOp::Add => Some(BinOp::Add),
            AssignOp::Sub => Some(BinOp::Sub),
            AssignOp::Mul => Some(BinOp::Mul),
            AssignOp::Div => Some(BinOp::Div),
            AssignOp::Mod => Some(BinOp::Mod),
        }
    }
}

#[derive(Clone, Debug)]
pub enum Stmt {
    Expr(Expr),
    Assign { id: ExprId, target: Expr, op: AssignOp, ty: Option<TypeAst>, value: Expr, span: Span },
}

#[derive(Clone, Debug)]
pub struct Param {
    pub name: String,
    pub ty: Option<TypeAst>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub enum TypeAst {
    Name(String, Span),
    Array(Box<TypeAst>),
    Map(Box<TypeAst>, Box<TypeAst>),
    Func(Vec<TypeAst>, Box<TypeAst>),
}

#[derive(Clone, Debug)]
pub struct FuncDef {
    pub name: String,
    pub params: Vec<Param>,
    pub ret: Option<TypeAst>,
    pub body: Expr,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct StructDef {
    pub name: String,
    pub fields: Vec<(String, TypeAst)>,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub enum Item {
    Import(String, Span),
    Struct(StructDef),
    Func(FuncDef),
    Stmt(Stmt),
}

#[derive(Clone, Debug, Default)]
pub struct Program {
    pub items: Vec<Item>,
    pub next_id: ExprId,
}

/// Prefix of compiler-generated variable names (`a[i++]`, `[e @x:xs]`, collecting loops).
/// A legal identifier, so formatted output re-parses; reserved by convention.
pub const GEN_PREFIX: &str = "deem__";

pub enum Child<'a> {
    E(&'a mut Expr),
    Stmts(&'a mut Vec<Stmt>),
}

impl Expr {
    /// Visit direct children.
    pub fn children(&self) -> Vec<&Expr> {
        use ExprKind::*;
        let mut v: Vec<&Expr> = Vec::new();
        match &self.kind {
            Int(_) | Float(_) | Bool(_) | Name(_) | Hole | TypedHole(_) | Break | Continue => {}
            Str(segs) => {
                for s in segs {
                    if let StrSeg::Expr(e) = s {
                        v.push(e)
                    }
                }
            }
            Array(xs) => v.extend(xs.iter()),
            Map(kv) => {
                for (k, x) in kv {
                    v.push(k);
                    v.push(x);
                }
            }
            Unary(_, a) => v.push(a),
            Binary(_, a, b) | Range(a, b) | Fallback(a, b) | Index(a, b) | MapPipe(a, b) | FilterPipe(a, b) => {
                v.push(a);
                v.push(b)
            }
            Cond(c, a, b) => {
                v.push(c);
                v.push(a);
                if let Some(b) = b {
                    v.push(b)
                }
            }
            Call { callee, args, .. } => {
                v.push(callee);
                v.extend(args.iter())
            }
            Field(a, _) => v.push(a),
            Lambda(_, b) => v.push(b),
            Block(stmts) => {
                for s in stmts {
                    match s {
                        Stmt::Expr(e) => v.push(e),
                        Stmt::Assign { target, value, .. } => {
                            v.push(target);
                            v.push(value)
                        }
                    }
                }
            }
            While(c, b) => {
                if let Some(c) = c {
                    v.push(c)
                }
                v.push(b)
            }
            For { iter, body, .. } => {
                v.push(iter);
                v.push(body)
            }
            Return(e) => {
                if let Some(e) = e {
                    v.push(e)
                }
            }
        }
        v
    }

    /// Visit direct children mutably (same order as `children`); statements of a
    /// block are exposed as `Child::Stmts` so passes can rewrite them.
    pub fn children_mut(&mut self, f: &mut dyn FnMut(Child<'_>)) {
        use ExprKind::*;
        match &mut self.kind {
            Int(_) | Float(_) | Bool(_) | Name(_) | Hole | TypedHole(_) | Break | Continue => {}
            Str(segs) => {
                for s in segs {
                    if let StrSeg::Expr(e) = s {
                        f(Child::E(e))
                    }
                }
            }
            Array(xs) => xs.iter_mut().for_each(|x| f(Child::E(x))),
            Map(kv) => {
                for (k, x) in kv {
                    f(Child::E(k));
                    f(Child::E(x));
                }
            }
            Unary(_, a) | Field(a, _) | Lambda(_, a) => f(Child::E(a)),
            Binary(_, a, b) | Range(a, b) | Fallback(a, b) | Index(a, b) | MapPipe(a, b) | FilterPipe(a, b) => {
                f(Child::E(a));
                f(Child::E(b))
            }
            Cond(c, a, b) => {
                f(Child::E(c));
                f(Child::E(a));
                if let Some(b) = b {
                    f(Child::E(b))
                }
            }
            Call { callee, args, .. } => {
                f(Child::E(callee));
                args.iter_mut().for_each(|x| f(Child::E(x)))
            }
            Block(stmts) => f(Child::Stmts(stmts)),
            While(c, b) => {
                if let Some(c) = c {
                    f(Child::E(c))
                }
                f(Child::E(b))
            }
            For { iter, body, .. } => {
                f(Child::E(iter));
                f(Child::E(body))
            }
            Return(e) => {
                if let Some(e) = e {
                    f(Child::E(e))
                }
            }
        }
    }

    pub fn count_nodes(&self) -> usize {
        1 + self.children().iter().map(|c| c.count_nodes()).sum::<usize>()
    }
}
