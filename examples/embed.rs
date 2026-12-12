//! Embedding rubine: run user-supplied Ruby that transforms a Hash.
//!
//! Run with: `cargo run --example embed`

use std::collections::HashMap;
use std::time::Duration;

use rubine::{Engine, Limits, Value};

fn main() {
    // 1. One-shot: parse and evaluate the source, call the function, and
    //    convert the resulting Hash back to Rust.
    let engine = Engine::new();
    let mut input = HashMap::new();
    input.insert("name".to_string(), Value::from("Ada"));
    input.insert("items".to_string(), Value::from(vec![1i64, 2, 3]));

    let out = engine
        .run_function_hash(
            r#"
            def transform(input)
              {
                greeting: "Hello, #{input[:name]}!",
                upper: input[:name].upcase,
                total: input[:items].sum,
              }
            end
            "#,
            "transform",
            input,
        )
        .expect("transform failed");

    println!("greeting = {}", out["greeting"].as_str().unwrap());
    println!("total    = {}", out["total"].as_i64().unwrap());

    // 2. Compile once, call many times. `prepare` parses and evaluates the
    //    source a single time, so only the call and conversion run per input.
    //
    //    `Limits` bound how long a single call may run, which is what makes it
    //    safe to execute code you did not write.
    let engine = Engine::new_with_limits(Limits {
        max_steps: Some(2_000_000),
        timeout: Some(Duration::from_millis(500)),
        max_depth: Some(1200),
        ..Limits::default()
    });
    let transform = engine
        .prepare(
            r#"
            def transform(input)
              { doubled: input.fetch(:n) * 2 }
            end
            "#,
            "transform",
        )
        .expect("prepare failed");

    for n in 1..=3 {
        let mut input = HashMap::new();
        input.insert("n".to_string(), Value::from(n));
        match transform.call_hash(input) {
            Ok(out) => println!("n = {n} -> doubled = {}", out["doubled"].as_i64().unwrap()),
            Err(e) => eprintln!("ruby error: {}: {}", e.class, e.message),
        }
    }

    // 3. Untrusted code cannot run forever: the step/time budget raises a Ruby
    //    TimeoutError, which comes back as a Rust `RubyError`.
    let err = engine.eval("while true; end").unwrap_err();
    println!("stopped runaway code with {}: {}", err.class, err.message);
}
