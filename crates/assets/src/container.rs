//! WZL/PAK 查看转换（P6-T07，规格 docs/protocol/asset-tools.md）。
//!
//! 净室：原版容器加密（解密需壳密钥，禁止），本模块为自定开放格式
//! openwzl 的读写/导出实现 + pak.txt 文本解析。不含任何版权素材。

/// 单幅图像（RGBA32）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    pub w: u16,
    pub h: u16,
    pub px: i16,
    pub py: i16,
    pub rgba: Vec<u8>,
}

/// openwzl 容器。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wzl {
    pub title: String,
    pub images: Vec<Image>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ContainerError {
    #[error("truncated")]
    Truncated,
    #[error("bad-title")]
    BadTitle,
    #[error("empty-container")]
    EmptyContainer,
    #[error("bad-index")]
    BadIndex,
    #[error("bad-image-size")]
    BadImageSize,
    #[error("bad-data-len")]
    BadDataLen,
    #[error("unsupported-format")]
    UnsupportedFormat,
    #[error("index-out-of-range")]
    IndexOutOfRange,
}

const TITLE_LEN: usize = 20;
const REC_HDR: usize = 14; // w2 h2 px2 py2 fmt1 rsv1 len4

fn u16le(d: &[u8], off: usize) -> Result<u16, ContainerError> {
    let b = d.get(off..off + 2).ok_or(ContainerError::Truncated)?;
    Ok(u16::from_le_bytes([b[0], b[1]]))
}

fn i16le(d: &[u8], off: usize) -> Result<i16, ContainerError> {
    Ok(u16le(d, off)? as i16)
}

