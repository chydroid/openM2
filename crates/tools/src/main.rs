//! openm2-tools 入口：运维工具 CLI（F12）。
//!
//! 用法：
//!   openm2-tools import-ini --kind gate|login|db <input.ini> [-o output.toml]
//!   openm2-tools merge-zone --base <base.txt> --zone <id>=<file> [--zone ...]
//!        [--policy rename|merge|reject] [-o output.txt]
//! 合区交换格式见 docs/protocol/merge-zone.md（account|/char|/guild| 行文本）。

use openm2_tools::{
    add_need_level, batch_merge, dbc_to_sql, idx_sort, import_bytes, parse_dbc, parse_pak_txt,
    to_png, GuildPolicy, IniKind, Wzl, ZoneData,
};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("import-ini") => import_ini_main(&args),
        Some("merge-zone") => merge_zone_main(&args),
        Some("convert-dbc") => convert_dbc_main(&args),
        Some("wzl-info") => wzl_info_main(&args),
        Some("wzl-export") => wzl_export_main(&args),
        Some("pak-list") => pak_list_main(&args),
        _ => {
            eprintln!(
                "usage: openm2-tools import-ini --kind gate|login|db <input.ini> [-o out.toml]\n\
                 usage: openm2-tools merge-zone --base <base.txt> --zone <id>=<file> [--policy rename|merge|reject] [-o out.txt]"
            );
            std::process::exit(2);
        }
    }
}

fn import_ini_main(args: &[String]) {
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

fn convert_dbc_main(args: &[String]) {
    // openm2-tools convert-dbc <input.DB> [--table name] [--no-sort] [-o out.sql]
    let mut input: Option<String> = None;
    let mut table: Option<String> = None;
    let mut output: Option<String> = None;
    let mut sort = true;
    let mut i = 2;
    while i < args.len() {
        match args[i].as_str() {
            "--table" => {
                i += 1;
                table = args.get(i).cloned();
            }
            "--no-sort" => sort = false,
            "-o" => {
                i += 1;
                output = args.get(i).cloned();
            }
            other => input = Some(other.to_string()),
        }
        i += 1;
    }
    let Some(input) = input else {
        eprintln!(
            "usage: openm2-tools convert-dbc <input.DB> [--table name] [--no-sort] [-o out.sql]"
        );
        std::process::exit(2);
    };
    let bytes = std::fs::read(&input).unwrap_or_else(|e| {
        eprintln!("read {input} failed: {e}");
        std::process::exit(1);
    });
    let mut t = parse_dbc(&bytes).unwrap_or_else(|e| {
        eprintln!("parse {input} failed: {e}");
        std::process::exit(1);
    });
    if sort {
        idx_sort(&mut t);
    }
    add_need_level(&mut t);
    let name = table.unwrap_or_else(|| {
        std::path::Path::new(&input)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "data".to_string())
    });
    let sql = dbc_to_sql(&t, &name);
    eprintln!(
        "converted {} rows, {} fields -> table {name}",
        t.rows.len(),
        t.fields.len()
    );
    match output {
        Some(path) => {
            if let Err(e) = std::fs::write(&path, &sql) {
                eprintln!("write {path} failed: {e}");
                std::process::exit(1);
            }
            println!("converted {input} -> {path}");
        }
        None => print!("{sql}"),
    }
}

fn read_wzl(path: &str) -> Wzl {
    let bytes = std::fs::read(path).unwrap_or_else(|e| {
        eprintln!("read {path} failed: {e}");
        std::process::exit(1);
    });
    Wzl::from_bytes(&bytes).unwrap_or_else(|e| {
        eprintln!("parse {path} failed: {e} (openwzl format only; encrypted legacy containers unsupported)");
        std::process::exit(1);
    })
}

fn wzl_info_main(args: &[String]) {
    // openm2-tools wzl-info <file.openwzl>
    let Some(input) = args.get(2) else {
        eprintln!("usage: openm2-tools wzl-info <file>");
        std::process::exit(2);
    };
    let w = read_wzl(input);
    println!("title: {}", w.title);
    println!("images: {}", w.images.len());
    for (i, img) in w.images.iter().enumerate() {
        println!("[{i}] {}x{} offset=({},{})", img.w, img.h, img.px, img.py);
    }
}

