# proto 模糊测试报告（P7-T01，2026-12-27）

## 范围

覆盖 `openm2-proto` 全部解析/编解码入口：

- `sixbit`：`encode_6bit/decode_6bit`（LSB-first）、`encode_header_6bit/decode_header_6bit`（MSB-first）
- `header`：`MessageHeader::{to_bytes,from_bytes,encode,decode}`
- `frame`：`ClientFrame::{to_wire,from_wire}`、`FrameScanner::feed`（增量流切分）、`Greeting::{to_wire,from_wire}`、`gateway_wrap/gateway_unwrap`
- `sel`：`SelRequest/SelResponse::{from_wire,to_wire}`、`SelGatePeer::on_request`
- `compat`：`parse_password_frame`、`Lfm2CompatM2Peer::on_password_frame`、`Lfm2CompatM2Peer::check_config_sync`、`Lfm2CompatGatePeer::on_m2_frame`、`down_frame_gate_slot`、`parse_session_message_frame`
- `handshake`：`HandshakeState::advance_to`

## 方法

`xtask fuzz-proto`：确定性 xorshift64 PRNG（固定种子），语料池覆盖畸形长度、边界值、全 0/全 0xFF、全字节值、16B 头长度、20B greeting 长度、定界符畸形帧、有效帧、网关信封、UTF-8 文本、超限大帧。不变量：

1. 任何输入不得 panic；
2. 合法编码 → 解码须往返一致（`--check-roundtrip`）；
3. 同 seed 输出逐位可复现（确定性回归）。

## 结果

- 单测：`fuzz_proto::tests` 3 项（确定性、边界不 panic、有效输入往返一致）全绿。
- CLI 冒烟（`--cases 50000 --seed 777 --check-roundtrip`）：
  - inputs=50000，parsed_ok=107914，rejected=49909，handshake_ok=50000，handshake_err=0；
  - 同 seed 两次运行输出逐位一致；
  - 无 panic、无往返不一致。
- CI：三 OS 矩阵新增 `Proto fuzz (P7-T01)` 步骤（20000 样本，默认种子，往返校验）。

## 缺陷与修复

本轮模糊测试未发现 panic 或往返不一致缺陷。`openm2-proto` 现有解析器在畸形输入下行为稳健：

- 长度校验先行（`FrameTooShort/FrameTooLarge/BadHeaderLen`），越界字符拒绝（`InvalidSixbit`），正文含定界符拒绝（`BodyContainsDelimiter`），greeting 零尾/波动选择子校验（`BadGreeting`），compat 载荷长度校验（`BadCompatSyncLen`）。
- `FrameScanner` 对超限帧丢弃到定界符防内存膨胀；`gateway_unwrap` 对非法信封返回 None。

## 扩展：fuzz-script（BK-01，2026-12-27）

`xtask fuzz-script [--cases N] [--seed S]`：脚本层确定性模糊，覆盖
`openm2-script` 解析入口 `parse`（Mir DSL）、`parse_label`、`parse_var`、
`Program::compile`、`parse_switch_ini`（系统插件.ini 远程脚本开关）、
`VarStore::{set_int, get_int, set_str, get_str, expand}`（变量存取与 `<$…>` 展开）。
语料 = 结构化 token 组合（段入口/指令/对话/注释/畸形括号/开关 ini/变量引用）
+ 随机字节 lossy UTF-8 扰动。不变量：任意文本不得 panic；成功解析的脚本每个
section 可被 `Script::section` 回查；合法 AST 编译不 panic；`parse_switch_ini`
确定性；合法变量名 `set_*`→`get_*` 往返一致；`expand` 确定性且未知引用原样保留。

- 单测：`fuzz_script::tests::small_run_no_panic_and_deterministic`（确定性 +
  计数守恒）、`switch_ini_and_expand_contracts`（开关/展开契约）绿。
