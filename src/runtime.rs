//! Class registry and method lookup.

use std::collections::HashMap;
use std::rc::Rc;

use crate::Limits;
use crate::builtins;
use crate::value::{Class, ExVal, Method, NativeFn, ObjObj, Value, Vis, new_class};

pub struct Runtime {
    pub classes: HashMap<String, Class>,
    pub object_class: Class,
    pub class_class: Class,
    pub module_class: Class,
    pub main: Value,
    pub globals: HashMap<String, Value>,
    pub current_exception: Option<ExVal>,
    pub test_results: Vec<TestOutcome>,
    pub limits: Limits,
    /// Compiled regexps, keyed by source and Ruby option bits.
    #[cfg(feature = "regexp")]
    pub regex_cache: HashMap<(String, i64), Rc<regex::Regex>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TestStatus {
    Pass,
    Fail,
    Skip,
}

#[derive(Debug, Clone)]
pub struct TestOutcome {
    pub name: String,
    pub status: TestStatus,
    pub message: String,
}

impl Runtime {
    pub fn new() -> Runtime {
        let object_class = new_class("Object", None, false);
        let module_class = new_class("Module", Some(object_class.clone()), false);
        let class_class = new_class("Class", Some(module_class.clone()), false);

        let mut rt = Runtime {
            classes: HashMap::new(),
            object_class: object_class.clone(),
            class_class: class_class.clone(),
            module_class: module_class.clone(),
            main: Value::Nil,
            globals: HashMap::new(),
            current_exception: None,
            test_results: Vec::new(),
            limits: Limits::default(),
            #[cfg(feature = "regexp")]
            regex_cache: HashMap::new(),
        };
        for c in [&object_class, &module_class, &class_class] {
            rt.classes.insert(c.borrow().name.clone(), c.clone());
        }

        // Primitive and core classes in a roughly MRI-like hierarchy.
        let kernel = rt.add_module("Kernel");
        rt.add_class("BasicObject", None);
        rt.add_class("NilClass", Some("Object"));
        rt.add_class("TrueClass", Some("Object"));
        rt.add_class("FalseClass", Some("Object"));
        let numeric = rt.add_class("Numeric", Some("Object"));
        rt.add_class("Integer", Some("Numeric"));
        rt.add_class("Float", Some("Numeric"));
        let string = rt.add_class("String", Some("Object"));
        rt.add_class("Symbol", Some("Object"));
        let array = rt.add_class("Array", Some("Object"));
        let hash = rt.add_class("Hash", Some("Object"));
        let range = rt.add_class("Range", Some("Object"));
        rt.add_class("Proc", Some("Object"));
        rt.add_class("Method", Some("Object"));
        rt.add_class("Binding", Some("Object"));

        let enumerable = rt.add_module("Enumerable");
        let comparable = rt.add_module("Comparable");

        // Kernel is mixed into Object.
        {
            let mut o = object_class.borrow_mut();
            o.includes.push(kernel.clone());
        }
        for c in [&numeric, &string] {
            c.borrow_mut().includes.push(comparable.clone());
        }
        for c in [&array, &hash, &range] {
            c.borrow_mut().includes.push(enumerable.clone());
        }

        // Exceptions.
        rt.add_class("Exception", Some("Object"));
        let std_error = rt.add_class("StandardError", Some("Exception"));
        for name in [
            "RuntimeError",
            "ArgumentError",
            "TypeError",
            "ZeroDivisionError",
            "IndexError",
            "StopIteration",
            "NotImplementedError",
            "LocalJumpError",
            "IOError",
            "SystemCallError",
            "ScriptError",
            "EncodingError",
            "RegexpError",
        ] {
            rt.add_class(name, Some("StandardError"));
        }
        rt.add_class("NameError", Some("StandardError"));
        rt.add_class("SyntaxError", Some("ScriptError"));
        rt.add_class("TimeoutError", Some("RuntimeError"));
        rt.add_class("NoMethodError", Some("NameError"));
        rt.add_class("KeyError", Some("IndexError"));
        rt.add_class("FrozenError", Some("RuntimeError"));
        rt.add_class("RangeError", Some("StandardError"));
        rt.add_class("FloatDomainError", Some("RangeError"));
        rt.add_class("NoMemoryError", Some("Exception"));
        rt.add_class("SystemExit", Some("Exception"));
        rt.add_class("SystemStackError", Some("Exception"));
        let _ = std_error;

        rt.add_module("Math");
        rt.add_module("GC");
        rt.add_module("ObjectSpace");

        // `main` is an Object instance.
        let main = Value::Obj(Rc::new(std::cell::RefCell::new(ObjObj {
            frozen: false,
            class: object_class.clone(),
            ivars: HashMap::new(),
            singleton_methods: HashMap::new(),
        })));
        rt.main = main;

        // Root constants point at every core class/module.
        let names: Vec<(String, Class)> = rt
            .classes
            .iter()
            .map(|(n, c)| (n.clone(), c.clone()))
            .collect();
        for (name, class) in names {
            object_class
                .borrow_mut()
                .constants
                .insert(name, Value::Class(class.clone()));
        }
        {
            let mut o = object_class.borrow_mut();
            o.constants
                .insert("RUBY_VERSION".into(), Value::string("3.3.0"));
            o.constants
                .insert("MRUBY_VERSION".into(), Value::string("4.0.0"));
            o.constants.insert("ARGV".into(), Value::array(Vec::new()));
        }

        // Float constants.
        let float = rt.class("Float");
        {
            let mut f = float.borrow_mut();
            f.constants.insert("NAN".into(), Value::Float(f64::NAN));
            f.constants
                .insert("INFINITY".into(), Value::Float(f64::INFINITY));
            f.constants
                .insert("EPSILON".into(), Value::Float(f64::EPSILON));
            f.constants.insert("MAX".into(), Value::Float(f64::MAX));
            f.constants.insert("MIN".into(), Value::Float(f64::MIN));
        }
        let math = rt.class("Math");
        {
            let mut m = math.borrow_mut();
            m.constants
                .insert("PI".into(), Value::Float(std::f64::consts::PI));
            m.constants
                .insert("E".into(), Value::Float(std::f64::consts::E));
        }
        let int = rt.class("Integer");
        {
            let mut i = int.borrow_mut();
            i.constants.insert("MAX".into(), Value::Int(i64::MAX));
            i.constants.insert("MIN".into(), Value::Int(i64::MIN));
        }

        builtins::install(&mut rt);
        rt
    }