fn wzl_export_main(args: &[String]) {
    // openm2-tools wzl-export <file> <idx> -o out.png
    let mut output: Option<String> = None;
    let mut pos: Vec<&String> = Vec::new();
    let mut i = 2;
    while i < args.len() {
        if args[i] == "-o" {
            i += 1;
            output = args.get(i).cloned();
        } else {
            pos.push(&args[i]);
        }
        i += 1;
    }
    let (Some(input), Some(idx_s), Some(output)) = (pos.first(), pos.get(1), output) else {
        eprintln!("usage: openm2-tools wzl-export <file> <idx> -o out.png");
        std::process::exit(2);
    };
    let idx: usize = idx_s.parse().unwrap_or_else(|_| {
        eprintln!("invalid index: {idx_s}");
        std::process::exit(2);
    });
    let w = read_wzl(input);
    let Some(img) = w.images.get(idx) else {
        eprintln!("index {idx} out of range (0..{})", w.images.len());
        std::process::exit(1);
    };
    let png = to_png(img).unwrap_or_else(|e| {
        eprintln!("encode failed: {e}");
        std::process::exit(1);
    });
    if let Err(e) = std::fs::write(&output, &png) {
        eprintln!("write {output} failed: {e}");
        std::process::exit(1);
    }
    println!(
        "exported [{idx}] {}x{} -> {output} ({} bytes)",
        img.w,
        img.h,
        png.len()
    );
}

fn pak_list_main(args: &[String]) {
    // openm2-tools pak-list <pak.txt>
    let Some(input) = args.get(2) else {
        eprintln!("usage: openm2-tools pak-list <pak.txt>");
        std::process::exit(2);
    };
    let text = std::fs::read_to_string(input).unwrap_or_else(|e| {
        eprintln!("read {input} failed: {e}");
        std::process::exit(1);
    });
    let entries = parse_pak_txt(&text);
    for e in &entries {
        println!("{}", e.display());
    }
    eprintln!("{} entries (passwords masked)", entries.len());
}

fn read_zone(path: &str) -> ZoneData {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| {
        eprintln!("read {path} failed: {e}");
        std::process::exit(1);
    });
    ZoneData::parse(&text).unwrap_or_else(|e| {
        eprintln!("parse {path} failed: {e}");
        std::process::exit(1);
    })
}

fn merge_zone_main(args: &[String]) {
    let mut base: Option<String> = None;
    let mut zones: Vec<(String, String)> = Vec::new();
    let mut policy = GuildPolicy::Rename;
    let mut output: Option<String> = None;
    let mut i = 2;
    while i < args.len() {
        match args[i].as_str() {
            "--base" => {
                i += 1;
                base = args.get(i).cloned();
            }
            "--zone" => {
                i += 1;
                let Some(spec) = args.get(i) else {
                    eprintln!("--zone needs <id>=<file>");
                    std::process::exit(2);
                };
                let Some((id, file)) = spec.split_once('=') else {
                    eprintln!("--zone expects <id>=<file>, got {spec}");
                    std::process::exit(2);
                };
                zones.push((id.to_string(), file.to_string()));
            }
            "--policy" => {
                i += 1;
                policy = match args.get(i).map(String::as_str) {
                    Some("rename") => GuildPolicy::Rename,
                    Some("merge") => GuildPolicy::Merge,
                    Some("reject") => GuildPolicy::Reject,
                    _ => {
                        eprintln!("invalid --policy (rename|merge|reject)");
                        std::process::exit(2);
                    }
                };
            }
            "-o" => {
                i += 1;
                output = args.get(i).cloned();
            }
            other => {
                eprintln!("unknown arg: {other}");
                std::process::exit(2);
            }
        }
        i += 1;
    }
    let (Some(base), false) = (base, zones.is_empty()) else {
        eprintln!("merge-zone needs --base and at least one --zone <id>=<file>");
        std::process::exit(2);
    };
    let mut all = vec![read_zone(&base)];
    let mut ids: Vec<String> = vec!["base".to_string()];
    for (id, file) in &zones {
        all.push(read_zone(file));
        ids.push(id.clone());
    }
    let id_refs: Vec<&str> = ids.iter().map(String::as_str).collect();
    let (merged, audits) = batch_merge(&all, &id_refs, policy).unwrap_or_else(|e| {
        eprintln!("merge failed: {e}");
        std::process::exit(1);
    });
    for (n, a) in audits.iter().enumerate() {
        eprintln!(
            "step {}: renames acc={} char={} guild={}, guilds merged={}",
            n + 1,
            a.account_renames.len(),
            a.char_renames.len(),
            a.guild_renames.len(),
            a.guilds_merged.len()
        );
    }
    let (na, nc, nm, gold) = merged.totals();
    eprintln!("totals: accounts={na} chars={nc} guild-members={nm} gold={gold}");
    let text = merged.export();
    match output {
        Some(path) => {
            if let Err(e) = std::fs::write(&path, &text) {
                eprintln!("write {path} failed: {e}");
                std::process::exit(1);
            }
            println!("merged {} zones -> {path}", all.len());
        }
        None => print!("{text}"),
    }
}
