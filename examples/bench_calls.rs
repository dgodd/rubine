//! Rough micro-benchmark of the Rust <-> Ruby call boundary.
//! Run with: `cargo run --release --example bench_calls`

use std::collections::HashMap;
use std::time::Instant;

use rubine::{Engine, Value};

fn input(n: i64) -> HashMap<String, Value> {
    let mut m = HashMap::new();
    m.insert("a".to_string(), Value::from(n));
    m.insert("b".to_string(), Value::from("hello"));
    m
}

fn per_call(d: std::time::Duration, iters: usize) -> String {
    format!("{:.3} us/call", d.as_secs_f64() * 1e6 / iters as f64)
}

fn hash_sum(v: &Value) -> i64 {
    if let Value::Hash(h) = v {
        let hb = h.borrow();
        for (k, v) in hb.entries.iter() {
            if k.to_rust_string().as_deref() == Some("sum") {
                return v.as_i64().unwrap_or(0);
            }
        }
    }
    0
}

fn main() {
    let work = r#"
      def transform(input)
        { sum: input[:a] + 1, greeting: "Hi " + input[:b] }
      end
    "#;
    let noop = r#"
      def noop(input)
        input
      end
    "#;

    // 1. Cold entry point: parse + eval the source + call + convert out, every time.
    {
        let engine = Engine::new();
        let iters = 20_000usize;
        for i in 0..1000 {
            std::hint::black_box(
                engine
                    .run_function_hash(work, "transform", input(i))
                    .unwrap(),
            );
        }
        let start = Instant::now();
        let mut acc = 0i64;
        for i in 0..iters {
            let out = engine
                .run_function_hash(work, "transform", input(i as i64))
                .unwrap();
            acc += out["sum"].as_i64().unwrap();
        }
        let d = start.elapsed();
        println!(
            "run_function_hash (parse+eval+call+convert): {}",
            per_call(d, iters)
        );
        std::hint::black_box(acc);
    }

    // 2. Steady-state: eval once, then call_with_hash (build input map + call + convert).
    {
        let engine = Engine::new();
        engine.eval(work).unwrap();
        let iters = 300_000usize;
        for i in 0..1000 {
            std::hint::black_box(engine.call_with_hash("transform", input(i)).unwrap());
        }
        let start = Instant::now();
        let mut acc = 0i64;
        for i in 0..iters {
            let out = engine.call_with_hash("transform", input(i as i64)).unwrap();
            acc += hash_sum(&out);
        }
        let d = start.elapsed();
        println!(
            "call_with_hash (map in + call + convert):   {}",
            per_call(d, iters)
        );
        std::hint::black_box(acc);
    }

    // 3. Steady-state: eval once, then bare `call` with a reused (Rc-cloned) hash.
    //    This isolates interpreter entry/dispatch from Rust map construction.
    {
        let engine = Engine::new();
        engine.eval(work).unwrap();
        let arg = Value::hash(vec![
            (Value::symbol("a"), Value::Int(41)),
            (Value::symbol("b"), Value::from("hello")),
        ]);
        let iters = 1_000_000usize;
        for _ in 0..1000 {
            std::hint::black_box(engine.call("transform", vec![arg.clone()]).unwrap());
        }
        let start = Instant::now();
        let mut acc = 0i64;
        for _ in 0..iters {
            let v = engine.call("transform", vec![arg.clone()]).unwrap();
            acc += hash_sum(&v);
        }
        let d = start.elapsed();
        println!(
            "call (Rc-shared arg, no conversion):         {}",
            per_call(d, iters)
        );
        std::hint::black_box(acc);
    }

    // 4. Bare call of a function that just returns its argument.
    {
        let engine = Engine::new();
        engine.eval(noop).unwrap();
        let arg = Value::hash(vec![(Value::symbol("a"), Value::Int(1))]);
        let iters = 1_000_000usize;
        for _ in 0..1000 {
            std::hint::black_box(engine.call("noop", vec![arg.clone()]).unwrap());
        }
        let start = Instant::now();
        for _ in 0..iters {
            std::hint::black_box(engine.call("noop", vec![arg.clone()]).unwrap());
        }
        let d = start.elapsed();
        println!(
            "call of `def noop(i) i end`:                 {}",
            per_call(d, iters)
        );
    }

    // 4b. No-argument call returning nil: closest to raw boundary cost.
    {
        let engine = Engine::new();
        engine.eval("def nilfun; nil; end").unwrap();
        let iters = 1_000_000usize;
        for _ in 0..1000 {
            std::hint::black_box(engine.call("nilfun", vec![]).unwrap());
        }
        let start = Instant::now();
        for _ in 0..iters {
            std::hint::black_box(engine.call("nilfun", vec![]).unwrap());
        }
        let d = start.elapsed();
        println!(
            "call of `def nilfun; nil end`:               {}",
            per_call(d, iters)
        );
    }

    // 5. Cost of a fresh engine (runtime construction).
    {
        let iters = 20_000usize;
        let start = Instant::now();
        for _ in 0..iters {
            std::hint::black_box(Engine::new());
        }
        let d = start.elapsed();
        println!(
            "Engine::new():                               {}",
            per_call(d, iters)
        );
    }

    // 6. Cost of parsing+eval only (no call).
    {
        let engine = Engine::new();
        let iters = 20_000usize;
        let start = Instant::now();
        for _ in 0..iters {
            std::hint::black_box(engine.eval(work).unwrap());
        }
        let d = start.elapsed();
        println!(
            "eval(source) (parse + define):               {}",
            per_call(d, iters)
        );
    }

    // 7. Pure Ruby loop throughput for context: 1000 iterations per call.
    {
        let src = r#"
          def loop1000
            i = 0
            s = 0
            while i < 1000
              s += i
              i += 1
            end
            s
          end
        "#;
        let engine = Engine::new();
        engine.eval(src).unwrap();
        let iters = 20_000usize;
        for _ in 0..100 {
            std::hint::black_box(engine.call("loop1000", vec![]).unwrap());
        }
        let start = Instant::now();
        let mut acc = 0i64;
        for _ in 0..iters {
            acc += engine.call("loop1000", vec![]).unwrap().as_i64().unwrap();
        }
        let d = start.elapsed();
        let total_ops = iters * 1000;
        println!(
            "Ruby while-loop: {:.1} ns per iteration ({} / call)",
            d.as_secs_f64() * 1e9 / total_ops as f64,
            per_call(d, iters)
        );
        std::hint::black_box(acc);
    }

    // 8. Prepared function, full embedding path: Rust map -> Ruby hash, call,
    //    Ruby hash -> Rust map. This is the recommended hot-loop API.
    {
        let engine = Engine::new();
        let f = engine.prepare(work, "transform").unwrap();
        let iters = 200_000usize;
        for i in 0..1000 {
            std::hint::black_box(f.call_hash(input(i)).unwrap());
        }
        let start = Instant::now();
        let mut acc = 0i64;
        for i in 0..iters {
            let out = f.call_hash(input(i as i64)).unwrap();
            acc += out["sum"].as_i64().unwrap();
        }
        let d = start.elapsed();
        println!(
            "PreparedFunction::call_hash (map in+out):    {}",
            per_call(d, iters)
        );
        std::hint::black_box(acc);
    }

    // 9. Prepared function, map in and Value out (no conversion out).
    {
        let engine = Engine::new();
        let f = engine.prepare(work, "transform").unwrap();
        let iters = 300_000usize;
        for i in 0..1000 {
            std::hint::black_box(f.call_with_hash(input(i)).unwrap());
        }
        let start = Instant::now();
        let mut acc = 0i64;
        for i in 0..iters {
            acc += hash_sum(&f.call_with_hash(input(i as i64)).unwrap());
        }
        let d = start.elapsed();
        println!(
            "PreparedFunction::call_with_hash (map in):   {}",
            per_call(d, iters)
        );
        std::hint::black_box(acc);
    }
}
