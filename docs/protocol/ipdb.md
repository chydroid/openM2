# IP 库升级规格（P6-T06，F12.14 / F6.28）

实现：`crates/tools/src/ipdb.rs`；CLI：`openm2-tools ipdb-info | ipdb-lookup | ipdb-upgrade`。

## 证据来源

- 原版「ip库升级」工具字符串（`.sinocode/dump_ip库升级/strings_interesting.txt`）：
  - 「纯真IP地址数据库 （CZ88.NET）」「数据库版本：纯真」→ 数据源为 QQWry(纯真) 格式；
  - 「当前数据库是最新版，无需升级！」「成功更新IP数据库！」→ 升级前先做版本比对；
  - 「数据库记录总数：」「当前数据库记录：%d条」→ 记录数作为辅助校验；
  - `http://update.cz88.net/ip/qqwry.rar` → 原版在线下载通道（本项目不实现自动下载，
    候选库由运维手动提供文件，避免外网依赖与供应链风险）。
- 格式事实来自授权样本 `Mir200/qqwry.dat` 的字节级观测（仅观测格式，不复制数据入库）：
  - 头 8 字节：`index_start u32LE` + `index_end u32LE`（末条索引的偏移）；
  - 索引 7 字节/条：`start_ip u32LE`（网络序数值）+ `offset u24LE`；
  - 记录：`end_ip u32LE` + 数据区；数据区首字节若为 `0x01` = 整体重定向（u24 偏移），
    `0x02` = 国家重定向（u24 偏移，area 在标记后第 4 字节起），否则为内联 country；
    **mode0 无标记字节**（end_ip 后直接是 country 字符串，实证 rec0 首字节 0x49='I'）；
  - 字符串 GBK、NUL 结尾；area 可为 mode2 重定向；
  - 末条索引 `start_ip=0xFFFFFF00`，其 area 为版本日期串（如「2023年05月24日IP数据」）。

## 行为规格

| 项 | 规则 |
|---|---|
| 解析 | 头/索引对齐/偏移越界显式报错（BadHeader/Truncated/BadOffset），不猜测 |
| 查询 | 二分找最大 `start_ip ≤ ip`；`ip > end_ip`（区间空洞）返回空串对 |
| 重定向 | mode1 允许再跳一层 mode1（防环上限两层）；mode2 国家重定向 + area 独立判定 |
| 版本 | 从末条 area 提取 `YYYY年MM月DD日`；月 1..12、日 1..31 校验 |
| 升级决策 | 版本日期新 → Upgrade；旧 → NoUpgrade（保守不降级，即使记录更多）；同版本记录数更多 → Upgrade；否则 NoUpgrade（「当前数据库是最新版，无需升级」） |
| 升级执行 | CLI `-o` 时整文件复制候选库（不做原地覆盖，保留回滚余地） |

## 测试

`ipdb::tests`（5 个）：合成夹具覆盖 mode0/1/2 全路径与边界 IP、点分十进制解析边界、
升级四分支 + 自比、版本日期解析边界、显式错误（截断/坏头/不对齐/坏偏移在 lookup 暴露）。

CLI 冒烟（真实样本，仅本地验证）：530870 条、版本 2023-05-24、`1.2.4.0` 查询正确、自比 NO-UPGRADE。

## 待实机复核

- 原版在线升级协议（copywrite.rar 版本头）未实现——净室纪律不复制其下载/解包逻辑；
  如后续需要自动升级，另行取证后扩展。