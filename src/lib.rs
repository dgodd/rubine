//! A small, embeddable Ruby interpreter.
//!
//! The intended use is running user-supplied Ruby functions for things like
//! data transformation:

//! ```no_run
//! use rubine::Engine;
//! use std::collections::HashMap;
//!
//! let engine = Engine::new();
//! let mut input = HashMap::new();
//! input.insert("name".to_string(), "Ada".into());
//!
//! let out = engine.run_function_hash(
//!     r#"
//!       def transform(input)
//!         { greeting: "Hello, #{input[:name]}!" }
//!       end
//!     "#,
//!     "transform",
//!     input,
//! ).unwrap();
//!
//! assert_eq!(out["greeting"].as_str().unwrap(), "Hello, Ada!");
//! ```

// Some structural choices in the evaluator trip style lints: native functions
// take a fixed, wide signature, the AST has a few large variants, and several
// recursive helpers thread a context parameter only to recurse with it.
#![allow(
    clippy::field_reassign_with_default,
    clippy::if_same_then_else,
    clippy::large_enum_variant,
    clippy::manual_find,
    clippy::match_like_matches_macro,
    clippy::needless_range_loop,
    clippy::only_used_in_recursion,
    clippy::ptr_arg,
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::while_let_loop
)]

use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt;
use std::rc::Rc;
use std::time::Duration;

use crate::interp::{Flow, Interp};
use crate::parser::parse_program;
use crate::runtime::{Runtime, TestOutcome, TestStatus};
pub use crate::value::Value;

pub mod ast;
pub mod builtins;
pub mod interp;
pub mod lexer;
pub mod parser;
pub mod runtime;
#[cfg(feature = "serde")]
pub mod serde_support;
pub mod value;

#[derive(Debug, Clone)]
pub struct RubyError {
    pub class: String,
    pub message: String,
    pub parse: bool,
    /// Ruby-level call stack (method names, innermost first) at the raise point.
    pub backtrace: Vec<String>,
}

impl fmt::Display for RubyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.parse {
            write!(f, "syntax error: {}", self.message)
        } else if self.class.is_empty() {
            write!(f, "{}", self.message)
        } else {
            write!(f, "{}: {}", self.class, self.message)
        }
    }
}

impl std::error::Error for RubyError {}

/// Bounds on a single `eval`/`call` used to run untrusted code. A `None` field
/// means that particular bound is disabled.
#[derive(Clone, Debug)]
pub struct Limits {
    /// Maximum number of evaluator steps (roughly, AST nodes executed).
    pub max_steps: Option<u64>,
    /// Wall-clock budget for the call.
    pub timeout: Option<Duration>,
    /// Maximum evaluator recursion depth (defaults to 1200).
    pub max_depth: Option<usize>,
    /// Maximum length of a single String, in bytes. Defaults to 64 MiB.
    pub max_string_bytes: Option<usize>,
    /// Maximum number of elements in an Array or entries in a Hash. Defaults
    /// to 4,000,000 (about 32 MiB of `mrb_value`-sized slots for an Array).
    pub max_collection_len: Option<usize>,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            max_steps: None,
            timeout: None,
            max_depth: None,
            max_string_bytes: Some(64 * 1024 * 1024),
            max_collection_len: Some(4_000_000),
        }
    }
}

