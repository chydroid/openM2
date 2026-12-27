//! fuzz-svc：周边服务确定性模糊测试（BK-01，扩展 fuzz 覆盖到 listsrv/update/tools 解析入口）。
//!
//! 用法：cargo run -p xtask -- fuzz-svc [--cases N] [--seed S]
//!
//! 覆盖的纯解析入口：
//! - `openm2_listsrv::{parse_list, parse_setup, gbk_to_utf8}`
//! - `openm2_update::parse_serverinfo`
//! - `openm2_tools::{import_ini::parse_ini, merge_zone::ZoneData::parse, ipdb::IpDb::parse,
//!   convert_dbc::parse}`
//! - `openm2_center::parse_gate_list`（!GateList.ini 段/端口）
//! - `openm2_assets::parse_pak_txt`（pak.txt 路径|口令）
//! - `openm2_log::LogRecord::parse_line`（JSON-lines 日志记录）
//! - `openm2_launchgen::{Wizard::validate, render_config_ini, render_gui_config_ini,
//!   render_config_txt, render_serverinfo, render_list, to_gbk}`（登录器配置生成）
//! - `openm2_gate::IpBlocklist::parse`（反外挂 IP 精确/段前缀名单）
//! - `openm2_plugin_sdk::{parse_payload, encode_payload}`（插件事件 payload 编解码）
//! - `openm2_assets::{Wzl::from_bytes, Pak::from_bytes, pak_optimize}`（openwzl/openpak 容器）
//! - `openm2_tools::weapon_sound::SoundTable::{from_bytes, from_text}`（OWSD 声效表）
//! - `openm2_tools::import_ini::{decode_gbk, import_bytes, IniKind::from_arg}`（GBK→TOML 导入）
//! - `openm2_tools::{filter_edit, doctor}`（词表编辑/开区体检纯逻辑）
//! - `openm2_tools::ipdb::{parse_version_date, IpDb::ip_from_str, decide_upgrade}`（IP 库辅助）
//! - `openm2_assets::import_user_pak`（用户自备 openpak 展开为 Sprite 索引）
//! - `openm2_center::Topology` JSON 解析与 `validate`（多区端口拓扑自检）
//! - `openm2_login::LoginConfig::from_ini_str`（Logsrv.ini [Server] 开关解析）
//! - `openm2_client::settings::Settings::from_json`（客户端设置 JSON 加载+规范化）
//! - `openm2_core::{StdItem, ItemInstance, Direction}`（物品域校验与八方向代数）
//! - `openm2_login::policy::{validate_registration, check_banned_words}`（注册字段校验）
//!
//! 不变量：任意输入不得 panic；`parse_ini`/`parse_list` 确定性（同输入同输出）；
//! `ZoneData::parse` 成功时导出→再解析往返一致；GBK 转码任意字节不 panic；
//! launchgen 合法配置的 `render_list` 产物可被 `parse_list` 接受；
//! `parse_payload` 与 `encode_payload` 往返一致；合法 Wzl/Pak/SoundTable
//! 序列化→解析往返一致，`pak_optimize` 产物可再解析且内容不变；
//! `filter_edit::add` 幂等、`remove` 后词表不含该词；`import_bytes` 确定性；
//! 合法 IP 四段串 `ip_from_str` 往返一致；`decide_upgrade` 自比对不升级；
//! `import_user_pak` 合法 pak 展开精灵数 = 图像总数且像素尺寸一致；
//! 合法 Topology 序列化→解析→`validate` 结果确定，同输入 `validate` 不变；
//! `LoginConfig::from_ini_str` 确定性且不 panic；`Settings::from_json` 规范化幂等，
//! 规范化后序列化→再加载往返一致；合法 Settings 样本往返一致且 sanitize
//! 钳制不变量成立（scale/音量/分辨率/键位）；`from_std` 成功实例必过 validate
//! 且满耐久不损坏；Direction 字节/位移往返与 opposite 对合；注册校验确定性。
//! 确定性：xorshift64 PRNG（固定种子），同 seed 输出逐位可复现。

use openm2_assets::{Image, Pak, PakFile, Wzl, import_user_pak, pak_optimize, parse_pak_txt};
use openm2_center::{SharedConfig, Topology, ZoneConfig, parse_gate_list};
use openm2_client::settings::Settings;
use openm2_core::{Direction, ItemId, ItemInstance, StdItem};
use openm2_gate::IpBlocklist;
use openm2_launchgen::{
    Step1, Step2, Step3, Wizard, render_config_ini, render_config_txt, render_gui_config_ini,
    render_list, render_serverinfo, to_gbk,
};
use openm2_listsrv::{gbk_to_utf8, parse_list, parse_setup};
use openm2_log::LogRecord;
use openm2_login::LoginConfig;
use openm2_login::Registration;
use openm2_login::policy::{check_banned_words, validate_registration};
use openm2_plugin_sdk::{encode_payload, parse_payload};
use openm2_tools::convert_dbc;
use openm2_tools::import_ini::{IniKind, decode_gbk, import_bytes, parse_ini};
use openm2_tools::ipdb::{IpDb, UpgradeDecision, decide_upgrade, parse_version_date};
use openm2_tools::merge_zone::ZoneData;
use openm2_tools::weapon_sound::{SoundEntry, SoundTable};
use openm2_tools::{doctor, filter_edit};
use openm2_update::parse_serverinfo;

const DEFAULT_CASES: usize = 5_000;
const DEFAULT_SEED: u64 = 0x5eed_7376_6300_0001;

/// 确定性 xorshift64 PRNG。
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed.max(1))
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn pick(&mut self, n: usize) -> usize {
        if n == 0 {
            0
        } else {
            (self.next_u64() % n as u64) as usize
        }
    }

    fn byte(&mut self) -> u8 {
        self.next_u64() as u8
    }
}

const LIST_TOKENS: &[&str] = &[
    "[Server]",
    "[server]",
    "[Other]",
    ";comment",
    "",
    "251=group|",
    "-1=t|",
    "abc=title|name|1.2.3.4|7100|1||7000|0|0",
    "0=t|n|ip|80|0|m|0|0|0",
    "0=t|n||80|0|m|0|0|0",
    "0=t|n|ip|99999|0|m|0|0|0",
    "0=t|n|ip|80|2|m|0|0|0",
    "0=t|n|ip|80|0|m|0|0",
    "0=t|n|ip|80|0|m|0|0|0|extra",
    "0",
    "=",
    "|",
    "255",
    "0=t|n|ip|80|1|m|7000|9|3",
];

