//! openm2-tools 入口：运维工具 CLI（F12）。
//!
//! 用法：
//!   openm2-tools import-ini --kind gate|login|db <input.ini> [-o output.toml]
//!   openm2-tools merge-zone --base <base.txt> --zone <id>=<file> [--zone ...]
//!        [--policy rename|merge|reject] [-o output.txt]
//! 合区交换格式见 docs/protocol/merge-zone.md（account|/char|/guild| 行文本）。

use openm2_tools::{
    GuildPolicy, IniKind, IpDb, Pak, PakFile, SoundTable, UpgradeDecision, Wzl, ZoneData,
    add_need_level, batch_merge, dbc_to_sql, decide_upgrade, idx_sort, import_bytes,
    import_serverinfo, pak_optimize, parse_dbc, parse_pak_txt, to_png,
};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("import-ini") => import_ini_main(&args),
        Some("import-serverinfo") => import_serverinfo_main(&args),
        Some("merge-zone") => merge_zone_main(&args),
        Some("convert-dbc") => convert_dbc_main(&args),
        Some("wzl-info") => wzl_info_main(&args),
        Some("wzl-export") => wzl_export_main(&args),
        Some("pak-list") => pak_list_main(&args),
        Some("pak-convert") => pak_convert_main(&args),
        Some("pak-optimize") => pak_optimize_main(&args),
        Some("pak-info") => pak_info_main(&args),
        Some("ipdb-info") => ipdb_info_main(&args),
        Some("ipdb-lookup") => ipdb_lookup_main(&args),
        Some("ipdb-upgrade") => ipdb_upgrade_main(&args),
        Some("sound-split") => sound_split_main(&args),
        Some("sound-merge") => sound_merge_main(&args),
        Some("filter-edit") => filter_edit_main(&args),
        Some("doctor") => doctor_main(&args),
        _ => {
            eprintln!(
                "usage: openm2-tools import-ini --kind gate|login|db|m2|update-gate <input.ini> [-o out.toml]\n\
                 usage: openm2-tools import-serverinfo <!serverinfo.txt> [-o out.toml]\n\
                 usage: openm2-tools merge-zone --base <base.txt> --zone <id>=<file> [--policy rename|merge|reject] [-o out.txt]"
            );
            std::process::exit(2);
        }
    }
}

fn import_serverinfo_main(args: &[String]) {
    // openm2-tools import-serverinfo <!serverinfo.txt> [-o out.toml]
    let mut input: Option<String> = None;
    let mut output: Option<String> = None;
    let mut i = 2;
    while i < args.len() {
        match args[i].as_str() {
            "-o" => {
                i += 1;
                output = args.get(i).cloned();
            }
            other => input = Some(other.to_string()),
        }
        i += 1;
    }
    let Some(input) = input else {
        eprintln!("usage: openm2-tools import-serverinfo <!serverinfo.txt> [-o out.toml]");
        std::process::exit(2);
    };
    let bytes = match std::fs::read(&input) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("read {input} failed: {e}");
            std::process::exit(1);
        }
    };
    let report = match import_serverinfo(&bytes) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("parse serverinfo failed: {e}");
            std::process::exit(1);
        }
    };
    match output {
        Some(path) => {
            if let Err(e) = std::fs::write(&path, &report.toml_text) {
                eprintln!("write {path} failed: {e}");
                std::process::exit(1);
            }
            println!("imported {} lines -> {path}", report.line_count);
        }
        None => print!("{}", report.toml_text),
    }
}

fn doctor_main(args: &[String]) {
    // openm2-tools doctor [--port name=port ...] [--config file.toml ...] [--words file.txt ...]
    use openm2_tools::doctor::{Check, check_config, check_ports, check_wordlist, summarize};
    let mut ports: Vec<(String, u16)> = Vec::new();
    let mut checks: Vec<Check> = Vec::new();
    let mut i = 2;
    while i < args.len() {
        match args[i].as_str() {
            "--port" => {
                i += 1;
                let Some(spec) = args.get(i) else {
                    eprintln!("--port needs name=port");
                    std::process::exit(2);
                };
                let Some((name, port_s)) = spec.split_once('=') else {
                    eprintln!("--port expects name=port, got '{spec}'");
                    std::process::exit(2);
                };
                match port_s.parse::<u16>() {
                    Ok(p) => ports.push((name.to_string(), p)),
                    Err(_) => {
                        eprintln!("invalid port '{port_s}'");
                        std::process::exit(2);
                    }
                }
            }
            "--config" | "--words" => {
                let is_config = args[i] == "--config";
                i += 1;
                let Some(path) = args.get(i) else {
                    eprintln!("--config/--words needs a file path");
                    std::process::exit(2);
                };
                let text = std::fs::read_to_string(path).unwrap_or_else(|e| {
                    eprintln!("read {path} failed: {e}");
                    std::process::exit(1);
                });
                checks.push(if is_config {
                    check_config(path, &text, &[])
                } else {
                    check_wordlist(path, &text)
                });
            }
            other => {
                eprintln!("unknown doctor arg '{other}'");
                std::process::exit(2);
            }
        }
        i += 1;
    }
    if ports.is_empty() && checks.is_empty() {
        eprintln!(
            "usage: openm2-tools doctor [--port name=port ...] [--config f.toml ...] [--words f.txt ...]"
        );
        std::process::exit(2);
    }
    let mut all = check_ports(&ports);
    all.extend(checks);
    let (healthy, report) = summarize(&all);
    print!("{report}");
    if !healthy {
        std::process::exit(1);
    }
}