fn flow_error(_rt: &Rc<RefCell<Runtime>>, flow: Flow) -> RubyError {
    match flow {
        Flow::Error(v) => match v {
            Value::Ex(e) => {
                let e = e.borrow();
                let class = e.class.borrow().name.clone();
                let message = e.message.clone();
                let backtrace = e.stack.clone();
                RubyError {
                    class,
                    message,
                    parse: false,
                    backtrace,
                }
            }
            other => RubyError {
                class: "Exception".into(),
                message: format!("{other:?}"),
                parse: false,
                backtrace: Vec::new(),
            },
        },
        Flow::Break(_) => RubyError {
            class: "LocalJumpError".into(),
            message: "break from proc-closure".into(),
            parse: false,
            backtrace: Vec::new(),
        },
        Flow::Return(_) => RubyError {
            class: "LocalJumpError".into(),
            message: "unexpected return".into(),
            parse: false,
            backtrace: Vec::new(),
        },
        Flow::Next(_) => RubyError {
            class: "LocalJumpError".into(),
            message: "unexpected next".into(),
            parse: false,
            backtrace: Vec::new(),
        },
        Flow::Redo | Flow::Retry => RubyError {
            class: "LocalJumpError".into(),
            message: "unexpected control flow".into(),
            parse: false,
            backtrace: Vec::new(),
        },
    }
}

fn key_string(v: &Value) -> Option<String> {
    match v {
        Value::Str(s) => Some(s.borrow().s.clone()),
        Value::Symbol(s) => Some(s.to_string()),
        Value::Int(i) => Some(i.to_string()),
        _ => None,
    }
}

fn convert_hash_result(
    result: &Value,
    function: &str,
) -> Result<HashMap<String, Value>, RubyError> {
    match result {
        Value::Hash(h) => {
            let entries = h.borrow().entries.clone();
            let mut out = HashMap::new();
            for (k, v) in entries {
                let key = key_string(&k).ok_or_else(|| RubyError {
                    class: "TypeError".into(),
                    message: "returned Hash keys must be strings or symbols".into(),
                    parse: false,
                    backtrace: Vec::new(),
                })?;
                out.insert(key, v);
            }
            Ok(out)
        }
        other => Err(RubyError {
            class: other.type_name().to_string(),
            message: format!(
                "function `{function}' must return a Hash, got {}",
                other.type_name()
            ),
            parse: false,
            backtrace: Vec::new(),
        }),
    }
}

/// An interpreter instance. Cloning the engine shares the same runtime state,
/// which is useful for cheap handles in multi-call embedding scenarios.
#[derive(Clone)]
pub struct Engine {
    rt: Rc<RefCell<Runtime>>,
    output: Rc<RefCell<String>>,
}

impl Default for Engine {
    fn default() -> Self {
        Self::new()
    }
}

impl Engine {
    pub fn new() -> Engine {
        Engine {
            rt: Rc::new(RefCell::new(Runtime::new())),
            output: Rc::new(RefCell::new(String::new())),
        }
    }

    /// An engine configured with execution limits (see [`Limits`]).
    pub fn new_with_limits(limits: Limits) -> Engine {
        let engine = Engine::new();
        engine.set_limits(limits);
        engine
    }

    /// Set the limits applied to every subsequent `eval`/`call` on this engine.
    pub fn set_limits(&self, limits: Limits) {
        self.rt.borrow_mut().limits = limits;
    }

    pub fn limits(&self) -> Limits {
        self.rt.borrow().limits.clone()
    }

    /// Evaluate Ruby source in the engine's persistent top-level context.
    /// Methods defined with `def` remain available for later `call`s.
    pub fn eval(&self, source: &str) -> Result<Value, RubyError> {
        let nodes = parse_program(source).map_err(|e| RubyError {
            class: "SyntaxError".into(),
            message: e,
            parse: true,
            backtrace: Vec::new(),
        })?;
        let mut interp = Interp::new(self.rt.clone());
        let r = interp.run_program(&nodes);
        self.output.borrow_mut().push_str(&interp.output);
        r.map_err(|f| flow_error(&self.rt, f))
    }

    /// Call a top-level Ruby function.
    pub fn call(&self, name: &str, args: Vec<Value>) -> Result<Value, RubyError> {
        let mut interp = Interp::new(self.rt.clone());
        let r = interp.call_function(name, args);
        self.output.borrow_mut().push_str(&interp.output);
        r.map_err(|f| flow_error(&self.rt, f))
    }

