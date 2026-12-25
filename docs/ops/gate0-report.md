# Gate-0 报告：Rune UI 框架集成验证（P0-T03）

日期：2026-12-25 ｜ 环境：Windows + Git Bash，stable-x86_64-pc-windows-gnu（rustc 1.99.0），WinLibs UCRT dlltool/as/gcc 在 PATH，代理 127.0.0.1:31181

## 总结论

**Windows-GNU：通过。** hello 示例 GNU 工具链构建成功，headless PNG 渲染 + 元素树导出 + headless 单测全部通过。无 D-UI 阻断。
**Linux：通过（2026-12-25 WSL2 Ubuntu 实测，见 §5.1）。** 全 workspace 测试 + headless PNG/元素树 + features/portability-check 全绿；并检出且修复了一个真实跨平台缺陷（xtask mock 分块敏感，commit 2ac4ed0）。
**macOS：本机无 Mac 硬件，待 GitHub macos-latest CI 冒烟验证**（书面风险评估见 §5，代码与上游 CI 证据显示风险可控）。

## 1. Pin rev

- 仓库：https://github.com/anomalyco/rune（MIT，pre-release）
- `git ls-remote` HEAD 与 refs/heads/dev 一致：**`fe9b5cfd5409a32d66958d3ecad4645197ae2c75`**
- shallow clone（`--depth 1 --branch dev`）到 `D:/cq/LFM2[20250822]/.sinocode/rune_src`，`git rev-parse HEAD` 与 ls-remote 一致。
- pin 文件：`.sinocode/gate0/rune_pin.txt`（一行 sha）。

## 2. 构建（Windows-GNU）

### 2.1 两个环境坑（均已解决，主会话接线时须注意）

1. **仓库自带 `rust-toolchain.toml` pin `channel = "1.99.1"`**，在 Windows 上默认解析为 MSVC host，rustup 甚至自动补装了 `1.99.1-x86_64-pc-windows-msvc`。规避：构建时设 **`RUSTUP_TOOLCHAIN=stable-x86_64-pc-windows-gnu`**（环境变量优先级高于 toolchain 文件；本机 stable-gnu = 1.99.0，满足 edition 2024 / resolver 3；仓库未声明 rust-version MSRV）。未改动 rune_src 内任何文件。
2. **cargo 内置 libgit2 走 schannel 经本地代理报 SSL 35**（`CRYPT_E_NO_REVOCATION_CHECK 0x80092012`），首次构建在解析 workspace git 依赖 `psychoscript`（Cargo.toml:315，仅 rune-psychoscript 成员使用）时失败。规避：**`CARGO_NET_GIT_FETCH_WITH_CLI=true`**（走 git CLI，与手工 clone 同路线）。注意：`psychoscript` 不在 `rune`  crate 的依赖链上（crates/rune、rune-host、rune-runtime 的 Cargo.toml 均无引用），下游 `rune = { git, rev }` 大概率不触发该 fetch，但保险起见 CI 统一带此环境变量。

### 2.2 构建命令与结果

```sh
cd "D:/cq/LFM2[20250822]/.sinocode/rune_src"
CARGO_NET_GIT_FETCH_WITH_CLI=true RUSTUP_TOOLCHAIN=stable-x86_64-pc-windows-gnu cargo build -p hello
```

- hello 是 workspace 成员（bin package，非 `--example`），故用 `-p hello`。
- 结果：`Finished \`dev\` profile [unoptimized + debuginfo] target(s) in 2m 08s`，EXIT=0；编译 51 个 crate，336 条 warning（均为 unused 类，无 error）。完整日志：`.sinocode/gate0/build_hello.log`（4847 行）。
- 产物：`rune_src/target/debug/hello.exe`（用 rune_src 自身 target，与 openm2 不冲突）。
- GNU 链接正常：README 所述 `windows-link` raw-dylib 需外部 dlltool/as 的问题，WinLibs UCRT binutils 在 PATH 即满足，无需额外 RUSTFLAGS。

## 3. Headless 冒烟（验收重点，全部通过）

