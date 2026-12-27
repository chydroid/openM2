//! openm2-assets：净室资源格式 + 开源示例素材包（C-T03/C-T04，client 与 tools 共用）。
//!
//! 素材策略（ADR 0005）：仓库只含自制/CC0 素材；版权 WZL/PAK 由用户自备、
//! 本地导入，不入库不分发。sample-v0 全部像素由生成脚本确定性产出（CC0-1.0）。

pub mod container;

use std::collections::BTreeMap;
use std::path::Path;

use serde::Deserialize;

pub use container::{
    ContainerError, Image, Pak, PakEntry, PakFile, Wzl, pak_optimize, parse_pak_txt, to_png,
};

/// 资源文件名大小写规范化（§2.5：Linux/macOS 大小写敏感，统一小写索引）。
pub fn normalize_asset_name(name: &str) -> String {
    name.to_ascii_lowercase()
}

#[derive(Debug, thiserror::Error)]
pub enum AssetError {
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("manifest json: {0}")]
    Json(#[from] serde_json::Error),
    #[error("entry {name}: pixel size {actual} != width*height*4 = {expected}")]
    SizeMismatch {
        name: String,
        actual: usize,
        expected: usize,
    },
    #[error("license {0} not allowed in repo (only CC0-1.0 / self-made)")]
    License(String),
    #[error("duplicate entry name: {0}")]
    Duplicate(String),
    #[error("container: {0}")]
    Container(#[from] container::ContainerError),
}

/// 示例包清单（assets/sample-v0/manifest.json 同构）。
#[derive(Debug, Clone, Deserialize)]
pub struct SampleManifest {
    pub name: String,
    pub version: u32,
    pub license: String,
    pub tile_size: u32,
    pub entries: Vec<SampleEntry>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SampleEntry {
    pub name: String,
    pub file: String,
    pub width: u32,
    pub height: u32,
}

/// 一张 RGBA8 精灵/图块（行主序，无压缩）。
#[derive(Debug, Clone)]
pub struct Sprite {
    pub name: String,
    pub width: u32,
    pub height: u32,
    /// 绘制偏移（openwzl 记录 px/py；示例包恒 0）。
    pub px: i16,
    pub py: i16,
    pub pixels: Vec<u8>,
}

impl Sprite {
    /// (x,y) 像素 RGBA；越界返回全透明。
    pub fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        if x >= self.width || y >= self.height {
            return [0, 0, 0, 0];
        }
        let i = ((y * self.width + x) * 4) as usize;
        [
            self.pixels[i],
            self.pixels[i + 1],
            self.pixels[i + 2],
            self.pixels[i + 3],
        ]
    }
}

/// 已加载的示例素材包：名字统一小写索引。
#[derive(Debug, Clone)]
pub struct SamplePack {
    pub manifest: SampleManifest,
    pub sprites: BTreeMap<String, Sprite>,
}

impl SamplePack {
    /// 从目录加载（manifest.json + 裸 RGBA 文件）。
    pub fn load(dir: &Path) -> Result<Self, AssetError> {
        let manifest: SampleManifest =
            serde_json::from_slice(&std::fs::read(dir.join("manifest.json"))?)?;
        Self::from_parts(manifest, |file| std::fs::read(dir.join(file)))
    }

    /// 内嵌 sample-v0（编译期打包，客户端无需文件系统即可渲染）。
    pub fn sample_v0() -> Result<Self, AssetError> {
        const MANIFEST: &[u8] = include_bytes!("../../../assets/sample-v0/manifest.json");
        const GRASS: &[u8] = include_bytes!("../../../assets/sample-v0/grass.rgba");
        const WALK0: &[u8] = include_bytes!("../../../assets/sample-v0/hero-walk-0.rgba");
        const WALK1: &[u8] = include_bytes!("../../../assets/sample-v0/hero-walk-1.rgba");
        let manifest: SampleManifest = serde_json::from_slice(MANIFEST)?;
        Self::from_parts(manifest, |file| match file {
            "grass.rgba" => Ok(GRASS.to_vec()),
            "hero-walk-0.rgba" => Ok(WALK0.to_vec()),
            "hero-walk-1.rgba" => Ok(WALK1.to_vec()),
            other => Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!("embedded sample-v0 missing {other}"),
            )),
        })
    }

    /// 内嵌 sample-v1（C-T07，C1 DoD 可玩素材集：v0 三张 + 水/攻击/怪物/NPC/物品）。
    pub fn sample_v1() -> Result<Self, AssetError> {
        const MANIFEST: &[u8] = include_bytes!("../../../assets/sample-v1/manifest.json");
        const GRASS: &[u8] = include_bytes!("../../../assets/sample-v1/grass.rgba");
        const WATER: &[u8] = include_bytes!("../../../assets/sample-v1/water.rgba");
        const WALK0: &[u8] = include_bytes!("../../../assets/sample-v1/hero-walk-0.rgba");
        const WALK1: &[u8] = include_bytes!("../../../assets/sample-v1/hero-walk-1.rgba");
        const ATK0: &[u8] = include_bytes!("../../../assets/sample-v1/hero-attack-0.rgba");
        const ATK1: &[u8] = include_bytes!("../../../assets/sample-v1/hero-attack-1.rgba");
        const MOB0: &[u8] = include_bytes!("../../../assets/sample-v1/mob-walk-0.rgba");
        const MOB1: &[u8] = include_bytes!("../../../assets/sample-v1/mob-walk-1.rgba");
        const NPC: &[u8] = include_bytes!("../../../assets/sample-v1/npc-stand.rgba");
        const POTION: &[u8] = include_bytes!("../../../assets/sample-v1/item-potion.rgba");
        const SWORD: &[u8] = include_bytes!("../../../assets/sample-v1/item-sword.rgba");
        let manifest: SampleManifest = serde_json::from_slice(MANIFEST)?;
        Self::from_parts(manifest, |file| match file {
            "grass.rgba" => Ok(GRASS.to_vec()),
            "water.rgba" => Ok(WATER.to_vec()),
            "hero-walk-0.rgba" => Ok(WALK0.to_vec()),
            "hero-walk-1.rgba" => Ok(WALK1.to_vec()),
            "hero-attack-0.rgba" => Ok(ATK0.to_vec()),
            "hero-attack-1.rgba" => Ok(ATK1.to_vec()),
            "mob-walk-0.rgba" => Ok(MOB0.to_vec()),
            "mob-walk-1.rgba" => Ok(MOB1.to_vec()),
            "npc-stand.rgba" => Ok(NPC.to_vec()),
            "item-potion.rgba" => Ok(POTION.to_vec()),
            "item-sword.rgba" => Ok(SWORD.to_vec()),
            other => Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!("embedded sample-v1 missing {other}"),
            )),
        })
    }

    /// 可玩素材集完备性（C1 DoD）：地形/英雄行走+攻击/怪物/NPC/物品图标齐全。
    pub fn playable_complete(&self) -> bool {
        const REQUIRED: &[&str] = &[
            "tiles/grass",
            "hum/walk-0",
            "hum/walk-1",
            "hum/attack-0",
            "hum/attack-1",
            "mon/walk-0",
            "mon/walk-1",
            "npc/stand",
            "item/potion",
            "item/sword",
        ];
        REQUIRED.iter().all(|n| self.get(n).is_some())
    }

    fn from_parts(
        manifest: SampleManifest,
        read: impl Fn(&str) -> std::io::Result<Vec<u8>>,
    ) -> Result<Self, AssetError> {
        // 法务清单：仓库内素材只允许 CC0-1.0（自制声明同许可发布）
        if manifest.license != "CC0-1.0" {
            return Err(AssetError::License(manifest.license));
        }
        let mut sprites = BTreeMap::new();
        for e in &manifest.entries {
            let pixels = read(&e.file)?;
            let expected = (e.width * e.height * 4) as usize;
            if pixels.len() != expected {
                return Err(AssetError::SizeMismatch {
                    name: e.name.clone(),
                    actual: pixels.len(),
                    expected,
                });
            }
            let key = normalize_asset_name(&e.name);
            let sprite = Sprite {
                name: key.clone(),
                width: e.width,
                height: e.height,
                px: 0,
                py: 0,
                pixels,
            };
            if sprites.insert(key.clone(), sprite).is_some() {
                return Err(AssetError::Duplicate(key));
            }
        }
        Ok(Self { manifest, sprites })
    }

    pub fn get(&self, name: &str) -> Option<&Sprite> {
        self.sprites.get(&normalize_asset_name(name))
    }
}