- CLI 冒烟（`--cases 20000`）：inputs=20000，parsed_ok=1343，rejected=18657，
  labels_ok=5668，vars_ok=1408，compiled_ok=1343，switch_ini=20000，
  var_roundtrips=1408，expands=20000；无 panic。
- CI：`nightly-fuzz` 任务（schedule 触发）跑 fuzz-proto 100 万样本往返校验 +
  fuzz-script 20 万样本；PR 矩阵仍跑 2 万样本 fuzz-proto。

## 扩展：fuzz-net / fuzz-db（BK-01，2026-12-27）

- `xtask fuzz-net [--cases N] [--seed S]`：覆盖 `openm2-net` 限流入口
  `TokenBucket::{new,unlimited,try_acquire}`、`IpLimiter::{new,acquire,release,count}`。
  不变量：任意容量/速率/时间序列不 panic；`unlimited` 恒放行；有限桶放行数
  ≤ 容量 + 补充量；`IpLimiter` 计数 ≤ 上限且 release 不 panic。
  CLI 冒烟（`--cases 20000 --seed 42`）：inputs=20000，bucket_allowed=613495，
  bucket_denied=16650，limiter_acquired=335232，limiter_rejected=83021；无 panic。
- `xtask fuzz-db [--cases N] [--seed S]`：覆盖 `openm2-db` 纯解析入口
  `NameFilter::from_lists`、`DenyLists::from_lists`、`Moderation::with_muted_names`
  及判定函数、`password::verify_password`（PHC 解析）。不变量：任意文本/PHC
  不 panic；空词表不命中；非法 PHC 返回 Err。
  CLI 冒烟（`--cases 5000 --seed 42`）：inputs=5000，name_blocks=1588，
  deny_hits=333，muted_hits=1771，phc_rejected=5000；无 panic。
- 单测：`fuzz_net::tests`、`fuzz_db::tests` 各 1 项（确定性 + 计数守恒）绿。
- CI：`nightly-fuzz` 任务新增 fuzz-net 10 万样本 + fuzz-db 2 万样本。

## 扩展：fuzz-m2（BK-01，2026-12-27）

`xtask fuzz-m2 [--cases N] [--seed S]`：覆盖 `openm2-m2` 纯解析入口
`Map::parse`（文本地图头/行宽/瓦片字符）与 `Deal::parse_line`（元宝流水
`seq|who|kind|amount|order_id`）。不变量：任意文本不 panic；合法地图逐格
tile/walkable 语义校验 + 越界拒绝；合法流水 `to_line`→`parse_line` 往返一致。

- 单测：`fuzz_m2::tests` 3 项（确定性 + 畸形地图拒绝 + 畸形流水拒绝）绿。
- CLI 冒烟（`--cases 20000`）：inputs=20000，maps_rejected=20000，deals_ok=71，
  deals_rejected=19929，roundtrips=20071（每 case 含 1 个构造合法地图往返）；无 panic。
- CI：`nightly-fuzz` 任务新增 fuzz-m2 2 万样本。

## 扩展：fuzz-svc（BK-01，2026-12-27）

