//! IDS 常驻链路（`login.md` §8，F2.14 `SendOnlineHumCountMsg` 语义）：
//! M2 侧在线人数统计、周期上报（断线自动重连）与进图前 `check` 认证查询解析。
//!
//! 线协议为 `openm2_login::IdsClient` 的 JSON-lines；本模块不臆造二进制命令字。

use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use openm2_login::IdsClient;
use serde_json::Value;
use tokio::task::JoinHandle;

use crate::engine::EngineEvent;
use openm2_core::EntityId;

/// 跟踪引擎在线玩家实体集合（`Entered` 加入、`Left`/`Kicked` 移除）。
#[derive(Debug, Default)]
pub struct OnlineTracker {
    entities: HashSet<EntityId>,
}

impl OnlineTracker {
    pub fn new() -> Self {
        Self::default()
    }

    /// 应用一条引擎事件；返回最新在线人数。
    pub fn apply(&mut self, ev: &EngineEvent) -> u64 {
        match ev {
            EngineEvent::Entered { id, .. } => {
                self.entities.insert(*id);
            }
            EngineEvent::Left { id } | EngineEvent::Kicked { id, .. } => {
                self.entities.remove(id);
            }
            _ => {}
        }
        self.count()
    }

    pub fn count(&self) -> u64 {
        self.entities.len() as u64
    }
}

/// 解析 `check` 响应中的 `data.certified` 字段（非布尔或缺失视为未认证）。
pub fn certified_from_check_response(resp: &Value) -> bool {
    resp.get("ok").and_then(Value::as_bool).unwrap_or(false)
        && resp
            .get("data")
            .and_then(|d| d.get("certified"))
            .and_then(Value::as_bool)
            .unwrap_or(false)
}

/// 向 IDS 查询某账号是否已通过 LoginSrv 认证（M2 进图前校验）。
pub async fn check_account(client: &mut IdsClient, name: &str) -> std::io::Result<bool> {
    let resp = client.check(name).await?;
    Ok(certified_from_check_response(&resp))
}

/// 启动周期在线人数上报任务（对应 `SendOnlineHumCountMsg` 由引擎 Run 周期调用）。
///
/// 每次成功连接后立即上报一次当前人数，随后每 `interval` 上报一次；
/// 上报失败（对端断开等）按 `reconnect_delay` 间隔重连，任务随调用方 drop `JoinHandle` 中止。
pub fn spawn_online_reporter(
    addr: String,
    server: String,
    online: Arc<AtomicU64>,
    interval: Duration,
    reconnect_delay: Duration,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        loop {
            match IdsClient::connect(&addr).await {
                Ok(mut client) => {
                    let mut ticker = tokio::time::interval(interval);
                    // 首次立即 tick：连接建立即上报一次，随后按周期上报。
                    loop {
                        ticker.tick().await;
                        let count = online.load(Ordering::Relaxed);
                        match client.send_online_count(&server, count).await {
                            Ok(resp) if resp.get("ok").and_then(Value::as_bool) == Some(true) => {}
                            Ok(resp) => {
                                eprintln!("ids: online_count rejected: {resp}");
                            }
                            Err(e) => {
                                eprintln!("ids: online_count failed: {e}");
                                break;
                            }
                        }
                    }
                }
                Err(e) => eprintln!("ids: connect {addr} failed: {e}"),
            }
            tokio::time::sleep(reconnect_delay).await;
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use openm2_core::MapPoint;
    use serde_json::json;

    #[test]
    fn tracker_counts_distinct_players_and_removes_on_leave_or_kick() {
        let mut t = OnlineTracker::new();
        let a = EntityId(1);
        let b = EntityId(2);
        let pos = MapPoint::new(0, 0);
        assert_eq!(
            t.apply(&EngineEvent::Entered {
                id: a,
                map: "0".into(),
                at: pos
            }),
            1
        );
        assert_eq!(
            t.apply(&EngineEvent::Entered {
                id: b,
                map: "0".into(),
                at: pos
            }),
            2
        );
        // 重复 Entered 不重复计数
        assert_eq!(
            t.apply(&EngineEvent::Entered {
                id: a,
                map: "0".into(),
                at: pos
            }),
            2
        );
        // Kicked 后 Left 再到达也保持幂等
        assert_eq!(
            t.apply(&EngineEvent::Kicked {
                id: a,
                reason: "speed"
            }),
            1
        );
        assert_eq!(t.apply(&EngineEvent::Left { id: a }), 1);
        assert_eq!(t.apply(&EngineEvent::Left { id: b }), 0);
    }

    #[test]
    fn certified_response_requires_ok_and_boolean_flag() {
        assert!(certified_from_check_response(
            &json!({"id": 1, "ok": true, "data": {"certified": true}})
        ));
        assert!(!certified_from_check_response(
            &json!({"id": 1, "ok": true, "data": {"certified": false}})
        ));
        assert!(!certified_from_check_response(
            &json!({"id": 1, "ok": false, "data": {"certified": true}})
        ));
        assert!(!certified_from_check_response(&json!({"ok": true})));
    }

    #[tokio::test]
    async fn reporter_connects_and_reconnects_after_server_drop() {
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
        use tokio::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        let online = Arc::new(AtomicU64::new(3));
        let handle = spawn_online_reporter(
            addr,
            "z0".into(),
            online.clone(),
            Duration::from_millis(50),
            Duration::from_millis(50),
        );

        // 第一轮连接：收到首帧上报后主动断开
        let (stream, _) = listener.accept().await.unwrap();
        let (rd, mut wr) = stream.into_split();
        let mut lines = BufReader::new(rd).lines();
        let line = tokio::time::timeout(Duration::from_secs(2), lines.next_line())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        let v: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(v["op"], "online_count");
        assert_eq!(v["server"], "z0");
        assert_eq!(v["count"], 3);
        wr.write_all(b"{\"id\":1,\"ok\":true,\"data\":{}}\n")
            .await
            .unwrap();
        drop(lines);
        drop(wr);

        // 第二轮连接：验证重连恢复（模拟 LoginSrv 重启）
        online.store(7, Ordering::Relaxed);
        let (stream2, _) = tokio::time::timeout(Duration::from_secs(3), listener.accept())
            .await
            .unwrap()
            .unwrap();
        let (rd2, mut wr2) = stream2.into_split();
        let mut lines2 = BufReader::new(rd2).lines();
        let line2 = tokio::time::timeout(Duration::from_secs(2), lines2.next_line())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        let v2: Value = serde_json::from_str(&line2).unwrap();
        assert_eq!(v2["count"], 7);
        wr2.write_all(b"{\"id\":1,\"ok\":true,\"data\":{}}\n")
            .await
            .unwrap();
        handle.abort();
    }
}
