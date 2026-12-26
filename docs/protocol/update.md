# 微端更新协议规格 v0（P5-T06，F11）

> 净室声明：本文仅记录行为规格与证据地址；实现引用本文，不翻译反编译代码。
> 证据来源：`.sinocode/dump_MirUpdateGate/strings_interesting.txt`（脱壳副本字符串）、
> `.sinocode/dump_UpdateServer_x64/strings_interesting.txt` 与 `dump_UpdateServer_x64(无缓存)` 对照。

## 1. 拓扑（规划 §4：7008 update-gate → 7009 update-srv）

- update-gate：面向登录器/客户端的线路分配入口。
- update-srv：资源文件服务（微端 pak/zip 清单与内容）。

## 2. 线路分配（update-gate）

证据：
- `!serverinfo.txt`（strings:83）；行格式注释 `;微端IP:微端端口 关键字`（strings:67）。
- `Config.ini` / `GateAddr` / `GatePort` / `ServerType`（strings:19,20,33,34）。
- 「分配普通组服务器」（strings:24）、「5分钟内只分配高防组服务器」（strings:56）。
- 「检测到客户端连接,IP地址:%s，地区:%s」（strings:123）+ `qqwry.dat`（strings:127）：
  按 IP 地理库判定地区/运营商。

OpenM2 行为规格（自定参数，净室）：
1. `serverinfo.txt` 每行 `ip:port 关键字`；`;` 开头为注释；空行忽略。
   关键字映射：含「电信」→Telecom，含「联通」→Unicom，含「高防」→HighDefense，其余→Default。
2. 地区判定抽象为 `RegionLookup`（可注入）；默认实现返回 Default（不捆绑 qqwry.dat 版权库）。
3. 高防窗口：启动后 `hd_window_ms`（默认 300_000，对应证据「5分钟」）内仅分配 HighDefense 组；
   无高防线路时回退普通分配。
4. 粘性分配：同一 client key 在连接存活期间保持同一线路；掉线（disconnect）清除粘性，
   下次连接重新分配（掉线重分配）。
5. 候选优先级：地区组 > Default > 任意；同组内选当前负载最小者（比例分配近似）。
6. 应答：单行 `ip:port\n`（ASCII）。

## 3. 资源服务（update-srv）与缓存双模式

证据：
- `UpdateFile` / `FilePassword`（UpdateServer strings）：文件清单 + 口令保护。
- `选择登录器配置器下的 【pak.txt】 文件`：清单来源 pak.txt。
- 缓存版与「无缓存」版二进制并存 → 双模式开关。

OpenM2 行为规格：
1. 请求：单行相对路径（`/` 分隔，拒绝 `..` 与绝对路径）；应答：原始字节。
2. 缓存双模式：
   - `Memory { ttl_ms }`：命中且未过期直接返回；过期/未命中回源并刷新。
   - `Direct`：每次回源（无缓存版语义）。
3. `invalidate(path)` 主动失效（资源热更）。
4. 资源根目录之外的路径一律拒绝（目录穿越防护）。

## 4. 配置导入映射（F11.6，P1-T10/P5-T06）

- 微端网关 `Config.ini`（GBK，[Setup] GateAddr/GatePort/ShowLog/CheckTime）→
  `update_gate.toml`：`openm2-tools import-ini --kind update-gate`，[Setup]→[update_gate]，
  键小写、整数推断（与其余 IniKind 同规则）。
- `!serverinfo.txt`（GBK，行格式 `ip:port 关键字`）→ 线路 TOML（`[[line]]` addr/port/group）：
  `openm2-tools import-serverinfo`；解析复用 `openm2_update::parse_serverinfo`（§2 分组），
  非法行报错退出，空文件/纯注释 → 0 线路。
- 真实样本冒烟：`微端服务器/微端网关/{Config.ini,!serverinfo.txt}` →
  gateport=7008 / 127.0.0.1:7009 default。

## 5. 延后项

- 实机登录器更新验收（需人工/真实登录器）→ 以单测 + TCP 回环集成测试替代（用户决策：测试集中自动化）。
- FilePassword 口令校验与 pak.txt 清单解析在 P5-T08 launchgen 联动时补充。