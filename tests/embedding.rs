//! Integration tests for embedding the interpreter.
//!
//! The main API is `Engine::run_function_hash`: run user-supplied Ruby that
//! defines a function taking a Hash and returning a Hash.

use std::collections::HashMap;
use std::time::Duration;

use rubine::{Engine, Limits, Value};

fn read_spec(name: &str) -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("specs/mruby")
        .join(format!("{name}.rb"));
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("reading {path:?}: {e}"))
}

#[test]
fn hash_transform_round_trip() {
    let engine = Engine::new();
    let mut input = HashMap::new();
    input.insert("name".to_string(), "Ada".into());
    input.insert("items".to_string(), Value::from(vec![1i64, 2, 3]));

    let out = engine
        .run_function_hash(
            r#"
            def transform(input)
              {
                greeting: "Hello, #{input[:name]}!",
                upper: input[:name].upcase,
                total: input[:items].sum,
                doubled: input[:items].map { |x| x * 2 },
              }
            end
            "#,
            "transform",
            input,
        )
        .expect("transform should succeed");

    assert_eq!(out["greeting"].as_str().unwrap(), "Hello, Ada!");
    assert_eq!(out["upper"].as_str().unwrap(), "ADA");
    assert_eq!(out["total"].as_i64(), Some(6));
    let doubled: Vec<i64> = match &out["doubled"] {
        Value::Array(a) => a
            .borrow()
            .elems
            .iter()
            .map(|v| v.as_i64().unwrap())
            .collect(),
        other => panic!("expected Array, got {other:?}"),
    };
    assert_eq!(doubled, vec![2, 4, 6]);
}

#[test]
fn input_hash_uses_symbol_keys() {
    let engine = Engine::new();
    let mut input = HashMap::new();
    input.insert("x".to_string(), 20i64.into());
    let out = engine
        .run_function_hash("def bump(h); {value: h[:x] + 1}; end", "bump", input)
        .unwrap();
    assert_eq!(out["value"].as_i64(), Some(21));
}

#[test]
fn non_hash_result_is_an_error() {
    let engine = Engine::new();
    let err = engine
        .run_function_hash("def bad(_h); 42; end", "bad", HashMap::new())
        .unwrap_err();
    assert_eq!(err.class, "Integer");
    assert!(err.message.contains("must return a Hash"));
}

#[test]
fn definitions_persist_between_calls() {
    let engine = Engine::new();
    engine.eval("def add(a, b); a + b; end").unwrap();
    let v = engine
        .call("add", vec![Value::Int(2), Value::Int(3)])
        .unwrap();
    assert_eq!(v.as_i64(), Some(5));
}

