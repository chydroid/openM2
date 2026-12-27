//! openm2-admin-api：管理 HTTP API（P1-T11，F12；供 UI 与远程工具）。
//!
//! 端点：GET /healthz、GET /api/accounts/{name}（脱敏视图）、GET /openapi.json、
//! GET /metrics（Prometheus 文本，P3-T06）、GET /api/logs（多条件查询，P3-T06）。
//! 鉴权：可选 Bearer token（--token）；未配置则仅限本机使用（main 默认 bind 127.0.0.1）。
//! 脱敏：不暴露 pass_hash/l2_password/密保答案（净室与安全基线）。
//! WebSocket 推送 P2 再加（依赖方向 §3.3：db <- admin-api <- ui）。

pub mod legacy;

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use openm2_db::{AccountStore, DbError};
use serde::Serialize;
use std::sync::Arc;

/// API 共享状态。
#[derive(Clone)]
pub struct ApiState {
    pub store: AccountStore,
    /// Some(token) 时要求 Authorization: Bearer <token>。
    pub token: Option<String>,
    /// 日志库（P3-T06；None 时 /api/logs 返 503）。
    pub logs: Option<openm2_log::LogStore>,
    /// 服务状态快照（P3-T06；/metrics 数据源，center 巡检刷新）。
    pub services: Vec<openm2_center::ServiceStatus>,
}

/// 账号脱敏视图（契约 schema：AccountView；键集由契约测试锁定）。
#[derive(Debug, Serialize)]
pub struct AccountView {
    pub id: u64,
    pub name: String,
    pub ban_until: i64,
    pub must_change_pw: bool,
    pub has_l2_password: bool,
    pub quiz1: String,
    pub quiz2: String,
    pub reg_ip: String,
    pub reg_time: i64,
    pub last_login_ip: String,
    pub last_login_time: i64,
    pub error_count: i64,
}

impl From<openm2_db::Account> for AccountView {
    fn from(a: openm2_db::Account) -> Self {
        Self {
            id: a.id.0,
            name: a.name,
            ban_until: a.ban_until,
            must_change_pw: a.must_change_pw,
            has_l2_password: !a.l2_password.is_empty(),
            quiz1: a.quiz1,
            quiz2: a.quiz2,
            reg_ip: a.reg_ip,
            reg_time: a.reg_time,
            last_login_ip: a.last_login_ip,
            last_login_time: a.last_login_time,
            error_count: a.error_count,
        }
    }
}

/// 错误响应体（契约 schema：Error）。
#[derive(Debug, Serialize)]
pub struct ErrorBody {
    pub error: String,
}

fn err(status: StatusCode, msg: impl Into<String>) -> Response {
    (status, Json(ErrorBody { error: msg.into() })).into_response()
}

/// 构建路由（契约测试与 main 共用）。
pub fn router(state: ApiState) -> Router {
    let shared = Arc::new(state);
    Router::new()
        .route("/healthz", get(healthz))
        .route("/openapi.json", get(openapi))
        .route("/api/accounts/{name}", get(get_account))
        .route("/metrics", get(metrics))
        .route("/api/logs", get(get_logs))
        .with_state(shared)
}

/// Prometheus 文本指标（F1.9；center::metrics exposition）。
async fn metrics(State(state): State<Arc<ApiState>>) -> Response {
    (
        [(
            axum::http::header::CONTENT_TYPE,
            "text/plain; version=0.0.4",
        )],
        openm2_center::prometheus_exposition(&state.services),
    )
        .into_response()
}

/// /api/logs 查询参数（键名对齐 LogQuery；缺省=不限）。
#[derive(Debug, serde::Deserialize)]
pub struct LogsParams {
    pub category: Option<String>,
    pub account: Option<String>,
    pub char: Option<String>,
    pub map: Option<String>,
    pub from: Option<i64>,
    pub to: Option<i64>,
    pub limit: Option<u32>,
}