const SERVERINFO_TOKENS: &[&str] = &[
    ";comment",
    "",
    "1.2.3.4:7000",
    "1.2.3.4:7000 高防",
    "1.2.3.4:7000 电信",
    "1.2.3.4:7000 联通",
    ":7000",
    "1.2.3.4:",
    "1.2.3.4:99999",
    "host:80 kw",
    "   ",
    "a:b:c",
    "1.2.3.4:7000 未知",
];

const INI_TOKENS: &[&str] = &[
    "[setup]",
    "[Setup]",
    "[Server]",
    "[DB]",
    "[Integer]",
    "[Other]",
    "ServerPort=7000",
    "EmptyLinkTime=5",
    "Key=Value",
    "ControlPassword=secret",
    "=v",
    "k=",
    "noequals",
    ";comment",
    "#comment",
    "[unclosed",
    "[]",
];

const ZONE_TOKENS: &[&str] = &[
    "account|alice|100",
    "char|hero|alice|10",
    "guild|g|alice|5|alice,bob",
    "guild|g|alice|5|",
    "account|b|notnum",
    "char|c|a|x",
    "unknown|x",
    "account||0",
    "char|||1",
    "account|a|1|extra",
    "",
    "   ",
];

const GATELIST_TOKENS: &[&str] = &[
    "[GateDBPort0]",
    "[GateDBPort1]",
    "[GateDBPort8]",
    "[GateDBPort9]",
    "[GateDBPort255]",
    "[GateDBPort]",
    "[GateDBPortx]",
    "[Other]",
    "[unclosed",
    "7000",
    "0",
    "0=7000",
    "1=7001",
    "x=7000",
    "0=99999",
    "65535",
    "65536",
    "-1",
    "abc",
    ";comment",
    "#comment",
    "",
    "   ",
];

const PAKTXT_TOKENS: &[&str] = &[
    "data/a.wzl",
    "data/a.wzl|secret",
    "data/a.wzl|",
    "|secret",
    "|",
    "#comment",
    ";comment",
    "",
    "   ",
    "a|b|c",
    "  spaced  |  pw  ",
];

const LOG_TOKENS: &[&str] = &[
    r#"{"ts":1,"category":"login"}"#,
    r#"{"ts":1,"category":"chat","level":"warn","account":"a","char":"H","map":"0","conn_id":42,"message":"m","extra":{"k":1}}"#,
    r#"{"ts":1,"category":"hack"}"#,
    r#"{"ts":1,"category":"login","level":"fatal"}"#,
    r#"{"ts":"x","category":"login"}"#,
    r#"{"category":"login"}"#,
    r#"{}"#,
    r#"[]"#,
    r#"null"#,
    "not json",
    "",
    "   ",
    r#"{"ts":1,"category":"login","extra":[1,2,3]}"#,
];

const LG_NAME_TOKENS: &[&str] = &["OpenM2", "", "  ", "a|b", "中文名", "a=b"];
const LG_HOST_TOKENS: &[&str] = &["127.0.0.1", "", "bad host", "a=b", "1.2.3.4", "a|b"];
const LG_PORT_TOKENS: &[u16] = &[0, 1, 7000, 65535];
const LG_ENDPOINT_TOKENS: &[&str] = &[
    "127.0.0.1:1923",
    "bad",
    ":0",
    "1.2.3.4:0",
    "1.2.3.4:99999",
    "1.2.3.4:7008",
    "",
];
const LG_URL_TOKENS: &[&str] = &[
    "http://127.0.0.1/Config.txt",
    "https://example.invalid/c",
    "ftp://x",
    "",
];
const LG_TEXT_TOKENS: &[&str] = &["OpenM2", "", "  ", "a|b", "http://example.invalid"];
const LG_PAK_TOKENS: &[&str] = &["NewopUI.Pak", "", "  ", "a b", "a|b", "a=b"];

const IPLIST_TOKENS: &[&str] = &[
    "127.0.0.1",
    "10.0.0.1",
    "#comment",
    "",
    "   ",
    "not-an-ip",
    "::1",
    "999.999.999.999",
    "10.",
    "10.0.",
    "1.2.3.4 extra",
];

// 字段内不洒 `\t`（encode_payload 契约：字段以 `\t` 分隔）。
const PAYLOAD_FIELD_TOKENS: &[&str] = &["", "alice", "100", "levelup", "中文字段"];

const REG_TOKENS: &[&str] = &[
    "",
    "abc",
    "tester01",
    "pass123",
    "aaaa",
    "123456",
    "abcdefg",
    "bad name",
    "有中文",
    "admin001",
    "a_b",
    "TESTER01",
];

const SETTINGS_TOKENS: &[&str] = &[
    "{",
    "}",
    "\"scale\":",
    "\"resolution\":",
    "\"master_volume\":",
    "\"key_up\":",
    "\"w\"",
    "\"\"",
    "0.1",
    "9.5",
    "100",
    "255",
    "[1280,720]",
    "[800,600]",
    "null",
    "",
    ",",
    ":",
    "not-json",
];

const TOPO_TOKENS: &[&str] = &[
    "{",
    "}",
    "[",
    "]",
    "\"shared\"",
    "\"zones\"",
    "\"login_client_port\"",
    "7000",
    "0",
    "99999",
    "-1",
    "\"x\"",
    ",",
    ":",
    "not-json",
];

const WORD_TOKENS: &[&str] = &[
    "",
    "  ",
    "#note",
    ";note",
    "BadWord",
    "badword",
    "外挂",
    "  Speed  ",
    "speed",
    "admin",
];

const CONFIG_TOKENS: &[&str] = &[
    "[a]",
    "b = 1",
    "x = \"s\"",
    "a.b = 2",
    "[x]",
    "y = true",
    "not toml =",
    "",
    "#c",
];

const KIND_TOKENS: &[&str] = &[
    "gate",
    "login",
    "db",
    "m2",
    "update-gate",
    "updategate",
    "bogus",
    "",
];

const VERSION_TOKENS: &[&str] = &[
    "2023年05月24日IP数据",
    "2023年13月01日",
    "2023年05月32日",
    "年",
    "2023年月日",
    "abc年1月1日",
    "2023年05月24日",
    "",
];