debug 构建自动含 headless CLI（release 需 `tooling` feature）。命令与结果：

```sh
./target/debug/hello.exe --snap <gate0>/hello_on.png --scene on   # EXIT=0
./target/debug/hello.exe --tree <gate0>/hello_tree.json --scene on
./target/debug/hello.exe --list-scenes                            # 输出: on
```

- **GPU 真实渲染**：stderr 显示 `rune: GPU "AMD Radeon(TM) 610M" (wgpu; Dx12, IntegratedGpu)`，1 帧 60fps 虚拟时钟，11 instances，layout nodes 4，glyphs 8。headless 无需窗口/显示服务器。
- **PNG**：`.sinocode/gate0/hello_on.png`，**640×400 像素**（逻辑 320×200 @scale 2）。目检：深色背景、居中 "Lights on" 文本、蓝色开关（knob 在右侧 = on 态），与 scene 语义一致。
- **元素树**：`.sinocode/gate0/hello_tree.json`（182 行）。摘要：viewport [320,200]，scale 2.0，4 个元素——根 group(fill #121314ff)、text "Lights on"(Inter 13/600)、`key:"switch"` role:"switch" label:"Lights" rect [141,105.13,38,22]、`key:"knob"` rect x=159（= on 位置 141+18）。附完整 accessibility 树：switch 节点 `states:["checked"]`、actions ["click","focus"]，window role/name "Hello"。**关键控件存在性与状态断言素材齐备，可直接进 CI。**
- **headless 单测**：`cargo test -p hello`（同环境变量）→ `test tests::a_tap_flips_the_switch_and_the_knob_springs_across ... ok`，1 passed 0 failed。该测试用 `Runtime` 无窗口驱动 pointer_down/up 并断言弹簧位移，证明脚本化输入路径可用。
- GUI 窗口模式：未实测（headless 为验收重点；本机有 GPU，预期可跑，留待 T04 Demo 阶段顺带确认）。

## 4. 给主会话的 ui crate 接线建议

### 4.1 依赖坐标

```toml
[dependencies]
rune = { git = "https://github.com/anomalyco/rune", rev = "fe9b5cfd5409a32d66958d3ecad4645197ae2c75" }
```

- crate 名就是 `rune`（crates/rune/Cargo.toml `name = "rune"`）。README 明确：零 vendored crates、**无需 `[patch.crates-io]`**。
- **default features 已含 `headless`、`png`、`json`、`devtools`、`cpu-boot`（无 GPU 时 CpuPainter 软渲染回退）、`x11`、`metal-backend` 等**（crates/rune/Cargo.toml:10），开发期直接用默认即可。
- **release 构建要 headless CLI 必须加 `features = ["tooling"]`**（examples/README.md 明示；debug 恒含）。CI 若跑 release 冒烟务必带上。
- 组件库另加 `rune-kit = { git = ..., rev = 同上 }`（所有 Rune 行必须同 URL 同 rev，上游有 check_rune_pins.py 校验该约定）。
- 注意：`rune-headless` crate 是**行为原语库**（ARIA 控件/焦点/浮层定位），不是 PNG 渲染器，别按名字误接。
- Windows-GNU 构建环境：外部 MinGW-w64 binutils（dlltool/as）在 PATH + `CARGO_NET_GIT_FETCH_WITH_CLI=true`；若 ui crate 放 openm2 workspace 且无 rust-toolchain.toml 冲突，则沿用目录 override 即可（rune_src 内的 toolchain 文件只影响其自身目录）。

### 4.2 headless API（全部摘自仓库真实源码/示例，非臆造）

**a) CLI 冒烟（examples/hello/src/main.rs 模式）**——app 用 `rune::run(AppSpec)` 即自动获得 `--snap/--tree/--script/--list-scenes`：

```rust
fn main() {
    rune::run(AppSpec::<State> {
        scenes: &[("on", |s| s.on = true)],
        ..AppSpec::new("Hello", (320.0, 200.0), State::default, view)
    });
}
// 运行: hello.exe --snap out.png --scene on [--at 0.4] [--settle] [--size 620x520] [--scale 2]
//       hello.exe --tree tree.json --scene on
//       hello.exe --script input.json --frames 24 --every 3 --strip strip.png
```

