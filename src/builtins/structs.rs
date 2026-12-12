//! `Struct.new` and the classes it builds.

use std::rc::Rc;

use crate::interp::{Flow, Interp};
use crate::runtime::Runtime;
use crate::value::{Class, Method, ProcObj, RtResult, Value, new_class};

pub fn install(rt: &mut Runtime) {
    let s = rt.add_class("Struct", Some("Object"));
    rt.object_class
        .borrow_mut()
        .constants
        .insert("Struct".to_string(), Value::Class(s.clone()));
    s.borrow_mut()
        .singleton_methods
        .insert("new".to_string(), Method::Native(s_new));
}

fn struct_members(interp: &mut Interp, class: &Class) -> Vec<String> {
    for c in interp.rt.borrow().ancestors(class) {
        if let Some(Value::Array(a)) = c.borrow().ivars.get("__members") {
            return a
                .borrow()
                .elems
                .iter()
                .filter_map(|v| v.to_rust_string())
                .collect();
        }
    }
    Vec::new()
}

fn keyword_init(interp: &mut Interp, class: &Class) -> bool {
    for c in interp.rt.borrow().ancestors(class) {
        if let Some(v) = c.borrow().ivars.get("__keyword_init") {
            return v.truthy();
        }
    }
    false
}

fn s_new(interp: &mut Interp, recv: Value, args: Vec<Value>, b: Option<Rc<ProcObj>>) -> RtResult {
    let struct_class = match &recv {
        Value::Class(c) => c.clone(),
        _ => return Err(interp.type_error("Struct.new called on non-class")),
    };
    let mut members: Vec<String> = Vec::new();
    let mut keyword = false;
    for a in &args {
        match a {
            Value::Symbol(s) => members.push(s.to_string()),
            Value::Str(s) => members.push(s.borrow().s.clone()),
            Value::Hash(h) => {
                let entries = h.borrow().entries.clone();
                for (k, v) in entries {
                    if k.to_rust_string().as_deref() == Some("keyword_init") {
                        keyword = v.truthy();
                    }
                }
            }
            _ => {
                return Err(interp.type_error(format!(
                    "struct member name must be a Symbol or String, got {}",
                    interp.describe(a)
                )));
            }
        }
    }

    let c = new_class("", Some(struct_class), false);
    {
        let mut cb = c.borrow_mut();
        cb.ivars.insert(
            "__members".to_string(),
            Value::array(members.iter().map(Value::symbol).collect()),
        );
        cb.ivars
            .insert("__keyword_init".to_string(), Value::Bool(keyword));
        for m in &members {
            cb.methods
                .insert(m.clone(), Method::AttrReader(format!("@{m}")));
            cb.methods
                .insert(format!("{m}="), Method::AttrWriter(format!("@{m}")));
        }
        cb.singleton_methods
            .insert("members".to_string(), Method::Native(struct_s_members));
        cb.singleton_methods.insert(
            "keyword_init?".to_string(),
            Method::Native(struct_s_keyword_init),
        );
        // A generated struct class constructs instances with Class#new, not
        // Struct.new (which its singleton would otherwise inherit).
        cb.singleton_methods.insert(
            "new".to_string(),
            Method::Native(crate::builtins::object::c_new),
        );
    }
    let rt = interp.rt.clone();
    rt.borrow_mut()
        .define_native_on(&c, "initialize", struct_initialize);
    rt.borrow_mut()
        .define_native_on(&c, "members", struct_members_method);
    rt.borrow_mut().define_native_on(&c, "to_a", struct_to_a);
    rt.borrow_mut().define_native_on(&c, "values", struct_to_a);
    rt.borrow_mut().define_native_on(&c, "to_h", struct_to_h);

    if let Some(p) = b {
        interp.send(Value::Class(c.clone()), "class_eval", Vec::new(), Some(p))?;
    }
    Ok(Value::Class(c))
}

fn struct_initialize(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let class = interp.rt.borrow().class_of(&recv);
    let members = struct_members(interp, &class);
    let keyword = keyword_init(interp, &class);
    if keyword {
        let h = match args.first() {
            None => Value::hash(Vec::new()),
            Some(Value::Hash(_)) => args[0].clone(),
            Some(_) => {
                return Err(interp.type_error("wrong argument type (expected Hash)"));
            }
        };
        if let Value::Hash(h) = h {
            for m in &members {
                let v = interp
                    .hash_get(&h, &Value::symbol(m.clone()))?
                    .unwrap_or(Value::Nil);
                interp.set_ivar(&recv, &format!("@{m}"), v)?;
            }
        }
    } else {
        if args.len() > members.len() {
            return Err(interp.argument_error(format!(
                "struct size differs (given {}, expected {})",
                args.len(),
                members.len()
            )));
        }
        for (i, m) in members.iter().enumerate() {
            let v = args.get(i).cloned().unwrap_or(Value::Nil);
            interp.set_ivar(&recv, &format!("@{m}"), v)?;
        }
    }
    Ok(Value::Nil)
}

fn struct_members_method(
    interp: &mut Interp,
    recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let class = interp.rt.borrow().class_of(&recv);
    Ok(Value::array(
        struct_members(interp, &class)
            .into_iter()
            .map(Value::symbol)
            .collect(),
    ))
}

fn struct_s_members(
    interp: &mut Interp,
    recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let class = match &recv {
        Value::Class(c) => c.clone(),
        _ => return Err(interp.type_error("members called on non-class")),
    };
    Ok(Value::array(
        struct_members(interp, &class)
            .into_iter()
            .map(Value::symbol)
            .collect(),
    ))
}

fn struct_s_keyword_init(
    interp: &mut Interp,
    recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let class = match &recv {
        Value::Class(c) => c.clone(),
        _ => return Err(interp.type_error("keyword_init? called on non-class")),
    };
    Ok(Value::Bool(keyword_init(interp, &class)))
}

fn struct_values(interp: &mut Interp, recv: &Value) -> Result<Vec<Value>, Flow> {
    let class = interp.rt.borrow().class_of(recv);
    Ok(struct_members(interp, &class)
        .into_iter()
        .map(|m| interp.get_ivar(recv, &format!("@{m}")))
        .collect())
}

fn struct_to_a(
    interp: &mut Interp,
    recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    Ok(Value::array(struct_values(interp, &recv)?))
}

fn struct_to_h(
    interp: &mut Interp,
    recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let class = interp.rt.borrow().class_of(&recv);
    let members = struct_members(interp, &class);
    let values = struct_values(interp, &recv)?;
    let mut entries: Vec<(Value, Value)> = Vec::new();
    let mut pairs: Vec<(Value, Value)> = members
        .into_iter()
        .zip(values)
        .map(|(m, v)| (Value::symbol(m), v))
        .collect();
    entries.append(&mut pairs);
    Ok(Value::hash(entries))
}