    pub fn add_class(&mut self, name: &str, super_name: Option<&str>) -> Class {
        let sc = super_name.map(|n| self.class(n));
        let c = new_class(name, sc, false);
        self.classes.insert(name.to_string(), c.clone());
        c
    }

    pub fn add_module(&mut self, name: &str) -> Class {
        // A module has no superclass; its methods reach Object through the
        // include chain instead.
        let c = new_class(name, None, true);
        self.classes.insert(name.to_string(), c.clone());
        c
    }

    pub fn class(&self, name: &str) -> Class {
        self.classes
            .get(name)
            .unwrap_or_else(|| panic!("missing core class {name}"))
            .clone()
    }

    pub fn class_of(&self, v: &Value) -> Class {
        match v {
            Value::Nil => self.class("NilClass"),
            Value::Bool(true) => self.class("TrueClass"),
            Value::Bool(false) => self.class("FalseClass"),
            Value::Int(_) => self.class("Integer"),
            Value::Float(_) => self.class("Float"),
            Value::Symbol(_) => self.class("Symbol"),
            Value::Str(a) => a
                .borrow()
                .class
                .clone()
                .unwrap_or_else(|| self.class("String")),
            Value::Array(a) => a
                .borrow()
                .class
                .clone()
                .unwrap_or_else(|| self.class("Array")),
            Value::Hash(h) => h
                .borrow()
                .class
                .clone()
                .unwrap_or_else(|| self.class("Hash")),
            Value::Range(r) => r.class.clone().unwrap_or_else(|| self.class("Range")),
            Value::Proc(_) => self.class("Proc"),
            Value::Obj(o) => o.borrow().class.clone(),
            Value::Class(c) => {
                if c.borrow().is_module {
                    self.module_class.clone()
                } else {
                    self.class_class.clone()
                }
            }
            Value::Ex(e) => e.borrow().class.clone(),
        }
    }

