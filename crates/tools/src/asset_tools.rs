//! WZL/PAK 查看转换（P6-T07 实现，C-T04 迁至 openm2-assets 共用）。
//!
//! 规格 docs/protocol/asset-tools.md；实现与测试在 `openm2_assets::container`，
//! 本模块保留旧路径 re-export（tools CLI 与既有引用不变）。
//! 净室：原版容器加密禁止解密；openwzl/openpak 为自定开放格式，不含版权素材。

pub use openm2_assets::container::{
    pak_optimize, parse_pak_txt, to_png, ContainerError as AssetError, Image, Pak, PakEntry,
    PakFile, Wzl,
};
