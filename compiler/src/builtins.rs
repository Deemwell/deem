//! Built-in function table (prelude). Typing rules live in `typeck`, runtime
//! implementations in `deem_runtime::builtins`. Effects and trapping are
//! declared here, so the optimizer knows what it may reorder or remove.

macro_rules! builtins {
    ($( $id:ident = $name:literal, $module:literal, $effect:literal, $trap:literal, $sig:literal; )*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        #[repr(u16)]
        pub enum Builtin { $($id),* }
        pub const ALL: &[Builtin] = &[$(Builtin::$id),*];
        impl Builtin {
            pub fn name(self) -> &'static str { match self { $(Builtin::$id => $name),* } }
            /// std module the function belongs to (documentation / `deem inspect --builtins`)
            pub fn module(self) -> &'static str { match self { $(Builtin::$id => $module),* } }
            /// Observable side effect (IO, randomness, clock). Effectful calls are never reordered,
            /// removed, deduplicated or parallelised.
            pub fn effectful(self) -> bool { match self { $(Builtin::$id => $effect),* } }
            /// May raise a runtime error. Trapping calls are not removed even if their result is unused.
            pub fn traps(self) -> bool { match self { $(Builtin::$id => $trap),* } }
            pub fn signature(self) -> &'static str { match self { $(Builtin::$id => $sig),* } }
            pub fn from_name(s: &str) -> Option<Builtin> { match s { $($name => Some(Builtin::$id),)* _ => None } }
            pub fn from_u16(v: u16) -> Option<Builtin> { ALL.get(v as usize).copied() }
        }
    };
}