fn u32le(d: &[u8], off: usize) -> Result<u32, ContainerError> {
    let b = d.get(off..off + 4).ok_or(ContainerError::Truncated)?;
    Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

impl Wzl {
    /// 序列化为 openwzl 字节（规格 §2）。
    pub fn to_bytes(&self) -> Result<Vec<u8>, ContainerError> {
        if self.images.is_empty() {
            return Err(ContainerError::EmptyContainer);
        }
        let title = self.title.as_bytes();
        if title.len() > TITLE_LEN || !title.is_ascii() {
            return Err(ContainerError::BadTitle);
        }
        let mut out = vec![0u8; TITLE_LEN + 4];
        out[..title.len()].copy_from_slice(title);
        let n = self.images.len();
        out[TITLE_LEN..TITLE_LEN + 4].copy_from_slice(&(n as u32).to_le_bytes());
        let idx_base = TITLE_LEN + 4;
        let mut data_off = idx_base + n * 4;
        let mut index = Vec::with_capacity(n * 4);
        let mut body = Vec::new();
        for img in &self.images {
            if img.w == 0 || img.h == 0 {
                return Err(ContainerError::BadImageSize);
            }
            let need = usize::from(img.w) * usize::from(img.h) * 4;
            if img.rgba.len() != need {
                return Err(ContainerError::BadDataLen);
            }
            index.extend_from_slice(&(data_off as u32).to_le_bytes());
            let mut rec = Vec::with_capacity(REC_HDR + need);
            rec.extend_from_slice(&img.w.to_le_bytes());
            rec.extend_from_slice(&img.h.to_le_bytes());
            rec.extend_from_slice(&img.px.to_le_bytes());
            rec.extend_from_slice(&img.py.to_le_bytes());
            rec.push(0); // fmt=RGBA32
            rec.push(0); // reserved
            rec.extend_from_slice(&(need as u32).to_le_bytes());
            rec.extend_from_slice(&img.rgba);
            data_off += rec.len();
            body.extend_from_slice(&rec);
        }
        out.extend_from_slice(&index);
        out.extend_from_slice(&body);
        Ok(out)
    }

    /// 解析 openwzl 字节（严格校验索引与记录）。
    pub fn from_bytes(d: &[u8]) -> Result<Self, ContainerError> {
        let title_raw = d.get(..TITLE_LEN).ok_or(ContainerError::Truncated)?;
        if !title_raw.is_ascii() {
            return Err(ContainerError::BadTitle);
        }
        let end = title_raw.iter().position(|&b| b == 0).unwrap_or(TITLE_LEN);
        let title = String::from_utf8_lossy(&title_raw[..end]).into_owned();
        if title.is_empty() {
            return Err(ContainerError::BadTitle);
        }
        let count = u32le(d, TITLE_LEN)? as usize;
        if count == 0 {
            return Err(ContainerError::EmptyContainer);
        }
        let idx_base = TITLE_LEN + 4;
        let mut offsets = Vec::with_capacity(count);
        let mut prev = idx_base + count * 4;
        for i in 0..count {
            let o = u32le(d, idx_base + i * 4)? as usize;
            if o < prev || o + REC_HDR > d.len() {
                return Err(ContainerError::BadIndex);
            }
            prev = o + 1;
            offsets.push(o);
        }
        let mut images = Vec::with_capacity(count);
        for (i, &o) in offsets.iter().enumerate() {
            let w = u16le(d, o)?;
            let h = u16le(d, o + 2)?;
            let px = i16le(d, o + 4)?;
            let py = i16le(d, o + 6)?;
            let fmt = d[o + 8];
            if fmt != 0 {
                return Err(ContainerError::UnsupportedFormat);
            }
            if w == 0 || h == 0 {
                return Err(ContainerError::BadImageSize);
            }
            let len = u32le(d, o + 10)? as usize;
            let need = usize::from(w) * usize::from(h) * 4;
            if len != need {
                return Err(ContainerError::BadDataLen);
            }
            let start = o + REC_HDR;
            let end = start + len;
            let limit = offsets.get(i + 1).copied().unwrap_or(d.len());
            if end > limit || end > d.len() {
                return Err(ContainerError::BadDataLen);
            }
            images.push(Image {
                w,
                h,
                px,
                py,
                rgba: d[start..end].to_vec(),
            });
        }
        Ok(Self { title, images })
    }
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for &x in data {
        a = (a + u32::from(x)) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

fn png_chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + 12);
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let mut crc_in = kind.to_vec();
    crc_in.extend_from_slice(data);
    out.extend_from_slice(&crc32(&crc_in).to_be_bytes());
    out
}

/// RGBA → PNG（8-bit RGBA、filter 0、zlib stored；规格 §3）。
pub fn to_png(img: &Image) -> Result<Vec<u8>, ContainerError> {
    let need = usize::from(img.w) * usize::from(img.h) * 4;
    if img.w == 0 || img.h == 0 || img.rgba.len() != need {
        return Err(ContainerError::BadDataLen);
    }
    let mut raw = Vec::with_capacity((need / usize::from(img.w) + 1) * usize::from(img.h));
    for y in 0..usize::from(img.h) {
        raw.push(0); // filter none
        let row = y * usize::from(img.w) * 4;
        raw.extend_from_slice(&img.rgba[row..row + usize::from(img.w) * 4]);
    }
    // zlib: 0x78 0x01 + stored deflate 块（每块 ≤65535）+ adler32
    let mut zlib = vec![0x78, 0x01];
    let mut pos = 0;
    while pos < raw.len() {
        let n = (raw.len() - pos).min(65535);
        let last = pos + n >= raw.len();
        zlib.push(u8::from(last));
        zlib.extend_from_slice(&(n as u16).to_le_bytes());
        zlib.extend_from_slice(&(!(n as u16)).to_le_bytes());
        zlib.extend_from_slice(&raw[pos..pos + n]);
        pos += n;
    }
    zlib.extend_from_slice(&adler32(&raw).to_be_bytes());
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&u32::from(img.w).to_be_bytes());
    ihdr.extend_from_slice(&u32::from(img.h).to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]); // 8bit RGBA
    out.extend_from_slice(&png_chunk(b"IHDR", &ihdr));
    out.extend_from_slice(&png_chunk(b"IDAT", &zlib));
    out.extend_from_slice(&png_chunk(b"IEND", &[]));
    Ok(out)
}