const IP_TOKENS: &[&str] = &[
    "1.2.3.4",
    "255.255.255.255",
    "256.1.1.1",
    "1.2.3",
    "1.2.3.4.5",
    "a.b.c.d",
    "",
    "0.0.0.0",
    "1.2.3.4 ",
    " 1.2.3.4",
];

const SOUND_TOKENS: &[&str] = &[
    "1=10",
    "2=20",
    "1=10",
    "1=99",
    "#comment",
    "",
    "   ",
    "x=1",
    "1=x",
    "1=4294967296",
    "noequals",
    " 3 = 30 ",
];

/// 构造合法 openwzl（title ASCII ≤ 20，图像 1..=3 幅，尺寸 1..=8）。
fn gen_wzl(rng: &mut Rng) -> Wzl {
    let n = 1 + rng.pick(3);
    let mut images = Vec::with_capacity(n);
    for _ in 0..n {
        let w = (1 + rng.pick(8)) as u16;
        let h = (1 + rng.pick(8)) as u16;
        let mut rgba = Vec::with_capacity(usize::from(w) * usize::from(h) * 4);
        for _ in 0..usize::from(w) * usize::from(h) {
            rgba.extend_from_slice(&[rng.byte(), rng.byte(), rng.byte(), 255]);
        }
        images.push(Image {
            w,
            h,
            px: rng.byte() as i16 - 64,
            py: rng.byte() as i16 - 64,
            rgba,
        });
    }
    Wzl {
        title: "openm2-fuzz".into(),
        images,
    }
}

fn gen_wizard(rng: &mut Rng) -> Wizard {
    let update_addr = if rng.pick(2) == 0 {
        None
    } else {
        Some(LG_ENDPOINT_TOKENS[rng.pick(LG_ENDPOINT_TOKENS.len())].to_string())
    };
    let pak_n = rng.pick(3);
    let mut ui_paks = Vec::with_capacity(pak_n);
    for _ in 0..pak_n {
        ui_paks.push(LG_PAK_TOKENS[rng.pick(LG_PAK_TOKENS.len())].to_string());
    }
    Wizard {
        s1: Step1 {
            name: LG_NAME_TOKENS[rng.pick(LG_NAME_TOKENS.len())].to_string(),
            ip: LG_HOST_TOKENS[rng.pick(LG_HOST_TOKENS.len())].to_string(),
            port: LG_PORT_TOKENS[rng.pick(LG_PORT_TOKENS.len())],
        },
        s2: Step2 {
            list_addr: LG_ENDPOINT_TOKENS[rng.pick(LG_ENDPOINT_TOKENS.len())].to_string(),
            config_url: LG_URL_TOKENS[rng.pick(LG_URL_TOKENS.len())].to_string(),
            update_addr,
        },
        s3: Step3 {
            shortcut: LG_TEXT_TOKENS[rng.pick(LG_TEXT_TOKENS.len())].to_string(),
            homepage: LG_TEXT_TOKENS[rng.pick(LG_TEXT_TOKENS.len())].to_string(),
            notice: LG_TEXT_TOKENS[rng.pick(LG_TEXT_TOKENS.len())].to_string(),
            windowed: rng.pick(2) == 0,
            multi_open: rng.pick(18) as u8,
            ui_paks,
        },
    }
}

fn gen_lines(rng: &mut Rng, tokens: &[&str], max_parts: usize) -> String {
    let parts = rng.pick(max_parts);
    let mut s = String::new();
    for i in 0..parts {
        if i > 0 {
            s.push_str(if rng.pick(2) == 0 { "\n" } else { "\r\n" });
        }
        s.push_str(tokens[rng.pick(tokens.len())]);
        if rng.pick(4) == 0 {
            let n = rng.pick(5);
            for _ in 0..n {
                s.push(rng.byte() as char);
            }
        }
    }
    s
}

