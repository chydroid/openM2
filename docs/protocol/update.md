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

OpenM2 行为规格（默认自研文本模式）：
1. 请求：单行相对路径（`/` 分隔，拒绝 `..` 与绝对路径）；应答：原始字节。
2. 缓存双模式：
   - `Memory { ttl_ms }`：命中且未过期直接返回；过期/未命中回源并刷新。
   - `Direct`：每次回源（无缓存版语义）。
3. `invalidate(path)` 主动失效（资源热更）。
4. 资源根目录之外的路径一律拒绝（目录穿越防护）。
5. 原版 `UpdateServer_x64` 二进制帧兼容：见 §5（`openm2-update-srv <root> [addr] [ttl] --lfm2` 切换）。

## 4. 配置导入映射（F11.6，P1-T10/P5-T06）

- 微端网关 `Config.ini`（GBK，[Setup] GateAddr/GatePort/ShowLog/CheckTime）→
  `update_gate.toml`：`openm2-tools import-ini --kind update-gate`，[Setup]→[update_gate]，
  键小写、整数推断（与其余 IniKind 同规则）。
- `!serverinfo.txt`（GBK，行格式 `ip:port 关键字`）→ 线路 TOML（`[[line]]` addr/port/group）：
  `openm2-tools import-serverinfo`；解析复用 `openm2_update::parse_serverinfo`（§2 分组），
  非法行报错退出，空文件/纯注释 → 0 线路。
- 真实样本冒烟：`微端服务器/微端网关/{Config.ini,!serverinfo.txt}` →
  gateport=7008 / 127.0.0.1:7009 default。

## 5. LFM2 `UpdateServer_x64` 在线协议（净室兼容，模块 `update::lfm2`）

> 取证对象：`.sinocode/dump_UpdateServer_x64/UpdateServer_x64_unpacked.exe`（ImageBase `0x400000`，x64）。
> 仅依据静态反汇编行为证据净室重写，不含原版二进制与脚本原文。

### 5.1 帧封装与拆包（`0x723770` 解析器）

- 直接跑在 TCP 字节流上（发送队列 `0x6fa530`/`0x6f9ee0` 无外层封装、无加密）：
  固定 20 字节小端 PACKED 头：`+0 u32 magic=0xbbddee11`、`+4 u32 p1`、`+8 u16 cmd`、
  `+10 u16 p2`、`+12 u32 p3`、`+16 u32 len`（负载字节数），其后紧跟 `len` 字节负载，帧总长 `20+len`
  （`0x723af5` 总长 `len+0x14`，`0x723b6d` Copy 起点 `0x15`=1-based 21，剩余字节循环继续拆包）。
- 缓冲不足 20 字节继续等待（`0x7238a2`）；不足 `20+len` 字节等待下次数据（`0x723b3a`）。
- 以下情况记日志并经 `0x724690` 延时 10ms 关闭：magic 不匹配（`0x7238e6`）、
  `cmd` 不在 `1000..=1004`（`0x723992`/`0x72399d`）、`len > 0xc8`(200)（`0x723a49`）。

### 5.2 上行命令（`0x723be3` 分派）

| cmd | 语义 | 证据与处理 |
| --- | --- | --- |
| 1000 (`0x3e8`) | 口令登录 | 负载转字符串后与全局配置 `[0x845f90]+0x20`（`Password`）比较，结果写 `ctx+0xac`（`FIsPasswordOK`），`ctx+0xc8=1` 触发登录应答（`0x723c21`） |
| 1001 (`0x3e9`) | 客户端校验码应答 | 读帧头 `p1`/`p3`（`0x723d46`/`0x723d52`），与两个摘要比较，一致置 `ctx+0xae=1`（`FIsRecvCheckCodeOK`，`0x723fc8`） |
| 1002 (`0x3ea`) | 请求文件（`p2` 为子命令） | 仅当 `ctx+0xac!=0`（口令正确）处理（`0x7240e0`）；负载非空入 `FClientMsgList(+0xd0)` 队列（记录 `+0x0=p1`、`+0x4=帧 p2` 低字节（`0x72416a`）、`+0x8=p3`（`0x72415a`）与路径副本，路径长度取前 `0xff` 字节，`0x724192`），负载为空记日志并延时 `0x12c`(300)ms 关闭（`0x724275`） |
| 1003 (`0x3eb`) | 无分派动作 | 解析器校验通过后落入循环尾部（`0x723c09`→`0x724391`） |
| 1004 (`0x3ec`) | 清空文件请求队列 | 分支位于 `0x724285` |