/// pak.txt 条目（口令仅内存持有，展示一律掩码）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PakEntry {
    pub path: String,
    pub password: Option<String>,
}

impl PakEntry {
    /// 展示行：口令掩码（规格 §4）。
    pub fn display(&self) -> String {
        match &self.password {
            Some(_) => format!("{}|***", self.path),
            None => self.path.clone(),
        }
    }
}

/// 解析 pak.txt 文本：`路径|口令` 或 `路径`；`#`/`;` 注释与空行跳过。
pub fn parse_pak_txt(text: &str) -> Vec<PakEntry> {
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        let (path, pw) = match line.split_once('|') {
            Some((p, w)) => (p.trim(), Some(w.trim()).filter(|w| !w.is_empty())),
            None => (line, None),
        };
        if path.is_empty() {
            continue;
        }
        out.push(PakEntry {
            path: path.to_string(),
            password: pw.map(str::to_string),
        });
    }
    out
}

/// openpak 容器（F12.16，净室自定格式）：多个 openwzl 文件的命名打包。
///
/// 布局：`OPAK` + version(u32=1) + count(u32) + count×(name[32] + off(u32) + len(u32)) + 数据区。
/// 数据区内容寻址：字节相同的 openwzl 只存一份（optimize 即去重重建）。
/// 原版加密 PAK 不在范围（净室禁止解密）；pak.txt 口令仅提示忽略。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pak {
    pub entries: Vec<PakFile>,
}

/// openpak 内一个命名 openwzl。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PakFile {
    pub name: String,
    pub wzl: Wzl,
}

const PAK_MAGIC: &[u8; 4] = b"OPAK";
const PAK_NAME_LEN: usize = 32;
const PAK_ENTRY_LEN: usize = PAK_NAME_LEN + 8;

impl Pak {
    /// 序列化（相同 openwzl 字节自动共享存储）。
    pub fn to_bytes(&self) -> Result<Vec<u8>, ContainerError> {
        if self.entries.is_empty() {
            return Err(ContainerError::EmptyContainer);
        }
        let mut blobs: Vec<Vec<u8>> = Vec::with_capacity(self.entries.len());
        let mut names: Vec<[u8; PAK_NAME_LEN]> = Vec::with_capacity(self.entries.len());
        for e in &self.entries {
            let nb = e.name.as_bytes();
            if e.name.is_empty() || nb.len() > PAK_NAME_LEN || !e.name.is_ascii() {
                return Err(ContainerError::BadTitle);
            }
            let mut name = [0u8; PAK_NAME_LEN];
            name[..nb.len()].copy_from_slice(nb);
            names.push(name);
            blobs.push(e.wzl.to_bytes()?);
        }
        let header_len = 12 + self.entries.len() * PAK_ENTRY_LEN;
        // 内容寻址：相同字节 → 同一偏移
        let mut shared: std::collections::HashMap<Vec<u8>, (u32, u32)> =
            std::collections::HashMap::new();
        let mut body = Vec::new();
        let mut metas: Vec<(u32, u32)> = Vec::with_capacity(self.entries.len());
        for blob in &blobs {
            let meta = match shared.get(blob) {
                Some(&m) => m,
                None => {
                    let off = (header_len + body.len()) as u32;
                    let len = blob.len() as u32;
                    body.extend_from_slice(blob);
                    shared.insert(blob.clone(), (off, len));
                    (off, len)
                }
            };
            metas.push(meta);
        }
        let mut out = Vec::with_capacity(header_len + body.len());
        out.extend_from_slice(PAK_MAGIC);
        out.extend_from_slice(&1u32.to_le_bytes());
        out.extend_from_slice(&(self.entries.len() as u32).to_le_bytes());
        for (name, (off, len)) in names.iter().zip(&metas) {
            out.extend_from_slice(name);
            out.extend_from_slice(&off.to_le_bytes());
            out.extend_from_slice(&len.to_le_bytes());
        }
        out.extend_from_slice(&body);
        Ok(out)
    }

