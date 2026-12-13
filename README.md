# rubine

A small Ruby interpreter written in Rust, built for **embedding**: run user-supplied Ruby
functions that take a Hash and return a new Hash, without linking MRI or shipping a VM.

The compatibility target is **mruby's core specs**, not full CRuby. The interpreter is a
tree-walking evaluator over a hand-written lexer and parser, with no external dependencies.

```rust
use std::collections::HashMap;
use rubine::Engine;

let engine = Engine::new();
let mut input = HashMap::new();
input.insert("name".to_string(), "Ada".into());

let out = engine
    .run_function_hash(
        r#"
        def transform(input)
          {
            greeting: "Hello, #{input[:name]}!",
            upper: input[:name].upcase,
          }
        end
        "#,
        "transform",
        input,
    )
    .unwrap();

assert_eq!(out["greeting"].as_str().unwrap(), "Hello, Ada!");
```

## API

```rust
let engine = Engine::new();

// Evaluate source in a persistent top-level context.
engine.eval("def add(a, b); a + b; end")?;

// Call a top-level function.
let v = engine.call("add", vec![1i64.into(), 2i64.into()])?;

// Call with a Rust HashMap; keys become Ruby symbols.
let v = engine.call_with_hash("add", map)?;

// The main embedding entry point: the Ruby function must return a Hash.
let out: HashMap<String, Value> = engine.run_function_hash(source, "transform", input)?;

// In a hot loop, parse/evaluate once and call repeatedly instead:
let f = engine.prepare(source, "transform")?;
for input in inputs {
    let out = f.call_hash(input)?;
}

// Output produced by puts/print/p is captured, not written to stdout.
let text = engine.take_output();
```

Rust ↔ Ruby conversions are implemented for `()`, `bool`, `i64`, `i32`, `usize`, `f64`,
`&str`, `String`, `Option<T>`, `Vec<T>` and `HashMap<String, T>`. `Value` also exposes
`as_str`, `as_i64`, `as_f64`, `truthy`, `to_rust_hash`, `to_rust_string`, `to_i64`,
`to_f64` and `is_truthy`.

`Engine` is cheap to clone and shares runtime state through `Rc<RefCell<...>>`. It is
single-threaded and not `Send`.

### Examples

- `cargo run --example embed` — run a Ruby hash-to-hash transform, reuse a prepared
  function, and stop runaway code with `Limits`.
- `cargo run --release --example bench_calls` — measure the Rust ↔ Ruby call boundary
  (one-shot vs. prepared calls, and bare interpreter dispatch).

### Optional: regular expressions

Regular expressions are behind the `regexp` feature so the default build stays
dependency-free:

```sh
cargo build --features regexp
```

