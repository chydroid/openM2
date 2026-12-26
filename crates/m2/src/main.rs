//! openm2-m2 入口（P2-T04 骨架：加载地图目录 + 消息泵自检）。
//!
//! 用法：openm2-m2 [--maps <dir>]
//! 网关接线（gate --mode run → m2）在 P2-T03/T05 完成；当前启动即自检退出码 0。

use openm2_m2::{Engine, EngineMsg, Map, MapSet};

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    let dir = args
        .iter()
        .position(|a| a == "--maps")
        .and_then(|i| args.get(i + 1))
        .cloned();
    let mut maps = MapSet::default();
    if let Some(dir) = dir {
        let rd = match std::fs::read_dir(&dir) {
            Ok(rd) => rd,
            Err(e) => {
                eprintln!("read maps dir {dir} failed: {e}");
                std::process::exit(1);
            }
        };
        for ent in rd.flatten() {
            let path = ent.path();
            if path.extension().and_then(|e| e.to_str()) != Some("map") {
                continue;
            }
            let name = path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            let text = match std::fs::read_to_string(&path) {
                Ok(t) => t,
                Err(e) => {
                    eprintln!("read {} failed: {e}", path.display());
                    continue;
                }
            };
            match Map::parse(&name, &text) {
                Ok(m) => {
                    println!("loaded map {} ({}x{})", m.name, m.width, m.height);
                    maps.insert(m);
                }
                Err(e) => eprintln!("parse {} failed: {e}", path.display()),
            }
        }
    }
    if maps.is_empty() {
        // 无地图目录：内置自检地图（8x8 全可走），验证消息泵可用。
        maps.insert(Map::parse("0", "OPENM2MAP 8 8\n........\n........\n........\n........\n........\n........\n........\n........\n").expect("builtin map"));
        println!("no maps dir; using builtin self-test map 0");
    }
    let mut engine = Engine::new(maps);
    let id = engine.alloc_entity();
    let ev = engine.handle(EngineMsg::Enter {
        id,
        map: "0".into(),
        at: openm2_core::MapPoint::new(0, 0),
    });
    println!("self-test enter events: {}", ev.len());
    let ev = engine.handle(EngineMsg::Leave { id });
    println!("self-test leave events: {}", ev.len());
    println!("openm2-m2 skeleton OK");
}
