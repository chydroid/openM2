//! DBC2000(Paradox)→SQLite 转换（P6-T06，规格 docs/protocol/convert-dbc.md）。
//!
//! 格式事实来自授权测试样本的字节级观测（见规格 §2）：块结构 0x800、
//! 6 字节块头、数值大端+符号位翻转、alpha GBK。解析器为独立净室实现。

/// 字段类型（观测到的三种；其余明确报错）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldType {
    Alpha,
    I16,
    I32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Field {
    pub name: String,
    pub ty: FieldType,
    pub size: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    Text(String),
    Int(i64),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Table {
    pub fields: Vec<Field>,
    pub rows: Vec<Vec<Value>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum DbcError {
    #[error("truncated")]
    Truncated,
    #[error("bad-header")]
    BadHeader,
    #[error("unsupported-field-type")]
    UnsupportedFieldType,
    #[error("names-not-found")]
    NamesNotFound,
    #[error("record-size-mismatch")]
    RecordSizeMismatch,
}

const BLOCK: usize = 0x800;
const BLOCK_HDR: usize = 6;

fn u16le(d: &[u8], off: usize) -> Result<usize, DbcError> {
    let b = d.get(off..off + 2).ok_or(DbcError::Truncated)?;
    Ok(u16::from_le_bytes([b[0], b[1]]) as usize)
}

fn u32le(d: &[u8], off: usize) -> Result<usize, DbcError> {
    let b = d.get(off..off + 4).ok_or(DbcError::Truncated)?;
    Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
}

/// 大端 + 符号位翻转 → 有符号整数。
fn decode_int(bytes: &[u8]) -> i64 {
    let mut v: u64 = 0;
    for &b in bytes {
        v = (v << 8) | u64::from(b);
    }
    let sign = 1u64 << (bytes.len() * 8 - 1);
    ((v ^ sign) as i64) << (64 - bytes.len() * 8) >> (64 - bytes.len() * 8)
}

fn valid_name(s: &str) -> bool {
    let mut c = s.chars();
    matches!(c.next(), Some(a) if a.is_ascii_alphabetic())
        && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// 自描述符表之后扫描名字表：首个能连续解出 nf 个合法标识符的位置。
fn find_names(d: &[u8], start: usize, limit: usize, nf: usize) -> Result<Vec<String>, DbcError> {
    for p in start..limit {
        let mut pos = p;
        let mut names = Vec::with_capacity(nf);
        let mut ok = true;
        for _ in 0..nf {
            let Some(rel) = d[pos..limit].iter().position(|&b| b == 0) else {
                ok = false;
                break;
            };
            let raw = &d[pos..pos + rel];
            if raw.is_empty() || raw.len() > 32 {
                ok = false;
                break;
            }
            let Ok(s) = std::str::from_utf8(raw) else {
                ok = false;
                break;
            };
            if !valid_name(s) {
                ok = false;
                break;
            }
            names.push(s.to_string());
            pos += rel + 1;
        }
        if ok && names.len() == nf {
            return Ok(names);
        }
    }
    Err(DbcError::NamesNotFound)
}

/// 解析 Paradox .DB 字节 → 表（字段 + 行）。
pub fn parse(d: &[u8]) -> Result<Table, DbcError> {
    let rec_sz = u16le(d, 0)?;
    let hdr_sz = u16le(d, 2)?;
    let nrec = u32le(d, 6)?;
    let nf = *d.get(0x21).ok_or(DbcError::Truncated)? as usize;
    if rec_sz == 0 || nf == 0 || hdr_sz < 0x78 + nf * 2 || hdr_sz % BLOCK != 0 {
        return Err(DbcError::BadHeader);
    }
    // 头部声明长度必须被实际字节覆盖，避免后续字段表越界（BK-01 fuzz-svc 发现）。
    if d.len() < hdr_sz {
        return Err(DbcError::Truncated);
    }
    let mut fields = Vec::with_capacity(nf);
    let mut sum = 0usize;
    for i in 0..nf {
        let t = d[0x78 + i * 2];
        let s = d[0x78 + i * 2 + 1] as usize;
        let ty = match (t, s) {
            (1, _) => FieldType::Alpha,
            (3, 2) => FieldType::I16,
            (4, 4) => FieldType::I32,
            _ => return Err(DbcError::UnsupportedFieldType),
        };
        if s == 0 {
            return Err(DbcError::BadHeader);
        }
        sum += s;
        fields.push(Field {
            name: String::new(),
            ty,
            size: s,
        });
    }
    if sum != rec_sz {
        return Err(DbcError::RecordSizeMismatch);
    }
    let names = find_names(d, 0x78 + nf * 2, hdr_sz, nf)?;
    for (f, n) in fields.iter_mut().zip(names) {
        f.name = n;
    }
    let per_block = (BLOCK - BLOCK_HDR) / rec_sz;
    if per_block == 0 {
        return Err(DbcError::BadHeader);
    }
    let mut rows = Vec::with_capacity(nrec);
    let mut taken = 0usize;
    let mut block = hdr_sz;
    while taken < nrec {
        let base = block + BLOCK_HDR;
        let end = base + per_block * rec_sz;
        if end > d.len() {
            return Err(DbcError::Truncated);
        }
        for r in 0..per_block {
            if taken >= nrec {
                break;
            }
            let rec = &d[base + r * rec_sz..base + (r + 1) * rec_sz];
            let mut row = Vec::with_capacity(nf);
            let mut off = 0usize;
            for f in &fields {
                let raw = &rec[off..off + f.size];
                row.push(match f.ty {
                    FieldType::Alpha => {
                        let end = raw.iter().position(|&b| b == 0).unwrap_or(raw.len());
                        let (cow, _, _) = encoding_rs::GBK.decode(&raw[..end]);
                        Value::Text(cow.into_owned())
                    }
                    FieldType::I16 | FieldType::I32 => Value::Int(decode_int(raw)),
                });
                off += f.size;
            }
            rows.push(row);
            taken += 1;
        }
        block += BLOCK;
    }
    Ok(Table { fields, rows })
}

/// idx-sort（F12.11）：存在 Idx/MagID 整型列时按其升序稳定排序。
pub fn idx_sort(t: &mut Table) {
    let Some(col) = t
        .fields
        .iter()
        .position(|f| (f.name == "Idx" || f.name == "MagID") && f.ty != FieldType::Alpha)
    else {
        return;
    };
    t.rows.sort_by_key(|r| match r.get(col) {
        Some(Value::Int(v)) => *v,
        _ => i64::MAX,
    });
}

/// need-level（F12.12）：StdItems 派生 EffNeedLevel 列。
/// Need==0 → NeedLevel；其他 Need 类型 → 0。无 Need/NeedLevel 列时不动。
pub fn add_need_level(t: &mut Table) {
    let need = t.fields.iter().position(|f| f.name == "Need");
    let level = t.fields.iter().position(|f| f.name == "NeedLevel");
    let (Some(need), Some(level)) = (need, level) else {
        return;
    };
    t.fields.push(Field {
        name: "EffNeedLevel".into(),
        ty: FieldType::I32,
        size: 4,
    });
    for row in &mut t.rows {
        let v = match (&row[need], &row[level]) {
            (Value::Int(0), Value::Int(l)) => *l,
            _ => 0,
        };
        row.push(Value::Int(v));
    }
}

fn sql_text(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

/// 生成 SQLite SQL 文本（CREATE TABLE + INSERT，自定格式见规格 §3）。
pub fn to_sql(t: &Table, table_name: &str) -> String {
    let mut out = String::new();
    let cols: Vec<String> = t
        .fields
        .iter()
        .map(|f| {
            let ty = if f.ty == FieldType::Alpha {
                "TEXT"
            } else {
                "INTEGER"
            };
            format!("\"{}\" {ty}", f.name)
        })
        .collect();
    out.push_str(&format!(
        "CREATE TABLE \"{table_name}\" ({});\n",
        cols.join(", ")
    ));
    let names: Vec<String> = t.fields.iter().map(|f| format!("\"{}\"", f.name)).collect();
    for row in &t.rows {
        let vals: Vec<String> = row
            .iter()
            .map(|v| match v {
                Value::Text(s) => sql_text(s),
                Value::Int(i) => i.to_string(),
            })
            .collect();
        out.push_str(&format!(
            "INSERT INTO \"{table_name}\" ({}) VALUES ({});\n",
            names.join(", "),
            vals.join(", ")
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 合成 Paradox 字节夹具（按规格 §2 格式事实构造，不含任何原版数据）。
    fn build(fields: &[(String, FieldType, usize)], rows: &[Vec<Value>]) -> Vec<u8> {
        let rec_sz: usize = fields.iter().map(|f| f.2).sum();
        let hdr_sz = BLOCK;
        let mut d = vec![0u8; hdr_sz];
        d[0..2].copy_from_slice(&(rec_sz as u16).to_le_bytes());
        d[2..4].copy_from_slice(&(hdr_sz as u16).to_le_bytes());
        d[6..10].copy_from_slice(&(rows.len() as u32).to_le_bytes());
        d[0x21] = fields.len() as u8;
        for (i, (_, ty, size)) in fields.iter().enumerate() {
            d[0x78 + i * 2] = match ty {
                FieldType::Alpha => 1,
                FieldType::I16 => 3,
                FieldType::I32 => 4,
            };
            d[0x78 + i * 2 + 1] = *size as u8;
        }
        let mut p = 0x200;
        for (name, _, _) in fields {
            d[p..p + name.len()].copy_from_slice(name.as_bytes());
            p += name.len() + 1;
        }
        let per_block = (BLOCK - BLOCK_HDR) / rec_sz;
        let nblocks = rows.len().div_ceil(per_block.max(1));
        for b in 0..nblocks {
            let mut blk = vec![0u8; BLOCK];
            blk[0..6].copy_from_slice(&[0, 0, 0, 0, 0, 0]);
            for r in 0..per_block {
                let idx = b * per_block + r;
                if idx >= rows.len() {
                    break;
                }
                let mut off = BLOCK_HDR + r * rec_sz;
                for ((_, ty, size), v) in fields.iter().zip(&rows[idx]) {
                    match (ty, v) {
                        (FieldType::Alpha, Value::Text(s)) => {
                            let (gbk, _, _) = encoding_rs::GBK.encode(s);
                            let n = gbk.len().min(*size);
                            blk[off..off + n].copy_from_slice(&gbk[..n]);
                        }
                        (_, Value::Int(i)) => {
                            let bits = size * 8;
                            let masked = (*i as u64) & ((1u64 << bits) - 1);
                            let flipped = masked ^ (1u64 << (bits - 1));
                            let be = flipped.to_be_bytes();
                            blk[off..off + size].copy_from_slice(&be[8 - size..]);
                        }
                        _ => panic!("fixture type mismatch"),
                    }
                    off += size;
                }
            }
            d.extend_from_slice(&blk);
        }
        d
    }

    fn sample_fields() -> Vec<(String, FieldType, usize)> {
        vec![
            ("Idx".into(), FieldType::I32, 4),
            ("Name".into(), FieldType::Alpha, 12),
            ("Need".into(), FieldType::I16, 2),
            ("NeedLevel".into(), FieldType::I16, 2),
        ]
    }

    #[test]
    fn roundtrip_block_boundary_and_extremes() {
        // rec_sz=20 → 每块 102 条；250 条跨 3 块。
        let fields = sample_fields();
        let mut rows = Vec::new();
        for i in 0..250i64 {
            rows.push(vec![
                Value::Int(i),
                Value::Text(format!("物品{i}")),
                Value::Int(if i % 2 == 0 { 0 } else { 1 }),
                Value::Int(30 + i % 20),
            ]);
        }
        // 极值行
        rows.push(vec![
            Value::Int(i64::from(i32::MIN)),
            Value::Text("a'b".into()),
            Value::Int(i64::from(i16::MIN)),
            Value::Int(i64::from(i16::MAX)),
        ]);
        rows.push(vec![
            Value::Int(i64::from(i32::MAX)),
            Value::Text(String::new()),
            Value::Int(-1),
            Value::Int(0),
        ]);
        let bytes = build(&fields, &rows);
        let t = parse(&bytes).unwrap();
        assert_eq!(t.fields.len(), 4);
        assert_eq!(t.fields[1].name, "Name");
        assert_eq!(t.rows, rows);
    }

    #[test]
    fn idx_sort_stable_and_noop_without_idx() {
        let fields = sample_fields();
        let rows = vec![
            vec![
                Value::Int(5),
                Value::Text("e".into()),
                Value::Int(0),
                Value::Int(1),
            ],
            vec![
                Value::Int(-2),
                Value::Text("a".into()),
                Value::Int(0),
                Value::Int(2),
            ],
            vec![
                Value::Int(5),
                Value::Text("f".into()),
                Value::Int(0),
                Value::Int(3),
            ],
            vec![
                Value::Int(0),
                Value::Text("z".into()),
                Value::Int(0),
                Value::Int(4),
            ],
        ];
        let mut t = parse(&build(&fields, &rows)).unwrap();
        idx_sort(&mut t);
        let idxs: Vec<i64> = t
            .rows
            .iter()
            .map(|r| match r[0] {
                Value::Int(v) => v,
                _ => unreachable!(),
            })
            .collect();
        assert_eq!(idxs, vec![-2, 0, 5, 5]);
        // 同键稳定：e 在 f 前
        assert_eq!(t.rows[2][1], Value::Text("e".into()));
        assert_eq!(t.rows[3][1], Value::Text("f".into()));
        // 无 Idx/MagID 列（Monster 型）→ 保持原序
        let mf = vec![
            ("Name".to_string(), FieldType::Alpha, 12),
            ("Lvl".to_string(), FieldType::I16, 2),
        ];
        let mr = vec![
            vec![Value::Text("b".into()), Value::Int(9)],
            vec![Value::Text("a".into()), Value::Int(1)],
        ];
        let mut mt = parse(&build(&mf, &mr)).unwrap();
        idx_sort(&mut mt);
        assert_eq!(mt.rows, mr);
    }

    #[test]
    fn need_level_derivation() {
        let fields = sample_fields();
        let rows = vec![
            vec![
                Value::Int(1),
                Value::Text("x".into()),
                Value::Int(0),
                Value::Int(35),
            ],
            vec![
                Value::Int(2),
                Value::Text("y".into()),
                Value::Int(2),
                Value::Int(40),
            ],
        ];
        let mut t = parse(&build(&fields, &rows)).unwrap();
        add_need_level(&mut t);
        assert_eq!(t.fields.last().unwrap().name, "EffNeedLevel");
        assert_eq!(t.rows[0].last(), Some(&Value::Int(35)));
        assert_eq!(t.rows[1].last(), Some(&Value::Int(0)));
        // 无 Need 列 → 不动
        let mf = vec![("Name".to_string(), FieldType::Alpha, 8)];
        let mut mt = parse(&build(&mf, &[vec![Value::Text("n".into())]])).unwrap();
        add_need_level(&mut mt);
        assert_eq!(mt.fields.len(), 1);
    }

    #[test]
    fn sql_generation_and_escaping() {
        let fields = sample_fields();
        let rows = vec![vec![
            Value::Int(7),
            Value::Text("it's".into()),
            Value::Int(0),
            Value::Int(9),
        ]];
        let mut t = parse(&build(&fields, &rows)).unwrap();
        add_need_level(&mut t);
        let sql = to_sql(&t, "StdItems");
        assert!(sql.starts_with("CREATE TABLE \"StdItems\" (\"Idx\" INTEGER, \"Name\" TEXT"));
        assert!(sql.contains("\"EffNeedLevel\" INTEGER"));
        assert!(sql.contains("'it''s'"));
        assert!(sql.contains("VALUES (7, 'it''s', 0, 9, 9);"));
    }

    #[test]
    fn errors_explicit() {
        assert_eq!(parse(&[]), Err(DbcError::Truncated));
        assert_eq!(parse(&[0u8; 4]), Err(DbcError::Truncated));
        assert_eq!(parse(&[0u8; 0x40]), Err(DbcError::BadHeader));
        let fields = sample_fields();
        let mut bytes = build(
            &fields,
            &[vec![
                Value::Int(1),
                Value::Text("x".into()),
                Value::Int(0),
                Value::Int(1),
            ]],
        );
        // 截断数据块
        bytes.truncate(BLOCK + 10);
        assert_eq!(parse(&bytes), Err(DbcError::Truncated));
        // 不支持的字段类型
        let mut bad = build(&fields, &[]);
        bad[0x78] = 9;
        assert_eq!(parse(&bad), Err(DbcError::UnsupportedFieldType));
        // rec_sz 与描述符和不一致
        let mut bad2 = build(&fields, &[]);
        bad2[0] = 0xff;
        assert_eq!(parse(&bad2), Err(DbcError::RecordSizeMismatch));
        // 名字表被破坏
        let mut bad3 = build(&fields, &[]);
        for b in &mut bad3[0x200..0x230] {
            *b = 0;
        }
        assert_eq!(parse(&bad3), Err(DbcError::NamesNotFound));
    }

    #[test]
    fn decode_int_boundaries() {
        assert_eq!(decode_int(&[0x00, 0x00]), i64::from(i16::MIN));
        assert_eq!(decode_int(&[0xff, 0xff]), i64::from(i16::MAX));
        assert_eq!(decode_int(&[0x7f, 0xff]), -1);
        assert_eq!(decode_int(&[0x00, 0x00, 0x00, 0x00]), i64::from(i32::MIN));
        assert_eq!(decode_int(&[0xff, 0xff, 0xff, 0xff]), i64::from(i32::MAX));
        assert_eq!(decode_int(&[0x80, 0x00, 0x00, 0x02]), 2);
    }
}
