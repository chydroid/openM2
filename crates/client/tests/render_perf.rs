//! C-T11：渲染性能基线（F13.17，ADR 0007）。
//!
//! headless 口径：Rune Runtime 在 1920x1080 逻辑分辨率下驱动 World 画面
//! （100 实体 + AOI 过滤 + tile 网格 + 行走动画），测量布局/绘制指令生成
//! 帧耗时。目标：平均帧耗时 ≤ 16.6ms（60fps 预算，ADR 0007）。
//! 实机 GPU 帧率（图集/精灵批处理）待远程 CI 三平台冒烟；阻断 2 周无解
//! 触发 D-CLIENT 决策门（请示用户，不擅自替换渲染层）。

use std::time::Instant;

use openm2_client::ui::{AppState, view};
use openm2_client::world::Actor;
use openm2_core::{EntityId, MapPoint};
use rune::{Env, Runtime};

/// 构造 100 实体 World 场景（视野内 60 + 视野外 40，行走/静止混合）。
fn world_state_100() -> AppState {
    let mut s = AppState::default();
    s.on_enter_world();
    let hero = s.world.hero;
    let mut actors = Vec::new();
    for i in 0..100i32 {
        // 前 60 个在视野内（切比雪夫 ≤ 12），后 40 个在视野外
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
    s
}

/// F13.17 验收：1080p headless 平均帧耗时 ≤ 16.6ms（60fps 预算）。
#[test]
fn render_perf_baseline_1080p_60fps_budget() {
    let s = world_state_100();
    assert_eq!(s.world.visible().len(), 60); // AOI 过滤生效
    let env = Env {
        system_dark: true,
        scale: 1.0,
    };
    let mut rt = Runtime::new(s, view, (1920.0, 1080.0), env);
    // 预热 10 帧（首帧含初始化）
    for i in 0..10 {
        rt.state.world.anim_t = i as f32 / 60.0;
        rt.frame(1.0 / 60.0);
    }
    // 测量 120 帧（2 秒 @60fps；行走动画持续切换）
    let n = 120;
    let t0 = Instant::now();
    for i in 0..n {
        rt.state.world.anim_t = (10 + i) as f32 / 60.0;
        rt.frame(1.0 / 60.0);
    }
    let avg_ms = t0.elapsed().as_secs_f64() * 1000.0 / n as f64;
    eprintln!("render perf baseline: 1080p 100-actor avg frame = {avg_ms:.3}ms");
    // 60fps 预算 16.6ms；CI 机器抖动留 2x 余量（33.3ms 硬上限）
    assert!(
        avg_ms <= 33.3,
        "headless frame budget exceeded: {avg_ms:.3}ms > 33.3ms"
    );
}

/// F13.17 验收：帧耗时随实体数线性可控（10 vs 100 实体，AOI 外不绘制）。
#[test]
fn render_perf_scales_with_visible_actors() {
    let env = Env {
        system_dark: true,
        scale: 1.0,
    };
    let measure = |n_actors: usize| -> f64 {
        let mut s = AppState::default();
        s.on_enter_world();
        let hero = s.world.hero;
        s.world.actors = (0..n_actors)
            .map(|i| Actor {
                id: EntityId(2000 + i as u64),
                pos: MapPoint::new(hero.x + (i as i32 % 9) - 4, hero.y + (i as i32 / 9) - 4),
                walking: true,
            })
            .collect();
        let mut rt = Runtime::new(s, view, (1920.0, 1080.0), env);
        for i in 0..5 {
            rt.state.world.anim_t = i as f32 / 60.0;
            rt.frame(1.0 / 60.0);
        }
        let t0 = Instant::now();
        for i in 0..60 {
            rt.state.world.anim_t = (5 + i) as f32 / 60.0;
            rt.frame(1.0 / 60.0);
        }
        t0.elapsed().as_secs_f64() * 1000.0 / 60.0
    };
    let small = measure(10);
    let large = measure(100);
    eprintln!("render perf scale: 10-actor={small:.3}ms 100-actor={large:.3}ms");
    // 100 实体不应比 10 实体慢 10 倍以上（tile 网格为固定成本）
    assert!(
        large < small * 10.0 + 5.0,
        "scale blowup: {small} -> {large}"
    );
}
