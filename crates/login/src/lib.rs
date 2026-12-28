//! openm2-login：账号认证服务（P1-T05，F2；login.md v0）。
//!
//! config：Logsrv.ini 开关映射；policy：注册校验（负值码）；
//! service：注册/登录/改密/找回/二级密码编排（限频+错误计数）。
//! 网络接入（proto 帧 ↔ service）由 gate P1-T06 / center P1-T08 接线。

pub mod addiction;
pub mod certification;
pub mod config;
pub mod error;
pub mod ids;
pub mod policy;
pub mod server;
pub mod service;

pub use addiction::{AddictionState, classify as addiction_classify};
pub use certification::{CertError, CertTransport, Certifier, MockTransport};
pub use config::LoginConfig;
pub use error::LoginError;
pub use ids::{IdsClient, IdsServer, IdsService};
pub use policy::Registration;
pub use server::{LoginServer, LoginServerConfig, LoginServerHandle};
pub use service::{LoginOk, LoginService};
