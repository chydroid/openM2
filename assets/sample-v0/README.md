# openm2-sample-v0（开源示例素材包 v0）

- 许可：**CC0-1.0**（自制素材，全部像素由 `generate.py` 确定性生成）。
- 策略：见 `docs/adr/0005-assets-strategy.md`；仓库不含任何版权素材。
- 格式：裸 RGBA8（行主序，无压缩）+ `manifest.json` 清单。

| 文件 | 资源名 | 尺寸 | 说明 |
| --- | --- | --- | --- |
| grass.rgba | tiles/grass | 32x32 | 草地 tile（绿色棋盘） |
| hero-walk-0.rgba | hum/walk-0 | 32x48 | 英雄行走帧 0（左腿前） |
| hero-walk-1.rgba | hum/walk-1 | 32x48 | 英雄行走帧 1（右腿前） |

## 复现

```bash
python assets/sample-v0/generate.py
```

重跑应得到逐字节一致的 `.rgba` 文件（`sample_v0_dir_load_matches_embedded`
测试校验目录加载与编译期内嵌一致）。

## 加载

- 编译期内嵌：`openm2_assets::SamplePack::sample_v0()`（客户端无需文件系统）。
- 目录加载：`openm2_assets::SamplePack::load(dir)`。
- 许可校验：非 `CC0-1.0` 清单直接拒绝（`AssetError::License`）。