    /// 解析（允许共享偏移；每个 blob 必须是合法 openwzl）。
    pub fn from_bytes(d: &[u8]) -> Result<Self, ContainerError> {
        if d.get(..4) != Some(PAK_MAGIC) {
            return Err(ContainerError::UnsupportedFormat);
        }
        if u32le(d, 4)? != 1 {
            return Err(ContainerError::UnsupportedFormat);
        }
        let count = u32le(d, 8)? as usize;
        if count == 0 {
            return Err(ContainerError::EmptyContainer);
        }
        let header_len = 12 + count * PAK_ENTRY_LEN;
        if header_len > d.len() {
            return Err(ContainerError::Truncated);
        }
        let mut entries = Vec::with_capacity(count);
        for i in 0..count {
            let base = 12 + i * PAK_ENTRY_LEN;
            let name_raw = &d[base..base + PAK_NAME_LEN];
            if !name_raw.is_ascii() {
                return Err(ContainerError::BadTitle);
            }
            let end = name_raw
                .iter()
                .position(|&b| b == 0)
                .unwrap_or(PAK_NAME_LEN);
            if end == 0 {
                return Err(ContainerError::BadTitle);
            }
            let name = String::from_utf8_lossy(&name_raw[..end]).into_owned();
            let off = u32le(d, base + PAK_NAME_LEN)? as usize;
            let len = u32le(d, base + PAK_NAME_LEN + 4)? as usize;
            if off < header_len || off + len > d.len() {
                return Err(ContainerError::BadIndex);
            }
            let wzl = Wzl::from_bytes(&d[off..off + len])?;
            entries.push(PakFile { name, wzl });
        }
        Ok(Self { entries })
    }
}