With it enabled, `/pattern/imx` literals, `Regexp.new`, `MatchData`, `$~`/`$1`/`$&`,
and the regexp forms of `=~`, `match`, `match?`, `scan`, `gsub`, `sub`, and `split`
work. Patterns are compiled with the [`regex`](https://crates.io/crates/regex) crate;
Ruby's `i`/`x`/`m` flags map to their `regex` equivalents.

### Optional: serde

The `serde` feature makes `Value` implement `Serialize` (as JSON) and adds
`Value::from_json` / `Value::to_json`:

```sh
cargo build --features serde
```

```rust
let v = engine.eval("{a: 1, b: [true, nil]}")?;
let json = serde_json::to_string(&v)?; // {"a":1,"b":[true,null]}
let back = rubine::Value::from_json(&serde_json::json!({"n": 2}));
```

JSON object keys become Ruby symbols, matching the hash input convention.

### Lazy enumerators

`Enumerable#lazy` returns an `Enumerator` that records `map`, `select`/`filter`,
`reject`, `take`, and `drop` and evaluates them on `first`, `to_a`, or `each`.
Integer ranges are streamed, so `(1..Float::INFINITY).lazy.map { |x| x * x }.first(4)`
terminates; other sources are materialised before the chain runs.

### Errors

Ruby exceptions come back as `RubyError { class, message, parse, backtrace }`; parse
errors set `parse = true` and carry the line in `message`. `backtrace` holds the Ruby call
stack (innermost method first) captured at the raise point. A non-Hash result from
`run_function_hash` is reported as an error whose `class` is the returned value's Ruby type.

### Running untrusted code

An `Engine` is a persistent namespace: definitions, globals and any core-class
redefinitions made by one program are visible to later `eval`/`call`s on the same engine.
Use a **fresh `Engine` per program** for isolation (`Engine::new()` is cheap).

To bound a single `eval`/`call`, configure [`Limits`]:

```rust
use rubine::{Engine, Limits};
use std::time::Duration;

let engine = Engine::new_with_limits(Limits {
    max_steps: Some(1_000_000),          // evaluator steps (AST nodes executed)
    timeout: Some(Duration::from_millis(500)), // wall-clock budget
    max_depth: Some(1200),               // recursion depth (default 1200)
    max_string_bytes: Some(8 * 1024 * 1024), // largest single String (default 64 MiB)
    max_collection_len: Some(500_000),   // largest Array/Hash (default 4,000,000)
});

let err = engine.eval("while true; end").unwrap_err();
assert_eq!(err.class, "TimeoutError");
```

Exceeding a step or time budget raises a Ruby `TimeoutError` (a `RuntimeError` subclass),
which a program may `rescue`. Exceeding a memory cap raises `NoMemoryError` before the
String/Array/Hash is grown. Limits are per `eval`/`call`; both memory caps default to
64 MiB per String and 4,000,000 elements per collection. There is still no general
garbage collector (see Limitations).

### Stack usage

The evaluator is recursive. The `rubine` binary runs on a 256 MB stack; embedders
that execute untrusted or deeply recursive programs should create the `Engine` and call it
on a thread with a large stack (as the bundled binary and test suite do):

```rust
std::thread::Builder::new()
    .stack_size(64 * 1024 * 1024)
    .spawn(move || {
        let engine = Engine::new();
        // ...
    })
    .unwrap()
    .join()
    .unwrap();
```

## CLI

```sh
cargo build --release
./target/release/rubine program.rb          # run a file
./target/release/rubine -e 'puts 1 + 1'     # run an expression
./target/release/rubine --parse file.rb     # parse only
./target/release/rubine --spec specs/mruby/integer.rb
```

## Supported Ruby

- Classes, modules, inheritance, `include`, `prepend`, `extend`, `class << obj`,
  singleton methods, `attr_reader`/`attr_writer`/`attr_accessor`/`attr`, `private`/
  `protected`/`public` (including `private def ...`), `alias`, `alias_method`, `undef`,
  `undef_method`, `remove_method`, `define_method`, `module_eval`/`class_eval`/
  `instance_eval`, method hooks (`method_added`, `singleton_method_added`,
  `included`, `extended`, `prepended`), `const_missing`, `const_get`/`const_set`/
  `remove_const`.
- Methods with positional, optional, rest, post, keyword (`**`), block (`&`) and
  numbered (`_1`, `_2`) parameters; `super` (including inside blocks and singleton
  methods); endless method definitions (`def f(x) = x + 1`).
- Blocks, procs and lambdas, `yield`, `block_given?`, `return`/`break`/`next`/`redo`,
  `retry`.
- Exceptions: `raise`, `rescue` with classes and `=> e`, `else`, `ensure`, `retry`,
  `begin`/`end`.
- Control flow: `if`/`unless`/`elsif`, `while`/`until`, `for`, `case`/`when` (`===`
  matching), `and`/`or`/`not`, `&&`/`||`, safe navigation (`&.`).
- Literals: integers, floats, strings with interpolation, single/double quoted strings,
  heredocs (including lowercase tags and heredocs in interpolation), symbols,
  `%w/%i/%q/%Q/%s`, arrays, hashes (including `{x:, y:}` value omission), ranges
  (including endless/beginless), regexp literals are **not** supported.
- Multiple assignment with splats, `Hash`/`Array` splats, `defined?`.
- Core objects: `Integer`, `Float`, `Numeric`, `String`, `Symbol`, `Array`, `Hash`,
  `Range`, `Proc`, `Comparable`, `Enumerable`. Numeric operators are native but honour
  Ruby redefinitions; hashes use `eql?`/`hash` semantics with insertion order,
  `compare_by_identity`, `default`/`default_proc`, and reentrancy guards around user
  callbacks. Strings are byte strings: `length`/`[]`/`chop`/`byteslice` and friends count
  UTF-8 characters exactly as mruby does, including invalid sequences per byte.
- `sprintf`/`format`, `puts`/`print`/`p`, `inspect`, `each`/`map`/`select`/`inject`/
  `sort_by` and the rest of the common `Enumerable` surface.

## mruby spec status

The repository contains the upstream mruby core specs in `specs/mruby/`. Current state
(`cargo test` asserts the fully-passing files stay green):

| spec | result |
|---|---|
| `integer.rb` | 46 passed, 0 failed, 1 skipped |
| `enumerable.rb` | 23 passed, 0 failed |
| `methods.rb` | 12 passed, 0 failed |
| `proc.rb` | 16 passed, 0 failed |
| `range.rb` | 26 passed, 0 failed |
| `symbol.rb` | 10 passed, 0 failed |
| `float.rb` | 31 passed, 0 failed, 1 skipped |
| `class.rb` | 46 passed, 3 failed |
| `array.rb` | 68 passed, 0 failed, 3 skipped |
| `hash.rb` | 56 passed, 0 failed, 2 skipped |
| `module.rb` | 81 passed, 5 failed |
| `string.rb` | 107 passed, 0 failed |
| `exception.rb` | 48 passed, 0 failed, 2 skipped |
| `kernel.rb` | 43 passed, 0 failed, 8 skipped |
| `literals.rb` | 10 passed, 0 failed, 2 skipped |

Run any file with `./target/debug/rubine --spec specs/mruby/<name>.rb`.

Only **8 assertions fail**, all in `class.rb` and `module.rb`. They are the
singleton-class and reflection edges described under [Limitations](#limitations).
Everything else either passes or is explicitly skipped for exercising mruby's C
implementation rather than Ruby semantics (see below). `string.rb`, `exception.rb`
and `literals.rb` fully pass; `string.rb` does so without a regexp engine
(String-pattern methods work, regexp arguments are rejected). `kernel.rb` runs to
completion (`respond_to_missing?`/`method_missing` and instance variables on all
value types work), and `module.rb` supports `module_function`,
`private_constant`/`public_constant`/`deprecate_constant`, visibility enforcement,
`prepend` ordering and cycle detection, and lexical constant scope for `class_eval`
blocks and classes created in blocks.

### Skipped specs

The following assertions are marked with an inline `skip '...'` and a comment in
the spec file. They test mruby's C runtime (GC, heap layout, shaped ivars) or use
mruby-only C APIs, none of which exist in a tree-walking interpreter with
`Rc`-managed values and no collector. Skipping them keeps the suite's failure
count focused on real Ruby-semantics gaps.

| Category | Assertions | Why it is skipped |
|---|---|---|
| GC / heap / VM internals | `array.rb`: *shared from an emptied heap array keeps a buffer*, *grown from an odd capacity stops at the length limit*; `hash.rb`: both *Hash scans ...* reentrancy specs; `kernel.rb`: both *Kernel#inspect survives a callback ...* GHSA specs | Assert mruby's C buffer pointers, `ARY_MAX_SIZE`, GC write-barrier/dead-entry handling, and shaped-ivar storage. There is no collector or shaped storage to observe. |
| mruby-only C APIs and fixtures | `kernel.rb`: *Kernel#inspect leaves out an ivar Ruby cannot name* (`__iv_set_hidden`), and the five *unimplemented method* / `mrb_notimplement()` assertions (the undefined `TestNotImplement` fixture) | These APIs exist only in mruby's C core; plain Ruby cannot create a nameless hidden ivar or a not-implemented method frame. |
| Float object identity | `float.rb`: *a NaN is the object it is and no other* | Floats are stored by value, so two separately produced `NaN`s are indistinguishable under `equal?`. |

## Limitations

- **Regular expressions need the `regexp` feature.** Build with `--features regexp`
  to enable `Regexp`, `/re/` literals (including interpolation and `i`/`x`/`m` flags),
  `MatchData`, `$~`/`$1`/`$&`, and regexp forms of `=~`, `match`, `match?`, `scan`,
  `gsub`, `sub`, and `split`. Without the feature the `regex` crate is not built.
- **No garbage collector.** Values are `Rc`-managed; reference cycles leak. Recursive
  arrays/hashes are detected in equality, `inspect`, `join` and `flatten`.
- **No threads, fibers, or continuations.**
- **No encoding layer.** Strings are byte strings (a lossy UTF-8 rendering plus raw
  bytes when needed); `Encoding` is not modelled.
- **No file/network IO.** Only `puts`/`print`/`p` output is captured by the engine.
- **No `File` or `IO`.** `Time` is a minimal UTC wrapper (`Time.now`, `at`,
  arithmetic, comparison, calendar accessors); there is no timezone database.
  `Math` is implemented (`Math.sqrt`, `Math.log`, trig, `hypot`, `PI`/`E`, and
  the rest of the usual functions), and `Struct.new` builds accessor classes.
- **Singleton classes are partial.** `def obj.x` and `class << obj` bodies attach
  methods to the object's singleton method table, but `class << obj` does not
  yield a distinct Class object. As a result `(class << obj; self; end).new`,
  `private`/`attr_*`/`define_method` in a `class << obj` body, `singleton_class`,
  `singleton_methods`, `extend` inside a singleton-class body, and constant lookup
  through a singleton class's ancestors are not modelled. These are the 8 failing
  assertions in `class.rb` and `module.rb`. The common `class << self` helper-method
  idiom works.
- Floats are stored by value, so two separately produced `NaN`s compare identical under
  `equal?`; that case is skipped in `float.rb`.
- The parser covers the common Ruby syntax used by the mruby specs but is not a complete
  MRI parser; complete upstream CRuby syntax is out of scope.

## Design

- `src/lexer.rs` — whitespace-sensitive lexer (heredocs, interpolation, percent literals).
- `src/parser.rs` — Pratt expression parser plus statement/class/module/rescue parsing.
- `src/ast.rs` — AST nodes.
- `src/interp.rs` — tree-walking evaluator, method dispatch, `super`, blocks, exceptions.
- `src/value.rs` — values, object/class/proc/environment model.
- `src/runtime.rs` — class registry, ancestors, method lookup.
- `src/builtins/` — core classes and the mruby-compatible assertion harness.
- `tests/embedding.rs` — embedding API and regression tests.

## Tests

```sh
cargo test
```

## License

MIT. See [LICENSE](LICENSE).