### 5.3 下行命令与握手时序

- `5000`（`0x1388`，登录应答，`0x721e8b`）：20 字节空载帧，`p1=0`、`p2=ctx+0xac`（1=口令正确，0=错误）、`p3=GetTickCount()`。
- `5001`（`0x1389`，校验码下发，`0x721f29`）：口令正确且开启客户端校验、未下发过时触发；
  `check1=ctx+0xb4`、`check2=ctx+0xb8` 各取 `Random(0x7ffffffe)+1`（值域 `1..=0x7ffffffe`）；
  帧字段 `p1=check1`、`p3=check2`、`len=0`；同时记录发送时间 `ctx+0xb0`。
  若 30000ms（`0x7530`）内 `ctx+0xae` 未置位则关闭连接（`0x722011`）。
- 校验码摘要（`0x723d6f..0x723f9a`）：
  - 字符串 1 = 常量字节 `14 28 32` + `IntToStr(check1)`，经 `0x4116d0` 拼接（`rdx` 盐串在前、`r8` 数字串在后）后转 AnsiString；
    摘要 A 初始 `0xaaaaaaaa`，对第 `i` 字节（1-based）：奇数位 `h ^= !((h<<13) ^ b ^ (h>>5))`，偶数位 `h ^= (h<<7) ^ b ^ (h>>3)`（32 位运算）。
  - 字符串 2 = 常量字节 `0b 16 0e` + `IntToStr(check2)`；摘要 B 为 PJW/ELF 变体（`h=(h<<4)+b`，高 nibble 非零折叠 `g>>24` 并清除 `g`）。
  - 客户端须在 `1001` 帧头回传 `p1=摘要A`、`p3=摘要B`。
  - 校验失败按全局 `CheckClientFailMode`（`[0x846cc8]+0x16`）分支处理：0/2 断开后延时 10ms 关闭，其它值延时 10ms 关闭（`0x72402c..0x7240c5`）；本实现统一延时 10ms 关闭。
- `5002`（`0x138a`，单文件结束/空文件/不可读）：`0x7cd6a1`/`0x7cd789`/`0x7cd30f` 发送 20 字节空载帧，`p1` 回显请求的关联标识，`p2=p3=0`、`len=0`。
- `5003`（`0x138b`，文件数据块）：`0x7cd62b` 发送，`p1` 回显请求关联标识、`p2=0`、`p3` 为上游 9 字节块描述符中的块参数（`[rbp+0x70]`，非固定递增序号），`len` 为块字节数，负载为原始字节。
- `5004`（`0x138c`）：上游缓存块描述符 `flag!=0` 分支使用的数据 cmd（`0x7cd548`/`0x7cd61f`）；普通磁盘文件块 `flag==0` 统一走 `5003`。净室实现按 `p2` 子命令分派：`p2∈{0,1,2}`（声音/地图/其他）走整文件直发 `0x7cad70` 语义——资源文件视为「9 字节头 + 负载」，`len=size-9`、`p3`=头部字节 4..7、`cmd` 由头部字节 8 决定（`0→5003`、`≠0→5004`），一次发完整文件后发 `5002`；`size<=9` 无负载仅发 `5002`。其余 `p2`（块容器/图片/计数分支，上游依赖 PAK 块表）净室实现退化为按 `chunk_size` 分块发 `5003`（首块 `p3=0`）+ `5002`（空文件仅发 `5002`）。
- `1002` 请求 `p2` 子命令分派（`0x722104` 读队列记录 `+0x4` 字节；`0x721bb0` 把 0xd8B 记录复制到 `[rbp+0x270]`，故 `[rbp+0x274]`=p2、`[rbp+0x278]`=p3、`[rbp+0x27c]`=路径）：
  - `p2∈{0,1,2}` → 对象 `0x846b28`（vmt `0x7cab58`）`+0x10` = `0x7cad70`（整文件直发，见下）；三个值分别配类别串 `0x7233e0`=「声音」、`0x7233f4`=「地图」、`0x723408`=「其他」（UTF-16LE 字面量，经 `0x4100e0` 赋给日志模板 `0x72341c`「[%s] 请求[%s]文件[%s]…」）。
  - `p2=3` → 对象 `0x846b88`（vmt `0x7cb698`）`+0x10` = `0x7cc590`（`0x722973`，第 5 参 = 记录 `+0x8`=p3）→ worker `0x7cbce0`（与 `0x7cd2d0` 同构，随机上限 `0xc8`；日志串 `0x723514`「请求黑名单文件」）。
  - `p2=4` → 对象 `0x846b50`（vmt `0x7cccd0`）`+0x10` = `0x7cdb60`（`0x72290c`，`[rsp+0x20]` = 记录 `+0x8` = p3）。
  - `p2=5` → `0x846b88` `+0x18` = `0x7cc700`（`0x722dec`）→ worker `0x7cc160`（`[obj+0x19]` 计数为 0 → 5002；偏移常量 `0xb2`/`0xc6`；日志串 `0x723550`「请求图片」）。
  - `p2=6` → `0x846b50` `+0x18` = `0x7cdcd0`（`0x722d97`）。
  - 实机抓包中客户端 1002 帧 `p2=0`（`11eeddbb 01000000 ea03 0000 ffffffff 0d000000 wav\\sound.lst`），故走 `0x7cad70` 而非分块 worker。