/// optimize：去重重建，返回 (新字节, 节省字节数)。幂等（已去重输入节省 0）。
pub fn pak_optimize(d: &[u8]) -> Result<(Vec<u8>, usize), ContainerError> {
    let pak = Pak::from_bytes(d)?;
    let out = pak.to_bytes()?;
    let saved = d.len().saturating_sub(out.len());
    Ok((out, saved))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn img(w: u16, h: u16, seed: u8) -> Image {
        let mut rgba = Vec::with_capacity(usize::from(w) * usize::from(h) * 4);
        for i in 0..usize::from(w) * usize::from(h) {
            let v = (i as u8).wrapping_mul(7).wrapping_add(seed);
            rgba.extend_from_slice(&[v, v.wrapping_add(1), v.wrapping_add(2), 255]);
        }
        Image {
            w,
            h,
            px: -3,
            py: 5,
            rgba,
        }
    }

    #[test]
    fn roundtrip_multi_image() {
        let w = Wzl {
            title: "openm2-wzl".into(),
            images: vec![img(4, 3, 1), img(16, 16, 9), img(1, 1, 200)],
        };
        let bytes = w.to_bytes().unwrap();
        let back = Wzl::from_bytes(&bytes).unwrap();
        assert_eq!(back, w);
    }

    #[test]
    fn roundtrip_large_image_multi_deflate_blocks() {
        // 128×128 RGBA = 65536+128 字节 raw → 跨 2 个 stored 块
        let w = Wzl {
            title: "big".into(),
            images: vec![img(128, 128, 3)],
        };
        let bytes = w.to_bytes().unwrap();
        let back = Wzl::from_bytes(&bytes).unwrap();
        assert_eq!(back, w);
        let png = to_png(&back.images[0]).unwrap();
        assert_eq!(&png[..8], &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
        // IHDR 宽高
        assert_eq!(&png[16..20], &128u32.to_be_bytes());
        assert_eq!(&png[20..24], &128u32.to_be_bytes());
        // IHDR CRC 正确
        let crc = crc32(&png[12..29]);
        assert_eq!(&png[29..33], &crc.to_be_bytes());
    }

    #[test]
    fn png_structure_and_checksums() {
        let im = img(2, 2, 42);
        let png = to_png(&im).unwrap();
        assert_eq!(&png[..8], &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
        assert_eq!(&png[12..16], b"IHDR");
        assert_eq!(&png[16..20], &2u32.to_be_bytes());
        assert_eq!(&png[24..29], &[8, 6, 0, 0, 0]);
        // 遍历所有 chunk 校验 CRC 与结尾 IEND
        let mut p = 8;
        let mut kinds = Vec::new();
        while p < png.len() {
            let len = u32::from_be_bytes(png[p..p + 4].try_into().unwrap()) as usize;
            let kind: [u8; 4] = png[p + 4..p + 8].try_into().unwrap();
            let crc = crc32(&png[p + 4..p + 8 + len]);
            assert_eq!(&png[p + 8 + len..p + 12 + len], &crc.to_be_bytes());
            kinds.push(kind);
            p += 12 + len;
        }
        assert_eq!(p, png.len());
        assert_eq!(kinds, [*b"IHDR", *b"IDAT", *b"IEND"]);
    }

    #[test]
    fn validation_errors_explicit() {
        let good = Wzl {
            title: "t".into(),
            images: vec![img(2, 2, 0)],
        };
        let bytes = good.to_bytes().unwrap();
        assert_eq!(Wzl::from_bytes(&[]), Err(ContainerError::Truncated));
        assert_eq!(
            Wzl::from_bytes(&bytes[..10]),
            Err(ContainerError::Truncated)
        );
        // 空容器
        assert_eq!(
            Wzl {
                title: "t".into(),
                images: vec![]
            }
            .to_bytes(),
            Err(ContainerError::EmptyContainer)
        );
        // 标题超长
        assert_eq!(
            Wzl {
                title: "x".repeat(21),
                images: vec![img(1, 1, 0)]
            }
            .to_bytes(),
            Err(ContainerError::BadTitle)
        );
        // 像素长度不符
        let mut bad = img(2, 2, 0);
        bad.rgba.pop();
        assert_eq!(
            Wzl {
                title: "t".into(),
                images: vec![bad]
            }
            .to_bytes(),
            Err(ContainerError::BadDataLen)
        );
        // 索引被破坏（指向头内）
        let mut b2 = bytes.clone();
        b2[24] = 0;
        assert_eq!(Wzl::from_bytes(&b2), Err(ContainerError::BadIndex));
        // 数据截断
        assert_eq!(
            Wzl::from_bytes(&bytes[..bytes.len() - 4]),
            Err(ContainerError::BadDataLen)
        );
        // 未知 fmt
        let mut b3 = bytes.clone();
        let off = u32::from_le_bytes(bytes[24..28].try_into().unwrap()) as usize;
        b3[off + 8] = 9;
        assert_eq!(Wzl::from_bytes(&b3), Err(ContainerError::UnsupportedFormat));
        // PNG 尺寸校验
        assert_eq!(
            to_png(&Image {
                w: 0,
                h: 1,
                px: 0,
                py: 0,
                rgba: vec![]
            }),
            Err(ContainerError::BadDataLen)
        );
    }

    #[test]
    fn pak_txt_parse_and_mask() {
        let text = "# comment\n; another\n\ndata/A.pak|secret\ndata/B.pak|\ndata/C.pak\n  data/D.pak | pw2  \n";
        let entries = parse_pak_txt(text);
        assert_eq!(entries.len(), 4);
        assert_eq!(entries[0].path, "data/A.pak");
        assert_eq!(entries[0].password.as_deref(), Some("secret"));
        assert_eq!(entries[0].display(), "data/A.pak|***");
        assert_eq!(entries[1].password, None); // 空口令视为无
        assert_eq!(entries[2].display(), "data/C.pak");
        assert_eq!(entries[3].path, "data/D.pak");
        assert_eq!(entries[3].display(), "data/D.pak|***");
        // 展示不含明文口令
        assert!(!entries.iter().any(|e| e.display().contains("secret")));
    }

    fn wzl(title: &str, seed: u8) -> Wzl {
        Wzl {
            title: title.into(),
            images: vec![img(4, 3, seed)],
        }
    }

    #[test]
    fn pak_roundtrip_multi_file() {
        let pak = Pak {
            entries: vec![
                PakFile {
                    name: "hum.openwzl".into(),
                    wzl: wzl("hum", 1),
                },
                PakFile {
                    name: "weapon.openwzl".into(),
                    wzl: wzl("weapon", 9),
                },
            ],
        };
        let bytes = pak.to_bytes().unwrap();
        assert_eq!(&bytes[..4], b"OPAK");
        let back = Pak::from_bytes(&bytes).unwrap();
        assert_eq!(back, pak);
    }

    #[test]
    fn pak_dedup_and_optimize_idempotent() {
        // 两个名字指向相同内容 → 存储只一份
        let same = wzl("same", 5);
        let pak = Pak {
            entries: vec![
                PakFile {
                    name: "a.openwzl".into(),
                    wzl: same.clone(),
                },
                PakFile {
                    name: "b.openwzl".into(),
                    wzl: same.clone(),
                },
                PakFile {
                    name: "c.openwzl".into(),
                    wzl: wzl("other", 7),
                },
            ],
        };
        let bytes = pak.to_bytes().unwrap();
        let back = Pak::from_bytes(&bytes).unwrap();
        assert_eq!(back.entries.len(), 3);
        assert_eq!(back.entries[0].wzl, back.entries[1].wzl);
        // 手工构造未去重包（每条目独立存储）→ optimize 节省一份 blob
        let blob = same.to_bytes().unwrap();
        let header_len = 12 + 2 * PAK_ENTRY_LEN;
        let mut fat = Vec::new();
        fat.extend_from_slice(PAK_MAGIC);
        fat.extend_from_slice(&1u32.to_le_bytes());
        fat.extend_from_slice(&2u32.to_le_bytes());
        for (i, name) in ["a.openwzl", "b.openwzl"].iter().enumerate() {
            let mut nb = [0u8; PAK_NAME_LEN];
            nb[..name.len()].copy_from_slice(name.as_bytes());
            fat.extend_from_slice(&nb);
            let off = (header_len + i * blob.len()) as u32;
            fat.extend_from_slice(&off.to_le_bytes());
            fat.extend_from_slice(&(blob.len() as u32).to_le_bytes());
        }
        fat.extend_from_slice(&blob);
        fat.extend_from_slice(&blob);
        let (opt, saved) = pak_optimize(&fat).unwrap();
        assert_eq!(saved, blob.len());
        assert_eq!(Pak::from_bytes(&opt).unwrap().entries.len(), 2);
        // 幂等：再优化节省 0
        let (opt2, saved2) = pak_optimize(&opt).unwrap();
        assert_eq!(saved2, 0);
        assert_eq!(opt2, opt);
    }

    #[test]
    fn pak_errors_explicit() {
        let good = Pak {
            entries: vec![PakFile {
                name: "a.openwzl".into(),
                wzl: wzl("a", 0),
            }],
        };
        let bytes = good.to_bytes().unwrap();
        assert_eq!(Pak::from_bytes(&[]), Err(ContainerError::UnsupportedFormat));
        assert_eq!(
            Pak::from_bytes(b"XXXX"),
            Err(ContainerError::UnsupportedFormat)
        );
        assert_eq!(
            Pak::from_bytes(&bytes[..10]),
            Err(ContainerError::Truncated)
        );
        // 空容器
        assert_eq!(
            Pak { entries: vec![] }.to_bytes(),
            Err(ContainerError::EmptyContainer)
        );
        // 名字超长/非 ASCII
        assert_eq!(
            Pak {
                entries: vec![PakFile {
                    name: "x".repeat(33),
                    wzl: wzl("a", 0)
                }]
            }
            .to_bytes(),
            Err(ContainerError::BadTitle)
        );
        // 偏移指向头内
        let mut bad = bytes.clone();
        bad[12 + PAK_NAME_LEN] = 0;
        assert_eq!(Pak::from_bytes(&bad), Err(ContainerError::BadIndex));
        // 数据截断
        assert!(Pak::from_bytes(&bytes[..bytes.len() - 4]).is_err());
        // optimize 对坏输入显式报错
        assert!(pak_optimize(b"XXXX").is_err());
    }
}