    pub fn define_native(&mut self, class_name: &str, name: &str, f: NativeFn) {
        let c = self.class(class_name);
        c.borrow_mut()
            .methods
            .insert(name.to_string(), Method::Native(f));
    }

    pub fn define_native_on(&mut self, class: &Class, name: &str, f: NativeFn) {
        class
            .borrow_mut()
            .methods
            .insert(name.to_string(), Method::Native(f));
    }

    pub fn define_singleton_native(&mut self, class_name: &str, name: &str, f: NativeFn) {
        let c = self.class(class_name);
        c.borrow_mut()
            .singleton_methods
            .insert(name.to_string(), Method::Native(f));
    }

    pub fn include_module(&mut self, class: &Class, module: &Class) {
        if class
            .borrow()
            .includes
            .iter()
            .any(|m| Rc::ptr_eq(m, module))
        {
            return;
        }
        // Whichever of include/prepend came first keeps its position.
        if class
            .borrow()
            .prepends
            .iter()
            .any(|m| Rc::ptr_eq(m, module))
        {
            return;
        }
        // A module's class variables override the including class's (mruby
        // #3235); copy them across so later lookups see the module's value.
        let cvars: Vec<(String, Value)> = module
            .borrow()
            .ivars
            .iter()
            .filter(|(k, _)| k.starts_with("@@"))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        for (k, v) in cvars {
            class.borrow_mut().ivars.insert(k, v);
        }
        class.borrow_mut().includes.push(module.clone());
    }

    /// The class/module in `class`'s ancestry that owns class variable `name`.
    pub fn cvar_owner(&self, class: &Class, name: &str) -> Option<Class> {
        for c in self.ancestors(class) {
            if c.borrow().ivars.contains_key(name) {
                return Some(c);
            }
        }
        None
    }

    /// Insert `module` ahead of `class`. Returns false when that would create a
    /// cycle or duplicate an existing position.
    pub fn prepend_module(&mut self, class: &Class, module: &Class) -> bool {
        if class
            .borrow()
            .prepends
            .iter()
            .any(|m| Rc::ptr_eq(m, module))
        {
            return true;
        }
        // Whichever of include/prepend came first keeps its position.
        if class
            .borrow()
            .includes
            .iter()
            .any(|m| Rc::ptr_eq(m, module))
        {
            return true;
        }
        if Rc::ptr_eq(class, module) || self.ancestors(module).iter().any(|c| Rc::ptr_eq(c, class))
        {
            return false;
        }
        class.borrow_mut().prepends.push(module.clone());
        true
    }

    pub fn ancestors(&self, class: &Class) -> Vec<Class> {
        let mut out = Vec::new();
        self.collect_ancestors(class, &mut out, 0);
        out
    }

    /// Whether `class` is, or inherits from, the class named `name`.
    pub fn inherits_from_named(&self, class: &Class, name: &str) -> bool {
        self.ancestors(class)
            .iter()
            .any(|c| c.borrow().name == name)
    }

    fn collect_ancestors(&self, class: &Class, out: &mut Vec<Class>, depth: usize) {
        // The same module may legitimately appear more than once (prepended at
        // different levels), so only a depth bound stops a cycle here.
        if depth > 64 {
            return;
        }
        let prepends = class.borrow().prepends.clone();
        for m in prepends.iter().rev() {
            self.collect_ancestors(m, out, depth + 1);
        }
        out.push(class.clone());
        let includes = class.borrow().includes.clone();
        for m in includes.iter().rev() {
            self.collect_ancestors(m, out, depth + 1);
        }
        if let Some(sc) = class.borrow().superclass.clone() {
            self.collect_ancestors(&sc, out, depth + 1);
        }
    }