fn gen_bytes(rng: &mut Rng, max_len: usize) -> Vec<u8> {
    let n = rng.pick(max_len);
    let mut v = Vec::with_capacity(n);
    for _ in 0..n {
        v.push(rng.byte());
    }
    v
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Stats {
    inputs: usize,
    list_ok: usize,
    list_rejected: usize,
    serverinfo_ok: usize,
    serverinfo_rejected: usize,
    ini_parsed: usize,
    zone_ok: usize,
    zone_rejected: usize,
    zone_roundtrips: usize,
    dbc_ok: usize,
    dbc_rejected: usize,
    gate_ok: usize,
    gate_rejected: usize,
    pak_parsed: usize,
    log_ok: usize,
    log_rejected: usize,
    lg_valid: usize,
    lg_invalid: usize,
    lg_rendered: usize,
    ip_lists_parsed: usize,
    payload_roundtrips: usize,
    wzl_ok: usize,
    wzl_rejected: usize,
    pak_ok: usize,
    pak_rejected: usize,
    container_roundtrips: usize,
    sound_ok: usize,
    sound_rejected: usize,
    sound_roundtrips: usize,
    gbk_decoded: usize,
    filter_edits: usize,
    doctor_checks: usize,
    ini_imports: usize,
    ip_helpers: usize,
    user_pak_ok: usize,
    user_pak_rejected: usize,
    user_pak_sprites: usize,
    topology_ok: usize,
    topology_rejected: usize,
    topology_valid: usize,
    topology_invalid: usize,
    login_cfg_parsed: usize,
    settings_ok: usize,
    settings_fallback: usize,
    settings_roundtrips: usize,
    settings_valid: usize,
    item_checks: usize,
    direction_checks: usize,
    reg_ok: usize,
    reg_rejected: usize,
    banned_checks: usize,
}

fn exercise(rng: &mut Rng, stats: &mut Stats) {
    stats.inputs += 1;

    // 1) listsrv 列表解析：确定性 + 不 panic。
    let list_text = gen_lines(rng, LIST_TOKENS, 8);
    let a = parse_list(&list_text);
    let b = parse_list(&list_text);
    assert_eq!(a, b, "parse_list must be deterministic");
    if a.is_ok() {
        stats.list_ok += 1;
    } else {
        stats.list_rejected += 1;
    }

    // 2) listsrv setup.ini 解析任意字节 + GBK 转码不 panic。
    let setup_bytes = gen_bytes(rng, 64);
    let _ = parse_setup(&setup_bytes);
    let _ = gbk_to_utf8(&setup_bytes);

    // 3) update serverinfo 线路解析。
    let si = gen_lines(rng, SERVERINFO_TOKENS, 8);
    if parse_serverinfo(&si).is_ok() {
        stats.serverinfo_ok += 1;
    } else {
        stats.serverinfo_rejected += 1;
    }

    // 4) tools import-ini 解析：确定性。
    let ini_text = gen_lines(rng, INI_TOKENS, 10);
    let i1 = parse_ini(&ini_text);
    let i2 = parse_ini(&ini_text);
    assert_eq!(i1, i2, "parse_ini must be deterministic");
    stats.ini_parsed += 1;

    // 5) tools merge_zone 交换格式：解析 + 归一化后幂等不变量。
    //    注：`lines()` 会剥掉行尾 `\r`，故含 `\r` 后缀的字段在首轮文本往返中会归一化；
    //    这里断言真正的语义不变量：经一轮 export→parse 归一化后，再往返逐字一致。
    let zone_text = gen_lines(rng, ZONE_TOKENS, 8);
    match ZoneData::parse(&zone_text) {
        Ok(z) => {
            stats.zone_ok += 1;
            let exported = z.export();
            let reparsed = ZoneData::parse(&exported).expect("zone export must reparse");
            let exported2 = reparsed.export();
            let reparsed2 = ZoneData::parse(&exported2).expect("zone export2 must reparse");
            assert_eq!(exported2, exported2.clone(), "sanity");
            assert_eq!(reparsed2.export(), exported2, "zone export must be stable");
            assert_eq!(reparsed2, reparsed, "zone data must be stable");
            stats.zone_roundtrips += 1;
        }
        Err(_) => stats.zone_rejected += 1,
    }

    // 6) tools convert_dbc / ipdb 二进制解析不 panic。
    let dbc = gen_bytes(rng, 80);
    if convert_dbc::parse(&dbc).is_ok() {
        stats.dbc_ok += 1;
    } else {
        stats.dbc_rejected += 1;
    }
    let ipdb = gen_bytes(rng, 80);
    let _ = IpDb::parse(&ipdb);
    let _ = dbc.is_empty() && ipdb.is_empty();

    // 7) center !GateList.ini 解析：确定性 + 不 panic。
    let gate_text = gen_lines(rng, GATELIST_TOKENS, 8);
    let g1 = parse_gate_list(&gate_text);
    let g2 = parse_gate_list(&gate_text);
    assert_eq!(g1, g2, "parse_gate_list must be deterministic");
    if g1.is_ok() {
        stats.gate_ok += 1;
    } else {
        stats.gate_rejected += 1;
    }

    // 8) assets pak.txt 解析：确定性 + 不 panic。
    let pak_text = gen_lines(rng, PAKTXT_TOKENS, 8);
    let p1 = parse_pak_txt(&pak_text);
    let p2 = parse_pak_txt(&pak_text);
    assert_eq!(p1, p2, "parse_pak_txt must be deterministic");
    stats.pak_parsed += 1;

    // 9) log JSON-lines 记录解析：不 panic + 合法记录往返一致。
    let log_line = LOG_TOKENS[rng.pick(LOG_TOKENS.len())].to_string();
    match LogRecord::parse_line(&log_line) {
        Ok(rec) => {
            stats.log_ok += 1;
            let back = LogRecord::parse_line(&rec.to_line()).expect("log record roundtrip");
            assert_eq!(back, rec, "log record roundtrip mismatch");
        }
        Err(_) => stats.log_rejected += 1,
    }

    // 10) launchgen 登录器配置生成：validate 不 panic；合法配置的 render 产物可被
    //     listsrv/parse_ini 接受，且 GBK 转码不 panic。
    let w = gen_wizard(rng);
    match w.validate() {
        Ok(()) => {
            stats.lg_valid += 1;
            let ini = render_config_ini(&w);
            let _ = parse_ini(&ini);
            let _ = render_gui_config_ini(&w);
            let _ = render_config_txt(&w);
            let _ = render_serverinfo(&w);
            let list = render_list(&w);
            assert!(
                parse_list(&list).is_ok(),
                "launchgen list.txt must be accepted by parse_list"
            );
            let _ = to_gbk(&list);
            stats.lg_rendered += 1;
        }
        Err(_) => stats.lg_invalid += 1,
    }

    // 11) gate 反外挂 IP 名单解析：确定性 + 任意查询不 panic。
    let exact_txt = gen_lines(rng, IPLIST_TOKENS, 8);
    let area_txt = gen_lines(rng, IPLIST_TOKENS, 8);
    let bl = IpBlocklist::parse(&exact_txt, &area_txt);
    let bl2 = IpBlocklist::parse(&exact_txt, &area_txt);
    for probe in ["127.0.0.1", "10.0.0.1", "10.0.5.5", "192.168.1.1"] {
        let ip: std::net::IpAddr = probe.parse().expect("probe ip");
        assert_eq!(
            bl.is_blocked(ip),
            bl2.is_blocked(ip),
            "IpBlocklist must be deterministic"
        );
    }
    assert_eq!(bl.is_empty(), bl2.is_empty());
    stats.ip_lists_parsed += 1;

    // 12) plugin-sdk payload 编解码：确定性 + encode→parse 往返一致。
    let field_n = rng.pick(5);
    let mut fields: Vec<&str> = Vec::with_capacity(field_n);
    for _ in 0..field_n {
        fields.push(PAYLOAD_FIELD_TOKENS[rng.pick(PAYLOAD_FIELD_TOKENS.len())]);
    }
    let encoded = encode_payload(&fields);
    let decoded = parse_payload(&encoded);
    let decoded2 = parse_payload(&encoded);
    assert_eq!(decoded, decoded2, "parse_payload must be deterministic");
    if encoded.is_empty() {
        // `parse_payload("")` 契约返回空列表（而非 [""]）。
        assert!(decoded.is_empty(), "empty payload must decode to no fields");
    } else {
        assert_eq!(decoded, fields, "encode→parse payload roundtrip mismatch");
    }
    // 含 `\t` 的任意原串只要求不 panic + 确定性。
    let raw = gen_lines(rng, PAYLOAD_FIELD_TOKENS, 6);
    let raw_a = parse_payload(&raw);
    let raw_b = parse_payload(&raw);
    assert_eq!(
        raw_a, raw_b,
        "parse_payload must be deterministic on raw text"
    );
    let _ = parse_payload("a\tb\t\t");
    stats.payload_roundtrips += 1;

    // 13) assets openwzl/openpak 容器：任意字节不 panic；合法容器往返一致，
    //     pak_optimize 产物可再解析且内容不变。
    let wzl_bytes = gen_bytes(rng, 128);
    if Wzl::from_bytes(&wzl_bytes).is_ok() {
        stats.wzl_ok += 1;
    } else {
        stats.wzl_rejected += 1;
    }
    let pak_bytes = gen_bytes(rng, 128);
    if Pak::from_bytes(&pak_bytes).is_ok() {
        stats.pak_ok += 1;
    } else {
        stats.pak_rejected += 1;
    }
    let _ = pak_optimize(&pak_bytes);
    let wzl = gen_wzl(rng);
    let wzl_wire = wzl.to_bytes().expect("valid wzl must serialize");
    assert_eq!(
        Wzl::from_bytes(&wzl_wire).expect("wzl roundtrip"),
        wzl,
        "wzl roundtrip mismatch"
    );
    let pak = Pak {
        entries: vec![
            PakFile {
                name: "a.wzl".into(),
                wzl: wzl.clone(),
            },
            PakFile {
                name: "b.wzl".into(),
                wzl,
            },
        ],
    };
    let pak_wire = pak.to_bytes().expect("valid pak must serialize");
    assert_eq!(
        Pak::from_bytes(&pak_wire).expect("pak roundtrip"),
        pak,
        "pak roundtrip mismatch"
    );
    let (optimized, _saved) = pak_optimize(&pak_wire).expect("pak_optimize on valid pak");
    assert_eq!(
        Pak::from_bytes(&optimized).expect("optimized pak must reparse"),
        pak,
        "pak_optimize must preserve content"
    );
    stats.container_roundtrips += 1;

    // 14) tools weapon_sound：任意字节/文本不 panic；合法表双格式往返一致。
    let sound_bytes = gen_bytes(rng, 64);
    let _ = SoundTable::from_bytes(&sound_bytes);
    let sound_text = gen_lines(rng, SOUND_TOKENS, 8);
    match SoundTable::from_text(&sound_text) {
        Ok(t) => {
            stats.sound_ok += 1;
            let back = SoundTable::from_bytes(&t.to_bytes()).expect("sound bytes roundtrip");
            assert_eq!(back, t, "sound bytes roundtrip mismatch");
            let back2 = SoundTable::from_text(&t.to_text()).expect("sound text roundtrip");
            assert_eq!(back2, t, "sound text roundtrip mismatch");
            stats.sound_roundtrips += 1;
        }
        Err(_) => stats.sound_rejected += 1,
    }
    let valid = SoundTable::new(vec![SoundEntry {
        weapon: rng.byte() as u32,
        sound: rng.byte() as u32,
    }])
    .expect("single entry table");
    assert_eq!(
        SoundTable::from_bytes(&valid.to_bytes()).expect("valid sound roundtrip"),
        valid
    );

    // 15) tools decode_gbk：任意字节不 panic + 确定性。
    let gbk_bytes = gen_bytes(rng, 64);
    assert_eq!(
        decode_gbk(&gbk_bytes),
        decode_gbk(&gbk_bytes),
        "decode_gbk must be deterministic"
    );
    stats.gbk_decoded += 1;

    // 16) tools filter_edit：add 幂等、remove 后词表不含该词、list 确定性。
    let word_text = gen_lines(rng, WORD_TOKENS, 6);
    let word = WORD_TOKENS[rng.pick(WORD_TOKENS.len())];
    assert_eq!(
        filter_edit::list(&word_text),
        filter_edit::list(&word_text),
        "filter list must be deterministic"
    );
    let added = filter_edit::add(&word_text, word);
    assert_eq!(
        filter_edit::add(&added, word),
        added,
        "filter add must be idempotent"
    );
    let removed = filter_edit::remove(&added, word);
    let w = word.trim().to_ascii_lowercase();
    assert!(
        !filter_edit::list(&removed).contains(&w),
        "filter remove must drop the word"
    );
    stats.filter_edits += 1;

    // 17) tools doctor：任意端口/配置/词表输入不 panic；summarize 与逐项一致。
    let n_ports = rng.pick(6);
    let ports: Vec<(String, u16)> = (0..n_ports)
        .map(|i| (format!("p{i}"), (rng.next_u64() & 0xffff) as u16))
        .collect();
    let mut checks = doctor::check_ports(&ports);
    checks.push(doctor::check_config(
        "fuzz",
        &gen_lines(rng, CONFIG_TOKENS, 4),
        &["a.b", "x"],
    ));
    checks.push(doctor::check_wordlist("fuzz", &word_text));
    let (healthy, report) = doctor::summarize(&checks);
    assert_eq!(healthy, checks.iter().all(|c| c.ok));
    assert!(report.contains("doctor:"));
    stats.doctor_checks += 1;

    // 18) tools import_bytes：任意 GBK 字节 × 任意 kind 不 panic + 确定性。
    let kind = [
        IniKind::Gate,
        IniKind::Login,
        IniKind::Db,
        IniKind::M2,
        IniKind::UpdateGate,
    ][rng.pick(5)];
    let ini_bytes = gen_bytes(rng, 96);
    let r1 = import_bytes(&ini_bytes, kind);
    let r2 = import_bytes(&ini_bytes, kind);
    assert_eq!(
        r1.toml_text, r2.toml_text,
        "import_bytes must be deterministic"
    );
    assert_eq!(r1.dropped_keys, r2.dropped_keys);
    let _ = IniKind::from_arg(KIND_TOKENS[rng.pick(KIND_TOKENS.len())]);
    stats.ini_imports += 1;

    // 19) tools ipdb 辅助：版本日期/IP 串解析不 panic；合法四段串往返；自比对不升级。
    let _ = parse_version_date(VERSION_TOKENS[rng.pick(VERSION_TOKENS.len())]);
    let ip_s = IP_TOKENS[rng.pick(IP_TOKENS.len())];
    if let Some(v) = IpDb::ip_from_str(ip_s) {
        let fmt = format!(
            "{}.{}.{}.{}",
            v >> 24,
            (v >> 16) & 255,
            (v >> 8) & 255,
            v & 255
        );
        assert_eq!(IpDb::ip_from_str(&fmt), Some(v), "ip_from_str roundtrip");
    }
    let ipdb_bytes = gen_bytes(rng, 96);
    if let Ok(db) = IpDb::parse(&ipdb_bytes) {
        let (decision, _) = decide_upgrade(&db, &db.clone());
        assert_eq!(
            decision,
            UpgradeDecision::NoUpgrade,
            "self-compare must not upgrade"
        );
        let _ = parse_version_date(&db.version);
    }
    stats.ip_helpers += 1;

    // 20) assets import_user_pak：任意字节不 panic；合法 pak 展开精灵数=图像总数。
    let user_bytes = gen_bytes(rng, 128);
    if import_user_pak(&user_bytes).is_ok() {
        stats.user_pak_ok += 1;
    } else {
        stats.user_pak_rejected += 1;
    }
    let sprites = import_user_pak(&pak_wire).expect("valid pak must import");
    let total: usize = pak.entries.iter().map(|f| f.wzl.images.len()).sum();
    assert_eq!(sprites.len(), total, "import_user_pak sprite count");
    for s in sprites.values() {
        assert_eq!(
            s.pixels.len(),
            (s.width * s.height * 4) as usize,
            "sprite pixel buffer size"
        );
    }
    stats.user_pak_sprites += sprites.len();

    // 21) center Topology JSON：任意文本不 panic；合法拓扑序列化→解析→
    //     validate 确定性（同输入同校验结果）。
    let topo_text = gen_lines(rng, TOPO_TOKENS, 6);
    if serde_json::from_str::<Topology>(&topo_text).is_ok() {
        stats.topology_ok += 1;
    } else {
        stats.topology_rejected += 1;
    }
    let topo = gen_topology(rng);
    let json = serde_json::to_string(&topo).expect("topology must serialize");
    let back: Topology = serde_json::from_str(&json).expect("topology must parse");
    assert_eq!(back, topo, "topology roundtrip mismatch");
    let errs = back.validate();
    assert_eq!(
        back.validate(),
        errs,
        "topology validate must be deterministic"
    );
    if errs.is_empty() {
        stats.topology_valid += 1;
    } else {
        stats.topology_invalid += 1;
    }
    // 任意乱码文本不得 panic（TopologyError 为枚举值，不是 panic）。
    let _ = serde_json::from_str::<Topology>("{\"shared\":{},\"zones\":[{}]}");
    let _ = serde_json::from_str::<Topology>("not-json");

    // 22) login 配置 INI：任意文本不 panic；同输入解析结果一致。
    let login_text = gen_lines(rng, INI_TOKENS, 10);
    let lc1 = LoginConfig::from_ini_str(&login_text);
    let lc2 = LoginConfig::from_ini_str(&login_text);
    assert_eq!(lc1, lc2, "LoginConfig::from_ini_str must be deterministic");
    stats.login_cfg_parsed += 1;

    // 23) client 设置 JSON：任意文本不 panic；规范化幂等；序列化→再加载往返一致。
    let set_text = gen_lines(rng, SETTINGS_TOKENS, 10);
    let s1 = Settings::from_json(&set_text);
    let mut s2 = s1.clone();
    s2.sanitize();
    assert_eq!(s1, s2, "Settings::from_json must return sanitized settings");
    let s3 = Settings::from_json(&s1.to_json());
    assert_eq!(s1, s3, "Settings json roundtrip mismatch");
    if s1 == Settings::default() {
        stats.settings_fallback += 1;
    } else {
        stats.settings_ok += 1;
    }
    stats.settings_roundtrips += 1;

    // 24) 合法 Settings 样本：序列化→from_json 往返一致，且 sanitize 不变量成立
    //     （scale 钳制 0.5..=4.0、音量 ≤100、分辨率在预设内、键位单字符小写）。
    let mut raw = gen_settings(rng);
    let wire = raw.to_json();
    let loaded = Settings::from_json(&wire);
    raw.sanitize();
    assert_eq!(loaded, raw, "valid settings json roundtrip mismatch");
    assert!((0.5..=4.0).contains(&loaded.scale), "scale clamp");
    assert!(loaded.master_volume <= 100, "volume clamp");
    assert!(
        openm2_client::settings::RESOLUTIONS.contains(&loaded.resolution),
        "resolution preset"
    );
    for k in [
        &loaded.key_up,
        &loaded.key_down,
        &loaded.key_left,
        &loaded.key_right,
        &loaded.key_attack,
        &loaded.key_items,
        &loaded.key_social,
    ] {
        assert_eq!(k.chars().count(), 1, "key single char");
        assert_eq!(k, &k.to_ascii_lowercase(), "key lowercase");
    }
    stats.settings_valid += 1;

    // 25) core 物品域：StdItem 校验确定性；from_std 成功实例必过 validate、
    //     满耐久且不损坏。
    let def = StdItem {
        std_idx: rng.pick(4) as u32,
        name: REG_TOKENS[rng.pick(REG_TOKENS.len())].to_string(),
        weight: rng.byte(),
        dura_max: rng.pick(6000) as u16,
        stackable: rng.pick(2) == 0,
        overlap: rng.pick(4) as u32,
    };
    let dv = def.validate();
    assert_eq!(
        def.validate(),
        dv,
        "StdItem::validate must be deterministic"
    );
    let count = rng.pick(6) as u32;
    if let Ok(inst) = ItemInstance::from_std(ItemId(1), &def, count) {
        assert!(inst.validate().is_ok(), "from_std instance must validate");
        assert_eq!(inst.dura, def.dura_max, "from_std full durability");
        assert!(!inst.is_broken(), "fresh instance must not be broken");
    }
    stats.item_checks += 1;

    // 26) Direction 代数：字节↔方向往返、opposite 对合、delta↔from_delta 往返；
    //     非法字节（≥8）与 (0,0) 位移拒绝。
    let b = rng.byte();
    match Direction::from_u8(b) {
        Some(d) => {
            assert_eq!(d.as_u8(), b, "direction byte roundtrip");
            assert_eq!(d.opposite().opposite(), d, "opposite involution");
            let (dx, dy) = d.delta();
            assert_eq!(Direction::from_delta(dx, dy), Some(d), "delta roundtrip");
        }
        None => assert!(b >= 8, "only >=8 rejected"),
    }
    assert_eq!(Direction::from_delta(0, 0), None);
    stats.direction_checks += 1;

    // 27) login 注册校验：任意字段/开关组合不 panic，同输入结果确定；
    //     禁用词检查确定性（含空词跳过语义）。
    let mut field = || REG_TOKENS[rng.pick(REG_TOKENS.len())];
    let reg = Registration {
        account: field(),
        password: field(),
        quiz1: field(),
        answer1: field(),
        quiz2: field(),
        answer2: field(),
    };
    let cfg = LoginConfig {
        disable_id_same_password: rng.pick(2) == 0,
        disable_quiz_same_answer: rng.pick(2) == 0,
        disable_password_same_chr: rng.pick(2) == 0,
        disable_password_all_num: rng.pick(2) == 0,
        disable_password_all_letter: rng.pick(2) == 0,
        ..Default::default()
    };
    let rv = validate_registration(&cfg, &reg);
    assert_eq!(
        validate_registration(&cfg, &reg),
        rv,
        "validate_registration must be deterministic"
    );
    if rv.is_ok() {
        stats.reg_ok += 1;
    } else {
        stats.reg_rejected += 1;
    }
    let words: Vec<String> = (0..rng.pick(3))
        .map(|_| REG_TOKENS[rng.pick(REG_TOKENS.len())].to_string())
        .collect();
    let bw = check_banned_words(&words, &reg);
    assert_eq!(
        check_banned_words(&words, &reg),
        bw,
        "check_banned_words must be deterministic"
    );
    stats.banned_checks += 1;
}

/// 生成确定性合法 Settings 样本（覆盖越界 scale/音量/分辨率/多字符键位，验证钳制）。
fn gen_settings(rng: &mut Rng) -> Settings {
    let keys = ["w", "A", "UP", "", "中", " "];
    let mut key = || keys[rng.pick(keys.len())].to_string();
    let scales = [0.0f32, 0.1, 0.5, 1.0, 2.5, 4.0, 9.5, -1.0];
    let resolutions = [
        (800u32, 600u32),
        (1280, 720),
        (1920, 1080),
        (0, 0),
        (9999, 9999),
    ];
    Settings {
        key_up: key(),
        key_down: key(),
        key_left: key(),
        key_right: key(),
        key_attack: key(),
        key_items: key(),
        key_social: key(),
        scale: scales[rng.pick(scales.len())],
        resolution: resolutions[rng.pick(resolutions.len())],
        master_volume: rng.byte(),
        sound_enabled: rng.pick(2) == 0,
        dark: rng.pick(2) == 0,
    }
}

/// 生成确定性 Topology 样本（端口取值覆盖 0/正常/边界，区索引 0..=9 覆盖越界）。
fn gen_topology(rng: &mut Rng) -> Topology {
    let zones: Vec<ZoneConfig> = (0..rng.pick(3))
        .map(|_| {
            let index = rng.pick(12) as u8;
            ZoneConfig {
                name: format!("z{index}"),
                index,
                sel_client_port: rng.pick(8) as u16,
                sel_server_port: rng.pick(8) as u16,
                run_client_ports: vec![rng.pick(8) as u16],
                run_server_port: rng.pick(8) as u16,
                db_port: rng.pick(8) as u16,
            }
        })
        .collect();
    Topology {
        shared: SharedConfig {
            login_client_port: rng.pick(8) as u16,
            login_server_port: rng.pick(8) as u16,
            log_port: rng.pick(8) as u16,
        },
        zones,
    }
}

fn run(cases: usize, seed: u64) -> Stats {
    let mut rng = Rng::new(seed);
    let mut stats = Stats::default();
    for _ in 0..cases {
        exercise(&mut rng, &mut stats);
    }
    stats
}

pub fn run_main(args: &[String]) -> Result<(), String> {
    let cases = args
        .iter()
        .position(|a| a == "--cases")
        .and_then(|i| args.get(i + 1))
        .and_then(|v| v.parse().ok())
        .unwrap_or(DEFAULT_CASES);
    let seed = args
        .iter()
        .position(|a| a == "--seed")
        .and_then(|i| args.get(i + 1))
        .and_then(|v| v.parse().ok())
        .unwrap_or(DEFAULT_SEED);

    let stats = std::panic::catch_unwind(|| run(cases, seed))
        .map_err(|_| "fuzz-svc: 检测到 panic（listsrv/update/tools 解析入口缺陷）".to_string())?;

    println!("fuzz-svc: cases={cases} seed={seed}");
    println!(
        "fuzz-svc: inputs={} list_ok={} list_rejected={} serverinfo_ok={} serverinfo_rejected={} ini_parsed={} zone_ok={} zone_rejected={} zone_roundtrips={} dbc_ok={} dbc_rejected={} gate_ok={} gate_rejected={} pak_parsed={} log_ok={} log_rejected={} lg_valid={} lg_invalid={} lg_rendered={} ip_lists_parsed={} payload_roundtrips={} wzl_ok={} wzl_rejected={} pak_ok={} pak_rejected={} container_roundtrips={} sound_ok={} sound_rejected={} sound_roundtrips={} gbk_decoded={} filter_edits={} doctor_checks={} ini_imports={} ip_helpers={} user_pak_ok={} user_pak_rejected={} user_pak_sprites={} topology_ok={} topology_rejected={} topology_valid={} topology_invalid={} login_cfg_parsed={} settings_ok={} settings_fallback={} settings_roundtrips={} settings_valid={} item_checks={} direction_checks={} reg_ok={} reg_rejected={} banned_checks={}",
        stats.inputs,
        stats.list_ok,
        stats.list_rejected,
        stats.serverinfo_ok,
        stats.serverinfo_rejected,
        stats.ini_parsed,
        stats.zone_ok,
        stats.zone_rejected,
        stats.zone_roundtrips,
        stats.dbc_ok,
        stats.dbc_rejected,
        stats.gate_ok,
        stats.gate_rejected,
        stats.pak_parsed,
        stats.log_ok,
        stats.log_rejected,
        stats.lg_valid,
        stats.lg_invalid,
        stats.lg_rendered,
        stats.ip_lists_parsed,
        stats.payload_roundtrips,
        stats.wzl_ok,
        stats.wzl_rejected,
        stats.pak_ok,
        stats.pak_rejected,
        stats.container_roundtrips,
        stats.sound_ok,
        stats.sound_rejected,
        stats.sound_roundtrips,
        stats.gbk_decoded,
        stats.filter_edits,
        stats.doctor_checks,
        stats.ini_imports,
        stats.ip_helpers,
        stats.user_pak_ok,
        stats.user_pak_rejected,
        stats.user_pak_sprites,
        stats.topology_ok,
        stats.topology_rejected,
        stats.topology_valid,
        stats.topology_invalid,
        stats.login_cfg_parsed,
        stats.settings_ok,
        stats.settings_fallback,
        stats.settings_roundtrips,
        stats.settings_valid,
        stats.item_checks,
        stats.direction_checks,
        stats.reg_ok,
        stats.reg_rejected,
        stats.banned_checks
    );
    println!("fuzz-svc: OK（无 panic、确定性与往返一致不变量成立）");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_run_no_panic_and_deterministic() {
        let a = run(60, 7);
        let b = run(60, 7);
        assert_eq!(a.inputs, 60);
        assert_eq!(a, b);
    }

    #[test]
    fn malformed_inputs_rejected_not_panicked() {
        assert!(parse_list("[Server]\n0=t|n|ip|80|0|m|0|0").is_err());
        assert!(parse_list("not-in-server").is_ok()); // 无 [Server] 段，忽略
        assert!(parse_serverinfo("1.2.3.4").is_err());
        assert!(ZoneData::parse("bogus|x").is_err());
        assert!(convert_dbc::parse(&[0u8; 3]).is_err());
        assert!(IpDb::parse(&[0u8; 3]).is_err());
        // 空输入不 panic。
        let _ = parse_setup(&[]);
        let _ = parse_ini("");
        let _ = gbk_to_utf8(&[0xff, 0xfe, 0x80]);
        // center/assets 解析入口。
        assert!(parse_gate_list("[GateDBPort9]\n0=7000").is_err());
        assert!(parse_gate_list("[Other]\n0=7000").is_err());
        assert!(parse_gate_list("[GateDBPort0]\n0=7000").is_ok());
        assert!(parse_pak_txt("#c\n;c\n\n").is_empty());
        assert_eq!(parse_pak_txt("a.wzl|pw").len(), 1);
        // log 记录解析。
        assert!(LogRecord::parse_line(r#"{"ts":1,"category":"login"}"#).is_ok());
        assert!(LogRecord::parse_line(r#"{"ts":1,"category":"hack"}"#).is_err());
        assert!(LogRecord::parse_line("not json").is_err());
        // launchgen 配置生成入口。
        let w = Wizard {
            s1: Step1 {
                name: "OpenM2".into(),
                ip: "127.0.0.1".into(),
                port: 7000,
            },
            s2: Step2 {
                list_addr: "127.0.0.1:1923".into(),
                config_url: "http://127.0.0.1/Config.txt".into(),
                update_addr: Some("127.0.0.1:7008".into()),
            },
            s3: Step3 {
                shortcut: "OpenM2".into(),
                homepage: "http://example.invalid".into(),
                notice: "http://example.invalid/n".into(),
                windowed: true,
                multi_open: 6,
                ui_paks: vec!["NewopUI.Pak".into()],
            },
        };
        assert!(w.validate().is_ok());
        assert!(parse_list(&render_list(&w)).is_ok());
        let mut bad = w.clone();
        bad.s1.port = 0;
        assert!(bad.validate().is_err());
        let mut bad2 = w.clone();
        bad2.s3.multi_open = 17;
        assert!(bad2.validate().is_err());
        // gate IP 名单。
        let bl = IpBlocklist::parse("127.0.0.1\nnot-an-ip", "10.0.\n");
        assert!(bl.is_blocked("127.0.0.1".parse().unwrap()));
        assert!(bl.is_blocked("10.0.5.5".parse().unwrap()));
        assert!(!bl.is_blocked("192.168.1.1".parse().unwrap()));
        assert!(IpBlocklist::parse("", "").is_empty());
        // plugin-sdk payload 编解码。
        assert!(parse_payload("").is_empty());
        assert_eq!(parse_payload("a\tb\t"), vec!["a", "b", ""]);
        assert_eq!(encode_payload(&["a", "b"]), "a\tb");
        // assets 容器。
        assert!(Wzl::from_bytes(&[]).is_err());
        assert!(Pak::from_bytes(b"XXXX").is_err());
        assert!(pak_optimize(b"XXXX").is_err());
        // weapon_sound。
        assert!(SoundTable::from_bytes(&[0u8; 3]).is_err());
        assert!(SoundTable::from_text("1=1\n1=2").is_err()); // 同武器不同声效 → Conflict
        assert!(SoundTable::from_text("bogus").is_err());
        let t = SoundTable::from_text("2=20\n1=10").unwrap();
        assert_eq!(t.entries[0].weapon, 1); // 排序
        assert_eq!(SoundTable::from_text(&t.to_text()).unwrap(), t);
        // decode_gbk 任意字节。
        let _ = decode_gbk(&[0xff, 0xfe, 0x80]);
        // tools filter_edit/doctor/import/ipdb 辅助。
        assert_eq!(filter_edit::add("a\n", "A"), "a\n"); // 大小写不敏感幂等
        assert_eq!(
            filter_edit::list(&filter_edit::remove("a\nb\n", "A")),
            vec!["b".to_string()]
        );
        assert!(
            doctor::check_ports(&[("x".into(), 0)])
                .iter()
                .all(|c| !c.ok)
        );
        assert!(!doctor::check_config("t", "not toml =", &[]).ok);
        let rep = import_bytes(b"[LoginGate]\nTitle=x\n", IniKind::Gate);
        assert!(!rep.toml_text.is_empty());
        assert_eq!(IniKind::from_arg("updategate"), Some(IniKind::UpdateGate));
        assert!(IniKind::from_arg("nope").is_none());
        assert_eq!(
            parse_version_date("2023年05月24日IP数据"),
            Some((2023, 5, 24))
        );
        assert!(parse_version_date("2023年13月01日").is_none());
        assert_eq!(IpDb::ip_from_str("1.2.3.4"), Some(0x0102_0304));
        assert!(IpDb::ip_from_str("256.1.1.1").is_none());
        // assets import_user_pak。
        assert!(import_user_pak(b"XXXX").is_err());
    }
}