    /// Call a Ruby function with a single Hash argument.
    pub fn call_with_hash(
        &self,
        name: &str,
        input: HashMap<String, Value>,
    ) -> Result<Value, RubyError> {
        let h = Value::hash(
            input
                .into_iter()
                .map(|(k, v)| (Value::symbol(k), v))
                .collect(),
        );
        self.call(name, vec![h])
    }

    /// Evaluate source defining `function`, call it with `input`, and convert
    /// the returned Hash back into Rust.
    ///
    /// This is the main embedding entry point. Keys may be strings or symbols
    /// in the returned Ruby Hash; both are converted to Rust `String` keys.
    pub fn run_function_hash(
        &self,
        source: &str,
        function: &str,
        input: HashMap<String, Value>,
    ) -> Result<HashMap<String, Value>, RubyError> {
        self.eval(source)?;
        let result = self.call_with_hash(function, input)?;
        convert_hash_result(&result, function)
    }

    /// Parse and evaluate `source` once, returning a handle that calls
    /// `function` without re-parsing or re-evaluating the source each time.
    ///
    /// Use this in hot loops instead of `run_function_hash`, which re-parses on
    /// every call.
    pub fn prepare(&self, source: &str, function: &str) -> Result<PreparedFunction, RubyError> {
        self.eval(source)?;
        Ok(PreparedFunction {
            engine: self.clone(),
            name: function.to_string(),
        })
    }

    /// Evaluate source and return the value of an arbitrary expression.
    pub fn eval_to_string(&self, source: &str) -> Result<String, RubyError> {
        let v = self.eval(source)?;
        let mut interp = Interp::new(self.rt.clone());
        let s = interp
            .inspect_value(&v)
            .map_err(|f| flow_error(&self.rt, f))?;
        Ok(s)
    }

    pub fn set_global(&self, name: &str, value: Value) {
        self.rt.borrow_mut().globals.insert(name.to_string(), value);
    }

    pub fn get_global(&self, name: &str) -> Option<Value> {
        self.rt.borrow().globals.get(name).cloned()
    }

    /// All output produced by `puts`, `print`, `p`, etc. since the last clear.
    pub fn output(&self) -> String {
        self.output.borrow().clone()
    }

    pub fn take_output(&self) -> String {
        std::mem::take(&mut *self.output.borrow_mut())
    }

    pub fn clear_output(&self) {
        self.output.borrow_mut().clear();
    }

    pub fn test_results(&self) -> Vec<TestOutcome> {
        self.rt.borrow().test_results.clone()
    }

    pub fn clear_test_results(&self) {
        self.rt.borrow_mut().test_results.clear();
    }

    /// Run an mruby-style spec file and summarise the assertions.
    pub fn run_spec(&self, source: &str) -> Result<SpecReport, RubyError> {
        let start = self.rt.borrow().test_results.len();
        let eval_result = self.eval(source);
        let results: Vec<TestOutcome> = self.rt.borrow().test_results[start..].to_vec();
        let mut report = SpecReport::default();
        report.output = self.output.borrow().clone();
        report.results = results.clone();
        for r in results {
            match r.status {
                TestStatus::Pass => report.passed += 1,
                TestStatus::Skip => report.skipped += 1,
                TestStatus::Fail => {
                    report.failed += 1;
                    report.failures.push((r.name, r.message));
                }
            }
        }
        if let Err(e) = eval_result {
            report.failed += 1;
            report.failures.push(("<load>".into(), e.to_string()));
        }
        Ok(report)
    }
}

/// A function that has already been parsed and evaluated once. Calling it does
/// not re-parse the source.
#[derive(Clone)]
pub struct PreparedFunction {
    engine: Engine,
    name: String,
}

impl PreparedFunction {
    pub fn call(&self, args: Vec<Value>) -> Result<Value, RubyError> {
        self.engine.call(&self.name, args)
    }