- `1002` 请求 `p3` → 起始块索引（`p2=4` 分支，已闭合）：记录 `+0x8`（`0x72415a` 写入，来源帧 `p3` 槽 `[rbp+0x238]`）→ 调用点 `0x72290c` 的 `[rsp+0x20]` → `0x7cdb60` 第 5 参 `[rbp+0xa0]` → `0x7cdc39 mov r9d,[rbp+0xa0]` → worker `0x7cd2d0` 的 `0x7cd2f4 [rbp+0xb8]`。worker `0x7cd40d` 判 `[rbp+0xb8]<0` → `0x7cd69b` 发 `5002` 收尾（客户端发的 `p3=0xffffffff` 即落此分支，原版不返回数据块）；`0x7cd3c7..0x7cd407` 在 `[rbp+0x45]!=0` 时用 `0x4099c0(Random)` 随机覆盖该索引（上限 `max(块数/3, 0x12c)`）。
- `1002` `p2=0` 整文件直发 handler `0x7cad70(rcx=表对象, rdx=会话, r8d=请求 p1, r9=路径串, [rbp+0xc0]=?, [rbp+0xc8]=缓冲, [rbp+0xd0]=缓冲容量)`：`0x6fccd0` 取句柄（`<0` → `5002`、返回 `0xffffffff`）；`0x435680` 校验（失败 → `5002`、返回 `0xfffffffe`）；`0x508e40` 建流（类 `0x4d7640`），`vmt[0]` 取流长 → `[rbp+0x70]=size-9`、`[rbp+0x84]=size-9+0x14`；`0x7caf12`/`0x7caffa` 读 9 字节头到 `[rbp+0x47]`；组帧 `5003/5004`：`p1=[rbp+0xb0]` 回显、`p2=0`、`len=[rbp+0x70]`（=size-9）、`p3=[rbp+0x4b]`（头部字节 4..7）、`cmd` 由头部字节 8（`[rbp+0x4f]`）决定（`0→5003`，`≠0→5004`），随后读 `size-9` 字节负载发送。即该分支把资源文件视为「9 字节头 + 负载」，一次发完整个文件。
- `1002` 请求处理调用链（`0x7cdb60`/`0x7cdcd0` 两个同构包装 + `0x7cd2d0`/`0x7cd750` 两个 worker；调用方经对象 `0x846b50` 的 vmt `0x7cccd0`（= `0x7ccc80+0x50`）间接调用，直接调用点为 `0x72290c`/`0x722d97`）：
  - 包装 `0x7cdb60(rcx=表对象, rdx=会话, r8d=请求 p1, r9=路径串, [rbp+0xa0]=起始块索引, [rbp+0xa8]=会话/对象, [rbp+0xb0]=参数)`：先调 `0x6fccd0` 取文件句柄/索引（`0x7cdba3`，结果 `[rbp+0x68]`）；`<0`（`0x7cdbab`）→ `0x7cdbed` 发 `5002` 空帧（`p1` 回显 `[rbp+0x90]`）并返回 `0xffffffff`；否则经 `[obj+0x30]` 虚表 `[rax+0x30]` 取文件对象，于 `0x7cdc56` 调 worker `0x7cd2d0`（`r9d=[rbp+0xa0]` 起始块索引、`[rsp+0x20]=[rbp+0xa8]`、`[rsp+0x28]=[rbp+0xb0]`）。
  - worker `0x7cd2d0`：`0x7cd302` 判 `[对象+0x18]!=0`，否则 `0x7cd30f` 发 `5002` 空帧并返回 `0xfffffffe`；`0x7cd40d` 起始块索引 `<0` 直接跳 `0x7cd69b` 发 `5002`；`0x7cd316` 用 `[rbp+0xb0]` 回显 5002/5003 的 `p1`。
  - worker 上游文件为 9 字节块描述符容器（`0x7cd434..0x7cd587`）：`[rbp+0x6b]` 1B flag、`[rbp+0x6c]` 4B len、`[rbp+0x70]` 4B param。`0x7cd434` 用 `[obj+0x10]` 块表按索引 `[rbp+0xb8]` 经 `0x4fe040` 取块偏移（`≥` 流长 `0x7cd464` → 5002）；`0x7cd46d..0x7cd4a4` Seek 后读 9 字节描述符（vtable[0x18]，读不满 9 → 5002）；`len<=0`（`0x7cd4b4`）→ 5002；`0x7cd4f8..0x7cd513` 读 len 字节。组帧（`0x7cd527..0x7cd587`）：`p1=[rbp+0xb0]` 回显、`flag!=0 → 0x138c(5004)` 否则 `0x138b(5003)`、`p2=0`、`len=[rbp+0x6c]`、`p3=[rbp+0x70]`；发送后 `[rbp+0x46]=1` 跳 `0x7cd69b` 发 5002 返回 —— **一次 1002 只回一个数据块 + 5002**，下一块需客户端再发 1002。
  - 实机核对（`docs/ops/evidence-windows.md` §6.2）：开启 `--check-client` 后客户端回传的 `1001 (p1,p3)` 与 `expected_check_reply` 逐字节一致，客户端收到 5003+5002 后仍不落盘、不回 1003。
  - 包装 `0x7cdcd0` 与 `0x7cdb60` 同构（`0x7cdd5d` 查表失败发 `5002` 并返回 `0xffffffff`），于 `0x7cddba` 调 worker `0x7cd750`：`[[rcx+0x10]+0x10]` 计数为 0 时 `0x7cd789` 发 `5002` 空帧返回 0；否则构造 24 字节帧 `5003`（`p2=0`、`len=4`、`p3=[obj+0x1c]`、负载=该计数 4 字节）经 `0x6fa530` 发送并返回 4。