`xtask fuzz-svc [--cases N] [--seed S]`：覆盖周边服务纯解析入口
`openm2_listsrv::{parse_list,parse_setup,gbk_to_utf8}`、
`openm2_update::parse_serverinfo`、
`openm2_tools::{import_ini::parse_ini, merge_zone::ZoneData::parse, ipdb::IpDb::parse, convert_dbc::parse}`、
`openm2_center::parse_gate_list`（!GateList.ini 段/端口）、
`openm2_assets::parse_pak_txt`（pak.txt 路径|口令）、
`openm2_log::LogRecord::parse_line`（JSON-lines 日志记录）、
`openm2_launchgen::{Wizard::validate, render_config_ini, render_gui_config_ini, render_config_txt, render_serverinfo, render_list, to_gbk}`（登录器配置生成）、
`openm2_gate::IpBlocklist::parse`（反外挂 IP 精确/段前缀名单）、
`openm2_plugin_sdk::{parse_payload, encode_payload}`（插件事件 payload 编解码）、
`openm2_assets::{Wzl::from_bytes, Pak::from_bytes, pak_optimize}`（openwzl/openpak 容器）、
`openm2_tools::weapon_sound::SoundTable::{from_bytes, from_text}`（OWSD 声效表）、
`openm2_tools::import_ini::{decode_gbk, import_bytes, IniKind::from_arg}`（GBK→TOML 导入）、
`openm2_tools::{filter_edit, doctor}`（词表编辑/开区体检纯逻辑）、
`openm2_tools::ipdb::{parse_version_date, IpDb::ip_from_str, decide_upgrade}`（IP 库辅助）、
`openm2_assets::import_user_pak`（用户自备 openpak 展开为 Sprite 索引）、
`openm2_center::Topology` JSON 解析与 `validate`（多区端口拓扑自检）、
`openm2_login::LoginConfig::from_ini_str`（Logsrv.ini [Server] 开关解析）、
`openm2_client::settings::Settings::from_json`（客户端设置 JSON 加载+规范化）、
`openm2_core::{StdItem, ItemInstance, Direction}`（物品域校验与八方向代数）、
`openm2_login::policy::{validate_registration, check_banned_words}`（注册字段校验）、
`openm2_log::nlf::{NlfRecord::{from_bytes, to_bytes, to_log_record, unix_secs}, parse_nlf, NlfStreamDecoder::{push, finish}}`
（`.nlf` 落盘二进制记录与流式分帧）、`openm2_log::parse_lfm2_datagram`（原版 UDP 裸 GBK 日志报文）。
不变量：任意输入不 panic；`parse_list`/`parse_ini`/`parse_gate_list`/`parse_pak_txt` 确定性；
GBK 转码任意字节不 panic；`ZoneData` 经一轮 export→parse 归一化后往返幂等；
合法日志记录 `to_line`→`parse_line` 往返一致；launchgen 合法配置的 `render_list` 产物可被 `parse_list` 接受；
`encode_payload`→`parse_payload` 往返一致（空编码串解为空列表）；
合法 Wzl/Pak/SoundTable 序列化→解析往返一致，`pak_optimize` 产物可再解析且内容不变；
`filter_edit::add` 幂等、`remove` 后词表不含该词；`import_bytes` 确定性；
合法 IP 四段串 `ip_from_str` 往返一致；`decide_upgrade` 自比对不升级；
`import_user_pak` 合法 pak 展开精灵数 = 图像总数且像素缓冲尺寸一致；
合法 Topology 序列化→解析→`validate` 确定，同输入 `validate` 结果不变；
`LoginConfig::from_ini_str` 确定性且不 panic；`Settings::from_json` 规范化幂等，
规范化后序列化→再加载往返一致，合法样本 sanitize 钳制不变量成立
（scale 0.5..=4.0、音量 ≤100、分辨率预设内、键位单字符小写）；
`from_std` 成功实例必过 `validate` 且满耐久不损坏；Direction 字节/位移往返与
`opposite` 对合，非法字节（≥8）与 (0,0) 位移拒绝；注册/禁用词校验确定性；
合法 `.nlf` 记录编码→解析→映射 `LogRecord`→JSON-lines 往返一致，
`NlfStreamDecoder` 整块喂入与分片喂入结果一致；合法 UDP 报文满足
`ident != 0`、`tag <= 6`、字符串 GBK 字节 ≤200、时间戳与落盘时刻一致，
且可编码为 `.nlf` 往返一致；任意字节变异与畸形 UDP/JSON-lines 不得 panic。

- **缺陷发现与修复**：`convert_dbc::parse` 在 `d.len() < hdr_sz` 时未校验即按
  `0x78 + i*2` 读字段表，样本 `len=43, index=120` 触发越界 panic。已加
  `d.len() < hdr_sz → DbcError::Truncated`（crates/tools/src/convert_dbc.rs）。
