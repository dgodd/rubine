//! Abstract syntax tree for the subset of Ruby implemented by this crate.

use std::rc::Rc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VarKind {
    Local,
    Instance,
    Global,
    Class,
}

#[derive(Debug, Clone, Default)]
pub struct Params {
    pub required: Vec<String>,
    pub optional: Vec<(String, Node)>,
    pub rest: Option<String>,
    pub post: Vec<String>,
    pub block: Option<String>,
    pub keywords: Vec<(String, Option<Node>)>,
    pub kwrest: Option<String>,
    /// Destructured positional parameters: (required slot index, names).
    pub destructures: Vec<(usize, Vec<String>)>,
}

impl Params {
    pub fn is_empty(&self) -> bool {
        self.required.is_empty()
            && self.optional.is_empty()
            && self.rest.is_none()
            && self.post.is_empty()
            && self.keywords.is_empty()
            && self.kwrest.is_none()
    }

    /// Number of positional parameters that are always present.
    pub fn arity(&self) -> usize {
        self.required.len() + self.post.len()
    }
}

#[derive(Debug, Clone)]
pub enum StrPart {
    Lit(String),
    Interp(Box<Node>),
}

#[derive(Debug, Clone)]
pub enum Arg {
    Pos(Node),
    Splat(Node),
    BlockPass(Node),
}

#[derive(Debug, Clone)]
pub struct BlockLit {
    pub params: Params,
    pub body: Rc<Vec<Node>>,
}

#[derive(Debug, Clone)]
pub enum Target {
    Var(VarKind, String),
    Const(Option<Box<Node>>, String),
    Attr(Box<Node>, String),
    Index(Box<Node>, Vec<Node>),
    Splat(Box<Target>),
}

#[derive(Debug, Clone)]
pub enum HashEntry {
    Pair(Node, Node),
    Splat(Node),
}

#[derive(Debug, Clone)]
pub struct When {
    pub values: Vec<Node>,
    pub body: Vec<Node>,
}

#[derive(Debug, Clone)]
pub struct Rescue {
    pub classes: Vec<Node>,
    pub var: Option<Target>,
    pub body: Vec<Node>,
}

#[derive(Debug, Clone)]
pub enum Node {
    Nil,
    True,
    False,
    SelfVal,
    Int(i64),
    Float(f64),
    Str(Vec<StrPart>),
    DynSymbol(Vec<StrPart>),
    Symbol(String),
    Array(Vec<Arg>),
    Hash(Vec<(Node, Node)>),
    /// Keyword arguments at a call site (`f(k: 1)`); distinct from a braced
    /// Hash literal, which is positional.
    KwHash(Vec<(Node, Node)>),
    HashSplat(Vec<HashEntry>),
    Range(Box<Node>, Box<Node>, bool),
    Var(VarKind, String),
    Const(Option<Box<Node>>, String),
    Asgn(Box<Node>, Box<Node>),
    MultiAsgn(Vec<Target>, Option<Box<Node>>),
    OpAsgn(Box<Node>, String, Box<Node>),
    BinOp(Box<Node>, String, Box<Node>),
    UnOp(String, Box<Node>),
    And(Box<Node>, Box<Node>),
    Or(Box<Node>, Box<Node>),
    Not(Box<Node>),
    If(Box<Node>, Vec<Node>, Vec<Node>),
    While {
        cond: Box<Node>,
        body: Vec<Node>,
        until: bool,
    },
    For {
        vars: Vec<Target>,
        iter: Box<Node>,
        body: Vec<Node>,
    },
    Case {
        subject: Option<Box<Node>>,
        whens: Vec<When>,
        else_body: Vec<Node>,
    },
    Def {
        name: String,
        params: Params,
        body: Rc<Vec<Node>>,
        singleton: bool,
        receiver: Option<Box<Node>>,
    },
    ClassDef {
        path: Vec<String>,
        superclass: Option<Box<Node>>,
        body: Vec<Node>,
        is_module: bool,
        absolute: bool,
        scope: Option<Box<Node>>,
    },
    SingletonClass {
        target: Box<Node>,
        body: Vec<Node>,
    },
    Return(Option<Box<Node>>),
    Break(Option<Box<Node>>),
    Next(Option<Box<Node>>),
    Redo,
    Retry,
    Yield(Vec<Arg>),
    Super {
        args: Vec<Arg>,
        block: Option<BlockLit>,
        forward: bool,
    },
    Call {
        recv: Option<Box<Node>>,
        name: String,
        args: Vec<Arg>,
        block: Option<BlockLit>,
        safe_nav: bool,
    },
    Lambda(BlockLit),
    Index(Box<Node>, Vec<Arg>),
    Begin {
        body: Vec<Node>,
        rescues: Vec<Rescue>,
        else_body: Vec<Node>,
        ensure: Vec<Node>,
    },
    Defined(Box<Node>),
    Alias(String, String),
    Undef(Vec<String>),
}
