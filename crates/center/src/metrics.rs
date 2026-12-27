//! 健康上报与 Prometheus 文本指标（P3-T05；F1.2/F1.9）。
//!
//!  exposition 格式（Prometheus text 0.0.4）：纯文本、跨平台、无额外依赖；
//! admin-api /metrics 路由直接返回本函数输出（P3-T06 接线）。

use crate::supervisor::ServiceStatus;

/// 生成 Prometheus 文本指标：每服务 up/restarts/pid 三族。
pub fn prometheus_exposition(services: &[ServiceStatus]) -> String {
    let mut out = String::new();
    out.push_str("# HELP openm2_service_up Service health (1=healthy, 0=down).\n");
    out.push_str("# TYPE openm2_service_up gauge\n");
    for s in services {
        out.push_str(&format!(
            "openm2_service_up{{service=\"{}\"}} {}\n",
            escape_label(&s.name),
            u8::from(s.healthy)
        ));
    }
    out.push_str("# HELP openm2_service_restarts Total restart count.\n");
    out.push_str("# TYPE openm2_service_restarts counter\n");
    for s in services {
        out.push_str(&format!(
            "openm2_service_restarts{{service=\"{}\"}} {}\n",
            escape_label(&s.name),
            s.restarts
        ));
    }
    out.push_str("# HELP openm2_service_pid Current PID (0=not running).\n");
    out.push_str("# TYPE openm2_service_pid gauge\n");
    for s in services {
        out.push_str(&format!(
            "openm2_service_pid{{service=\"{}\"}} {}\n",
            escape_label(&s.name),
            s.pid.unwrap_or(0)
        ));
    }
    out.push_str("# HELP openm2_service_queue_backlog Pending queue backlog for the service.\n");
    out.push_str("# TYPE openm2_service_queue_backlog gauge\n");
    for s in services {
        out.push_str(&format!(
            "openm2_service_queue_backlog{{service=\"{}\"}} {}\n",
            escape_label(&s.name),
            s.queue_backlog
        ));
    }
    out
}

/// Prometheus label 值转义（\\、\"、\n）。
fn escape_label(v: &str) -> String {
    v.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
}

/// 健康汇总（UI/admin-api JSON 用）。
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
pub struct HealthReport {
    pub total: usize,
    pub healthy: usize,
    pub services: Vec<ServiceStatus>,
}

impl HealthReport {
    pub fn from_services(services: Vec<ServiceStatus>) -> Self {
        let total = services.len();
        let healthy = services.iter().filter(|s| s.healthy).count();
        Self {
            total,
            healthy,
            services,
        }
    }

    pub fn all_healthy(&self) -> bool {
        self.total > 0 && self.healthy == self.total
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status(name: &str, pid: Option<u32>, restarts: u64, healthy: bool) -> ServiceStatus {
        ServiceStatus {
            name: name.into(),
            pid,
            restarts,
            healthy,
            queue_backlog: 0,
        }
    }

    #[test]
    fn exposition_format_and_values() {
        let text = prometheus_exposition(&[
            status("gate", Some(42), 3, true),
            status("m2", None, 0, false),
        ]);
        assert!(text.contains("# TYPE openm2_service_up gauge\n"));
        assert!(text.contains("openm2_service_up{service=\"gate\"} 1\n"));
        assert!(text.contains("openm2_service_up{service=\"m2\"} 0\n"));
        assert!(text.contains("openm2_service_restarts{service=\"gate\"} 3\n"));
        assert!(text.contains("openm2_service_pid{service=\"gate\"} 42\n"));
        assert!(text.contains("openm2_service_pid{service=\"m2\"} 0\n"));
        assert!(text.contains("openm2_service_queue_backlog{service=\"gate\"} 0\n"));
        // 每行合法：name{label} value
        for line in text.lines().filter(|l| !l.starts_with('#')) {
            assert!(
                line.contains('{') && line.contains("} "),
                "bad line: {line}"
            );
        }
    }

    #[test]
    fn label_escaping() {
        let text = prometheus_exposition(&[status("a\"b\\c", Some(1), 0, true)]);
        assert!(text.contains("service=\"a\\\"b\\\\c\"")); // portability:allow 转义测试字面量，非路径
    }

    #[test]
    fn health_report_aggregation() {
        let r = HealthReport::from_services(vec![
            status("a", Some(1), 0, true),
            status("b", None, 2, false),
        ]);
        assert_eq!(r.total, 2);
        assert_eq!(r.healthy, 1);
        assert!(!r.all_healthy());
        assert!(HealthReport::from_services(vec![status("a", Some(1), 0, true)]).all_healthy());
        assert!(!HealthReport::from_services(vec![]).all_healthy());
        // JSON roundtrip（admin-api 契约）
        let back: HealthReport = serde_json::from_str(&serde_json::to_string(&r).unwrap()).unwrap();
        assert_eq!(back, r);
    }
}