- 单测：`fuzz_svc::tests` 2 项（确定性 + 畸形输入拒绝不 panic）绿。
- CLI 冒烟（`--cases 20000`）：inputs=20000，list_ok=16714，list_rejected=3286，
  serverinfo_ok=6745，serverinfo_rejected=13255，ini_parsed=20000，zone_ok=5798，
  zone_rejected=14202，zone_roundtrips=5798，dbc_ok=0，dbc_rejected=20000，
  gate_ok=3333，gate_rejected=16667，pak_parsed=20000，log_ok=4767，
  log_rejected=15233，lg_valid=60，lg_invalid=19940，lg_rendered=60，
  ip_lists_parsed=20000，payload_roundtrips=20000，wzl_ok=0，wzl_rejected=20000，
  pak_ok=0，pak_rejected=20000，container_roundtrips=20000，sound_ok=4905，
  sound_rejected=15095，sound_roundtrips=4905，gbk_decoded=20000，filter_edits=20000，
  doctor_checks=20000，ini_imports=20000，ip_helpers=20000，user_pak_ok=0，
  user_pak_rejected=20000，user_pak_sprites=80068，topology_ok=0，
  topology_rejected=20000，topology_valid=2723，topology_invalid=17277，
  login_cfg_parsed=20000，settings_roundtrips=20000，settings_valid=20000，
  item_checks=20000，direction_checks=20000，reg_ok=1633，reg_rejected=18367，
  banned_checks=20000；无 panic。
- CI：`nightly-fuzz` 任务新增 fuzz-svc 2 万样本。

## 扩展：fuzz-log（BK-01，2026-12-29）

`xtask fuzz-log [--cases N] [--seed S]`：日志层确定性模糊，覆盖 `.nlf` 落盘二进制
记录 `NlfRecord::{from_bytes, to_bytes, to_log_record, unix_secs}`、`parse_nlf`、
`NlfStreamDecoder::{push, finish}`、原版 UDP 报文 `parse_lfm2_datagram` 与
`LogRecord::{parse_line, to_line}`。语料 = 合法 `.nlf` 结构编码 + 截断/位翻转/
串长字段/时间戳变异 + 随机 GBK `\t` 分隔 UDP 报文 + 随机字节 lossy UTF-8 JSON-lines。
不变量：任意字节/文本不 panic；合法 `.nlf` 记录 `to_bytes`→`from_bytes`→
`to_log_record`→`to_line` 往返一致；流式分帧整块与分片结果一致；合法 UDP 报文
`ident != 0`、`tag <= 6`、时间戳一致、各字符串 GBK 长度 ≤200 且可编码 `.nlf` 往返。
随机字节变异解析出的记录可能含 GBK 非法序列（U+FFFD），故只校验确定性与不 panic，
不要求再编码往返一致。

- 单测：`fuzz_log::tests` 2 项（确定性 + 畸形输入拒绝不 panic）绿。
- CLI 冒烟（`--cases 20000 --seed 0x5eed6c6f67000001`）：inputs=20000，
  nlf_ok=0，nlf_rejected=20000，nlf_roundtrips=20000，stream_records=20000，
  udp_ok=8370，udp_zero_ident=11630，udp_invalid_ts=0，udp_roundtrips=8370，
  mutations_ok=9754，mutations_rejected=10246，log_ok=0，log_rejected=20000；
  同 seed 两次运行输出逐位一致，无 panic。
- CI：PR/push 三 OS `build-test` 新增 `Fuzz smoke (BK-01)`（6 个入口各 2000 样本，
  含 `fuzz-proto` 20000 样本）；`nightly-fuzz` 新增 `fuzz-log` 2 万样本。

## 局限与后续

- 当前为确定性语料模糊（非 libFuzzer 式覆盖引导）；如需更强覆盖，可接入 `cargo-fuzz`（规划 P7-T01 后续项，依赖新增 dev 工具链）。
- `sel` 正文角色名/账号字段布局未由实机回包差异确证，模糊测试仅固化已证实的 ident 与响应头，不臆造正文解析。
