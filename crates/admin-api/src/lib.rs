//! openm2-admin-api：管理 API 骨架。P1-T11 实现 axum 路由 + OpenAPI 契约。

/// API 版本前缀（OpenAPI 契约根路径）。
pub const API_PREFIX: &str = "/api/v1";

/// 拼接端点路径（用 `/` 拼接，跨平台纪律 §2.5：URL 路径与 OS 无关）。
pub fn endpoint(resource: &str) -> String {
    format!("{API_PREFIX}/{resource}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoint_builds_versioned_path() {
        assert_eq!(endpoint("accounts"), "/api/v1/accounts");
        assert_eq!(endpoint("logs/query"), "/api/v1/logs/query");
    }
}
