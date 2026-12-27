//! 远程账号管理兼容层（P3-T08，F2.16）。
//!
//! 规格：docs/protocol/remote-admin.md（等价协议 v0）。
//! 原版控制端口（ServerSocketControl，默认 3000）的 wire 字节格式未确证，
//! 本模块按已确证的 SqliteAccountDB 操作语义实现等价文本行协议；
//! 原工具实连验收延后（规格 §4）。
//!
//! 协议：TCP 行协议（`\n` 结尾），命令大小写不敏感；
//! 配置 token 时首行必须 `AUTH <token>`；GET/LIST 不回传哈希与密保。

use openm2_db::{AccountStore, DbError, NewAccount};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;

/// 单行命令处理（纯逻辑，便于测试）。`authed` 由连接状态机维护。
/// 返回 (应答文本不含换行, 新 authed 状态)。
pub async fn handle_line(
    store: &AccountStore,
    token: Option<&str>,
    authed: bool,
    line: &str,
) -> (String, bool) {
    let mut it = line.split_whitespace();
    let cmd = it.next().unwrap_or("").to_ascii_uppercase();
    let args: Vec<&str> = it.collect();

    // AUTH 永远可尝试（幂等）。
    if cmd == "AUTH" {
        return match (token, args.first()) {
            (Some(t), Some(given)) if crate::constant_time_eq(given.as_bytes(), t.as_bytes()) => {
                ("+OK".into(), true)
            }
            (None, _) => ("+OK".into(), true), // 未配置 token：视为已鉴权
            _ => ("-ERR auth".into(), false),
        };
    }
    if token.is_some() && !authed {
        return ("-ERR auth".into(), false);
    }

    let reply = match cmd.as_str() {
        "" => return (String::new(), authed), // 空行忽略
        "GET" => match args.first() {
            Some(name) => match store.get_by_name(name).await {
                Ok(a) => format!(
                    "+OK {} {} {} {} {} {}",
                    a.name,
                    a.ban_until,
                    a.error_count,
                    a.reg_time,
                    a.last_login_ip,
                    a.last_login_time
                ),
                Err(DbError::NotFound(_)) => "-ERR notfound".into(),
                Err(_) => "-ERR internal".into(),
            },
            None => "-ERR invalid".into(),
        },
        "ADD" => match (args.first(), args.get(1)) {
            (Some(name), Some(pw)) if args.len() == 2 => {
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs() as i64)
                    .unwrap_or(0);
                match store
                    .create(NewAccount {
                        name,
                        password: pw,
                        quiz1: "",
                        answer1: "",
                        quiz2: "",
                        answer2: "",
                        reg_ip: "legacy",
                        reg_time: now,
                    })
                    .await
                {
                    Ok(_) => "+OK".into(),
                    Err(DbError::AlreadyExists(_)) => "-ERR exists".into(),
                    Err(_) => "-ERR internal".into(),
                }
            }
            _ => "-ERR invalid".into(),
        },
        "DEL" => match args.first() {
            Some(name) if args.len() == 1 => match store.delete(name).await {
                Ok(()) => "+OK".into(),
                Err(DbError::NotFound(_)) => "-ERR notfound".into(),
                Err(_) => "-ERR internal".into(),
            },
            _ => "-ERR invalid".into(),
        },
        "CHG" => match (args.first(), args.get(1)) {
            (Some(name), Some(pw)) if args.len() == 2 => {
                match store.change_password(name, pw).await {
                    Ok(()) => "+OK".into(),
                    Err(DbError::NotFound(_)) => "-ERR notfound".into(),
                    Err(_) => "-ERR internal".into(),
                }
            }
            _ => "-ERR invalid".into(),
        },
        "LOCK" => match (args.first(), args.get(1)) {
            (Some(name), Some(until)) if args.len() == 2 => match until.parse::<i64>() {
                Ok(ts) => match store.set_ban(name, ts).await {
                    Ok(()) => "+OK".into(),
                    Err(DbError::NotFound(_)) => "-ERR notfound".into(),
                    Err(_) => "-ERR internal".into(),
                },
                Err(_) => "-ERR invalid".into(),
            },
            _ => "-ERR invalid".into(),
        },
        "UNLOCK" => match args.first() {
            Some(name) if args.len() == 1 => {
                // enabled_Account(Disable=0) + unlock_Account（清错误计数）。
                match store.set_ban(name, 0).await {
                    Ok(()) => match store.unlock(name).await {
                        Ok(()) => "+OK".into(),
                        Err(_) => "-ERR internal".into(),
                    },
                    Err(DbError::NotFound(_)) => "-ERR notfound".into(),
                    Err(_) => "-ERR internal".into(),
                }
            }
            _ => "-ERR invalid".into(),
        },
        "LIST" => match store.list_brief().await {
            Ok(rows) => {
                let mut out = format!("+OK {}\n", rows.len());
                for (name, ban) in rows {
                    out.push_str(&format!("{name} {ban}\n"));
                }
                out.push_str("+END");
                out
            }
            Err(_) => "-ERR internal".into(),
        },
        "COUNT" => match store.count().await {
            Ok(n) => format!("+OK {n}"),
            Err(_) => "-ERR internal".into(),
        },
        _ => "-ERR unknown".into(),
    };
    (reply, authed)
}