/// 日志多条件查询（F8.3 经 HTTP；契约同 LogStore::query）。
async fn get_logs(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Query(p): Query<LogsParams>,
) -> Response {
    if !authorized(&state, &headers) {
        return err(StatusCode::UNAUTHORIZED, "invalid bearer token");
    }
    let Some(logs) = &state.logs else {
        return err(StatusCode::SERVICE_UNAVAILABLE, "log store not configured");
    };
    let q = openm2_log::LogQuery {
        category: p.category,
        account: p.account,
        char: p.char,
        map: p.map,
        from_ts: p.from,
        to_ts: p.to,
        limit: p.limit,
    };
    match logs.query(&q).await {
        Ok(recs) => Json(recs).into_response(),
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn healthz() -> impl IntoResponse {
    Json(serde_json::json!({"status": "ok"}))
}

async fn openapi() -> impl IntoResponse {
    // 内嵌 OpenAPI 3.0 文档（单一来源；契约测试校验键集一致）。
    Json(openapi_doc())
}

/// OpenAPI 文档（serde_json 值；paths 与 schemas 与实现同步由契约测试保证）。
pub fn openapi_doc() -> serde_json::Value {
    serde_json::json!({
        "openapi": "3.0.3",
        "info": {"title": "OpenM2 Admin API", "version": "0.0.1"},
        "paths": {
            "/healthz": {"get": {"operationId": "healthz", "responses": {"200": {"description": "liveness"}}}},
            "/openapi.json": {"get": {"operationId": "openapi", "responses": {"200": {"description": "this document"}}}},
            "/metrics": {"get": {"operationId": "metrics", "responses": {"200": {"description": "Prometheus text exposition (0.0.4)"}}}},
            "/api/logs": {"get": {
                "operationId": "queryLogs",
                "parameters": [
                    {"name": "category", "in": "query", "required": false, "schema": {"type": "string"}},
                    {"name": "account", "in": "query", "required": false, "schema": {"type": "string"}},
                    {"name": "char", "in": "query", "required": false, "schema": {"type": "string"}},
                    {"name": "map", "in": "query", "required": false, "schema": {"type": "string"}},
                    {"name": "from", "in": "query", "required": false, "schema": {"type": "integer"}},
                    {"name": "to", "in": "query", "required": false, "schema": {"type": "integer"}},
                    {"name": "limit", "in": "query", "required": false, "schema": {"type": "integer"}}
                ],
                "responses": {
                    "200": {"description": "log records (LogRecord schema, ts asc)"},
                    "401": {"description": "missing/invalid bearer token"},
                    "503": {"description": "log store not configured", "content": {"application/json": {"schema": {"$ref": "#/components/schemas/Error"}}}}
                }
            }},
            "/api/accounts/{name}": {"get": {
                "operationId": "getAccount",
                "parameters": [{"name": "name", "in": "path", "required": true, "schema": {"type": "string"}}],
                "responses": {
                    "200": {"description": "account view", "content": {"application/json": {"schema": {"$ref": "#/components/schemas/AccountView"}}}},
                    "401": {"description": "missing/invalid bearer token"},
                    "404": {"description": "account not found", "content": {"application/json": {"schema": {"$ref": "#/components/schemas/Error"}}}}
                }
            }}
        },
        "components": {
            "securitySchemes": {"bearer": {"type": "http", "scheme": "bearer"}},
            "schemas": {
                "AccountView": {
                    "type": "object",
                    "required": ["id","name","ban_until","must_change_pw","has_l2_password","quiz1","quiz2","reg_ip","reg_time","last_login_ip","last_login_time","error_count"],
                    "properties": {
                        "id": {"type": "integer"},
                        "name": {"type": "string"},
                        "ban_until": {"type": "integer"},
                        "must_change_pw": {"type": "boolean"},
                        "has_l2_password": {"type": "boolean"},
                        "quiz1": {"type": "string"},
                        "quiz2": {"type": "string"},
                        "reg_ip": {"type": "string"},
                        "reg_time": {"type": "integer"},
                        "last_login_ip": {"type": "string"},
                        "last_login_time": {"type": "integer"},
                        "error_count": {"type": "integer"}
                    }
                },
                "Error": {
                    "type": "object",
                    "required": ["error"],
                    "properties": {"error": {"type": "string"}}
                }
            }
        }
    })
}

fn authorized(state: &ApiState, headers: &HeaderMap) -> bool {
    match &state.token {
        None => true,
        Some(t) => headers
            .get(axum::http::header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .is_some_and(|v| constant_time_eq(v.as_bytes(), t.as_bytes())),
    }
}

/// 常量时间字符串比较（P7-T04：避免 Bearer/AUTH token 时序侧信道）。
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    use subtle::ConstantTimeEq;
    a.len().ct_eq(&b.len()).unwrap_u8() == 1 && bool::from(a.ct_eq(b))
}

async fn get_account(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Path(name): Path<String>,
) -> Response {
    if !authorized(&state, &headers) {
        return err(StatusCode::UNAUTHORIZED, "invalid bearer token");
    }
    match state.store.get_by_name(&name).await {
        Ok(acc) => Json(AccountView::from(acc)).into_response(),
        Err(DbError::NotFound(_)) => {
            err(StatusCode::NOT_FOUND, format!("account not found: {name}"))
        }
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::Request;
    use http_body_util::BodyExt;
    use openm2_db::NewAccount;
    use tower::ServiceExt;

    async fn test_state(token: Option<&str>) -> ApiState {
        let store = AccountStore::open_memory().await.unwrap();
        store
            .create(NewAccount {
                name: "alice",
                password: "pw-123456",
                quiz1: "q1",
                answer1: "a1",
                quiz2: "q2",
                answer2: "a2",
                reg_ip: "127.0.0.1",
                reg_time: 1000,
            })
            .await
            .unwrap();
        ApiState {
            store,
            token: token.map(|s| s.to_string()),
            logs: None,
            services: Vec::new(),
        }
    }

    async fn test_state_with_logs() -> ApiState {
        let mut s = test_state(None).await;
        let logs = openm2_log::LogStore::open_memory().await.unwrap();
        for (ts, cat) in [(100, "login"), (200, "chat"), (300, "trade")] {
            logs.insert(&openm2_log::LogRecord {
                ts,
                category: cat.into(),
                level: "info".into(),
                account: "alice".into(),
                char: "Hero".into(),
                map: "0".into(),
                conn_id: 1,
                message: format!("{cat} event"),
                extra: serde_json::json!({}),
            })
            .await
            .unwrap();
        }
        s.logs = Some(logs);
        s.services = vec![openm2_center::ServiceStatus {
            name: "gate".into(),
            pid: Some(42),
            restarts: 1,
            healthy: true,
        }];
        s
    }

    async fn send(app: Router, req: Request<Body>) -> (StatusCode, serde_json::Value) {
        let resp = app.oneshot(req).await.unwrap();
        let status = resp.status();
        let bytes = resp.into_body().collect().await.unwrap().to_bytes();
        let json = if bytes.is_empty() {
            serde_json::Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap()
        };
        (status, json)
    }

    #[tokio::test]
    async fn healthz_ok() {
        let app = router(test_state(None).await);
        let (status, body) = send(app, Request::get("/healthz").body(Body::empty()).unwrap()).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["status"], "ok");
    }

    #[tokio::test]
    async fn account_view_sanitized() {
        let app = router(test_state(None).await);
        let (status, body) = send(
            app,
            Request::get("/api/accounts/alice")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["name"], "alice");
        assert_eq!(body["reg_time"], 1000);
        // 脱敏：不得出现哈希/密保答案/原始 l2 字段
        let text = body.to_string();
        assert!(!text.contains("pass_hash"));
        assert!(!text.contains("\"l2_password\":"));
        assert!(!text.contains("answer1"));
        assert!(!text.contains("\"a1\""));
        assert!(!text.contains("$argon2"));
        assert_eq!(body["has_l2_password"], false);
    }

    #[tokio::test]
    async fn account_not_found_404() {
        let app = router(test_state(None).await);
        let (status, body) = send(
            app,
            Request::get("/api/accounts/nobody")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert!(body["error"].as_str().unwrap().contains("nobody"));
    }

    #[tokio::test]
    async fn bearer_auth_enforced() {
        let state = test_state(Some("secret-token")).await;
        // 无 token → 401
        let (status, _) = send(
            router(state.clone()),
            Request::get("/api/accounts/alice")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        // 错 token → 401
        let (status, _) = send(
            router(state.clone()),
            Request::get("/api/accounts/alice")
                .header("authorization", "Bearer wrong")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        // 对 token → 200
        let (status, body) = send(
            router(state),
            Request::get("/api/accounts/alice")
                .header("authorization", "Bearer secret-token")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["name"], "alice");
    }

    /// P3-T06：/metrics 返回 Prometheus 文本（含服务状态）。
    #[tokio::test]
    async fn metrics_prometheus_text() {
        let app = router(test_state_with_logs().await);
        let resp = app
            .oneshot(Request::get("/metrics").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let ct = resp
            .headers()
            .get("content-type")
            .unwrap()
            .to_str()
            .unwrap()
            .to_string();
        assert!(ct.starts_with("text/plain"));
        let bytes = resp.into_body().collect().await.unwrap().to_bytes();
        let text = String::from_utf8(bytes.to_vec()).unwrap();
        assert!(text.contains("openm2_service_up{service=\"gate\"} 1"));
        assert!(text.contains("openm2_service_restarts{service=\"gate\"} 1"));
        assert!(text.contains("openm2_service_pid{service=\"gate\"} 42"));
    }

    /// P3-T06：/api/logs 多条件查询契约（AND/时间区间/limit）+ 503/401。
    #[tokio::test]
    async fn logs_query_contract() {
        let state = test_state_with_logs().await;
        // 全量：ts 升序 3 条
        let (status, body) = send(
            router(state.clone()),
            Request::get("/api/logs").body(Body::empty()).unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let arr = body.as_array().unwrap();
        assert_eq!(arr.len(), 3);
        assert_eq!(arr[0]["ts"], 100);
        assert_eq!(arr[2]["category"], "trade");
        // 条件过滤：category=chat AND account=alice
        let (_, body) = send(
            router(state.clone()),
            Request::get("/api/logs?category=chat&account=alice")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(body.as_array().unwrap().len(), 1);
        assert_eq!(body[0]["ts"], 200);
        // 时间区间闭开 [200,300) + limit
        let (_, body) = send(
            router(state.clone()),
            Request::get("/api/logs?from=200&to=300&limit=1")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(body.as_array().unwrap().len(), 1);
        assert_eq!(body[0]["ts"], 200);
        // 未配置日志库 → 503
        let (status, body) = send(
            router(test_state(None).await),
            Request::get("/api/logs").body(Body::empty()).unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert!(body["error"].as_str().unwrap().contains("log store"));
        // 鉴权：带 token 的 state 无凭证 → 401
        let mut authed = state;
        authed.token = Some("secret-token".into());
        let (status, _) = send(
            router(authed),
            Request::get("/api/logs").body(Body::empty()).unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }

    /// 契约测试：/openapi.json 可解析、paths 覆盖实现路由、
    /// AccountView schema 键集 == 实际响应键集（防文档漂移）。
    #[tokio::test]
    async fn openapi_contract_matches_response() {
        let app = router(test_state(None).await);
        let (status, doc) = send(
            app.clone(),
            Request::get("/openapi.json").body(Body::empty()).unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(doc["openapi"], "3.0.3");
        for p in [
            "/healthz",
            "/openapi.json",
            "/api/accounts/{name}",
            "/metrics",
            "/api/logs",
        ] {
            assert!(doc["paths"].get(p).is_some(), "missing path {p}");
        }
        let schema_keys: std::collections::BTreeSet<String> =
            doc["components"]["schemas"]["AccountView"]["properties"]
                .as_object()
                .unwrap()
                .keys()
                .cloned()
                .collect();
        let required: std::collections::BTreeSet<String> =
            doc["components"]["schemas"]["AccountView"]["required"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_str().unwrap().to_string())
                .collect();
        assert_eq!(schema_keys, required);
        let (_, body) = send(
            app,
            Request::get("/api/accounts/alice")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        let resp_keys: std::collections::BTreeSet<String> =
            body.as_object().unwrap().keys().cloned().collect();
        assert_eq!(resp_keys, schema_keys, "AccountView schema drift");
        // 404 响应也符合 Error schema
        let err_schema_keys: std::collections::BTreeSet<String> =
            doc["components"]["schemas"]["Error"]["properties"]
                .as_object()
                .unwrap()
                .keys()
                .cloned()
                .collect();
        let (_, err_body) = send(
            router(test_state(None).await),
            Request::get("/api/accounts/nobody")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        let err_keys: std::collections::BTreeSet<String> =
            err_body.as_object().unwrap().keys().cloned().collect();
        assert_eq!(err_keys, err_schema_keys);
    }
}