**b) 进程内测试（examples/hello/src/main.rs tests，实测通过）**——`Runtime` 直接驱动输入与断言：

```rust
use rune::{Env, Runtime};
let env = Env { system_dark: true, scale: 2.0 };
let mut rt = Runtime::new(State::default(), view, (320.0, 200.0), env);
rt.frame(0.0);
let (x, y) = rt.find("switch").unwrap();
rt.pointer_down(x, y); rt.pointer_up(x, y);
for _ in 0..60 { rt.frame(1.0 / 60.0); }
assert!(rt.state.on);
let knob_x = rt.presented("knob").unwrap().0[0]; // 呈现坐标断言
```

**c) 从 App 构建无窗口 runtime（crates/rune-host/src/app/headless.rs:25/62，含官方 doctest）**：

```rust
use rune::{App, AppSpec, Env, el};
let size = (160.0, 100.0);
let app = App::new(AppSpec::new("Ready", size, || 0u8, |_, _| el()));
let mut rt = app.headless_runtime(size, Env::default()); // on_ready 默认跳过
rt.frame(0.0);
// 需要 on_ready 时用 app.headless_runtime_with_on_ready(size, Env::default())
```

元素树 JSON：`rt.accessibility_json()`（crates/rune-runtime/src/runtime/api/a11y.rs:137，需 `json` feature，默认开）。

**d) 低层离屏渲染（examples/site-scenes/src/main.rs:415-439，纯 headless 程序范例）**：

```rust
use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen, Renderer, write_png};
// Gpu::headless() 见 crates/rune-host/src/render/device.rs:270
let mut renderer = Renderer::new(&ctx.device, OFFSCREEN_FORMAT);
let target = Offscreen::new(&ctx.device, PW, PH);
let mut rt = Runtime::new(state, view, (W, H), Env::new(true, scale));
rt.frame(t as f64);
renderer.render_runtime_to_offscreen(&ctx.device, &ctx.queue, &target, &mut rt);
let px = target.read(&ctx.device);
write_png(&out_path, PW, PH, &px).unwrap(); // crates/rune-host/src/render/offscreen.rs:114
```

### 4.3 工程纪律建议

- `ui` crate 内薄封装隔离 Rune API（pre-release，dev 快跑；官方不收 PR，问题走 issue）。
- 每界面 headless 测试走 b)/c) 路线进 `cargo test`；PNG 基线走 a) `--snap`，元素树断言走 `--tree` JSON（key/role/rect/states 字段稳定可断言）。
- bump rev 时所有 rune-* 行同 URL 同 rev。

## 5. macOS/Linux 成熟度风险评估（本机无法实测，**待三 OS CI 冒烟验证**）

代码存在性（rune_src 实测统计）：

| 后端 | 路径 | 规模 |
|---|---|---|
| Metal | crates/rune-gpu/src/metal | 59 文件 / 29,753 行 |
| Vulkan（Linux/Win） | crates/rune-gpu/src/vulkan | 67 文件 / 39,493 行 |
| DX12（Win，本次实测走通） | crates/rune-gpu/src/dx12 | 60 文件 / 38,233 行 |
| macOS 平台层 | crates/rune-host/src/platform/macos | 31 文件 / 9,624 行 |
| Wayland | crates/rune-host/src/platform/wayland | 45 文件 / 15,013 行 |
| X11 | crates/rune-host/src/platform/x11 | 24 文件 / 6,203 行 |
| Win32 | crates/rune-host/src/platform/win32 | 53 文件 / 19,358 行 |

上游 CI（.github/workflows/）：`macos-tests.yml` 在 macOS runner 跑 rune-headless/rune-kit 等测试；`linux-windows-tests.yml` 在 ubuntu-latest 与 windows-latest 跑测试；另有 android/ios workflow。**注意：上游 Windows CI 走 MSVC（rustup toolchain install 按 rust-toolchain.toml），windows-gnu 路线上游 CI 不覆盖——本次本地验证恰好补上这一缺口，OpenM2 自己的 Win-GNU CI 必须自建。**