fn filter_edit_main(args: &[String]) {
    // openm2-tools filter-edit <file> list|add|remove [word]
    let (Some(file), Some(op)) = (args.get(2), args.get(3)) else {
        eprintln!("usage: openm2-tools filter-edit <file> list|add|remove [word]");
        std::process::exit(2);
    };
    // 文件不存在：list/remove 报错；add 视为空表新建
    let text = match std::fs::read_to_string(file) {
        Ok(t) => t,
        Err(e) if op == "add" && e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => {
            eprintln!("read {file} failed: {e}");
            std::process::exit(1);
        }
    };
    match op.as_str() {
        "list" => {
            for w in openm2_tools::filter_edit::list(&text) {
                println!("{w}");
            }
        }
        "add" | "remove" => {
            let Some(word) = args.get(4) else {
                eprintln!("usage: openm2-tools filter-edit <file> {op} <word>");
                std::process::exit(2);
            };
            let out = if op == "add" {
                openm2_tools::filter_edit::add(&text, word)
            } else {
                openm2_tools::filter_edit::remove(&text, word)
            };
            if let Err(e) = std::fs::write(file, &out) {
                eprintln!("write {file} failed: {e}");
                std::process::exit(1);
            }
            println!(
                "{op} {word} -> {file} ({} words)",
                openm2_tools::filter_edit::list(&out).len()
            );
        }
        other => {
            eprintln!("unknown op '{other}' (list|add|remove)");
            std::process::exit(2);
        }
    }
}