### 5.4 净室实现边界与 CLI

- 实现位置：`crates/update/src/lfm2.rs`（`Frame`/`FrameDecoder`/`Lfm2Session`/`expected_check_reply`），文件读取复用 `ResourceSrv`（含目录穿越防护与缓存模式）。
- CLI：`openm2-update-srv <root_dir> [listen_addr] [cache_ttl_ms] --lfm2 [--password <pwd>] [--check-client]`。
  - 口令默认取环境变量 `OPENM2_UPDATE_PASSWORD`，`--password` 优先；不传 `--check-client` 时 `check_client=false`（仅校验口令），传 `--check-client` 时开启 5001/1001 校验码握手与 30s 超时。
- **与 `pak.txt`/`FilePassword` 的区别**：`pak.txt` 的 `FilePassword` 是加密 PAK 文件口令（`0x713680` 用于打开 PAK，失败码 4 对应「密码错误: 」），**不是** `1000` 网络登录口令；网络登录口令对应配置项 `Password`。
- **不在净室范围**：原版加密 PAK 内部资源的密钥解密与块索引还原（上游 worker 的 9 字节块描述符来自 PAK 缓存索引）。本实现面向已解出的普通文件/资源目录；`p2∈{0,1,2}` 分支按 `0x7cad70` 语义把文件视为「9 字节头 + 负载」（`crates/update/src/lfm2.rs` `WHOLE_FILE_HEADER_LEN`）。
- 尚未与原版 `MirUpdateGate`/登录器做实机联调，`F11.7` 保持未勾选。

## 6. 延后项