评估：
- **macOS：低风险。** Metal 是一等后端（大量 macOS 专属特性：系统材质、原生菜单、IOSurface），上游 macOS CI 常跑。待验证项：`cargo build -p hello` + `--snap/--tree` 在 macos-latest（arm64）冒烟。
- **Linux：中低风险。** Wayland 代码量约为 X11 的 2.4 倍（lean 示例 hello-400k 甚至 Wayland-only），X11 相对薄。headless `--snap` **无需显示服务器**（crates/rune/README.md:79）；无 Vulkan 驱动时可见窗口回退 CpuPainter。运行时 `dlopen` libxkbcommon.so.0 / libwayland-client.so.0（无链接期依赖），CI 装 `libxkbcommon0 libwayland-client0`（X11/Xvfb 另加 libxkbcommon-x11-0、mesa-vulkan-drivers）。待验证项：ubuntu-latest 上 headless 冒烟 + 软件 Vulkan（lavapipe）下 GPU 路径。
- **共性风险：** pre-release、dev 分支演进快（必须 pin）；文本/字体栈自带（embedded-fonts 默认开），三 OS 渲染像素一致性需 PNG 基线 diff 阈值管理；windows-gnu 属上游 CI 盲区，升级 rev 时 OpenM2 CI 是唯一 GNU 回归防线。

## 5.1 Linux 实测（2026-12-25，WSL2 Ubuntu，rustc 1.100.1）

复刻 ci.yml Linux 步骤（脚本 `.sinocode/wsl_linux_smoke.sh`，独立 `CARGO_TARGET_DIR` 避免与 Windows 构建互斥）：

- `cargo fmt --all -- --check`：通过。
- `cargo test --workspace`：全绿（含 xtask 21、ui status_panel 5、proto 7 等）。
- headless 冒烟：`openm2-status-panel --snap/--tree` 两场景 PNG（36,156 / 37,461 字节）+ 元素树 JSON（17,385 字节，service-list/dot-db/refresh 断言全过）。WSL 无 GPU 直通，走 CpuPainter 软渲染回退——恰好验证了无 Vulkan 驱动路径。
- `features-check` / `portability-check`：OK，0 违规。
- 终态输出 `LINUX_SMOKE_ALL_GREEN`（日志 `.sinocode/background/bg-48.log`）。

**检出并修复的跨平台缺陷**：`replay::tests::record_then_replay_self_consistent_diff_zero` 在 Linux 上失败（expected 37 / actual 34，首差 @22）。根因：测试 mock server 按收到的 TCP chunk 回包（每 chunk 加 3 字节头），而回放 speed=100 时两帧几乎同时发出，Linux 内核合并为一次 read → 少一个头；Windows 时序恰好分开才碰巧通过。这违背「字节流级 diff，分块边界不稳定」的设计决策——是测试 mock 缺陷而非产品缺陷。修复：mock 改为每连接只发一次 3 字节头、其余逐字节回显（commit 2ac4ed0），Windows/Linux 双侧复证全绿。

## 6. 产物清单

| 路径 | 说明 |
|---|---|
| D:/cq/LFM2[20250822]/.sinocode/gate0/rune_pin.txt | pin rev（一行 sha） |
| D:/cq/LFM2[20250822]/.sinocode/gate0/hello_on.png | headless 渲染 PNG，640×400 |
| D:/cq/LFM2[20250822]/.sinocode/gate0/hello_tree.json | 元素树 + a11y 树导出 |
| D:/cq/LFM2[20250822]/.sinocode/gate0/build_hello.log | 完整构建日志（EXIT=0） |
| D:/cq/LFM2[20250822]/.sinocode/gate0_report.md | 本报告 |
| D:/cq/LFM2[20250822]/.sinocode/rune_src/ | shallow clone @ fe9b5cf（含 target/debug/hello.exe） |

未创建/修改 openm2/ 目录；未动原始 EXE；rune_src 源码零改动（环境规避全部经环境变量）。