    pub fn call_with_hash(&self, input: HashMap<String, Value>) -> Result<Value, RubyError> {
        self.engine.call_with_hash(&self.name, input)
    }

    /// Call with a Hash of inputs and convert the returned Hash to Rust.
    pub fn call_hash(
        &self,
        input: HashMap<String, Value>,
    ) -> Result<HashMap<String, Value>, RubyError> {
        let v = self.engine.call_with_hash(&self.name, input)?;
        convert_hash_result(&v, &self.name)
    }
}

#[derive(Debug, Clone, Default)]
pub struct SpecReport {
    pub passed: usize,
    pub failed: usize,
    pub skipped: usize,
    pub failures: Vec<(String, String)>,
    pub results: Vec<TestOutcome>,
    pub output: String,
}

impl SpecReport {
    pub fn success(&self) -> bool {
        self.failed == 0
    }

    pub fn summary(&self) -> String {
        format!(
            "{} passed, {} failed, {} skipped",
            self.passed, self.failed, self.skipped
        )
    }
}

// ----- Rust conversions ---------------------------------------------------

impl Value {
    /// Convert a Ruby String (or Symbol) into a Rust String.
    pub fn to_rust_string(&self) -> Option<String> {
        match self {
            Value::Str(s) => Some(s.borrow().s.clone()),
            Value::Symbol(s) => Some(s.to_string()),
            _ => None,
        }
    }

    /// Convert a Ruby Hash into a Rust HashMap when all values are already
    /// directly usable as `Value`s (keys must be strings or symbols).
    pub fn to_rust_hash(&self) -> Option<HashMap<String, Value>> {
        match self {
            Value::Hash(h) => {
                let mut out = HashMap::new();
                for (k, v) in h.borrow().entries.iter() {
                    out.insert(key_string(k)?, v.clone());
                }
                Some(out)
            }
            _ => None,
        }
    }

    /// A Ruby Integer as `i64`.
    pub fn to_i64(&self) -> Option<i64> {
        self.as_i64()
    }

    /// A Ruby Float (or Integer) as `f64`.
    pub fn to_f64(&self) -> Option<f64> {
        self.as_f64()
    }

    /// Ruby truthiness.
    pub fn is_truthy(&self) -> bool {
        self.truthy()
    }
}

impl From<()> for Value {
    fn from(_: ()) -> Self {
        Value::Nil
    }
}

impl From<bool> for Value {
    fn from(v: bool) -> Self {
        Value::Bool(v)
    }
}

impl From<i64> for Value {
    fn from(v: i64) -> Self {
        Value::Int(v)
    }
}

impl From<i32> for Value {
    fn from(v: i32) -> Self {
        Value::Int(v as i64)
    }
}

impl From<usize> for Value {
    fn from(v: usize) -> Self {
        Value::Int(v as i64)
    }
}

impl From<f64> for Value {
    fn from(v: f64) -> Self {
        Value::Float(v)
    }
}

impl From<&str> for Value {
    fn from(v: &str) -> Self {
        Value::string(v)
    }
}

impl From<String> for Value {
    fn from(v: String) -> Self {
        Value::string(v)
    }
}

impl From<&String> for Value {
    fn from(v: &String) -> Self {
        Value::string(v.clone())
    }
}

impl<T: Into<Value>> From<Option<T>> for Value {
    fn from(v: Option<T>) -> Self {
        match v {
            Some(v) => v.into(),
            None => Value::Nil,
        }
    }
}

impl<T: Into<Value>> From<Vec<T>> for Value {
    fn from(v: Vec<T>) -> Self {
        Value::array(v.into_iter().map(Into::into).collect())
    }
}

impl<T: Into<Value>> From<HashMap<String, T>> for Value {
    fn from(v: HashMap<String, T>) -> Self {
        Value::hash(
            v.into_iter()
                .map(|(k, v)| (Value::symbol(k), v.into()))
                .collect(),
        )
    }
}