- 实机登录器更新验收（需人工/真实登录器窗口）→ 当前以单测 + 回环集成测试替代；`F11.7` 保持未勾选。
- `pak.txt` 清单解析已在 `crates/assets/src/container.rs` 实现（`PakEntry`/`parse_pak_txt`，`路径|口令` 格式，`#`/`;` 注释，口令仅作元数据展示与掩码）；加密 PAK 内容解密不在净室范围。

## 7. LFM2 `MirUpdateGate`（微端网关，`:7008`）净室兼容

原版微端更新拓扑为「登录器 → `MirUpdateGate`（默认 `:7008`）→ 资源服 `UpdateServer_x64`（`:7009` 等）」：登录器首先裸 TCP 连接 `:7008` 取得一条资源服地址，再按 §5 协议连接该资源服。取证与反汇编证据仅留存于仓库外工作目录，地址偏移对应 `MirUpdateGate` 模块。

### 7.1 线路配置 `!serverinfo.txt`

- GBK 编码文本，行格式 `IP或域名:探活端口 关键字[\t类型号]`；`;` 起首或 Trim 后为空的行忽略（`0x4a9e11..0x4a9f6f`，Trim 见 `0x40b17c`）。
- 分隔规则：首个 `':'` 分隔主机与端口段，`':'` 后首个 `' '`（空格）分隔端口与尾部；尾部若无 `\t` 则类型号为 `0`，否则 TAB 字符后为整型类型（解析失败按 `0`）。
- 类型号 `1` 为高防组线路，其余（通常 `0`）为普通线路。

### 7.2 网关探活（网关 → 资源服，长连接）

- 网关对 `!serverinfo.txt` 每条线路维护一条主动 TCP 探活连接（目标地址取 `host:probe_port`），每 30s（`0x7530`）发送 12 字节定长探活帧：
  - `+0 u32` 魔数 `0xad62c1c3`；
  - `+4 u16` 命令字 `100`（`0x64`）；
  - `+6..+12` 为 `0`。
- 资源服应答 12 字节帧（对应 `UpdateServer_x64` 探活分支 `0x7da5e0`）：
  - `+0 u32` 魔数 `0xad62c1c3`；
  - `+4 u16` 命令字 `500`（`0x1f4`）；
  - `+6 u16` 运行 tick 低 16 位（参考值）；
  - `+8 u16` **下发业务端口**（原版读取配置中的对外服务端口，`0x7da600`），写入网关线路的 `advertised_port`（`line+0x20`）。
- 线路可分配前提：探活连接在线且 `advertised_port > 0`；连接断开时清零在线计数与下发端口（`0x4aa3e0..0x4aa410`）。

### 7.3 登录器分配协议（登录器 → 网关）

- 登录器裸 TCP 连上 `:7008` 后**无需发送任何请求字节**（连接事件 `0x4a9a90` 触发分配）。
- 地区串：原版从 `QQWry` 按客户端 IP 查询归属地（`0x4a8d08`）；净室实现不内置版权 IP 库，地区串通过 CLI `--region` 或环境变量 `OPENM2_GATE_REGION` 注入（默认 `默认`）。
- 分配算法（`0x4a9840`）：候选池要求在线且下发端口 `>0` 且关键字非空，在候选内均匀随机抽取（无连接粘性、无并发计数表），三级回退：
  1. 仅高防窗口激活时：优先选 `line_type==1` 且 `region.contains(keyword)` 的线路；
  2. 不限类型，选 `region.contains(keyword)` 的线路；
  3. 兜底选 `"默认".contains(keyword)` 的线路（对应原版 `Pos(keyword, '默认')`）。
- 命中后下发字节串为 `host|advertised_port`（**竖线 `|` 分隔、无换行、无长度头**，拼接函数 `0x404c0c`、格式引用 `0x4aa15b..0x4aa210`），发送后立即主动关闭连接；无可分配线路时不发任何字节直接断开。

### 7.4 高防切换状态机（定时器 `0x4aa838`）

- 离线计时：线路断开且距最近一次离线记录持续 ≥5s（`0x1388`）计入「长离线」数；长离线线路数 **≥2**（`0x4aa874`）且当前非高防模式 → 开启高防模式。
- 高防模式持续窗口 300s（`0x493e0`），到期自动恢复普通模式并重置统计周期。
- 故障统计重置周期 600s（`0x927c0` = 10 分钟），到点清零计数并跳过当拍触发判断。