/// 在既有监听器上服务兼容协议（main 与测试共用）。
/// 每连接独立鉴权状态；单行上限 4 KiB（防滥用）。
pub async fn serve_legacy(listener: TcpListener, store: AccountStore, token: Option<String>) {
    loop {
        let Ok((stream, _peer)) = listener.accept().await else {
            continue;
        };
        let store = store.clone();
        let token = token.clone();
        tokio::spawn(async move {
            let (rd, mut wr) = stream.into_split();
            let mut lines = BufReader::new(rd).lines();
            let mut authed = token.is_none();
            while let Ok(Some(line)) = lines.next_line().await {
                if line.len() > 4096 {
                    let _ = wr.write_all(b"-ERR toolong\n").await;
                    break;
                }
                let (reply, new_authed) =
                    handle_line(&store, token.as_deref(), authed, &line).await;
                authed = new_authed;
                if reply.is_empty() {
                    continue;
                }
                if wr.write_all(reply.as_bytes()).await.is_err() {
                    break;
                }
                if wr.write_all(b"\n").await.is_err() {
                    break;
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::AsyncWriteExt;
    use tokio::net::TcpStream;

    async fn store_with_alice() -> AccountStore {
        let s = AccountStore::open_memory().await.unwrap();
        s.create(NewAccount {
            name: "alice",
            password: "pw-123456",
            quiz1: "",
            answer1: "",
            quiz2: "",
            answer2: "",
            reg_ip: "127.0.0.1",
            reg_time: 1000,
        })
        .await
        .unwrap();
        s
    }

    async fn cmd(s: &AccountStore, line: &str) -> String {
        handle_line(s, None, true, line).await.0
    }

    /// 全命令语义等价（remote-admin.md §3 表逐行）。
    #[tokio::test]
    async fn command_semantics() {
        let s = store_with_alice().await;
        // GET：脱敏字段序
        let r = cmd(&s, "get alice").await;
        assert!(r.starts_with("+OK alice 0 0 1000 "), "got {r}");
        assert!(!r.contains("$argon2"));
        assert_eq!(cmd(&s, "GET nobody").await, "-ERR notfound");
        // ADD / 重复 / 参数缺失
        assert_eq!(cmd(&s, "ADD bob pw-abcdef").await, "+OK");
        assert_eq!(cmd(&s, "ADD bob pw-abcdef").await, "-ERR exists");
        assert_eq!(cmd(&s, "ADD onlyname").await, "-ERR invalid");
        // CHG：改密后可验证
        assert_eq!(cmd(&s, "CHG bob pw-fedcba").await, "+OK");
        assert!(s.verify_password("bob", "pw-fedcba").await.unwrap());
        assert_eq!(cmd(&s, "CHG nobody pw-abcdef").await, "-ERR notfound");
        // LOCK / UNLOCK
        assert_eq!(cmd(&s, "LOCK alice 9999").await, "+OK");
        assert_eq!(s.get_by_name("alice").await.unwrap().ban_until, 9999);
        assert_eq!(cmd(&s, "LOCK alice notanum").await, "-ERR invalid");
        assert_eq!(cmd(&s, "UNLOCK alice").await, "+OK");
        let a = s.get_by_name("alice").await.unwrap();
        assert_eq!(a.ban_until, 0);
        assert_eq!(a.error_count, 0);
        // LIST / COUNT
        assert_eq!(cmd(&s, "COUNT").await, "+OK 2");
        let list = cmd(&s, "LIST").await;
        assert!(list.starts_with("+OK 2\n"));
        assert!(list.contains("alice 0\n"));
        assert!(list.contains("bob 0\n"));
        assert!(list.ends_with("+END"));
        // DEL / unknown / 空行
        assert_eq!(cmd(&s, "DEL bob").await, "+OK");
        assert_eq!(cmd(&s, "DEL bob").await, "-ERR notfound");
        assert_eq!(cmd(&s, "COUNT").await, "+OK 1");
        assert_eq!(cmd(&s, "FROB").await, "-ERR unknown");
        assert_eq!(cmd(&s, "   ").await, "");
    }

    /// 鉴权状态机：token 配置时未 AUTH 一律拒绝；错 token 拒绝；对 token 放行。
    #[tokio::test]
    async fn auth_state_machine() {
        let s = store_with_alice().await;
        let tok = Some("secret-token");
        let (r, authed) = handle_line(&s, tok, false, "GET alice").await;
        assert_eq!(r, "-ERR auth");
        assert!(!authed);
        let (r, authed) = handle_line(&s, tok, false, "AUTH wrong").await;
        assert_eq!(r, "-ERR auth");
        assert!(!authed);
        let (r, authed) = handle_line(&s, tok, false, "AUTH secret-token").await;
        assert_eq!(r, "+OK");
        assert!(authed);
        let (r, _) = handle_line(&s, tok, true, "COUNT").await;
        assert_eq!(r, "+OK 1");
    }

    /// TCP 端到端：真实监听器 + 行协议往返（含多行 LIST 与鉴权）。
    #[tokio::test]
    async fn tcp_roundtrip() {
        let s = store_with_alice().await;
        let lis = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = lis.local_addr().unwrap();
        tokio::spawn(serve_legacy(lis, s, Some("t0ken".into())));

        let c = TcpStream::connect(addr).await.unwrap();
        let (rd, mut wr) = c.into_split();
        let mut lines = tokio::io::BufReader::new(rd);
        // 未鉴权 → 拒绝
        wr.write_all(b"COUNT\n").await.unwrap();
        let mut first = String::new();
        tokio::io::AsyncBufReadExt::read_line(&mut lines, &mut first)
            .await
            .unwrap();
        assert_eq!(first, "-ERR auth\n");
        // 鉴权 → COUNT → LIST 多行
        wr.write_all(b"AUTH t0ken\nCOUNT\nLIST\n").await.unwrap();
        let mut acc = String::new();
        loop {
            let mut line = String::new();
            tokio::io::AsyncBufReadExt::read_line(&mut lines, &mut line)
                .await
                .unwrap();
            acc.push_str(&line);
            if line.trim_end() == "+END" {
                break;
            }
        }
        let text = acc;
        assert!(
            text.starts_with("+OK\n+OK 1\n+OK 1\nalice 0\n+END\n"),
            "got {text}"
        );
    }
}