#[test]
fn output_is_captured() {
    let engine = Engine::new();
    engine.eval(r#"puts "hello"; print "world""#).unwrap();
    assert_eq!(engine.take_output(), "hello\nworld");
    assert_eq!(engine.output(), "");
}

#[test]
fn ruby_exceptions_become_ruby_errors() {
    let engine = Engine::new();
    let err = engine.eval("raise ArgumentError, 'nope'").unwrap_err();
    assert_eq!(err.class, "ArgumentError");
    assert_eq!(err.message, "nope");
}

#[test]
fn step_budget_stops_runaway_code() {
    let engine = Engine::new_with_limits(Limits {
        max_steps: Some(10_000),
        ..Default::default()
    });
    let err = engine.eval("while true; end").unwrap_err();
    assert_eq!(err.class, "TimeoutError");
    assert_eq!(err.message, "execution expired");

    // Ordinary code still runs within the budget.
    assert_eq!(engine.eval("1 + 1").unwrap().as_i64(), Some(2));
}

#[test]
fn wall_clock_timeout_stops_runaway_code() {
    let engine = Engine::new_with_limits(Limits {
        max_steps: Some(u64::MAX),
        timeout: Some(Duration::from_millis(50)),
        ..Default::default()
    });
    let err = engine.eval("while true; end").unwrap_err();
    assert_eq!(err.class, "TimeoutError");
}

#[cfg(feature = "regexp")]
#[test]
fn regexp_feature_works() {
    let engine = Engine::new();
    assert_eq!(
        engine.eval(r#""a1b2".gsub(/\d/, "-")"#).unwrap().as_str(),
        Some("a-b-".to_string())
    );
    assert_eq!(engine.eval(r#""abc" =~ /b/"#).unwrap().as_i64(), Some(1));
    assert!(engine.eval(r#""HELLO".match?(/hello/i)"#).unwrap().truthy());
    assert_eq!(
        engine
            .eval(r#"/(?<w>\w+)/.match("hi")[:w]"#)
            .unwrap()
            .as_str(),
        Some("hi".to_string())
    );
    let err = engine.eval(r#"Regexp.new("(")"#).unwrap_err();
    assert_eq!(err.class, "RegexpError");
}

#[cfg(feature = "serde")]
#[test]
fn serde_feature_works() {
    let engine = Engine::new();
    let v = engine.eval(r#"{a: 1, b: [true, nil], c: "x"}"#).unwrap();
    assert_eq!(
        serde_json::to_value(&v).unwrap(),
        serde_json::json!({"a": 1, "b": [true, null], "c": "x"})
    );
    let back = Value::from_json(&serde_json::json!({"n": 2}));
    assert_eq!(back.to_json(), serde_json::json!({"n": 2}));
}

#[test]
fn cloned_module_and_lambda_visibility() {
    let engine = Engine::new();
    assert!(
        engine
            .eval(
                r#"
                module M1; def initialize; super(); end; def foo; true; end; end
                class B; include M1.clone; end
                B.new.foo
                "#
            )
            .unwrap()
            .truthy()
    );
    let err = engine
        .eval(
            r#"
            f = nil
            c = Class.new { private; f = -> { def bad!; 1; end } }
            f.call
            c.new.bad!
            "#,
        )
        .unwrap_err();
    assert_eq!(err.class, "NoMethodError");
}

#[test]
fn nested_module_does_not_reopen_a_toplevel_constant() {
    let engine = Engine::new();
    // A bare `module X` defines or reopens X in the lexical scope. It must not
    // capture a same-named top-level constant (mruby's `Module#const_get`
    // tests depend on the two staying distinct).
    let v = engine
        .eval(
            r#"
            module TopLevelB; TOP = 1; end
            module Holder
              module TopLevelB; NESTED = 2; end
            end
            [Holder::TopLevelB.equal?(TopLevelB),
             Holder::TopLevelB.const_defined?(:NESTED),
             TopLevelB.const_defined?(:NESTED)]
            "#,
        )
        .unwrap();
    let Value::Array(a) = v else {
        panic!("expected Array, got {v:?}");
    };
    let got: Vec<bool> = a.borrow().elems.iter().map(|v| v.truthy()).collect();
    assert_eq!(got, vec![false, true, false]);
}

#[test]
fn const_get_rereads_the_path_after_const_missing() {
    let engine = Engine::new();
    // `const_missing` may mutate the path string it is handed; the remaining
    // `::` segments must be recomputed from the current contents.
    let out = engine
        .eval(
            r#"
            c = Class.new do
              def self.path=(s); @path = s; end
              def self.const_missing(n); @path.replace("A"); self; end
            end
            c.path = path = ("A" * 60) + "::" + ("B" * 40)
            c.const_get(path).equal?(c)
            "#,
        )
        .unwrap();
    assert!(out.truthy(), "expected const_get to return the receiver");
}

#[test]
fn nested_heredocs_read_in_declaration_order() {
    let engine = Engine::new();
    // A heredoc declared inside another heredoc's interpolation has its body
    // read right after the declaring line, before the outer body continues.
    let v = engine
        .eval(
            r#"
            [1, <<XXX1,
foo #{<<XXX2} bar
222 #{<<XXX3} 444
333
XXX3
5
XXX2
6
XXX1
                9]
            "#,
        )
        .unwrap();
    let Value::Array(a) = v else {
        panic!("expected Array, got {v:?}");
    };
    let elems = a.borrow().elems.clone();
    assert_eq!(elems.len(), 3);
    assert_eq!(elems[0].as_i64(), Some(1));
    assert_eq!(
        elems[1].as_str().unwrap(),
        "foo 222 333\n 444\n5\n bar\n6\n"
    );
    assert_eq!(elems[2].as_i64(), Some(9));
}

#[test]
fn squiggly_heredoc_strips_common_indentation() {
    let engine = Engine::new();
    assert_eq!(
        engine
            .eval("<<~A\n    x\n      y\n  A\n")
            .unwrap()
            .as_str()
            .unwrap(),
        "x\n  y\n"
    );
    // A blank line is preserved but ignored when computing the indentation.
    assert_eq!(
        engine
            .eval("<<~A\n\n    x\n  A\n")
            .unwrap()
            .as_str()
            .unwrap(),
        "\nx\n"
    );
    // Quoted squiggly heredocs stay non-interpolating.
    assert_eq!(
        engine
            .eval("<<~'A'\n  #{1 + 2}\n  A\n")
            .unwrap()
            .as_str()
            .unwrap(),
        "#{1 + 2}\n"
    );
}

#[test]
fn interpolation_assignment_declares_an_enclosing_local() {
    let engine = Engine::new();
    // Assigning inside `#{...}` introduces a local in the surrounding scope.
    let v = engine.eval(r##"x = "#{y = 5}"; [x, y]"##).unwrap();
    let Value::Array(a) = v else {
        panic!("expected Array, got {v:?}");
    };
    let vals: Vec<Value> = a.borrow().elems.clone();
    assert_eq!(vals[0].as_str().unwrap(), "5");
    assert_eq!(vals[1].as_i64(), Some(5));
}

#[test]
fn heredoc_inside_percent_word_array() {
    let engine = Engine::new();
    let v = engine
        .eval("%W( 1 #{<<WWW} 3\nwww\nWWW\n      4 5 )")
        .unwrap();
    let Value::Array(a) = v else {
        panic!("expected Array, got {v:?}");
    };
    let got: Vec<String> = a
        .borrow()
        .elems
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert_eq!(got, vec!["1", "www\n", "3", "4", "5"]);
}

#[test]
fn class_variables_are_shared() {
    let engine = Engine::new();
    assert_eq!(
        engine
            .eval(
                r#"
                class A; @@x = 1; def get; @@x; end; end
                class B < A; def set(v); @@x = v; end; end
                b = B.new
                b.set(9)
                A.new.get
                "#
            )
            .unwrap()
            .as_i64(),
        Some(9)
    );
    // An included module's class variable overrides the class's own (#3235).
    assert_eq!(
        engine
            .eval(
                r#"
                module M; @@v = 1; end
                class C; @@v = 2; include M; def v; @@v; end; end
                C.new.v
                "#
            )
            .unwrap()
            .as_i64(),
        Some(1)
    );
    // Writing through a subclass touches the frozen owner and raises.
    let err = engine
        .eval(
            r#"
            class FA; @@a = 0; end
            FA.freeze
            class FB < FA; def set(v); @@a = v; end; end
            FB.new.set(1)
            "#,
        )
        .unwrap_err();
    assert_eq!(err.class, "FrozenError");
}

#[test]
fn positional_hash_is_not_keywords() {
    let engine = Engine::new();
    engine.eval("def kw(**opts); opts; end").unwrap();
    // A Hash built by the embedding API is positional, so a method that takes
    // only keywords rejects it (as CRuby does).
    let positional = Value::hash(vec![(Value::symbol("k"), Value::Int(1))]);
    let err = engine.call("kw", vec![positional]).unwrap_err();
    assert_eq!(err.class, "ArgumentError");
    // Keyword syntax at the call site is keywords.
    let out = engine.eval("kw(k: 2)").unwrap();
    assert_eq!(out.to_rust_hash().unwrap()["k"].as_i64(), Some(2));
}

#[test]
fn lazy_enumerator_works() {
    let engine = Engine::new();
    assert_eq!(
        engine
            .eval("(1..10).lazy.map { |x| x * 2 }.select { |x| x % 3 == 0 }.to_a.length")
            .unwrap()
            .as_i64(),
        Some(3)
    );
    assert_eq!(
        engine
            .eval("(1..Float::INFINITY).lazy.map { |x| x * x }.first(4).inspect")
            .unwrap()
            .as_str()
            .unwrap(),
        "[1, 4, 9, 16]"
    );
    assert_eq!(
        engine
            .eval("(1..100).lazy.drop(2).take(3).first(2).inspect")
            .unwrap()
            .as_str()
            .unwrap(),
        "[3, 4]"
    );
}

#[test]
fn time_works() {
    let engine = Engine::new();
    assert_eq!(
        engine.eval("Time.at(0).to_s").unwrap().as_str().unwrap(),
        "1970-01-01 00:00:00 UTC"
    );
    assert_eq!(engine.eval("Time.at(86400).day").unwrap().as_i64(), Some(2));
    assert_eq!(
        engine
            .eval("(Time.at(10) - Time.at(4)).to_i")
            .unwrap()
            .as_i64(),
        Some(6)
    );
    assert!(engine.eval("Time.now.to_i > 0").unwrap().truthy());
    assert!(engine.eval("Time.at(0) < Time.at(1)").unwrap().truthy());
}

#[test]
fn struct_works() {
    let engine = Engine::new();
    assert_eq!(
        engine
            .eval("S = Struct.new(:x, :y); S.new(1, 2).to_a.sum")
            .unwrap()
            .as_i64(),
        Some(3)
    );
    assert_eq!(
        engine
            .eval("K = Struct.new(:a, keyword_init: true); K.new(a: 5).a")
            .unwrap()
            .as_i64(),
        Some(5)
    );
    assert_eq!(
        engine
            .eval("S = Struct.new(:x, :y); S.members.length")
            .unwrap()
            .as_i64(),
        Some(2)
    );
}

#[test]
fn math_module_works() {
    let engine = Engine::new();
    assert_eq!(engine.eval("Math.sqrt(16).to_i").unwrap().as_i64(), Some(4));
    assert_eq!(
        engine.eval("Math.hypot(3, 4).to_i").unwrap().as_i64(),
        Some(5)
    );
    assert_eq!(
        engine.eval("Math.log(8, 2).to_i").unwrap().as_i64(),
        Some(3)
    );
    assert!(engine.eval("Math::PI > 3.14").unwrap().truthy());
    let err = engine.eval("Math.sqrt(-1)").unwrap_err();
    assert_eq!(err.class, "ArgumentError");
}

#[test]
fn memory_limits_stop_large_allocations() {
    let engine = Engine::new_with_limits(Limits {
        max_string_bytes: Some(1_000),
        max_collection_len: Some(100),
        ..Default::default()
    });

    assert_eq!(
        engine
            .eval(r#""x" * 1000"#)
            .unwrap()
            .as_str()
            .map(|s| s.len()),
        Some(1000)
    );
    let err = engine.eval(r#""x" * 1001"#).unwrap_err();
    assert_eq!(err.class, "NoMemoryError");

    let err = engine.eval("a = []; 101.times { a << 1 }; a").unwrap_err();
    assert_eq!(err.class, "NoMemoryError");

    let err = engine.eval("(1..101).to_a").unwrap_err();
    assert_eq!(err.class, "NoMemoryError");

    let err = engine
        .eval("h = {}; 101.times { |i| h[i] = i }; h")
        .unwrap_err();
    assert_eq!(err.class, "NoMemoryError");

    // Below the caps everything still works.
    assert_eq!(
        engine.eval("(1..100).to_a.length").unwrap().as_i64(),
        Some(100)
    );
}

#[test]
fn limits_apply_to_function_calls() {
    let engine = Engine::new();
    engine.eval("def spin; while true; end; end").unwrap();
    engine.set_limits(Limits {
        max_steps: Some(5_000),
        ..Default::default()
    });
    let err = engine.call("spin", Vec::new()).unwrap_err();
    assert_eq!(err.class, "TimeoutError");
}

#[test]
fn prepared_function_runs_repeatedly() {
    let engine = Engine::new();
    let f = engine
        .prepare("def t(i); { n: i[:n] + 1 }; end", "t")
        .unwrap();
    for k in 0i64..10 {
        let mut input = HashMap::new();
        input.insert("n".to_string(), Value::from(k));
        let out = f.call_hash(input).unwrap();
        assert_eq!(out["n"].as_i64(), Some(k + 1));
    }
}

#[test]
fn runtime_errors_carry_a_backtrace() {
    let engine = Engine::new();
    engine
        .eval("def boom; raise 'x'; end; def outer; boom; end")
        .unwrap();
    let err = engine.call("outer", Vec::new()).unwrap_err();
    assert_eq!(err.class, "RuntimeError");
    assert!(
        err.backtrace.iter().any(|f| f == "outer"),
        "{:?}",
        err.backtrace
    );
    assert!(
        err.backtrace.iter().any(|f| f == "boom"),
        "{:?}",
        err.backtrace
    );
}

#[test]
fn core_specs_pass() {
    // These mruby-core spec files are fully supported. They act as a
    // regression suite for the interpreter's language semantics.
    for name in [
        "exception",
        "integer",
        "enumerable",
        "methods",
        "proc",
        "range",
        "string",
        "symbol",
    ] {
        let source = read_spec(name);
        // The evaluator is recursive, and some specs (exception's stack-overflow
        // cases) need more stack than the default test thread provides. Run each
        // spec on a thread with the same large stack the CLI uses.
        let report = std::thread::Builder::new()
            .stack_size(256 * 1024 * 1024)
            .spawn(move || Engine::new().run_spec(&source).unwrap())
            .unwrap()
            .join()
            .unwrap();
        assert!(report.success(), "spec {name} failed: {}", report.summary());
    }
}

#[test]
fn spec_pass_counts_do_not_regress() {
    // Floors, not exact values, so unrelated improvements do not fail the
    // build while a regression in a partially-supported spec does.
    let expectations: &[(&str, usize, usize)] = &[
        // The only real failures left are the singleton-class/reflection
        // assertions in `class` and `module`; the mruby-internal cases are
        // skipped in the spec files (see README "Skipped specs").
        ("array", 68, 0),
        ("class", 46, 3),
        ("enumerable", 23, 0),
        ("exception", 48, 0),
        ("float", 31, 0),
        ("hash", 56, 0),
        ("integer", 46, 0),
        ("literals", 10, 0),
        ("methods", 12, 0),
        ("module", 81, 5),
        ("proc", 16, 0),
        ("range", 26, 0),
        ("string", 107, 0),
        ("symbol", 10, 0),
    ];
    // `kernel` is intentionally excluded: its GC stress case builds a 500,000
    // link instance-variable chain and takes minutes without a collector.
    for (name, min_passed, max_failed) in expectations {
        let source = read_spec(name);
        let report = std::thread::Builder::new()
            .stack_size(256 * 1024 * 1024)
            .spawn(move || Engine::new().run_spec(&source).unwrap())
            .unwrap()
            .join()
            .unwrap();
        assert!(
            report.passed >= *min_passed,
            "spec {name}: {} passed, expected at least {min_passed}",
            report.passed
        );
        assert!(
            report.failed <= *max_failed,
            "spec {name}: {} failed, expected at most {max_failed}",
            report.failed
        );
    }
}

#[test]
fn float_spec_passes_with_the_nan_case_skipped() {
    // `Float::NAN.equal?(Float::NAN)` is skipped: floats are stored by value,
    // not by identity, so two separately produced NaNs are indistinguishable.
    let engine = Engine::new();
    let report = engine.run_spec(&read_spec("float")).unwrap();
    assert!(
        report.failed == 0 && report.skipped >= 1,
        "unexpected float failures: {}",
        report.summary()
    );
}
