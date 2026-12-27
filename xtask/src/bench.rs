//! bench：性能基准基线（P7-T03，详细规划 §11.2）。
//!
//! 口径：
//! - **引擎吞吐**：`openm2_m2::Engine` 单 actor 100 / 500 实体混合消息泵
//!   （走 / 聊天 / Tick），输出 msg/s 与单消息耗时（服务端在线数上限的 CPU 侧基线）。
//! - **渲染帧耗时**：`openm2_client` headless 1920x1080 逻辑分辨率下 100 实体
//!   布局/绘制指令生成帧耗时（ADR 0007，60fps 预算 16.6ms）。
//!
//! 用法：cargo run -p xtask -- bench --json <path>
//!
//! 口径约定：不设跨机器硬阈值（CI 机器差异大），记录实测值并写入报告；
//! 报告 `bench.md` 与 JSON 同目录生成，LFM2 同机对标待用户窗口。

use std::io::Write;
use std::path::Path;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use openm2_client::ui::{AppState, view};
use openm2_client::world::Actor;
use openm2_core::{Direction, EntityId, MapPoint};
use openm2_m2::{ChatChannel, Engine, EngineMsg, Map, MapSet};
use rune::{Env, Runtime};

/// 一条基准结果。
#[derive(Debug, Clone, serde::Serialize)]
struct BenchResult {
    name: String,
    scenario: String,
    measured_ms: f64,
    total_msgs: u64,
    rate_per_sec: f64,
    per_msg_us: f64,
    budget_ms: f64,
    verdict: String,
}

/// 引擎单 actor 消息泵基准（与 m2 `bench_single_actor_100_entities` 同口径）。
fn bench_engine(entities: u32, rounds: u64) -> BenchResult {
    // 64×64 全开阔图。
    let rows = "................................................................";
    let mut src = String::from("OPENM2MAP 64 64\n");
    for _ in 0..64 {
        src.push_str(rows);
        src.push('\n');
    }
    let mut maps = MapSet::default();
    maps.insert(Map::parse("bench", &src).expect("bench map parse"));
    let mut e = Engine::new(maps);

    let mut ids = Vec::new();
    for i in 0..entities {
        let id = e.alloc_entity();
        e.handle(EngineMsg::Enter {
            id,
            map: "bench".into(),
            at: MapPoint::new((i % 10 * 6 + 1) as i32, (i / 10 * 6 + 1) as i32),
        });
        ids.push(id);
    }

    let start = Instant::now();
    let mut msgs = 0u64;
    for r in 0..rounds {
        for (k, &id) in ids.iter().enumerate() {
            let dir = Direction::ALL[(k + r as usize) % 8];
            e.handle(EngineMsg::Walk { id, dir });
            msgs += 1;
            if k % 10 == 0 {
                e.handle(EngineMsg::Chat {
                    from: id,
                    channel: ChatChannel::Say,
                    text: "hello bench".into(),
                    target: None,
                    now_ms: r * 1000,
                });
                msgs += 1;
            }
        }
        e.handle(EngineMsg::Tick { seq: r + 1 });
        msgs += 1;
    }
    let elapsed = start.elapsed();
    let ms = elapsed.as_secs_f64() * 1000.0;
    let secs = elapsed.as_secs_f64().max(1e-9);
    BenchResult {
        name: "engine".into(),
        scenario: format!("{entities} entities x {rounds} rounds"),
        measured_ms: ms,
        total_msgs: msgs,
        rate_per_sec: msgs as f64 / secs,
        per_msg_us: ms * 1000.0 / msgs as f64,
        budget_ms: 0.0,
        verdict: "baseline".into(),
    }
}

/// 渲染 headless 帧耗时（1080p、100 实体；与 client `render_perf` 同场景）。
fn bench_render() -> BenchResult {
    let mut s = AppState::default();
    s.on_enter_world();
    let hero = s.world.hero;
    let mut actors = Vec::new();
    for i in 0..100i32 {
        let (dx, dy) = if i < 60 {
            ((i % 11) - 5, (i / 11) - 2)
        } else {
            (20 + (i % 5), 20 + (i / 5))
        };
        actors.push(Actor {
            id: EntityId(1000 + i as u64),
            pos: MapPoint::new(hero.x + dx, hero.y + dy),
            walking: i % 3 == 0,
        });
    }
    s.world.actors = actors;

    let env = Env {
        system_dark: true,
        scale: 1.0,
    };
    let mut rt = Runtime::new(s, view, (1920.0, 1080.0), env);
    for i in 0..10 {
        rt.state.world.anim_t = i as f32 / 60.0;
        rt.frame(1.0 / 60.0);
    }
    let frames = 120u32;
    let t0 = Instant::now();
    for i in 0..frames {
        rt.state.world.anim_t = (10 + i) as f32 / 60.0;
        rt.frame(1.0 / 60.0);
    }
    let elapsed = t0.elapsed();
    let avg_ms = elapsed.as_secs_f64() * 1000.0 / frames as f64;
    BenchResult {
        name: "render".into(),
        scenario: "1080p headless 100 actors".into(),
        measured_ms: avg_ms,
        total_msgs: frames as u64,
        rate_per_sec: frames as f64 / elapsed.as_secs_f64().max(1e-9),
        per_msg_us: avg_ms * 1000.0,
        budget_ms: 16.6,
        verdict: if avg_ms <= 16.6 {
            "within 60fps budget".into()
        } else {
            "over 16.6ms budget (headless; CI 余量见 render_perf 2x 上限)".into()
        },
    }
}

