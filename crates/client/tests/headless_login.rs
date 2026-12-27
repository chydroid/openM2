//! C-T02：headless 登录流程断言（进程内 gate + Rune Runtime 驱动 UI 状态机）。
//!
//! 流程：Login 按钮按下 → login_requested → ClientSession 注册+登录（真实 TCP）
//! → on_login_ok → 选角画面元素断言 → 选角按下 → selected。
//! 进三 OS CI（cargo test 矩阵）；sel/run 网络 ident 延后（m2.md §4）。

use std::net::SocketAddr;
use std::sync::Arc;

use openm2_client::session::register_and_login;
use openm2_client::ui::{AppState, Screen, view};
use openm2_db::AccountStore;
use openm2_gate::{GateConfig, LoginGate};
use openm2_login::{LoginConfig, LoginService};
use rune::{Env, Runtime};

async fn start_gate() -> SocketAddr {
    let store = AccountStore::open_memory().await.unwrap();
    let svc = Arc::new(LoginService::new(store, LoginConfig::default()));
    let cfg = GateConfig {
        listen: "127.0.0.1:0".to_string(),
        cc_burst: 0,
        ..Default::default()
    };
    Arc::new(LoginGate::new(svc, cfg)).start().await.unwrap()
}

fn runtime(s: AppState) -> Runtime<AppState> {
    let env = Env {
        system_dark: true,
        scale: 2.0,
    };
    let mut rt = Runtime::new(s, view, (420.0, 360.0), env);
    rt.frame(0.0);
    rt
}

fn press(rt: &mut Runtime<AppState>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    for _ in 0..10 {
        rt.frame(1.0 / 60.0);
    }
}

/// 全链路：登录画面按钮 → 真实 TCP 注册/登录 → 选角画面 → 选中角色。
#[tokio::test]
async fn headless_login_flow_to_char_select() {
    let addr = start_gate().await;
    // 1) 登录画面：填账号 + 按 Login
    let s = AppState {
        account: "headless01".into(),
        password: "pw123abc".into(),
        ..Default::default()
    };
    let mut rt = runtime(s);
    assert_eq!(rt.state.screen, Screen::Login);
    press(&mut rt, "login-btn");
    assert!(rt.state.login_requested);
    // 2) 外部驱动消费意图：真实 TCP 注册+登录（限频窗口由 register_and_login 处理）
    let st = rt.state.clone();
    let _body = register_and_login(addr, &st.account, &st.password)
        .await
        .unwrap();
    // 3) 登录成功 → 选角画面（角色列表 C-T02 文本级注入；2014 载荷解析待 sel 线证据）
    let mut s2 = rt.state.clone();
    s2.on_login_ok(vec!["Hero01".into()]);
    let mut rt2 = runtime(s2);
    assert_eq!(rt2.state.screen, Screen::CharSelect);
    assert!(rt2.find("char-select-screen").is_some());
    assert!(rt2.find("char-0").is_some());
    assert!(rt2.find("create-btn").is_some());
    // 4) 选角按下 → selected + 意图
    press(&mut rt2, "char-0");
    assert_eq!(rt2.state.selected, Some(0));
    assert!(rt2.state.select_requested);
    // a11y 树暴露选角按钮（PNG+元素树断言基础）
    let json = rt2.accessibility_json().to_string();
    assert!(json.contains("Hero01"));
    assert!(json.contains("button"));
}

/// 登录失败分支：错误码进状态栏，停留登录画面。
#[tokio::test]
async fn headless_login_failure_stays_on_login() {
    let addr = start_gate().await;
    let mut s = AppState {
        account: "headless02".into(),
        password: "pw123abc".into(),
        ..Default::default()
    };
    // 先注册（真实 TCP），再用错误密码登录
    let mut sess = openm2_client::ClientSession::connect(addr).await.unwrap();
    sess.version_check(1).await.unwrap();
    sess.register("headless02", "pw123abc").await.unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(3100)).await;
    let err = sess.login("headless02", "wrong-pw").await.unwrap_err();
    s.on_login_err(&err.to_string());
    let rt = runtime(s);
    assert_eq!(rt.state.screen, Screen::Login);
    assert!(rt.state.message.contains("503"));
    assert!(rt.find("login-btn").is_some());
}
