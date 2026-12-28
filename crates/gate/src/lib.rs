//! openm2-gate：三合一网关（P1-T06 交付 login 模式，F3）。
//!
//! local 后端：内嵌 LoginService（bot/新客户端直连）；
//! forward 后端：gateway_wrap 转发上游 LoginSrv（LFM2 兼容链路）。
//! sel/run 模式（P2-T03）：ForwardGate + 反外挂基线（guard，selgate.md §4）。

pub mod backend;
pub mod config;
pub mod forward;
pub mod guard;
pub mod lfm2_bridge;
pub mod login;

pub use backend::{BackendPool, PoolStats};
pub use config::GateConfig;
pub use forward::ForwardGate;
pub use guard::{IpBlocklist, NewIdRateLimiter};
pub use login::LoginGate;