/// 用户自备 openpak 包导入（F13.7）：展开为小写索引 Sprite 表。
/// 版权包由用户本地自备，不入库不分发（ADR 0005 D2）。
pub fn import_user_pak(bytes: &[u8]) -> Result<BTreeMap<String, Sprite>, AssetError> {
    let pak = container::Pak::from_bytes(bytes)?;
    let mut out = BTreeMap::new();
    for f in &pak.entries {
        for (i, img) in f.wzl.images.iter().enumerate() {
            let key = normalize_asset_name(&format!("{}/{i}", f.name));
            out.insert(
                key.clone(),
                Sprite {
                    name: key,
                    width: u32::from(img.w),
                    height: u32::from(img.h),
                    px: img.px,
                    py: img.py,
                    pixels: img.rgba.clone(),
                },
            );
        }
    }
    Ok(out)
}

/// 资源解析：用户包覆盖示例包兜底（ADR 0005 D2）。
pub fn resolve_sprite<'a>(
    user: &'a BTreeMap<String, Sprite>,
    sample: &'a SamplePack,
    name: &str,
) -> Option<&'a Sprite> {
    let key = normalize_asset_name(name);
    user.get(&key).or_else(|| sample.get(&key))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_asset_name_lowercases_ascii() {
        assert_eq!(normalize_asset_name("NewopUI.Pak"), "newopui.pak");
        assert_eq!(normalize_asset_name("DATA/Hum.wzl"), "data/hum.wzl");
        assert_eq!(normalize_asset_name("已经小写.wzl"), "已经小写.wzl");
    }

    /// F13.5 验收：内嵌 sample-v0 可加载，3 张图尺寸/像素正确。
    #[test]
    fn sample_v0_embedded_loads() {
        let pack = SamplePack::sample_v0().unwrap();
        assert_eq!(pack.manifest.name, "openm2-sample-v0");
        assert_eq!(pack.manifest.license, "CC0-1.0");
        assert_eq!(pack.sprites.len(), 3);
        let grass = pack.get("Tiles/Grass").unwrap(); // 大小写不敏感索引
        assert_eq!((grass.width, grass.height), (32, 32));
        assert_eq!(grass.pixel(0, 0), [34, 139, 34, 255]);
        assert_eq!(grass.pixel(8, 0), [46, 160, 46, 255]);
        assert_eq!(grass.pixel(32, 0), [0, 0, 0, 0]); // 越界透明
    }

    /// 行走两帧：透明背景 + 帧间腿部差异（动画可驱动）。
    #[test]
    fn sample_v0_walk_frames_differ() {
        let pack = SamplePack::sample_v0().unwrap();
        let f0 = pack.get("hum/walk-0").unwrap();
        let f1 = pack.get("hum/walk-1").unwrap();
        assert_eq!((f0.width, f0.height), (32, 48));
        assert_eq!(f0.pixel(0, 0)[3], 0); // 背景透明
        assert_eq!(f0.pixel(16, 6), [230, 190, 150, 255]); // 头
        assert_ne!(f0.pixels, f1.pixels); // 腿部交替
        assert_eq!(f0.pixel(12, 42)[3], 255); // 帧0 左腿前伸
        assert_eq!(f1.pixel(12, 42)[3], 0);
    }

    /// 目录加载与内嵌一致（往返：同一份文件两种途径）。
    #[test]
    fn sample_v0_dir_load_matches_embedded() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/sample-v0");
        let from_dir = SamplePack::load(&dir).unwrap();
        let embedded = SamplePack::sample_v0().unwrap();
        assert_eq!(from_dir.sprites.len(), embedded.sprites.len());
        for (k, v) in &embedded.sprites {
            assert_eq!(from_dir.get(k).unwrap().pixels, v.pixels, "{k}");
        }
    }

    /// F13.7 验收：用户自备 openpak 导入 → 小写索引 + 像素/偏移一致。
    #[test]
    fn user_pak_import_roundtrip() {
        let img = container::Image {
            w: 2,
            h: 2,
            px: -3,
            py: 5,
            rgba: vec![7u8; 16],
        };
        let pak = container::Pak {
            entries: vec![container::PakFile {
                name: "Hum.openwzl".into(),
                wzl: container::Wzl {
                    title: "hum".into(),
                    images: vec![img.clone()],
                },
            }],
        };
        let bytes = pak.to_bytes().unwrap();
        let idx = import_user_pak(&bytes).unwrap();
        let s = idx.get("hum.openwzl/0").unwrap();
        assert_eq!((s.width, s.height, s.px, s.py), (2, 2, -3, 5));
        assert_eq!(s.pixels, img.rgba);
        // 非法容器显式报错
        assert!(import_user_pak(b"XXXX").is_err());
    }

    /// 解析顺序：用户包覆盖示例包兜底。
    #[test]
    fn resolve_user_overrides_sample() {
        let sample = SamplePack::sample_v0().unwrap();
        let mut user = BTreeMap::new();
        let custom = Sprite {
            name: "tiles/grass".into(),
            width: 1,
            height: 1,
            px: 0,
            py: 0,
            pixels: vec![9, 9, 9, 255],
        };
        user.insert("tiles/grass".to_string(), custom);
        let got = resolve_sprite(&user, &sample, "Tiles/Grass").unwrap();
        assert_eq!(got.pixels, vec![9, 9, 9, 255]);
        // 用户未提供的资源回落示例包
        assert!(resolve_sprite(&user, &sample, "hum/walk-0").is_some());
        assert!(resolve_sprite(&user, &sample, "no/such").is_none());
    }

    /// F13.11 验收：内嵌 sample-v1 可加载，11 张图可玩素材集完备。
    #[test]
    fn sample_v1_embedded_playable_complete() {
        let pack = SamplePack::sample_v1().unwrap();
        assert_eq!(pack.manifest.name, "openm2-sample-v1");
        assert_eq!(pack.manifest.version, 1);
        assert_eq!(pack.manifest.license, "CC0-1.0");
        assert_eq!(pack.sprites.len(), 11);
        assert!(pack.playable_complete());
        // v0 三张与 v1 逐字节一致（向后兼容）
        let v0 = SamplePack::sample_v0().unwrap();
        assert!(!v0.playable_complete()); // v0 缺攻击/怪物/NPC/物品
        for k in ["tiles/grass", "hum/walk-0", "hum/walk-1"] {
            assert_eq!(
                pack.get(k).unwrap().pixels,
                v0.get(k).unwrap().pixels,
                "{k}"
            );
        }
        // 新增素材尺寸/关键像素
        let water = pack.get("tiles/water").unwrap();
        assert_eq!((water.width, water.height), (32, 32));
        assert_eq!(water.pixel(0, 0), [30, 90, 180, 255]);
        let atk = pack.get("hum/attack-1").unwrap();
        assert_eq!((atk.width, atk.height), (48, 48));
        assert_eq!(atk.pixel(30, 17), [200, 200, 210, 255]); // 剑平举
        let mob0 = pack.get("mon/walk-0").unwrap();
        let mob1 = pack.get("mon/walk-1").unwrap();
        assert_ne!(mob0.pixels, mob1.pixels); // 两帧交替
        assert_eq!(mob0.pixel(11, 13), [255, 255, 255, 255]); // 左眼
        let npc = pack.get("npc/stand").unwrap();
        assert_eq!(npc.pixel(15, 20), [200, 170, 40, 255]); // 黄袍
        let potion = pack.get("item/potion").unwrap();
        assert_eq!((potion.width, potion.height), (16, 16));
        assert_eq!(potion.pixel(8, 8), [220, 40, 40, 255]);
        let sword = pack.get("item/sword").unwrap();
        assert_eq!(sword.pixel(8, 5), [200, 200, 210, 255]);
    }

    /// v1 目录加载与内嵌一致（往返）。
    #[test]
    fn sample_v1_dir_load_matches_embedded() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/sample-v1");
        let from_dir = SamplePack::load(&dir).unwrap();
        let embedded = SamplePack::sample_v1().unwrap();
        assert_eq!(from_dir.sprites.len(), embedded.sprites.len());
        for (k, v) in &embedded.sprites {
            assert_eq!(from_dir.get(k).unwrap().pixels, v.pixels, "{k}");
        }
    }

    /// 法务清单：非 CC0 许可拒绝入库加载。
    #[test]
    fn rejects_non_cc0_license() {
        let mut m: SampleManifest =
            serde_json::from_slice(include_bytes!("../../../assets/sample-v0/manifest.json"))
                .unwrap();
        m.license = "proprietary".into();
        let err = SamplePack::from_parts(m, |_| Ok(vec![])).unwrap_err();
        assert!(matches!(err, AssetError::License(_)));
    }

    /// 尺寸校验：像素数与 w*h*4 不符报错。
    #[test]
    fn rejects_size_mismatch() {
        let m: SampleManifest =
            serde_json::from_slice(include_bytes!("../../../assets/sample-v0/manifest.json"))
                .unwrap();
        let err = SamplePack::from_parts(m, |_| Ok(vec![0u8; 10])).unwrap_err();
        assert!(matches!(err, AssetError::SizeMismatch { .. }));
    }
}
