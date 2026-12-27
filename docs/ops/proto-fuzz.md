# proto 模糊测试报告（P7-T01，2026-12-27）

## 范围

覆盖 `openm2-proto` 全部解析/编解码入口：

- `sixbit`：`encode_6bit/decode_6bit`（LSB-first）、`encode_header_6bit/decode_header_6bit`（MSB-first）
- `header`：`MessageHeader::{to_bytes,from_bytes,encode,decode}`
- `frame`：`ClientFrame::{to_wire,from_wire}`、`FrameScanner::feed`（增量流切分）、`Greeting::{to_wire,from_wire}`、`gateway_wrap/gateway_unwrap`
- `sel`：`SelRequest/SelResponse::{from_wire,to_wire}`、`SelGatePeer::on_request`
- `compat`：`parse_password_frame`、`Lfm2CompatM2Peer::on_password_frame`、`Lfm2CompatM2Peer::check_config_sync`、`Lfm2CompatGatePeer::on_m2_frame`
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

## 局限与后续

- 当前为确定性语料模糊（非 libFuzzer 式覆盖引导）；如需更强覆盖，可接入 `cargo-fuzz`（规划 P7-T01 后续项，依赖新增 dev 工具链）。
- `sel` 正文角色名/账号字段布局未由实机回包差异确证，模糊测试仅固化已证实的 ident 与响应头，不臆造正文解析。