fn import_ini_main(args: &[String]) {
    let mut kind: Option<IniKind> = None;
    let mut input: Option<String> = None;
    let mut output: Option<String> = None;
    let mut login_srv: Option<String> = None;
    let mut i = 2;
    while i < args.len() {
        match args[i].as_str() {
            "--kind" => {
                i += 1;
                kind = args.get(i).and_then(|s| IniKind::from_arg(s));
                if kind.is_none() {
                    eprintln!("invalid --kind (gate|login|db|m2|update-gate)");
                    std::process::exit(2);
                }
            }
            "-o" => {
                i += 1;
                output = args.get(i).cloned();
            }
            "--login-srv" => {
                i += 1;
                login_srv = args.get(i).cloned();
            }
            other => input = Some(other.to_string()),
        }
        i += 1;
    }
    let (Some(kind), Some(input)) = (kind, input) else {
        eprintln!(
            "usage: openm2-tools import-ini --kind gate|login|db|m2|update-gate <input.ini> [-o output.toml] [--login-srv Logsrv.ini]"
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
    // F12.6：m2 导入附端口差异自检（可选 --login-srv 做跨文件一致性）
    if kind == IniKind::M2 {
        use openm2_tools::import_ini::{decode_gbk, m2_port_selfcheck, parse_ini};
        let setup = parse_ini(&decode_gbk(&bytes));
        let login = login_srv.as_ref().map(|p| {
            let b = std::fs::read(p).unwrap_or_else(|e| {
                eprintln!("read {p} failed: {e}");
                std::process::exit(1);
            });
            parse_ini(&decode_gbk(&b))
        });
        let checks = m2_port_selfcheck(&setup, login.as_ref());
        let (healthy, text) = openm2_tools::doctor::summarize(&checks);
        eprint!("{text}");
        if !healthy {
            std::process::exit(1);
        }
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

fn pak_convert_main(args: &[String]) {
    // openm2-tools pak-convert <name=file.openwzl> [...] -o out.openpak
    let mut output: Option<String> = None;
    let mut entries: Vec<PakFile> = Vec::new();
    let mut i = 2;
    while i < args.len() {
        if args[i] == "-o" {
            i += 1;
            output = args.get(i).cloned();
        } else {
            let Some((name, path)) = args[i].split_once('=') else {
                eprintln!("expected name=file.openwzl, got '{}'", args[i]);
                std::process::exit(2);
            };
            entries.push(PakFile {
                name: name.to_string(),
                wzl: read_wzl(path),
            });
        }
        i += 1;
    }
    let (Some(output), false) = (output, entries.is_empty()) else {
        eprintln!("usage: openm2-tools pak-convert <name=file.openwzl> [...] -o out.openpak");
        std::process::exit(2);
    };
    let bytes = Pak { entries }.to_bytes().unwrap_or_else(|e| {
        eprintln!("pack failed: {e}");
        std::process::exit(1);
    });
    std::fs::write(&output, &bytes).unwrap_or_else(|e| {
        eprintln!("write {output} failed: {e}");
        std::process::exit(1);
    });
    println!("packed -> {output} ({} bytes)", bytes.len());
}

fn pak_optimize_main(args: &[String]) {
    // openm2-tools pak-optimize <in.openpak> -o out.openpak
    let mut output: Option<String> = None;
    let mut input: Option<String> = None;
    let mut i = 2;
    while i < args.len() {
        if args[i] == "-o" {
            i += 1;
            output = args.get(i).cloned();
        } else {
            input = Some(args[i].clone());
        }
        i += 1;
    }
    let (Some(input), Some(output)) = (input, output) else {
        eprintln!("usage: openm2-tools pak-optimize <in.openpak> -o out.openpak");
        std::process::exit(2);
    };
    let bytes = std::fs::read(&input).unwrap_or_else(|e| {
        eprintln!("read {input} failed: {e}");
        std::process::exit(1);
    });
    let (out, saved) = pak_optimize(&bytes).unwrap_or_else(|e| {
        eprintln!("optimize failed: {e}");
        std::process::exit(1);
    });
    std::fs::write(&output, &out).unwrap_or_else(|e| {
        eprintln!("write {output} failed: {e}");
        std::process::exit(1);
    });
    println!(
        "optimized {input} -> {output}: {} -> {} bytes (saved {saved})",
        bytes.len(),
        out.len()
    );
}

fn pak_info_main(args: &[String]) {
    // openm2-tools pak-info <file.openpak>
    let Some(input) = args.get(2) else {
        eprintln!("usage: openm2-tools pak-info <file.openpak>");
        std::process::exit(2);
    };
    let bytes = std::fs::read(input).unwrap_or_else(|e| {
        eprintln!("read {input} failed: {e}");
        std::process::exit(1);
    });
    let pak = Pak::from_bytes(&bytes).unwrap_or_else(|e| {
        eprintln!(
            "parse {input} failed: {e} (openpak format only; encrypted legacy PAK unsupported)"
        );
        std::process::exit(1);
    });
    for (i, e) in pak.entries.iter().enumerate() {
        println!(
            "[{i}] {} ({} images, title={})",
            e.name,
            e.wzl.images.len(),
            e.wzl.title
        );
    }
    eprintln!("{} entries", pak.entries.len());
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

fn read_ipdb(path: &str) -> IpDb {
    let bytes = std::fs::read(path).unwrap_or_else(|e| {
        eprintln!("read {path} failed: {e}");
        std::process::exit(1);
    });
    IpDb::parse(&bytes).unwrap_or_else(|e| {
        eprintln!("parse {path} failed: {e}");
        std::process::exit(1);
    })
}

fn ipdb_info_main(args: &[String]) {
    // openm2-tools ipdb-info <qqwry.dat>
    let Some(input) = args.get(2) else {
        eprintln!("usage: openm2-tools ipdb-info <qqwry.dat>");
        std::process::exit(2);
    };
    let db = read_ipdb(input);
    println!("records: {}", db.count);
    println!("version: {}", db.version);
    match db.version_date {
        Some((y, m, d)) => println!("version-date: {y:04}-{m:02}-{d:02}"),
        None => println!("version-date: (unparsed)"),
    }
}

fn ipdb_lookup_main(args: &[String]) {
    // openm2-tools ipdb-lookup <qqwry.dat> <a.b.c.d>
    let (Some(input), Some(ip_s)) = (args.get(2), args.get(3)) else {
        eprintln!("usage: openm2-tools ipdb-lookup <qqwry.dat> <a.b.c.d>");
        std::process::exit(2);
    };
    let Some(ip) = IpDb::ip_from_str(ip_s) else {
        eprintln!("invalid ip: {ip_s}");
        std::process::exit(2);
    };
    let db = read_ipdb(input);
    let (country, area) = db.lookup(ip).unwrap_or_else(|e| {
        eprintln!("lookup failed: {e}");
        std::process::exit(1);
    });
    println!("{country}\t{area}");
}

fn ipdb_upgrade_main(args: &[String]) {
    // openm2-tools ipdb-upgrade <current.dat> <candidate.dat> [-o out.dat]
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
    let (Some(cur_path), Some(cand_path)) = (pos.first(), pos.get(1)) else {
        eprintln!("usage: openm2-tools ipdb-upgrade <current.dat> <candidate.dat> [-o out.dat]");
        std::process::exit(2);
    };
    let current = read_ipdb(cur_path);
    let candidate = read_ipdb(cand_path);
    let (decision, msg) = decide_upgrade(&current, &candidate);
    match decision {
        UpgradeDecision::Upgrade => {
            println!("UPGRADE: {msg}");
            if let Some(path) = output {
                let bytes = std::fs::read(cand_path.as_str()).unwrap_or_else(|e| {
                    eprintln!("read {cand_path} failed: {e}");
                    std::process::exit(1);
                });
                if let Err(e) = std::fs::write(&path, &bytes) {
                    eprintln!("write {path} failed: {e}");
                    std::process::exit(1);
                }
                println!("成功更新IP数据库 -> {path}");
            }
        }
        UpgradeDecision::NoUpgrade => println!("NO-UPGRADE: {msg}"),
    }
}

fn read_sound(path: &str) -> SoundTable {
    let bytes = std::fs::read(path).unwrap_or_else(|e| {
        eprintln!("read {path} failed: {e}");
        std::process::exit(1);
    });
    let t = if bytes.starts_with(b"OWSD") {
        SoundTable::from_bytes(&bytes)
    } else {
        SoundTable::from_text(&String::from_utf8_lossy(&bytes))
    };
    t.unwrap_or_else(|e| {
        eprintln!("parse {path} failed: {e}");
        std::process::exit(1);
    })
}

fn sound_split_main(args: &[String]) {
    // openm2-tools sound-split <input.owsd|txt> --parts N -o <prefix>
    let mut parts: Option<usize> = None;
    let mut prefix: Option<String> = None;
    let mut input: Option<String> = None;
    let mut i = 2;
    while i < args.len() {
        match args[i].as_str() {
            "--parts" => {
                i += 1;
                parts = args.get(i).and_then(|s| s.parse().ok());
            }
            "-o" => {
                i += 1;
                prefix = args.get(i).cloned();
            }
            other => input = Some(other.to_string()),
        }
        i += 1;
    }
    let (Some(input), Some(parts), Some(prefix)) = (input, parts, prefix) else {
        eprintln!("usage: openm2-tools sound-split <input> --parts N -o <prefix>");
        std::process::exit(2);
    };
    let t = read_sound(&input);
    let shards = t.split(parts).unwrap_or_else(|e| {
        eprintln!("split failed: {e}");
        std::process::exit(1);
    });
    for (i, (shard, (lo, hi))) in shards.iter().enumerate() {
        let path = format!("{prefix}.{i}.txt");
        if let Err(e) = std::fs::write(&path, shard.to_text()) {
            eprintln!("write {path} failed: {e}");
            std::process::exit(1);
        }
        println!(
            "shard {i}: weapons {lo}..{hi}, {} entries -> {path}",
            shard.entries.len()
        );
    }
}

fn sound_merge_main(args: &[String]) {
    // openm2-tools sound-merge <file1> <file2> [...] [-o out.txt]
    let mut output: Option<String> = None;
    let mut inputs: Vec<String> = Vec::new();
    let mut i = 2;
    while i < args.len() {
        if args[i] == "-o" {
            i += 1;
            output = args.get(i).cloned();
        } else {
            inputs.push(args[i].clone());
        }
        i += 1;
    }
    if inputs.len() < 2 {
        eprintln!("usage: openm2-tools sound-merge <file1> <file2> [...] [-o out.txt]");
        std::process::exit(2);
    }
    let tables: Vec<SoundTable> = inputs.iter().map(|p| read_sound(p)).collect();
    let merged = SoundTable::merge(&tables).unwrap_or_else(|e| {
        eprintln!("merge failed: {e}");
        std::process::exit(1);
    });
    let text = merged.to_text();
    match output {
        Some(path) => {
            if let Err(e) = std::fs::write(&path, &text) {
                eprintln!("write {path} failed: {e}");
                std::process::exit(1);
            }
            println!(
                "merged {} files, {} entries -> {path}",
                inputs.len(),
                merged.entries.len()
            );
        }
        None => print!("{text}"),
    }
}