    pub fn is_a(&self, value: &Value, class: &Class) -> bool {
        let c = self.class_of(value);
        self.ancestors(&c).iter().any(|a| Rc::ptr_eq(a, class))
    }

    /// Find a method and the class that owns it, for `super` support.
    pub fn find_method(&self, class: &Class, name: &str) -> Option<(Method, Class)> {
        let ancestors = self.ancestors(class);
        for c in ancestors {
            let b = c.borrow();
            if b.undef_methods.contains(name) {
                return None;
            }
            if let Some(m) = b.methods.get(name) {
                return Some((m.clone(), c.clone()));
            }
        }
        None
    }

    pub fn find_method_after(&self, class: &Class, name: &str) -> Option<(Method, Class)> {
        self.find_method_after_in(class, class, name)
    }

    /// Find `name` after `owner` in `receiver_class`'s ancestry.
    pub fn find_method_after_in(
        &self,
        receiver_class: &Class,
        owner: &Class,
        name: &str,
    ) -> Option<(Method, Class)> {
        let ancestors = self.ancestors(receiver_class);
        let mut skip = true;
        for c in ancestors {
            if skip {
                if Rc::ptr_eq(&c, owner) {
                    skip = false;
                }
                continue;
            }
            if let Some(m) = c.borrow().methods.get(name) {
                return Some((m.clone(), c.clone()));
            }
        }
        None
    }

    pub fn lookup_method(&self, class: &Class, name: &str) -> Option<Method> {
        self.find_method(class, name).map(|(m, _)| m)
    }

    pub fn find_singleton_method(&self, class: &Class, name: &str) -> Option<Method> {
        self.find_singleton_method_with_owner(class, name)
            .map(|(m, _)| m)
    }

    pub fn find_singleton_method_with_owner(
        &self,
        class: &Class,
        name: &str,
    ) -> Option<(Method, Class)> {
        let mut cur = Some(class.clone());
        while let Some(c) = cur {
            let b = c.borrow();
            if b.singleton_undef_methods.contains(name) {
                return None;
            }
            if let Some(m) = b.singleton_methods.get(name) {
                return Some((m.clone(), c.clone()));
            }
            cur = b.superclass.clone();
        }
        None
    }

    /// The visibility of `name` as invoked on `recv` with an explicit receiver.
    pub fn method_visibility(&self, recv: &Value, name: &str) -> Vis {
        if let Value::Class(c) = recv {
            let mut cur = Some(c.clone());
            while let Some(k) = cur {
                let b = k.borrow();
                if b.singleton_private_methods.contains(name) {
                    return Vis::Private;
                }
                if b.singleton_protected_methods.contains(name) {
                    return Vis::Protected;
                }
                if b.singleton_methods.contains_key(name) {
                    return Vis::Public;
                }
                cur = b.superclass.clone();
            }
        }
        let lookup = match recv {
            Value::Class(c) => {
                // An instance method defined on the class itself first, then
                // the method inherited through its metaclass (Class/Module).
                if self.find_method(c, name).is_some() {
                    c.clone()
                } else {
                    self.class_of(recv)
                }
            }
            _ => self.class_of(recv),
        };
        if let Some((_, owner)) = self.find_method(&lookup, name) {
            let b = owner.borrow();
            if b.private_methods.contains(name) {
                return Vis::Private;
            }
            if b.protected_methods.contains(name) {
                return Vis::Protected;
            }
        }
        Vis::Public
    }

    pub fn const_in(&self, class: &Class, name: &str) -> Option<Value> {
        for c in self.ancestors(class) {
            if let Some(v) = c.borrow().constants.get(name) {
                return Some(v.clone());
            }
        }
        None
    }

    /// The class in `class`'s ancestry that actually holds constant `name`.
    pub fn const_owner(&self, class: &Class, name: &str) -> Option<Class> {
        for c in self.ancestors(class) {
            if c.borrow().constants.contains_key(name) {
                return Some(c);
            }
        }
        None
    }
}

impl Default for Runtime {
    fn default() -> Self {
        Runtime::new()
    }
}
