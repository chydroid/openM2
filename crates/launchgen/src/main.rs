//! openm2-launchgen CLI（F10，P5-T08，规格 docs/protocol/launchgen.md §3）。
//! 非交互三步参数 → Config.ini/Config.txt/list.txt[/serverinfo.txt]（GBK/LF）。

use std::path::PathBuf;

use openm2_launchgen::{generate, Step1, Step2, Step3, Wizard};

fn usage() -> ! {
    eprintln!(
        "usage: openm2-launchgen --name <名> --ip <IP> --port <端口> --list <ip:port> \
--config-url <URL> [--update <ip:port>] [--shortcut <名>] [--homepage <URL>] \
[--notice <URL>] [--windowed] [--multi-open <N>] [--ui-pak <文件名>]... [--out <DIR>]"
    );
    std::process::exit(1);
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut name = String::new();
    let mut ip = String::new();
    let mut port: u16 = 0;
    let mut list = String::from("127.0.0.1:1923");
    let mut config_url = String::new();
    let mut update: Option<String> = None;
    let mut shortcut = String::from("OpenM2");
    let mut homepage = String::new();
    let mut notice = String::new();
    let mut windowed = false;
    let mut multi_open: u8 = 6;
    let mut ui_paks: Vec<String> = Vec::new();
    let mut out = PathBuf::from("launcher-config");
    let mut i = 0;
    while i < args.len() {
        let flag = args[i].as_str();
        if flag == "--windowed" {
            windowed = true;
            i += 1;
            continue;
        }
        let Some(val) = args.get(i + 1) else { usage() };
        match flag {
            "--name" => name = val.clone(),
            "--ip" => ip = val.clone(),
            "--port" => port = val.parse().unwrap_or_else(|_| usage()),
            "--list" => list = val.clone(),
            "--config-url" => config_url = val.clone(),
            "--update" => update = Some(val.clone()),
            "--shortcut" => shortcut = val.clone(),
            "--homepage" => homepage = val.clone(),
            "--notice" => notice = val.clone(),
            "--multi-open" => multi_open = val.parse().unwrap_or_else(|_| usage()),
            "--ui-pak" => ui_paks.push(val.clone()),
            "--out" => out = PathBuf::from(val),
            _ => usage(),
        }
        i += 2;
    }
    if name.is_empty() || ip.is_empty() || config_url.is_empty() {
        usage();
    }
    let w = Wizard {
        s1: Step1 { name, ip, port },
        s2: Step2 {
            list_addr: list,
            config_url,
            update_addr: update,
        },
        s3: Step3 {
            shortcut,
            homepage,
            notice,
            windowed,
            multi_open,
            ui_paks,
        },
    };
    match generate(&w, &out) {
        Ok(files) => {
            for f in files {
                println!("wrote {}", f.display());
            }
        }
        Err(e) => {
            eprintln!("generate failed: {e}");
            std::process::exit(1);
        }
    }
}
