//! openm2-tools：运维工具 CLI（F12）。P1-T10 交付 import-ini。

pub mod import_ini;

pub use import_ini::{import_bytes, import_ini, parse_ini, ImportReport, IniKind};