fn format_row(r: &BenchResult) -> String {
    format!(
        "{name:<8} {scenario:<28} {ms:>10.2} ms  {msgs:>8}  {rate:>10.0}/s  {per:>8.2} µs  [{verdict}]",
        name = r.name,
        scenario = r.scenario,
        ms = r.measured_ms,
        msgs = r.total_msgs,
        rate = r.rate_per_sec,
        per = r.per_msg_us,
        verdict = r.verdict,
    )
}

pub fn run_main(args: &[String]) -> Result<(), String> {
    let json_path = args
        .iter()
        .position(|a| a == "--json")
        .and_then(|i| args.get(i + 1))
        .ok_or_else(|| "缺少 --json <path>（输出基准 JSON）".to_string())?
        .clone();

    // 预热一轮，减少首轮分配抖动。
    let _ = bench_engine(100, 5);

    let results = vec![
        bench_engine(100, 200),
        bench_engine(500, 20),
        bench_render(),
    ];
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);

    println!("=== 性能基准基线（P7-T03）===");
    for r in &results {
        println!("{}", format_row(r));
    }

    let json = serde_json::json!({
        "timestamp_sec": stamp,
        "results": results,
    });
    std::fs::write(&json_path, format!("{json}\n"))
        .map_err(|e| format!("写入 {json_path} 失败: {e}"))?;

    let report_path = Path::new(&json_path)
        .parent()
        .map(|p| p.join("bench.md"))
        .unwrap_or_else(|| Path::new("bench.md").to_path_buf());
    let mut md = String::new();
    md.push_str("# 性能基准基线（P7-T03）\n\n");
    md.push_str("口径：服务端引擎消息吞吐（CPU 侧，m2 单 actor）+ 客户端 headless 帧耗时（1080p 逻辑分辨率，ADR 0007）。\n\n");
    md.push_str("说明：`measured_ms` 对 engine 为总耗时、对 render 为平均帧耗时；`per_msg_us` 对 render 即平均帧耗时（µs）。\n");
    md.push_str("LFM2 同机在线数/延迟对标待用户窗口（见规划表 P7-T03 done-with-deferrals）。\n\n");
    md.push_str(
        "| 基准 | 场景 | 实测 | 总量 | 吞吐 | 单次耗时 | 判定 |\n|---|---|---|---|---|---|---|\n",
    );
    for r in &results {
        md.push_str(&format!(
            "| {name} | {scenario} | {ms:.2} ms | {msgs} | {rate:.0}/s | {per:.2} µs | {verdict} |\n",
            name = r.name,
            scenario = r.scenario,
            ms = r.measured_ms,
            msgs = r.total_msgs,
            rate = r.rate_per_sec,
            per = r.per_msg_us,
            verdict = r.verdict,
        ));
    }
    md.push_str(&format!("\n生成时间戳（epoch 秒）：{stamp}\n"));
    let mut f = std::fs::File::create(&report_path)
        .map_err(|e| format!("写入 {report_path:?} 失败: {e}"))?;
    f.write_all(md.as_bytes())
        .map_err(|e| format!("写入 {report_path:?} 失败: {e}"))?;

    println!("基准报告: {report_path:?}");
    println!("基准 JSON: {json_path}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bench_engine_produces_sane_rates() {
        let r = bench_engine(100, 20);
        assert_eq!(r.name, "engine");
        assert!(r.total_msgs > 0);
        assert!(r.rate_per_sec > 0.0);
        assert!(r.per_msg_us > 0.0);
    }

    #[test]
    fn bench_engine_scales_entities() {
        let small = bench_engine(100, 20);
        let large = bench_engine(500, 20);
        assert!(large.total_msgs > small.total_msgs);
        assert!(large.total_msgs > 10_000);
        assert_eq!(large.scenario, "500 entities x 20 rounds");
    }

    #[test]
    fn bench_render_reports_budget() {
        let r = bench_render();
        assert_eq!(r.name, "render");
        assert!(r.budget_ms > 0.0);
        assert!(r.per_msg_us > 0.0);
        assert!(r.total_msgs == 120);
    }

    #[test]
    fn run_main_requires_json_path() {
        let err = run_main(&[]).unwrap_err();
        assert!(err.contains("--json"));
    }

    #[test]
    fn run_main_writes_json_and_report() {
        let dir = std::env::temp_dir().join(format!("openm2-bench-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let json = dir.join("bench.json");
        let json_str = json.to_string_lossy().into_owned();
        run_main(&["--json".into(), json_str]).unwrap();
        let body = std::fs::read_to_string(&json).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(parsed["results"].as_array().unwrap().len(), 3);
        let md = std::fs::read_to_string(dir.join("bench.md")).unwrap();
        assert!(md.contains("| engine |"));
        assert!(md.contains("| render |"));
        std::fs::remove_dir_all(&dir).ok();
    }
}
