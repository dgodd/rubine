use std::io::Read;
use std::process::ExitCode;

use rubine::Engine;

fn main() -> ExitCode {
    // The tree-walking evaluator is recursive, so give it a generous stack.
    // Embedders can do the same, or keep user programs shallow.
    let handle = std::thread::Builder::new()
        .name("rubine".into())
        .stack_size(256 * 1024 * 1024)
        .spawn(run)
        .expect("failed to spawn interpreter thread");
    match handle.join() {
        Ok(code) => code,
        Err(_) => ExitCode::FAILURE,
    }
}

fn run() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut spec = false;
    let mut parse_only = false;
    let mut expr: Option<String> = None;
    let mut file: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--spec" => spec = true,
            "--parse" => parse_only = true,
            "-e" => {
                i += 1;
                if i < args.len() {
                    expr = Some(args[i].clone());
                }
            }
            "-h" | "--help" => {
                println!("usage: rubine [--spec] [FILE] | -e 'SOURCE'");
                return ExitCode::SUCCESS;
            }
            other => file = Some(other.to_string()),
        }
        i += 1;
    }

    let source = if let Some(e) = expr {
        e
    } else if let Some(f) = file {
        match std::fs::read_to_string(&f) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("rubine: {f}: {e}");
                return ExitCode::FAILURE;
            }
        }
    } else {
        let mut s = String::new();
        if let Err(e) = std::io::stdin().read_to_string(&mut s) {
            eprintln!("rubine: {e}");
            return ExitCode::FAILURE;
        }
        s
    };

    let engine = Engine::new();
    if parse_only {
        return match rubine::parser::parse_program(&source) {
            Ok(_) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("{e}");
                ExitCode::FAILURE
            }
        };
    }
    if spec {
        match engine.run_spec(&source) {
            Ok(report) => {
                print!("{}", report.output);
                for (name, msg) in &report.failures {
                    eprintln!("FAIL: {name}\n{msg}\n");
                }
                println!("{}", report.summary());
                return if report.success() {
                    ExitCode::SUCCESS
                } else {
                    ExitCode::FAILURE
                };
            }
            Err(e) => {
                eprintln!("{e}");
                return ExitCode::FAILURE;
            }
        }
    }

    match engine.eval(&source) {
        Ok(_) => {
            print!("{}", engine.output());
            ExitCode::SUCCESS
        }
        Err(e) => {
            print!("{}", engine.output());
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