builtins! {
    Print = "print", "core", true, false, "(..any)->unit";
    Str = "str", "core", false, false, "(T)->str";
    Int = "int", "core", false, true, "(int|float|str|bool|any)->int";
    Float = "float", "core", false, true, "(int|float|str|any)->float";
    Bool = "bool", "core", false, true, "(bool|int|str|any)->bool";
    Len = "len", "core", false, false, "([T]|str|[K:V]|range|any)->int";
    Type = "type", "core", false, false, "(T)->str";
    Fail = "fail", "core", false, true, "(str)->never";
    Assert = "assert", "core", false, true, "(bool[,str])->unit";
    Abs = "abs", "math", false, false, "(N)->N";
    Min = "min", "math", false, true, "(T,T)->T | ([T])->T";
    Max = "max", "math", false, true, "(T,T)->T | ([T])->T";
    Sqrt = "sqrt", "math", false, false, "(float)->float";
    Sin = "sin", "math", false, false, "(float)->float";
    Cos = "cos", "math", false, false, "(float)->float";
    Tan = "tan", "math", false, false, "(float)->float";
    Exp = "exp", "math", false, false, "(float)->float";
    Log = "log", "math", false, false, "(float)->float";
    Floor = "floor", "math", false, false, "(float)->int";
    Ceil = "ceil", "math", false, false, "(float)->int";
    Round = "round", "math", false, false, "(float)->int";
    Rand = "rand", "math", true, false, "()->float";
    Randint = "randint", "math", true, false, "(int,int)->int";
    Seed = "seed", "math", true, false, "(int)->unit";
    Sum = "sum", "data", false, false, "([N])->N";
    Prod = "prod", "data", false, false, "([N])->N";
    Sort = "sort", "data", false, false, "([T])->[T]";
    Sortby = "sortby", "data", false, true, "([T],(T)->K)->[T]";
    Rev = "rev", "data", false, false, "([T])->[T] | (str)->str";
    Push = "push", "data", false, false, "([T],T)->[T]";
    Pop = "pop", "data", false, true, "([T])->[T]";
    Fill = "fill", "data", false, false, "(int,T)->[T]";
    Map = "map", "data", false, true, "([T],(T)->U)->[U]";
    Filter = "filter", "data", false, true, "([T],(T)->bool)->[T]";
    Fold = "fold", "data", false, true, "([T],A,(A,T)->A)->A";
    Any = "any", "data", false, true, "([T],(T)->bool)->bool";
    All = "all", "data", false, true, "([T],(T)->bool)->bool";
    Find = "find", "data", false, false, "([T],T)->int | (str,str)->int";
    Has = "has", "data", false, false, "([K:V],K)->bool";
    Contains = "contains", "data", false, false, "([T],T)->bool | (str,str)->bool | ([K:V],K)->bool";
    Keys = "keys", "data", false, false, "([K:V])->[K]";
    Vals = "vals", "data", false, false, "([K:V])->[V]";
    Del = "del", "data", false, false, "([K:V],K)->[K:V]";
    Join = "join", "data", false, false, "([T],str)->str";
    Split = "split", "data", false, false, "(str,str)->[str]";
    Chars = "chars", "data", false, false, "(str)->[str]";
    Trim = "trim", "data", false, false, "(str)->str";
    Upper = "upper", "data", false, false, "(str)->str";
    Lower = "lower", "data", false, false, "(str)->str";
    Replace = "replace", "data", false, false, "(str,str,str)->str";
    Starts = "starts", "data", false, false, "(str,str)->bool";
    Ends = "ends", "data", false, false, "(str,str)->bool";
    Ord = "ord", "data", false, true, "(str)->int";
    Chr = "chr", "data", false, true, "(int)->str";
    Slice = "slice", "data", false, true, "([T],int,int)->[T] | (str,int,int)->str";
    Dot = "dot", "math", false, true, "([N],[N])->N";
    Matmul = "matmul", "math", false, true, "([[float]],[[float]])->[[float]]";
    Read = "read", "io", true, true, "(str)->str";
    Write = "write", "io", true, true, "(str,str)->unit";
    Append = "append", "io", true, true, "(str,str)->unit";
    Lines = "lines", "io", true, true, "(str)->[str]";
    Exists = "exists", "io", true, false, "(str)->bool";
    Args = "args", "io", true, false, "()->[str]";
    Input = "input", "io", true, false, "()->str";
    Time = "time", "io", true, false, "()->float";
    Json = "json", "json", false, true, "(str)->any";
    Tojson = "tojson", "json", false, false, "(T)->str";
    // appended last: keeps the numeric ids of the binary format stable
    Error = "error", "core", true, false, "()->str";
    // character classes (true if the string is non-empty and every char matches)
    Isalpha = "isalpha", "data", false, false, "(str)->bool";
    Isdigit = "isdigit", "data", false, false, "(str)->bool";
    Isspace = "isspace", "data", false, false, "(str)->bool";
    Isupper = "isupper", "data", false, false, "(str)->bool";
    Islower = "islower", "data", false, false, "(str)->bool";
    // display of a program's final value: arrays as items separated by spaces, rows on lines
    Show = "show", "io", true, false, "(T)->unit";
    // top-level variables that functions change: one cell per variable (inserted by the compiler)
    Sget = "deem__sget", "core", true, true, "(int)->T";
    Sset = "deem__sset", "core", true, false, "(int,T)->unit";
    Stake = "deem__stake", "core", true, true, "(int)->T";
    // heavy textbook algorithms of the library, implemented natively
    Edit = "edit", "algo", false, false, "(S,S)->int";
    Lcs = "lcs", "algo", false, false, "(S,S)->int";
    Lis = "lis", "algo", false, false, "([T])->int";
    Knap = "knap", "algo", false, true, "(int,[[int]])->int";
    Ways = "ways", "algo", false, true, "(int,[int])->int";
    Mincoins = "mincoins", "algo", false, true, "(int,[int])->int";
    // `m[k] ?? literal` on a map, inserted by the compiler (internal)
    Getor = "deem__getor", "core", false, false, "([K:V],K,V)->V";
}

/// Builtins taking a function argument: the call is pure iff the argument is pure.
pub fn is_higher_order(b: Builtin) -> bool {
    matches!(b, Builtin::Map | Builtin::Filter | Builtin::Fold | Builtin::Any | Builtin::All | Builtin::Sortby)
}