### 7.5 净室实现与 CLI

- 纯逻辑状态机与编解码：`crates/update/src/gate_lfm2.rs`（`GateEngine`/`parse_serverinfo_gbk`/`build_probe_request`/`build_probe_reply`/`ProbeReplyDecoder`）；导出见 `update::gate_lfm2`。
- 资源服侧探活应答：`lfm2::Lfm2Session` 支持同端口上的 12 字节 `0xad62c1c3`/`cmd=100` 探活帧拆包并回复 `cmd=500`（含 `tick16` 与 `advertise_port`），因此网关与登录器可连接同一 `UpdateServer_x64` 端口（或分开配置）。
  - `openm2-update-srv` 新增 `--advertise-port <port>`：显式指定探活应答 `+8` 回报给网关的下发端口（默认取监听地址端口）。
- 网关 CLI：
  ```text
  openm2-update-gate [serverinfo.txt] [listen_addr] --lfm2 [--config <Config.ini>] [--region <地区关键字>] [--probe-interval-ms <ms>]
  ```
  - `--lfm2` 开启原版兼容模式（`serverinfo.txt` 默认 `!serverinfo.txt`，GBK 解码），默认监听 `0.0.0.0:7008`；
  - `--config <微端网关Config.ini>` 按 GBK 解析 `[Setup]` 的 `GateAddr`/`GatePort` 作为监听地址，未显式给出 `serverinfo` 位置参数时默认读取 `Config.ini` 同目录的 `!serverinfo.txt`；
  - 后台每线路探活线程（断线 2s 重连，默认每 30s 发探活帧）+ 250ms 高防定时器；客户端连上即发 `host|advertised_port` 并关闭。
  - 不传 `--lfm2` 时保持原有 `openm2` 自有文本协议行为不变。
- **边界说明**：未内置 QQWry 库（避免版权数据入库）；未与原版登录器做实机联调，`F11.7` 继续保持未勾选。待集中测试阶段统一运行单测与回环联测。
## 8. 微端更新三段兼容链路部署串联（listsrv + update-gate + update-srv）

原版微端更新由三个进程串接，净室对应关系如下（全部支持显式开关切换，默认保持 OpenM2 自有协议不变）：

1. **列表服务器（默认 `:1923`，`openm2-listsrv [列表目录] [setup.ini] --lfm2`）**
   - 实现 `TCP列表服务器` 二进制协议（详见 `docs/protocol/listsrv.md` §5）：请求魔数 `0x5676cf96` + GBK 文件名，应答 `u32 长度 + GBK 数据`，同连接支持连续拉取多个列表。
2. **微端网关（默认 `:7008`，`openm2-update-gate [serverinfo.txt] [listen_addr] --lfm2`）**
   - 读取 `!serverinfo.txt` 中的探活地址（可指向第 3 步资源服监听地址），后台发 `0xad62c1c3/cmd=100` 探活帧并接收 `cmd=500` 回报的下发端口；
   - 登录器裸 TCP 连入后分配 `host|advertised_port`（竖线分隔、无换行、发完即关闭）。
3. **资源服（默认 `:7009`，`openm2-update-srv <root_dir> [listen_addr] [cache_ttl_ms] --lfm2`）**
   - 实现 `UpdateServer_x64` `0xbbddee11` 帧协议：1000 口令 → 5000 登录应答 →（开启 `--check-client` 时）5001/1001 校验码握手 → 1002 文件请求 → 分块 5003 + 结束 5002；
   - 内置 `0xad62c1c3` 探活应答，并可用 `--advertise-port` 指定回报给网关的对客户端服务端口；
   - 口令默认取环境变量 `OPENM2_UPDATE_PASSWORD` 或 `--password` 参数；`--check-client` 开启校验码握手（也可用其单独开启 `lfm2_mode`）。
4. **边界与未验证项**
   - 原版加密 PAK 的口令破解/解包不在净室范围；`pak.txt` 仅作为普通可读元数据按 1002 请求提供。
   - 未使用原版 `GameLogin.exe` 或加密 PAK 做实机验证，`F11.7` 保持未勾选。
   - 三段联动回环集成测试位于 `crates/update/tests/microclient_chain.rs`，按集中测试约定后续统一执行。
