//! openm2-tools 入口：运维工具 CLI（F12）。
//!
//! 用法：openm2-tools import-ini --kind gate|login|db <input.ini> [-o output.toml]
//! GBK INI → UTF-8 TOML；敏感键（ControlPassword 等）剔除并打印审计清单。

use openm2_tools::{import_bytes, IniKind};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 || args[1] != "import-ini" {
        eprintln!(
            "usage: openm2-tools import-ini --kind gate|login|db <input.ini> [-o output.toml]"
        );
        std::process::exit(2);
    }
    let mut kind: Option<IniKind> = None;
    let mut input: Option<String> = None;
    let mut output: Option<String> = None;
    let mut i = 2;
    while i < args.len() {
        match args[i].as_str() {
            "--kind" => {
                i += 1;
                kind = args.get(i).and_then(|s| IniKind::from_arg(s));
                if kind.is_none() {
                    eprintln!("invalid --kind (gate|login|db)");
                    std::process::exit(2);
                }
            }
            "-o" => {
                i += 1;
                output = args.get(i).cloned();
            }
            other => input = Some(other.to_string()),
        }
        i += 1;
    }
    let (Some(kind), Some(input)) = (kind, input) else {
        eprintln!(
            "usage: openm2-tools import-ini --kind gate|login|db <input.ini> [-o output.toml]"
        );
        std::process::exit(2);
    };
    let bytes = match std::fs::read(&input) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("read {input} failed: {e}");
            std::process::exit(1);
        }
    };
    let report = import_bytes(&bytes, kind);
    for k in &report.dropped_keys {
        eprintln!("dropped sensitive key: {k}");
    }
    match output {
        Some(path) => {
            if let Err(e) = std::fs::write(&path, &report.toml_text) {
                eprintln!("write {path} failed: {e}");
                std::process::exit(1);
            }
            println!("imported {input} -> {path}");
        }
        None => print!("{}", report.toml_text),
    }
}
