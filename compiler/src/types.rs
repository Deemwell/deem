//! Types and the unification store.

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Type {
    Int,
    Float,
    Bool,
    Str,
    Unit,
    Any,
    Range,
    /// Type of expressions that never produce a value (`^x`, `@^`, `fail(..)`).
    Never,
    Array(Box<Type>),
    Map(Box<Type>, Box<Type>),
    Struct(u32),
    /// Fixed-size record written as an array of different types: `[name, 3, 1.5]`.
    Tuple(Vec<Type>),
    Func(Vec<Type>, Box<Type>),
    Var(u32),
}

impl Type {
    pub fn arr(t: Type) -> Type {
        Type::Array(Box::new(t))
    }
    pub fn is_concrete(&self) -> bool {
        match self {
            Type::Var(_) => false,
            Type::Array(t) => t.is_concrete(),
            Type::Map(k, v) => k.is_concrete() && v.is_concrete(),
            Type::Func(ps, r) => ps.iter().all(|p| p.is_concrete()) && r.is_concrete(),
            Type::Tuple(ts) => ts.iter().all(|t| t.is_concrete()),
            _ => true,
        }
    }
    pub fn is_scalar(&self) -> bool {
        matches!(self, Type::Int | Type::Float | Type::Bool | Type::Unit)
    }
    pub fn display(&self, structs: &[String]) -> String {
        match self {
            Type::Int => "int".into(),
            Type::Float => "float".into(),
            Type::Bool => "bool".into(),
            Type::Str => "str".into(),
            Type::Unit => "unit".into(),
            Type::Any => "any".into(),
            Type::Range => "range".into(),
            Type::Never => "never".into(),
            Type::Array(t) => format!("[{}]", t.display(structs)),
            Type::Map(k, v) => format!("[{}:{}]", k.display(structs), v.display(structs)),
            Type::Struct(i) => structs.get(*i as usize).cloned().unwrap_or_else(|| format!("struct#{}", i)),
            Type::Func(ps, r) => format!("({})->{}", ps.iter().map(|p| p.display(structs)).collect::<Vec<_>>().join(","), r.display(structs)),
            Type::Tuple(ts) => format!("({})", ts.iter().map(|t| t.display(structs)).collect::<Vec<_>>().join(",")),
            Type::Var(v) => format!("?{}", v),
        }
    }
}

#[derive(Default, Clone)]
pub struct Subst {
    bind: Vec<Option<Type>>,
    /// Variable created for an integer literal: may only become `int` or `float`.
    numlit: Vec<bool>,
}

impl Subst {
    pub fn fresh(&mut self) -> Type {
        self.bind.push(None);
        self.numlit.push(false);
        Type::Var((self.bind.len() - 1) as u32)
    }
    pub fn fresh_num(&mut self) -> Type {
        self.bind.push(None);
        self.numlit.push(true);
        Type::Var((self.bind.len() - 1) as u32)
    }
    pub fn is_numlit(&self, t: &Type) -> bool {
        matches!(self.shallow(t), Type::Var(v) if self.numlit[v as usize])
    }
    pub fn shallow(&self, t: &Type) -> Type {
        let mut t = t.clone();
        while let Type::Var(v) = t {
            match &self.bind[v as usize] {
                Some(b) => t = b.clone(),
                None => return Type::Var(v),
            }
        }
        t
    }
    pub fn resolve(&self, t: &Type) -> Type {
        match self.shallow(t) {
            Type::Array(e) => Type::Array(Box::new(self.resolve(&e))),
            Type::Map(k, v) => Type::Map(Box::new(self.resolve(&k)), Box::new(self.resolve(&v))),
            Type::Func(ps, r) => Type::Func(ps.iter().map(|p| self.resolve(p)).collect(), Box::new(self.resolve(&r))),
            Type::Tuple(ts) => Type::Tuple(ts.iter().map(|t| self.resolve(t)).collect()),
            t => t,
        }
    }
    /// Resolve and replace remaining variables by their defaults (numeric literal → int, other → unit).
    pub fn finalize(&self, t: &Type) -> Type {
        match self.shallow(t) {
            Type::Var(v) => {
                if self.numlit[v as usize] {
                    Type::Int
                } else {
                    Type::Unit
                }
            }
            Type::Array(e) => Type::Array(Box::new(self.finalize(&e))),
            Type::Map(k, v) => Type::Map(Box::new(self.finalize(&k)), Box::new(self.finalize(&v))),
            Type::Func(ps, r) => Type::Func(ps.iter().map(|p| self.finalize(p)).collect(), Box::new(self.finalize(&r))),
            Type::Tuple(ts) => Type::Tuple(ts.iter().map(|t| self.finalize(t)).collect()),
            t => t,
        }
    }
    /// Bind all still-unbound numeric-literal variables to `int`.
    pub fn default_numlits(&mut self) -> bool {
        let mut changed = false;
        for i in 0..self.bind.len() {
            if self.bind[i].is_none() && self.numlit[i] {
                self.bind[i] = Some(Type::Int);
                changed = true;
            }
        }
        changed
    }
    fn occurs(&self, v: u32, t: &Type) -> bool {
        match self.shallow(t) {
            Type::Var(w) => v == w,
            Type::Array(e) => self.occurs(v, &e),
            Type::Map(k, x) => self.occurs(v, &k) || self.occurs(v, &x),
            Type::Func(ps, r) => ps.iter().any(|p| self.occurs(v, p)) || self.occurs(v, &r),
            Type::Tuple(ts) => ts.iter().any(|t| self.occurs(v, t)),
            _ => false,
        }
    }
    pub fn unify(&mut self, a: &Type, b: &Type) -> Result<(), ()> {
        let a = self.shallow(a);
        let b = self.shallow(b);
        match (&a, &b) {
            _ if a == b => Ok(()),
            (Type::Never, _) | (_, Type::Never) => Ok(()),
            (Type::Var(x), Type::Var(y)) => {
                let n = self.numlit[*x as usize] || self.numlit[*y as usize];
                self.numlit[*y as usize] = n;
                self.bind[*x as usize] = Some(b.clone());
                Ok(())
            }
            (Type::Var(x), t) | (t, Type::Var(x)) => {
                if self.numlit[*x as usize] && !matches!(t, Type::Int | Type::Float) {
                    return Err(());
                }
                if self.occurs(*x, t) {
                    return Err(());
                }
                self.bind[*x as usize] = Some(t.clone());
                Ok(())
            }
            (Type::Array(x), Type::Array(y)) => self.unify(&x.clone(), &y.clone()),
            (Type::Map(k1, v1), Type::Map(k2, v2)) => {
                self.unify(&k1.clone(), &k2.clone())?;
                self.unify(&v1.clone(), &v2.clone())
            }
            (Type::Tuple(x), Type::Tuple(y)) => {
                if x.len() != y.len() {
                    return Err(());
                }
                for (p, q) in x.clone().iter().zip(y.clone().iter()) {
                    self.unify(p, q)?;
                }
                Ok(())
            }
            (Type::Func(p1, r1), Type::Func(p2, r2)) => {
                if p1.len() != p2.len() {
                    return Err(());
                }
                for (x, y) in p1.clone().iter().zip(p2.clone().iter()) {
                    self.unify(x, y)?;
                }
                self.unify(&r1.clone(), &r2.clone())
            }
            _ => Err(()),
        }
    }
}
