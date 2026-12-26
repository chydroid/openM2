# 脚本命令清单矩阵 v0（P4-T01，F9）

状态：**证据录入完成**。命令名与证据偏移来自脱壳副本
`.sinocode/dump_M2Server/M2Server_fullmem.bin`（UTF-16LE Delphi UnicodeString 常量表）；
语义列依据 Mir2 脚本公开资料惯例填写，**逐条语义以 P4-T03 实现单测锁定为准**。
净室声明：本矩阵只记录命令名/偏移/行为描述，不复制原版脚本内容与实现代码。

## 1. 证据定位（关键发现）

M2Server 为 Delphi 2009+（RTTI 含 `TPair<System.string,System.string>` 泛型，
证据 0x899e51），脚本命令名以 **UTF-16LE** 存储——ASCII 扫描不可见，
须按 UTF-16LE 提取（`.sinocode/extract_script_commands.py` +
`script_cmd_utf16_regions.txt`，1024 行原始提取）。

| 表 | 区域（文件偏移） | 内容 |
|---|---|---|
| 条件命令表（#IF） | 0x5778c4–0x5792xx | CHECK*/IS*/EQUAL/LARGE/SMALL/RANDOM 等 287 条 |
| 动作命令表（#ACT） | 0x581da8–0x5863xx | GIVE/TAKE/SET/MOV/GOTO/MAPMOVE 等 712 条 |
| 解析指令区 | 0x6a5ac4–0x6a5c08 | @HOME/@main/#IF/#ACT/#ELSEACT/#OR/#RAND/#SAY/#ELSESAY |
| 脚本目录常量 | 0x6a5f8c–0x6a64f4 | Market_Def\ / Npc_def\ / .\Envir\Market_Saved\(.sav) / Market_Prices\(.prc) |
| GM 命令表（@前缀，非 NPC 脚本） | 0x1242d81–0x1243xxx（ASCII） | Move/Kick/MapMove/Recall/ChangeJob 等（F12 管理域，另行录入） |

## 2. DSL 语法要点（解析指令区证据）

- 脚本文件：`.txt`（0x6a5a30），按 NPC 名存放于 `Envir\Market_Def\`（商店）与
  `Envir\Npc_def\`（普通 NPC）；商店价格 `.prc`、保存 `.sav`。
- 段结构：`[@标签]` 入口（`@main` 0x6a5adc、`@HOME` 0x6a5ac4）；
  `#IF` 条件段 → `#ACT` 动作段 → `#SAY` 对话段；
  条件不满足走 `#ELSEACT` / `#ELSESAY`；`#OR` 或条件；`#RAND` 随机分支。
- 任务标记：`{Quest` / `{~Quest`（0x6a5b5c/0x6a5b7c，任务开始/结束标记文本）。
- 变量：`<$USERNAME>` 等尖括号内建变量 + `GetVariableText`（RTTI 0x898352，
  参数 sVariable/IsBreakParseVar/nPos）；自定义变量经 CHECKVAR/SET/MOV 族操作。
- 商品段：`[goods]`（0x6a5bb8）+ `TRUE`（0x6a5bd8）。

## 3. 命令矩阵

分类：cond=#IF 条件；act=#ACT 动作；directive=解析指令。
状态：recorded=语义已录（待实现单测锁定）；semantics-TBD=长尾待核对（P4-T06）。
总计 1020 条（cond 287 / act 712 / directive 21）。

| 命令 | 类 | 证据偏移 | 语义（公开惯例） | 状态 |
|---|---|---|---|---|
| CHECK | cond | 0x5778c4 | — | semantics-TBD |
| RANDOM | cond | 0x5778dc | 1/n 概率命中 | recorded |
| RANDOMEX | cond | 0x5778f8 | n/m 概率命中 | recorded |
| GENDER | cond | 0x577918 | — | semantics-TBD |
| DAYTIME | cond | 0x577934 | 白天/夜晚 | recorded |
| CHECKLEVEL | cond | 0x577950 | 等级 >= n | recorded |
| CHECKJOB | cond | 0x577974 | 职业 = warrior/wizard/taoist | recorded |
| CHECKBBCOUNT | cond | 0x577994 | 宝宝数量（别名） | recorded |
| CHECKITEM | cond | 0x5779bc | 背包物品名 数量 >= n | recorded |
| CHECKITEMW | cond | 0x5779dc | 身上装备物品 数量 >= n | recorded |
| CHECKGOLD | cond | 0x577a00 | 金币 >= n | recorded |
| ISTAKEITEM | cond | 0x577a20 | 手持物品条件 | recorded |
| CHECKDURA | cond | 0x577a44 | 装备持久 >= n | recorded |
| CHECKDURAEVA | cond | 0x577a64 | 装备持久纯度 >= n | recorded |
| DAYOFWEEK | cond | 0x577a8c | 星期几比较 | recorded |
| HOUR | cond | 0x577aac | 小时比较 | recorded |
| MIN | cond | 0x577ac4 | 分钟比较 | recorded |
| CHECKPKPOINT | cond | 0x577ad8 | PK 值比较 | recorded |
| CHECKMONMAP | cond | 0x577b00 | 地图怪物数比较 | recorded |
| CHECKHUM | cond | 0x577b24 | 地图人数比较 | recorded |
| CHECKBAGGAGE | cond | 0x577b44 | 背包空位 >= n | recorded |
| EQUAL | cond | 0x577b6c | 变量 = n | recorded |
| LARGE | cond | 0x577b84 | 变量 > n | recorded |
| SMALL | cond | 0x577b9c | 变量 < n | recorded |
| CHECKNAMELIST | cond | 0x577bb4 | 名字在名单文件中 | recorded |
| ISGUILDMASTER | cond | 0x577bdc | 是行会掌门 | recorded |
| ISCASTLEGUILD | cond | 0x577c04 | 行会占领沙巴克 | recorded |
| ISATTACKGUILD | cond | 0x577c2c | 是攻城方行会 | recorded |
| ISDEFENSEGUILD | cond | 0x577c54 | 是守城方行会 | recorded |
| HAVEGUILD | cond | 0x577c80 | 有行会 | recorded |
| CHECKCASTLEDOOR | cond | 0x577ca0 | 城门/墙状态 | recorded |
| CHECKPOS | cond | 0x577ccc | 坐标 = x,y | recorded |
| ISATTACKALLYGUILD | cond | 0x577cec | 攻城联盟行会 | recorded |
| ISDEFENSEALLYGUILD | cond | 0x577d1c | 守城联盟行会 | recorded |
| ISSYSOP | cond | 0x577d50 | 是 GM（SysOp） | recorded |
| ISADMIN | cond | 0x577d6c | 是管理员 | recorded |
| CHECKGROUPCOUNT | cond | 0x577d88 | 组队人数比较 | recorded |
| CHECKACCOUNTLIST | cond | 0x577db4 | 账号在名单文件中 | recorded |
| CHECKIPLIST | cond | 0x577de4 | IP 在名单文件中 | recorded |
| CHECKCREDITPOINT | cond | 0x577e08 | 声望比较 | recorded |
| CHECKPOSEDIR | cond | 0x577e38 | 对面玩家方向 | recorded |
| CHECKPOSELEVEL | cond | 0x577e60 | 对面玩家等级 | recorded |
| CHECKPOSEGENDER | cond | 0x577e8c | 对面玩家性别 | recorded |
| CHECKLEVELEX | cond | 0x577eb8 | 等级扩展比较（含转生） | recorded |
| CHECKBONUSPOINT | cond | 0x577ee0 | 属性点比较 | recorded |
| CHECKMARRY | cond | 0x577f0c | 已婚 | recorded |
| CHECKPOSEMARRY | cond | 0x577f30 | 对面玩家婚姻 | recorded |
| CHECKMARRYCOUNT | cond | 0x577f5c | 结婚次数比较 | recorded |
| CHECKMASTER | cond | 0x577f88 | 有师父 | recorded |
| HAVEMASTER | cond | 0x577fac | 有师父 | recorded |
| CHECKPOSEMASTER | cond | 0x577fd0 | 对面玩家师徒 | recorded |
| POSEHAVEMASTER | cond | 0x577ffc | 对面有师父 | recorded |
| CHECKISMASTER | cond | 0x578028 | 是师父 | recorded |
| CHECKPOSEISMASTER | cond | 0x578050 | 对面是师父 | recorded |
| CHECKNAMEIPLIST | cond | 0x578080 | 名字+IP 名单 | recorded |
| CHECKACCOUNTIPLIST | cond | 0x5780ac | 账号+IP 名单 | recorded |
| CHECKSLAVECOUNT | cond | 0x5780e0 | 宝宝数量比较 | recorded |
| ISCASTLEMASTER | cond | 0x57810c | 是城堡主人 | recorded |
| ISNEWHUMAN | cond | 0x578138 | 新手（等级低于阈值） | recorded |
| CHECKMEMBERTYPE | cond | 0x57815c | 行会成员类型 | recorded |
| CHECKMEMBERLEVEL | cond | 0x578188 | 行会成员等级 | recorded |
| CHECKGAMEGOLD | cond | 0x5781b8 | 元宝比较 | recorded |
| CHECKGAMEPOINT | cond | 0x5781e0 | 游戏点比较 | recorded |
| CHECKNAMELISTPOSITION | cond | 0x57820c | 名单中位置比较 | recorded |
| CHECKGUILDLIST | cond | 0x578244 | 行会在名单中 | recorded |
| CHECKRENEWLEVEL | cond | 0x578270 | 转生等级比较 | recorded |
| CHECKSLAVELEVEL | cond | 0x57829c | 宝宝等级比较 | recorded |
| CHECKSLAVENAME | cond | 0x5782c8 | 宝宝名字匹配 | recorded |
| CHECKOFGUILD | cond | 0x5782f4 | 属于指定行会 | recorded |
| CHECKPAYMENT | cond | 0x57831c | 充值额比较 | recorded |
| CHECKUSEITEM | cond | 0x578344 | 指定装备位有物品 | recorded |
| CHECKBAGSIZE | cond | 0x57836c | 背包空格数比较 | recorded |
| CHECKLISTCOUNT | cond | 0x578394 | 名单行数比较 | recorded |
| CHECKDC | cond | 0x5783c0 | 攻击上限比较 | recorded |
| CHECKMC | cond | 0x5783dc | 魔法上限比较 | recorded |
| CHECKSC | cond | 0x5783f8 | 道术上限比较 | recorded |
| CHECKHP | cond | 0x578414 | HP 比较 | recorded |
| CHECKMP | cond | 0x578430 | MP 比较 | recorded |
| CHECKITEMTYPE | cond | 0x57844c | 物品 StdMode 分类比较 | recorded |
| CHECKEXP | cond | 0x578474 | 经验比较 | recorded |
| CHECKCASTLEGOLD | cond | 0x578494 | 城堡金币比较 | recorded |
| PASSWORDERRORCOUNT | cond | 0x5784c0 | 密码错误次数比较 | recorded |
| ISLOCKPASSWORD | cond | 0x5784f4 | 密码锁定 | recorded |
| ISLOCKSTORAGE | cond | 0x578520 | 仓库锁定 | recorded |
| CHECKGUILDBUILDPOINT | cond | 0x578548 | 行会建设点比较 | recorded |
| CHECKGUILDAURAEPOINT | cond | 0x578580 | 行会人气点比较 | recorded |
| CHECKGUILDSTABILITYPOINT | cond | 0x5785b8 | 行会安定点比较 | recorded |
| CHECKGUILDFLOURISHPOINT | cond | 0x5785f8 | 行会繁荣点比较 | recorded |
| CHECKCONTRIBUTION | cond | 0x578634 | 贡献度比较 | recorded |
| CHECKRANGEMONCOUNT | cond | 0x578664 | 范围内怪物数比较 | recorded |
| CHECKITEMADDVALUE | cond | 0x578698 | 物品极品附加值比较 | recorded |
| CHECKINMAPRANGE | cond | 0x5786c8 | 在地图范围内 | recorded |
| CASTLECHANGEDAY | cond | 0x5786f4 | 占领天数比较 | recorded |
| CASTLEWARAY | cond | 0x578720 | 攻城日比较 | recorded |
| ONLINELONGMIN | cond | 0x578744 | 连续在线分钟比较 | recorded |
| CHECKGUILDCHIEFITEMCOUNT | cond | 0x57876c | — | semantics-TBD |
| CHECKNAMEDATELIST | cond | 0x5787ac | 名字+日期名单 | recorded |
| CHECKMAPHUMANCOUNT | cond | 0x5787dc | 地图人数比较（扩展） | recorded |
| CHECKMAPMONCOUNT | cond | 0x578810 | 地图怪物数比较（扩展） | recorded |
| CHECKVAR | cond | 0x578840 | 自定义变量比较 | recorded |
| CHECKSERVERNAME | cond | 0x578860 | 服务器名匹配 | recorded |
| ISONMAP | cond | 0x57888c | 在指定地图 | recorded |
| CHECKMAPNAME | cond | 0x5788a8 | 当前地图名 = s | recorded |
| INSAFEZONE | cond | 0x5788d0 | 在安全区 | recorded |
| CHECKSKILL | cond | 0x5788f4 | 技能等级比较 | recorded |
| CHECKUSERDATE | cond | 0x578918 | 用户日期比较 | recorded |
| CHECKCONTAINSTEXT | cond | 0x578940 | 文本包含子串 | recorded |
| COMPARETEXT | cond | 0x578970 | 文本相等比较 | recorded |
| CHECKTEXTLIST | cond | 0x578994 | 文本在名单中 | recorded |
| ISGROUPMASTER | cond | 0x5789bc | 是队长 | recorded |
| CHECKCONTAINSTEXTLIST | cond | 0x5789e4 | 文本包含名单项 | recorded |
| CHECKONLINE | cond | 0x578a1c | 在线时长/人数比较 | recorded |
| CHECKTEXTLENGTH | cond | 0x578a40 | 文本长度比较 | recorded |
| ISDUPMODE | cond | 0x578a6c | 重复模式 | recorded |
| CHECKGAMEDIAMOND | cond | 0x578a8c | 金刚石比较 | recorded |
| CHECKGAMEGIRD | cond | 0x578abc | 灵符比较 | recorded |
| CHECKHUMCREDITEX | cond | 0x578ae4 | 声望扩展比较 | recorded |
| CHECKGAMEGLORY | cond | 0x578b14 | 荣誉值比较 | recorded |
| CHECKSTRINGLENGTH | cond | 0x578b40 | 字符串长度比较 | recorded |
| HAVHERO | cond | 0x578b70 | 有英雄 | recorded |
| CHECKONLINEPLAYCOUNT | cond | 0x578b8c | 在线人数比较 | recorded |
| CHECKRANGEMONCOUNTEX | cond | 0x578bc4 | 范围怪物数扩展 | recorded |
| CHECKMAPMOVE | cond | 0x578bfc | 地图移动条件 | recorded |
| CHECKNAMEDATETIMELIST | cond | 0x578c24 | 名字+日期时间名单 | recorded |
| KILLERRACE | cond | 0x578c5c | 击杀者种族 | recorded |
| CHECKCASTLEWARAREA | cond | 0x578c80 | 在攻城区域 | recorded |
| CHECKCASTLEWAR | cond | 0x578cb4 | 攻城战进行中 | recorded |
| CHECKUNDERWAR | cond | 0x578ce0 | 处于攻城战 | recorded |
| CHECKCURRTARGETRACE | cond | 0x578d08 | 当前目标种族 | recorded |
| CHECKMAPSAMEMONCOUNT | cond | 0x578d3c | 地图同名怪数 | recorded |
| CHECKMYSHOP | cond | 0x578d74 | 有个人商店 | recorded |
| CHECKSHOPNAME | cond | 0x578d98 | 个人商店名匹配 | recorded |
| CHECKSLAVEINRANGE | cond | 0x578dc0 | 宝宝在范围内 | recorded |
| CHECKRANGEHUMCOUNT | cond | 0x578df0 | 范围内人数 | recorded |
| CHECKHUMINRANGE | cond | 0x578e24 | 人在范围内 | recorded |
| CHECKGUILDMEMBERMAXLIMITCOUNT | cond | 0x578e50 | 行会人数上限 | recorded |
| CHECKNEWITEMVALUE | cond | 0x578e98 | 新物品附加值比较 | recorded |
| CHECKSHOPSTALLSTATUS | cond | 0x578ec8 | 摆摊状态 | recorded |
| CHECKHEROLOYAL | cond | 0x578f00 | 英雄忠诚度 | recorded |
| ISDUMMY | cond | 0x578f2c | 是假人 | recorded |
| CHECKDUMMYCOUNT | cond | 0x578f48 | 假人数量 | recorded |
| MAPHUMISSAMEGUILD | cond | 0x578f74 | 地图玩家同行会 | recorded |
| CHECKKILLMONNAME | cond | 0x578fa4 | 击杀怪物名匹配 | recorded |
| CHECKHITMONNAME | cond | 0x578fd4 | 攻击怪物名匹配 | recorded |
| CHECKOFFLINE | cond | 0x579000 | 离线挂机状态 | recorded |
| CHECKITEMNAMECOLOR | cond | 0x579028 | 物品名颜色 | recorded |
| KILLBYHUM | cond | 0x57905c | 被人击杀（死亡触发） | recorded |
| CHECKRANDOMNO | cond | 0x57907c | 随机数种子比较 | recorded |
| CHECKFOUNDRYITEM | cond | 0x5790a4 | 熔炼物品条件 | recorded |
| CHECKGUILDMEMBERCOUNT | cond | 0x5790d4 | 行会成员数 | recorded |
| CHECKUPGRADEITEMNAME | cond | 0x57910c | 升级物品名匹配 | recorded |
| CHECKLUCKPOINT | cond | 0x579144 | 幸运值比较 | recorded |
| CHECKMINE | cond | 0x579170 | 矿石数量 | recorded |
| CHECKHEROCOUNT | cond | 0x579190 | 英雄数量 | recorded |
| CHECKMAGICNAME | cond | 0x5791bc | 有指定技能 | recorded |
| CHECKKILLMOBNAME | cond | 0x5791e8 | 击杀怪物名匹配（Mob 变体） | recorded |
| CHECKKILLSLAVENAME | cond | 0x579218 | 宝宝击杀名匹配 | recorded |
| CHECKGUILDMEMBER | cond | 0x57924c | 是指定行会成员 | recorded |
| CHECKNATIONCREDIT | cond | 0x57927c | — | semantics-TBD |
| CHECKGAMEGOLDEX | cond | 0x5792ac | — | semantics-TBD |
| CHECKPULSELEVEL | cond | 0x5792d8 | — | semantics-TBD |
| CHECKHUMANPULSE | cond | 0x579304 | — | semantics-TBD |
| CHECKOPENPULSELEVEL | cond | 0x579330 | — | semantics-TBD |
| CHECKHEROAUTOPRACTICE | cond | 0x579364 | 英雄自动修炼开启（attrs heroautopractice != 0） | recorded |
| CHECKDEPUTYHERO | cond | 0x57939c | 副英雄槽占用（attrs herodeputy != 0） | recorded |
| CHECKHEROINSTORAGE | cond | 0x5793c8 | 英雄寄存中（attrs herostorage != 0） | recorded |
| CHECKREADSKILLNG | cond | 0x5793fc | — | semantics-TBD |
| CHECKNGLEVEL | cond | 0x57942c | — | semantics-TBD |
| CHECKOPENLASTSKILL | cond | 0x579454 | — | semantics-TBD |
| CHECKHEROJOB | cond | 0x579488 | 英雄职业 >= n（attrs herojob：0战1法2道） | recorded |
| CHECKHEROONLINE | cond | 0x5794b0 | 英雄出战中（attrs heroonline != 0） | recorded |
| CHECKINWARAREA | cond | 0x5794dc | — | semantics-TBD |
| CHECKITEMSTATE | cond | 0x579508 | — | semantics-TBD |
| CHECKPKPOINTEX | cond | 0x579534 | — | semantics-TBD |
| ISNEWSERVER | cond | 0x579560 | — | semantics-TBD |
| CHECKSUCKDAMAGE | cond | 0x579584 | — | semantics-TBD |
| CHECKMAPDUMMYCOUNT | cond | 0x5795b0 | — | semantics-TBD |
| CHECKGUILDMASTER | cond | 0x5795e4 | — | semantics-TBD |
| CHECKRECALL | cond | 0x579614 | — | semantics-TBD |
| CHECKTAKEOFFITEM | cond | 0x579638 | — | semantics-TBD |
| ISHIGH | cond | 0x579668 | — | semantics-TBD |
| CHECKHUMBAG | cond | 0x579684 | — | semantics-TBD |
| CHECKHAVEHERO | cond | 0x5796a8 | 有英雄（attrs herocount > 0，同 HAVHERO） | recorded |
| CHECKHEROLEVEL | cond | 0x5796d0 | 英雄等级 >= n（attrs herolevel） | recorded |
| CHECKHEROPKPOINT | cond | 0x5796fc | 英雄 PK 点 >= n（attrs heropkpoint） | recorded |
| CHECKHEROSUCKDAMAGE | cond | 0x57972c | 英雄吸血 >= n（attrs herosuckdamage） | recorded |
| CHECKITEMUPGRADECOUNT | cond | 0x579760 | — | semantics-TBD |
| CHECKATTACKMODE | cond | 0x579798 | — | semantics-TBD |
| DAYOFMONTH | cond | 0x5797c4 | — | semantics-TBD |
| CHECKITEMDURA | cond | 0x5797e8 | — | semantics-TBD |
| MONTHOFYEAR | cond | 0x579810 | — | semantics-TBD |
| CHECKNUMOFKICK | cond | 0x579834 | — | semantics-TBD |
| CHECKNATION | cond | 0x579860 | — | semantics-TBD |
| CHECKNATIONHUMCOUNT | cond | 0x579884 | — | semantics-TBD |
| CHECKITEMADDVALUEEX | cond | 0x5798b8 | — | semantics-TBD |
| CHECKGROUPMEMBERCOUNT | cond | 0x5798ec | — | semantics-TBD |
| CHECKTRANPOINT | cond | 0x579924 | — | semantics-TBD |
| CHECKMAPQUEST | cond | 0x579950 | 地图任务标记 == n（宿主 attrs 键 mapquest:地图名） | recorded |
| CHECKSTATIONTIME | cond | 0x579978 | — | semantics-TBD |
| CHECKKIMNEEDLE | cond | 0x5799a8 | — | semantics-TBD |
| CHECKHPPER | cond | 0x5799d4 | — | semantics-TBD |
| CHECKMPPER | cond | 0x5799f8 | — | semantics-TBD |
| CHECKDEARONLINE | cond | 0x579a1c | — | semantics-TBD |
| CHECKDEARONMAP | cond | 0x579a48 | — | semantics-TBD |
| CHECKREPAIRALLGOLD | cond | 0x579a74 | — | semantics-TBD |
| CHECKOPENGODBLESS | cond | 0x579aa8 | — | semantics-TBD |
| CHECKSHOWGODBLESS | cond | 0x579ad8 | — | semantics-TBD |
| CHECKFENGHAO | cond | 0x579b08 | — | semantics-TBD |
| CHECKFENGHAOCOUNT | cond | 0x579b30 | — | semantics-TBD |
| CHECKCLIENTWIDTH | cond | 0x579b60 | — | semantics-TBD |
| CHECKCLIENTHEIGHT | cond | 0x579b90 | — | semantics-TBD |
| CHECKNEWFENGHAOVALUE | cond | 0x579bc0 | — | semantics-TBD |
| CHECKKILLBYHUM | cond | 0x579bf8 | — | semantics-TBD |
| CHECKMASTERONLINE | cond | 0x579c24 | — | semantics-TBD |
| CHECKMASTERONMAP | cond | 0x579c54 | — | semantics-TBD |
| CHECKISPRENTICE | cond | 0x579c84 | — | semantics-TBD |
| CHECKPOSEISPRENTICE | cond | 0x579cb0 | — | semantics-TBD |
| CHECKFLUTECOUNT | cond | 0x579ce4 | — | semantics-TBD |
| CHECKITEMSTONECOUNT | cond | 0x579d10 | — | semantics-TBD |
| CHECKNPCSETIMAGE | cond | 0x579d44 | — | semantics-TBD |
| CHECKUPGRADECOUNT | cond | 0x579d74 | — | semantics-TBD |
| CHECKITEMS | cond | 0x579da4 | — | semantics-TBD |
| CHECKITEMWLOOKS | cond | 0x579dc8 | — | semantics-TBD |
| CHECKBOXITEMCOUNT | cond | 0x579df4 | — | semantics-TBD |
| CHECKONHORSE | cond | 0x579e24 | — | semantics-TBD |
| CHECKITEMHASSTONE | cond | 0x579e4c | — | semantics-TBD |
| CHECKACTIVEFENGHAO | cond | 0x579e7c | — | semantics-TBD |
| CHECKCUSTOMITEMPROGRESSBAR | cond | 0x579eb0 | — | semantics-TBD |
| CHECKCUSTOMITEMPROGRESSBARVALUE | cond | 0x579ef4 | — | semantics-TBD |
| CHECKCUSTOMITEMVALUE | cond | 0x579f40 | — | semantics-TBD |
| CHECKCUSTOMITEMBINDTYPE | cond | 0x579f78 | — | semantics-TBD |
| CHECKBAGITEMCOUNTEX | cond | 0x579fb4 | — | semantics-TBD |
| CHECKTAKEONITEM | cond | 0x579fe8 | — | semantics-TBD |
| CHECKSTONECOUNT | cond | 0x57a014 | — | semantics-TBD |
| CHECKITEMFLUTEINDEXHASSTONE | cond | 0x57a040 | — | semantics-TBD |
| ISNATIONKING | cond | 0x57a084 | — | semantics-TBD |
| CHECKNATIONNAMEEXISTS | cond | 0x57a0ac | — | semantics-TBD |
| CANVERIFYCODE | cond | 0x57a0e4 | — | semantics-TBD |
| CHECKVERIFYCODE | cond | 0x57a10c | — | semantics-TBD |
| CHECKMIRRORMAP | cond | 0x57a138 | — | semantics-TBD |
| CHECKMOBILENUMBER | cond | 0x57a164 | — | semantics-TBD |
| CHECKMOBILEBIND | cond | 0x57a194 | — | semantics-TBD |
| CHECKSTORAGEOPEN | cond | 0x57a1c0 | — | semantics-TBD |
| CHECKSCRIPTPARAM | cond | 0x57a1f0 | — | semantics-TBD |
| CANMOVEECTYPE | cond | 0x57a220 | — | semantics-TBD |
| POSEHAVEPRENTICE | cond | 0x57a248 | — | semantics-TBD |
| CHECKSELFRANKNO | cond | 0x57a278 | — | semantics-TBD |
| CHECKMAPMONINFO | cond | 0x57a2a4 | — | semantics-TBD |
| CHECKCALLGAMEPET | cond | 0x57a2d0 | — | semantics-TBD |
| CHECKGAMEPETLEVEL | cond | 0x57a300 | — | semantics-TBD |
| CHECKGAMEPETSKILLMAGIC | cond | 0x57a330 | — | semantics-TBD |
| CHECKSHOWFASHION | cond | 0x57a36c | — | semantics-TBD |
| CHECKISSELLPLAYER | cond | 0x57a39c | — | semantics-TBD |
| CHECKISSELLPLAYDELEGATOR | cond | 0x57a3cc | — | semantics-TBD |
| GETSTRINGPOSEX | cond | 0x57a40c | — | semantics-TBD |
| CacheGetStringPosEx | cond | 0x57a438 | — | semantics-TBD |
| CHECKCACHECONTAINSTEXTLIST | cond | 0x57a46c | — | semantics-TBD |
| CHECKCURRENTITEM | cond | 0x57a4b0 | — | semantics-TBD |
| CHECKGROUPLEADER | cond | 0x57a4e0 | — | semantics-TBD |
| CHECKSTOPM2MAKEMON | cond | 0x57a510 | — | semantics-TBD |
| CHECKANGRYVALUE | cond | 0x57a544 | — | semantics-TBD |
| CheckBagItems | cond | 0x57a570 | — | semantics-TBD |
| CacheCheckBagItems | cond | 0x57a598 | — | semantics-TBD |
| FindNpcPoint | cond | 0x57a5cc | — | semantics-TBD |
| FindMonPoint | cond | 0x57a5f4 | — | semantics-TBD |
| CheckGroupItem | cond | 0x57a61c | — | semantics-TBD |
| CheckInMiniMap | cond | 0x57a648 | — | semantics-TBD |
| CheckVarInList | cond | 0x57a674 | — | semantics-TBD |
| CheckListAllDigit | cond | 0x57a6a0 | — | semantics-TBD |
| CheckSpaceMotaebo | cond | 0x57a6d0 | — | semantics-TBD |
| CheckCacheTextList | cond | 0x57a700 | — | semantics-TBD |
| IsEscorting | cond | 0x57a734 | — | semantics-TBD |
| CHECKCURRRTARGETSLAVE | cond | 0x57a758 | — | semantics-TBD |
| CHECKCURRTARGETSLAVE | cond | 0x57a790 | — | semantics-TBD |
| CHECKSHIELDSTATEOPEN | cond | 0x57a7c8 | — | semantics-TBD |
| CheckBattleStatus | cond | 0x57a800 | — | semantics-TBD |
| CheckPoseActor | cond | 0x57a830 | — | semantics-TBD |
| CheckStateValue | cond | 0x57a85c | — | semantics-TBD |
| CheckAssessHero | cond | 0x57a888 | — | semantics-TBD |
| CheckDictAllDigit | cond | 0x57a8b4 | — | semantics-TBD |
| CheckInDict | cond | 0x57a8e4 | — | semantics-TBD |
| IsSpanRegionHumam | cond | 0x57a908 | — | semantics-TBD |
| CheckConnectToSpanRegionMaster | cond | 0x57a938 | — | semantics-TBD |
| CheckBindMoney | cond | 0x57a984 | — | semantics-TBD |
| CheckChangeItemName | cond | 0x57a9b0 | — | semantics-TBD |
| CheckCustomItemOpen | cond | 0x57a9e4 | — | semantics-TBD |
| CheckItemTrainingCount | cond | 0x57aa18 | — | semantics-TBD |
| SET | act | 0x581da8 | 变量赋值 [n]=v | recorded |
| TAKE | act | 0x581dbc | 收取物品 名 数量 | recorded |
| GIVE | act | 0x581dd4 | 给予物品 名 数量 | recorded |
| TAKEW | act | 0x581dec | 收取身上装备 | recorded |
| CLOSE | act | 0x581e04 | 关闭对话窗 | recorded |
| RESET | act | 0x581e1c | 变量清零/名单重置 [n] | recorded |
| BREAK | act | 0x581e34 | 中断当前脚本段 | recorded |
| TIMERECALL | act | 0x581e4c | 定时召回 分钟 @标签 | recorded |
| PARAM1 | act | 0x581e70 | 参数槽 1 | recorded |
| PARAM2 | act | 0x581e8c | 参数槽 2 | recorded |
| PARAM3 | act | 0x581ea8 | 参数槽 3 | recorded |
| PARAM4 | act | 0x581ec4 | 参数槽 4 | recorded |
| EXEACTION | act | 0x581ee0 | 执行动作串 | recorded |
| MAPMOVE | act | 0x581f00 | 传送 地图 x y | recorded |
| MAP | act | 0x581f1c | 同图随机传送 | recorded |
| TAKECHECKITEM | act | 0x581f30 | 检查并收取物品 | recorded |
| MONGEN | act | 0x581f58 | 刷怪 地图 x y 怪名 数量 范围 | recorded |
| MONCLEAR | act | 0x581f74 | 清图怪物 地图 怪名 | recorded |
| MOV | act | 0x581f94 | 变量传送 MOV dst src | recorded |
| INC | act | 0x581fa8 | 变量加 | recorded |
| DEC | act | 0x581fbc | 变量减 | recorded |
| SUM | act | 0x581fd0 | 变量求和 | recorded |
| DIV | act | 0x581fe4 | 变量除 | recorded |
| MUL | act | 0x581ff8 | 变量乘 | recorded |
| PERCENT | act | 0x58200c | 变量百分比 | recorded |
| BREAKTIMERECALL | act | 0x582028 | 清除定时召回 | recorded |
| SENDMSG | act | 0x582054 | 发送消息 类型 内容（频道由类型码定） | recorded |
| LINEMSG | act | 0x582070 | 行消息 | recorded |
| CHANGEMODE | act | 0x58208c | 改模式（隐身/无敌等） | recorded |
| PKPOINT | act | 0x5820b0 | PK 值操作 | recorded |
| RECALLMOB | act | 0x5820cc | 召唤宝宝 怪名 等级 数量 | recorded |
| KICK | act | 0x5820ec | 踢下线 | recorded |
| MOVR | act | 0x582104 | 变量随机赋值 MOVR dst n | recorded |
| EXCHANGEMAP | act | 0x58211c | 交换地图玩家 | recorded |
| RECALLMAP | act | 0x582140 | 召回地图全体玩家 | recorded |
| ADDBATCH | act | 0x582160 | 批量加入 | recorded |
| BATCHDELAY | act | 0x582180 | 批量延迟 | recorded |
| BATCHMOVE | act | 0x5821a4 | 批量移动 | recorded |
| PLAYDICE | act | 0x5821c4 | 掷骰子 | recorded |
| ADDNAMELIST | act | 0x5821e4 | 名字加入名单文件 | recorded |
| DELNAMELIST | act | 0x582208 | 名字移出名单 | recorded |
| ADDGUILDLIST | act | 0x58222c | 行会加入名单 | recorded |
| DELGUILDLIST | act | 0x582254 | 行会移出名单 | recorded |
| ADDACCOUNTLIST | act | 0x58227c | 账号加入名单 | recorded |
| DELACCOUNTLIST | act | 0x5822a8 | 账号移出名单 | recorded |
| ADDIPLIST | act | 0x5822d4 | IP 加入名单 | recorded |
| DELIPLIST | act | 0x5822f4 | IP 移出名单 | recorded |
| GOQUEST | act | 0x582314 | 进入任务地图 | recorded |
| ENDQUEST | act | 0x582330 | 结束任务 | recorded |
| GOTO | act | 0x582350 | 跳转 @标签 | recorded |
| HAIRCOLOR | act | 0x582368 | 改发色 | recorded |
| WEARCOLOR | act | 0x582388 | 改衣色 | recorded |
| HAIRSTYLE | act | 0x5823a8 | 改发型 | recorded |
| MONRECALL | act | 0x5823c8 | 怪物召回 | recorded |
| HAIRRNDCOL | act | 0x5823e8 | 随机发色 | recorded |
| RANDSETDAILYQUEST | act | 0x58240c | 随机日常任务 | recorded |
| RECALLGROUPMEMBERS | act | 0x58243c | 召回队友 | recorded |
| MAPTING | act | 0x582470 | 地图随机传送（Ting） | recorded |
| DELAYCALL | act | 0x58248c | 延迟调用 @标签 | recorded |
| DELAYGOTO | act | 0x5824ac | 延迟跳转 秒 @标签 | recorded |
| MONADDITEM | act | 0x5824cc | 给怪物加掉落物 | recorded |
| CLEARITEMMAP | act | 0x5824f0 | 清地图物品 | recorded |
| CHANGEGENDER | act | 0x582518 | 变性 | recorded |
| CREATENPC | act | 0x582540 | 创建 NPC | recorded |
| CLEARDELAYGOTO | act | 0x582560 | 清除延迟跳转 | recorded |
| GROUPMOVE | act | 0x58258c | 组队传送 | recorded |
| CLEARNAMELIST | act | 0x5825ac | 清空名单 | recorded |
| KILLSLAVE | act | 0x5825d4 | 杀死宝宝 | recorded |
| CHANGELEVEL | act | 0x5825f4 | 调整等级 | recorded |
| MARRY | act | 0x582618 | 结婚 | recorded |
| UNMARRY | act | 0x582630 | 离婚 | recorded |
| GETMARRY | act | 0x58264c | 取配偶名 | recorded |
| GETMASTER | act | 0x58266c | 取师父名 | recorded |
| CLEARSKILL | act | 0x58268c | 清空技能 | recorded |
| DELNOJOBSKILL | act | 0x5826b0 | 删非职业技能 | recorded |
| DELSKILL | act | 0x5826d8 | 删技能 | recorded |
| ADDSKILL | act | 0x5826f8 | 加技能 名 等级 | recorded |
| SKILLLEVEL | act | 0x582718 | 调技能等级 | recorded |
| CHANGEPKPOINT | act | 0x58273c | 调整 PK 值 | recorded |
| CHANGEEXP | act | 0x582764 | 调整经验 | recorded |
| CHANGEJOB | act | 0x582784 | 转职 | recorded |
| MISSION | act | 0x5827a4 | 设定任务地图/坐标（MOBPLACE 刷怪地点） | recorded |
| MOBPLACE | act | 0x5827c0 | 在 MISSION 地点刷任务怪（怪名支持 <$STR(Sn)>；PARAM1..4 随副作用下发） | recorded |
| SETMEMBERTYPE | act | 0x5827e0 | — | semantics-TBD |
| SETMEMBERLEVEL | act | 0x582808 | — | semantics-TBD |
| GAMEGOLD | act | 0x582834 | — | semantics-TBD |
| AUTOADDGAMEGOLD | act | 0x582854 | — | semantics-TBD |
| AUTOSUBGAMEGOLD | act | 0x582880 | — | semantics-TBD |
| CHANGENAMECOLOR | act | 0x5828ac | — | semantics-TBD |
| CLEARPASSWORD | act | 0x5828d8 | — | semantics-TBD |
| RENEWLEVEL | act | 0x582900 | — | semantics-TBD |
| KILLMONEXPRATE | act | 0x582924 | — | semantics-TBD |
| POWERRATE | act | 0x582950 | — | semantics-TBD |
| CHANGEPERMISSION | act | 0x582970 | — | semantics-TBD |
| KILL | act | 0x5829a0 | — | semantics-TBD |
| BONUSPOINT | act | 0x5829b8 | — | semantics-TBD |
| RESTRENEWLEVEL | act | 0x5829dc | — | semantics-TBD |
| DELMARRY | act | 0x582a08 | — | semantics-TBD |
| DELMASTER | act | 0x582a28 | — | semantics-TBD |
| MASTER | act | 0x582a48 | — | semantics-TBD |
| UNMASTER | act | 0x582a64 | — | semantics-TBD |
| CREDITPOINT | act | 0x582a84 | — | semantics-TBD |
| CLEARNEEDITEMS | act | 0x582aa8 | — | semantics-TBD |
| CLEARMAKEITEMS | act | 0x582ad4 | — | semantics-TBD |
| SETSENDMSGFLAG | act | 0x582b00 | — | semantics-TBD |
| UPGRADEITEM | act | 0x582b2c | — | semantics-TBD |
| UPGRADEITEMEX | act | 0x582b50 | — | semantics-TBD |
| MONGENEX | act | 0x582b78 | — | semantics-TBD |
| CLEARMAPMON | act | 0x582b98 | — | semantics-TBD |
| SETMPAMODE | act | 0x582bbc | — | semantics-TBD |
| GAMEPOINT | act | 0x582be0 | — | semantics-TBD |
| PKZONE | act | 0x582c00 | — | semantics-TBD |
| RESTBONUSPOINT | act | 0x582c1c | — | semantics-TBD |
| TAKECASTLEGOLD | act | 0x582c48 | — | semantics-TBD |
| HUMANHP | act | 0x582c74 | — | semantics-TBD |
| HUMANMP | act | 0x582c90 | — | semantics-TBD |
| GUILDBUILDPOINT | act | 0x582cac | — | semantics-TBD |
| GUILDAURAEPOINT | act | 0x582cd8 | — | semantics-TBD |
| GUILDSTABILITYPOINT | act | 0x582d04 | — | semantics-TBD |
| GUILDFLOURISHPOINT | act | 0x582d38 | — | semantics-TBD |
| OPENITEMBOX | act | 0x582d6c | — | semantics-TBD |
| SETRANKLEVELNAME | act | 0x582d90 | — | semantics-TBD |
| GMEXECUTE | act | 0x582dc0 | — | semantics-TBD |
| GUILDCHIEFITEMCOUNT | act | 0x582de0 | — | semantics-TBD |
| ADDNAMEDATELIST | act | 0x582e14 | — | semantics-TBD |
| ADDUSERDATE | act | 0x582e40 | — | semantics-TBD |
| DELNAMEDATELIST | act | 0x582e64 | — | semantics-TBD |
| DELUSERDATE | act | 0x582e90 | — | semantics-TBD |
| MOBFIREBURN | act | 0x582eb4 | — | semantics-TBD |
| MESSAGEBOX | act | 0x582ed8 | — | semantics-TBD |
| SETSCRIPTFLAG | act | 0x582efc | — | semantics-TBD |
| SETAUTOGETEXP | act | 0x582f24 | — | semantics-TBD |
| VAR | act | 0x582f4c | — | semantics-TBD |
| LOADVAR | act | 0x582f60 | — | semantics-TBD |
| SAVEVAR | act | 0x582f7c | — | semantics-TBD |
| CALCVAR | act | 0x582f98 | — | semantics-TBD |
| OFFLINE | act | 0x582fb4 | — | semantics-TBD |
| OFFLINEPLAY | act | 0x582fd0 | — | semantics-TBD |
| KICKOFFLINE | act | 0x582ff4 | — | semantics-TBD |
| STARTTAKEGOLD | act | 0x583018 | — | semantics-TBD |
| ANSIREPLACETEXT | act | 0x583040 | — | semantics-TBD |
| ENCODETEXT | act | 0x58306c | — | semantics-TBD |
| DECODETEXT | act | 0x583090 | — | semantics-TBD |
| ADDTEXTLIST | act | 0x5830b4 | — | semantics-TBD |
| DELTEXTLIST | act | 0x5830d8 | — | semantics-TBD |
| DELTEXTLISTLINE | act | 0x5830fc | — | semantics-TBD |
| GROUPMAPMOVE | act | 0x583128 | — | semantics-TBD |
| RECALLHUMAN | act | 0x583150 | — | semantics-TBD |
| REGOTO | act | 0x583174 | — | semantics-TBD |
| GUILDMOVE | act | 0x583190 | — | semantics-TBD |
| GUILDMAPMOVE | act | 0x5831b0 | — | semantics-TBD |
| RANDOMMOVE | act | 0x5831d8 | — | semantics-TBD |
| USEBONUSPOINT | act | 0x5831fc | — | semantics-TBD |
| GAMEDIAMOND | act | 0x583224 | — | semantics-TBD |
| GAMEGIRD | act | 0x583248 | — | semantics-TBD |
| CHANGENHUMCREDITEX | act | 0x583268 | — | semantics-TBD |
| GAMEGLORY | act | 0x58329c | 荣誉操作 | recorded |
| AUTOTAKEONITEM | act | 0x5832bc | 自动穿装备 | recorded |
| TAKEONITEM | act | 0x5832e8 | 穿装备 | recorded |
| TAKEON | act | 0x58330c | 穿装备（简式） | recorded |
| AUTOTAKEONITEMEX | act | 0x583328 | 自动穿装备扩展 | recorded |
| AUTOTAKEOFFITEM | act | 0x583358 | 自动脱装备 | recorded |
| TAKEOFFITEM | act | 0x583384 | 脱装备 | recorded |
| TAKEOFF | act | 0x5833a8 | 脱装备（简式） | recorded |
| AUTOGOTOXY | act | 0x5833c4 | 自动寻路 x y | recorded |
| CLICKNPCLABEL | act | 0x5833e8 | 触发 NPC 标签 | recorded |
| CREATEHERO | act | 0x583410 | 创建英雄 | recorded |
| DELETEHERO | act | 0x583434 | 删除英雄 | recorded |
| OPENMISSIONDLG | act | 0x583458 | 打开任务框 | recorded |
| GETRANDOMTEXT | act | 0x583484 | 取随机文本行 | recorded |
| GETRANDOMLINETEXT | act | 0x5834ac | 取随机行文本 | recorded |
| CREATEFILE | act | 0x5834dc | 创建文件 | recorded |
| RECALLMOBEX | act | 0x583500 | 召唤宝宝扩展 | recorded |
| CHANGERANGEMONPOS | act | 0x583524 | 改范围怪物位置 | recorded |
| SETONTIMER | act | 0x583554 | 开启定时器 编号 秒 @标签 | recorded |
| SETOFFTIMER | act | 0x583578 | 关闭定时器 编号 | recorded |
| SENDMOVEMSG | act | 0x58359c | 移动消息 | recorded |
| SENDCENTERMSG | act | 0x5835c0 | 屏幕中央消息 | recorded |
| SENDDELAYMSG | act | 0x5835e8 | 延迟消息 | recorded |
| QUERYYBDEAL | act | 0x583610 | 查询元宝交易 | recorded |
| QUERYYBSELL | act | 0x583634 | 查询元宝出售 | recorded |
| OPENYBDEAL | act | 0x583658 | 打开元宝交易 | recorded |
| ADDNAMEDATETIMELIST | act | 0x58367c | 名字+时间加入名单 | recorded |
| SENDTOPCHATBOARDMSG | act | 0x5836b0 | 顶部聊天板消息 | recorded |
| TAGMAPMOVE | act | 0x5836e4 | 标记传送 | recorded |
| TAGMAPINFO | act | 0x583708 | 标记点信息 | recorded |
| CLEARREMEMBER | act | 0x58372c | 清记忆 | recorded |
| PLAYEFFECT | act | 0x583754 | 播放特效 | recorded |
| SCREENEFFECT | act | 0x583778 | 屏幕特效 | recorded |
| MAPEFFECT | act | 0x5837a0 | 地图特效 | recorded |
| PLAYSOUND | act | 0x5837c0 | 播放声音 编号 | recorded |
| OPENBIGDIALOGBOX | act | 0x5837e0 | 打开大对话框 | recorded |
| OPENMERCHANTBIGDLG | act | 0x583810 | 打开商人大对话框 | recorded |
| CLOSEMERCHANTBIGDLG | act | 0x583844 | 关闭商人大对话框 | recorded |
| CHANGESPEED | act | 0x583878 | 调整速度（攻/移/魔） | recorded |
| ACTREPAIRALL | act | 0x58389c | 全身特修 | recorded |
| GOHOME | act | 0x5838c4 | 回城 | recorded |
| ADDTOCASTLEWARLIST | act | 0x5838e0 | 加入攻城名单 | recorded |
| ADDGUILDMEMBER | act | 0x583914 | 加行会成员 | recorded |
| RELIVE | act | 0x583940 | 复活 | recorded |
| REALIVE | act | 0x58395c | 真复活 | recorded |
| THROWITEM | act | 0x583978 | 扔物品 地图 x y 名 数量 | recorded |
| CREATEMYSHOP | act | 0x583998 | 创建个人商店 | recorded |
| GUILDNOTICEMSG | act | 0x5839c0 | 行会公告 | recorded |
| HCALL | act | 0x5839ec | 行会召唤 | recorded |
| CHANGEGUILDMEMBERMAXLIMITCOUNT | act | 0x583a04 | 改行会人数上限 | recorded |
| OPENUPGRADEDLG | act | 0x583a50 | 打开升级框 | recorded |
| TAKEDLGITEM | act | 0x583a7c | 收取对话框物品 | recorded |
| RECLAIMITEM | act | 0x583aa0 | 取回物品 | recorded |
| SETNEWITEMVALUE | act | 0x583ac4 | 设物品附加值 | recorded |
| SETITEMEFFECT | act | 0x583af0 | 设物品特效 | recorded |
| SETBODYCOLOR | act | 0x583b18 | 设身体颜色 | recorded |
| MAKEPOSION | act | 0x583b40 | 施毒 | recorded |
| SHOPSTALL | act | 0x583b64 | 摆摊 | recorded |
| SETICON | act | 0x583b84 | 设置图标 | recorded |
| OPENWEBSITE | act | 0x583ba0 | 打开网址 | recorded |
| WEBBROWSER | act | 0x583bc4 | 内嵌浏览器 | recorded |
| CHANGEHUMABILITY | act | 0x583be8 | 改人物属性 | recorded |
| CHANGEHUMABILITYEX | act | 0x583c18 | 改人物属性扩展 | recorded |
| SETSTRINGBLANK | act | 0x583c4c | 字符串置空 | recorded |
| GETITEMADDVALUE | act | 0x583c78 | 取极品附加值 | recorded |
| CHANGEITEMADDVALUE | act | 0x583ca4 | 改极品附加值 | recorded |
| CHANGEMODEEX | act | 0x583cd8 | 改模式扩展 | recorded |
| MOVEMAPPLAY | act | 0x583d00 | 地图玩家批量移动 | recorded |
| CHANGEHEROLOYAL | act | 0x583d24 | 英雄忠诚 | recorded |
| MAGICDISABLED | act | 0x583d50 | 禁用魔法 | recorded |
| GETRANDOMLINETEXTEX | act | 0x583d78 | 取随机行文本扩展 | recorded |
| GETPOSENAME | act | 0x583dac | 取对面玩家名 | recorded |
| CHANGEATTATCKMODE | act | 0x583dd0 | 改攻击模式 | recorded |
| GETDUMMYNAME | act | 0x583e00 | 取假人名 | recorded |
| RECALLHERO | act | 0x583e28 | 召回英雄 | recorded |
| SETDUMMYHERONAME | act | 0x583e4c | 设假人英雄名 | recorded |
| SETDUMMYCONFIGFILENAME | act | 0x583e7c | 设假人配置文件 | recorded |
| LOADDUMMYCONFIGFILE | act | 0x583eb8 | 加载假人配置 | recorded |
| DUMMYSTART | act | 0x583eec | 假人启动 | recorded |
| DUMMYSTOP | act | 0x583f10 | 假人停止 | recorded |
| DUMMYLOGON | act | 0x583f30 | 假人登录 | recorded |
| SETWEATHEREFFECT | act | 0x583f54 | 天气特效 | recorded |
| ADDMAPGATE | act | 0x583f84 | 加地图门点 | recorded |
| DELMAPGATE | act | 0x583fa8 | 删地图门点 | recorded |
| GETMAPGATE | act | 0x583fcc | 取地图门点 | recorded |
| RECALLSELF | act | 0x583ff0 | 自我召回 | recorded |
| SENDTOPMSG | act | 0x584014 | 顶部滚动公告 | recorded |
| CHANGESLAVELEVEL | act | 0x584038 | 调宝宝等级 | recorded |
| SETHUMATTACKMODE | act | 0x584068 | 设攻击模式 | recorded |
| GETLISTSTRING | act | 0x584098 | 取名单行 | recorded |
| GETUSERITEMNAME | act | 0x5840c0 | 取装备名 | recorded |
| GETCALLMOB | act | 0x5840ec | 取召唤怪名 | recorded |
| KILLCALLMOB | act | 0x584110 | 杀召唤怪 | recorded |
| ADDATTACKSABUKALL | act | 0x584134 | 全体攻城 | recorded |
| CHANGEITEMNAMECOLOR | act | 0x584164 | 改物品名颜色 | recorded |
| SETRANDOMNO | act | 0x584198 | 设随机种子 | recorded |
| GIVEFOUNDRYITEM | act | 0x5841bc | 给予熔炼物品 | recorded |
| SHOWFOUNDRYITEM | act | 0x5841e8 | 展示熔炼物品 | recorded |
| CHALLENGMAPMOVE | act | 0x584214 | 挑战地图传送 | recorded |
| GETCHALLENGEBAKITEM | act | 0x584240 | 取挑战备份物品 | recorded |
| DELNPC | act | 0x584274 | 删除 NPC | recorded |
| PLAYMUSIC | act | 0x584290 | 播放音乐 | recorded |
| OPENUPGRADEDIALOG | act | 0x5842b0 | 打开升级对话框 | recorded |
| SETUPGRADEFAIL | act | 0x5842e0 | 设置升级失败 | recorded |
| CLEARSTONEUPGRADE | act | 0x58430c | 清除宝石升级 | recorded |
| TAKEMINE | act | 0x58433c | 收取矿石 | recorded |
| SETSUCKDAMAGE | act | 0x58435c | 设吸血 | recorded |
| SETHEROSUCKDAMAGE | act | 0x584384 | 设英雄吸血 | recorded |
| GETSTRINGPOS | act | 0x5843b4 | 取子串位置 | recorded |
| CHANGEITEMNAME | act | 0x5843dc | 改物品名 | recorded |
| THROUGHHUM | act | 0x584408 | 穿透人物 | recorded |
| CREATEGROUPFAIL | act | 0x58442c | 建队失败触发 | recorded |
| CHANGEHEARMSGCOLOR | act | 0x584458 | 改喊话颜色 | recorded |
| ADDGUILDMEMBERCOUNT | act | 0x58448c | 加行会人数上限 | recorded |
| GOTONOW | act | 0x5844c0 | 立即跳转 | recorded |
| CHANGESLAVENAMECOLOR | act | 0x5844dc | 改宝宝名颜色 | recorded |
| ADDFUNITEMDURA | act | 0x584514 | 加功能物品持久 | recorded |
| GIVEMINE | act | 0x584540 | 给予矿石 | recorded |
| GAMEGOLDEX | act | 0x584560 | 元宝扩展操作 | recorded |
| GETOPPOSITEHUMNAME | act | 0x584584 | 取对面人名 | recorded |
| OPENDRAGONBOX | act | 0x5845b8 | 打开龙箱 | recorded |
| SAVEHERO | act | 0x5845e0 | 保存英雄 | recorded |
| GETHERO | act | 0x584600 | 取英雄 | recorded |
| CLOSEDRINK | act | 0x58461c | 关闭饮酒 | recorded |
| PLAYDRINKMSG | act | 0x584640 | 饮酒消息 | recorded |
| OPENPLAYDRINK | act | 0x584668 | 开启饮酒 | recorded |
| ASSESSMENTHERO | act | 0x584690 | 英雄评定 | recorded |
| OPENHEROAUTOPRACTICE | act | 0x5846bc | — | semantics-TBD |
| STOPHEROAUTOPRACTICE | act | 0x5846f4 | — | semantics-TBD |
| OPENPULSE | act | 0x58472c | — | semantics-TBD |
| CHANGEPULSELEVEL | act | 0x58474c | — | semantics-TBD |
| READSKILLNG | act | 0x58477c | — | semantics-TBD |
| CHANGENGLEVEL | act | 0x5847a0 | — | semantics-TBD |
| CHANGENGEXP | act | 0x5847c8 | — | semantics-TBD |
| OPENLASTSKILL | act | 0x5847ec | — | semantics-TBD |
| CHANGEHEROLEVEL | act | 0x584814 | 英雄等级 +n/-n/设定（attrs herolevel，下限 0） | recorded |
| CHANGEHEROPKPOINT | act | 0x584840 | 英雄 PK 点 +n/-n/设定（attrs heropkpoint） | recorded |
| GIVESTATEITEM | act | 0x584870 | — | semantics-TBD |
| SETITEMSTATE | act | 0x584898 | — | semantics-TBD |
| DELETESKILLNG | act | 0x5848c0 | — | semantics-TBD |
| SORTVARTOLIST | act | 0x5848e8 | — | semantics-TBD |
| SORTHUMVARTOLIST | act | 0x584910 | — | semantics-TBD |
| SORTHUMVARTOLISTEX | act | 0x584940 | — | semantics-TBD |
| SETSHOPNAME | act | 0x584974 | — | semantics-TBD |
| FORBIDMYSHOP | act | 0x584998 | — | semantics-TBD |
| ADDMAPROUTE | act | 0x5849c0 | — | semantics-TBD |
| SETMAPROUTE | act | 0x5849e4 | — | semantics-TBD |
| DELMAPROUTE | act | 0x584a08 | — | semantics-TBD |
| GETMAPROUTEINFO | act | 0x584a2c | — | semantics-TBD |
| CHANGEMAPDESC | act | 0x584a58 | — | semantics-TBD |
| CHANGEITEMDURA | act | 0x584a80 | — | semantics-TBD |
| CHANGEDRESSEFFECT | act | 0x584aac | — | semantics-TBD |
| CHANGEGUILDMASTER | act | 0x584adc | — | semantics-TBD |
| ADDGUILD | act | 0x584b0c | — | semantics-TBD |
| CLEARHEROALLSKILL | act | 0x584b2c | 清空英雄技能（引擎 effect 钩子） | recorded |
| TAKEEX | act | 0x584b5c | — | semantics-TBD |
| RANDOMKILLMON | act | 0x584b78 | — | semantics-TBD |
| SETSHOPITEMPRICERATE | act | 0x584ba0 | — | semantics-TBD |
| SETITEMSLIGHT | act | 0x584bd8 | — | semantics-TBD |
| TAKEHERO | act | 0x584c00 | 收回英雄（heroonline=0 + effect 钩子） | recorded |
| ADDTEXTLISTEX | act | 0x584c20 | — | semantics-TBD |
| MOVEMONTOPOS | act | 0x584c48 | — | semantics-TBD |
| FORCEDIRECTORIES | act | 0x584c70 | — | semantics-TBD |
| OPENITEMBOXEX | act | 0x584ca0 | — | semantics-TBD |
| GETUSERNAME | act | 0x584cc8 | — | semantics-TBD |
| GOTOLABEL | act | 0x584cec | — | semantics-TBD |
| JOINNATION | act | 0x584d0c | — | semantics-TBD |
| ADDBUTTON | act | 0x584d30 | — | semantics-TBD |
| DELBUTTON | act | 0x584d50 | — | semantics-TBD |
| CHANGENATIONCREDIT | act | 0x584d70 | — | semantics-TBD |
| SHOWPHANTOM | act | 0x584da4 | 显示幻影 | recorded |
| SETCLIENTBUFF | act | 0x584dc8 | — | semantics-TBD |
| CLOSECLIENTBUFF | act | 0x584df0 | — | semantics-TBD |
| CHANGEITEMUPGRADECOUNT | act | 0x584e1c | — | semantics-TBD |
| CHANGEHEROJOB | act | 0x584e58 | 英雄职业 +n/-n/设定（attrs herojob，0..2） | recorded |
| CHANGETRANPOINT | act | 0x584e80 | — | semantics-TBD |
| SUPERMOVEMSG | act | 0x584eac | — | semantics-TBD |
| SENDNEWLINEMSG | act | 0x584ed4 | — | semantics-TBD |
| OPENBOOKS | act | 0x584f00 | — | semantics-TBD |
| CREATEECTYPE | act | 0x584f20 | — | semantics-TBD |
| MOVEECTYPE | act | 0x584f48 | — | semantics-TBD |
| MOVEGROUPECTYPE | act | 0x584f6c | — | semantics-TBD |
| MOBECTYPEMON | act | 0x584f98 | 怪物类型标记 | recorded |
| CLEARECTYPEMON | act | 0x584fc0 | 清类型标记 | recorded |
| SETMAPQUEST | act | 0x584fec | 设置地图任务标记 | recorded |
| TAKEKIMNEEDLE | act | 0x585010 | 收取金针 | recorded |
| SCENESHAKE | act | 0x585038 | 场景震动 | recorded |
| CHANGESTATE | act | 0x58505c | 改变状态 | recorded |
| ACTIVATIONCASKET | act | 0x585080 | 激活宝箱 | recorded |
| CLOSESNDACASKET | act | 0x5850b0 | 关闭二级宝箱 | recorded |
| SETSNDACASKET | act | 0x5850dc | 设二级宝箱 | recorded |
| SHOWPROGRESSBARDLG | act | 0x585104 | 显示进度条 | recorded |
| TAKEBAGITEM | act | 0x585138 | 收取背包物品 | recorded |
| ADDHPPER | act | 0x58515c | 按百分比加 HP | recorded |
| ADDMPPER | act | 0x58517c | 按百分比加 MP | recorded |
| GETPLAYINFO | act | 0x58519c | 取玩家信息 | recorded |
| SETPLAYINFO | act | 0x5851c0 | 设玩家信息 | recorded |
| SETUPGRADEITEM | act | 0x5851e4 | 放入升级物品 | recorded |
| RETURNBOXITEM | act | 0x585210 | 返回宝箱物品 | recorded |
| DELBOXITEM | act | 0x585238 | 删除宝箱物品 | recorded |
| UNALLOWITEMINTOBOX | act | 0x58525c | 禁止物品入箱 | recorded |
| PLAYMAGICBALLEFFECT | act | 0x585290 | 魔法球特效 | recorded |
| REFRESHBAG | act | 0x5852c4 | 刷新背包 | recorded |
| GIVEBOXITEM | act | 0x5852e8 | 给予宝箱物品 | recorded |
| GIVEBOXITEMEX | act | 0x58530c | 给予宝箱物品扩展 | recorded |
| SETMONCOLOR | act | 0x585334 | 设怪物颜色 | recorded |
| CHANGEBMZ | act | 0x585358 | 改变身 | recorded |
| GETNEWITEMVALUE | act | 0x585378 | 取物品附加值 | recorded |
| SETNEWITEMVALUEEX | act | 0x5853a4 | 设物品附加值扩展 | recorded |
| HIGHLEVELKILLMONFIXEXP | act | 0x5853d4 | 高级杀怪经验修正 | recorded |
| SETOFFLINEPLAY | act | 0x585410 | 设置离线挂机 | recorded |
| SHOWGODBLESS | act | 0x58543c | 显示祝福 | recorded |
| OPENGODBLESS | act | 0x585464 | 开启祝福 | recorded |
| CLOSEGODBLESS | act | 0x58548c | 关闭祝福 | recorded |
| STOPPLAYEFFECT | act | 0x5854b4 | 停止特效 | recorded |
| CLEARPLAYEFFECT | act | 0x5854e0 | 清除特效 | recorded |
| HEROLOGINOUT | act | 0x58550c | 英雄上下线 | recorded |
| GOLDCOUNT | act | 0x585534 | 金币计数 | recorded |
| GIVEFENGHAO | act | 0x585554 | 给予封号 | recorded |
| RECYCFENGHAO | act | 0x585578 | 回收封号 | recorded |
| UPGRADEFENGHAO | act | 0x5855a0 | 升级封号 | recorded |
| SETNEWFENGHAOVALUE | act | 0x5855cc | 设封号属性 | recorded |
| CLEARALLPULSE | act | 0x585600 | 清经脉 | recorded |
| OPENGAMESHOP | act | 0x585628 | 打开游戏商城 | recorded |
| DELGUILDMEMBER | act | 0x585650 | 删行会成员 | recorded |
| CREATGROUP | act | 0x58567c | 创建队伍 | recorded |
| GETGROUPCOUNT | act | 0x5856a0 | 取队伍人数 | recorded |
| GETMASTERCOUNT | act | 0x5856c8 | 取徒弟数 | recorded |
| GETMASTERLIST | act | 0x5856f4 | 取徒弟名单 | recorded |
| SETFLUTECOUNT | act | 0x58571c | 设孔数 | recorded |
| SETNPCIMAGE | act | 0x585744 | 设 NPC 图片 | recorded |
| SETNPCIMAGETIME | act | 0x585768 | 设 NPC 图片时长 | recorded |
| OPENSTORAGEVIEW | act | 0x585794 | 打开仓库视图 | recorded |
| CLOSEBIGDIALOGBOX | act | 0x5857c0 | 关闭大对话框 | recorded |
| STARTAUTOPLAYGAME | act | 0x5857f0 | 开始自动挂机 | recorded |
| STOPAUTOPLAYGAME | act | 0x585820 | 停止自动挂机 | recorded |
| OPENGAMESHOPDLG | act | 0x585850 | 打开商城框 | recorded |
| ITEMFLUTESTONE | act | 0x58587c | 物品打孔 | recorded |
| ITEMFLUTESTONEEX | act | 0x5858a8 | 物品打孔扩展 | recorded |
| PLAYSOUNDEXT | act | 0x5858d8 | 播放声音扩展 | recorded |
| DETOXIFCATION | act | 0x585900 | 解毒 | recorded |
| REFRESHMISSPAGE | act | 0x585928 | 刷新任务页 | recorded |
| OPENUSERSHOP | act | 0x585954 | 打开个人商店 | recorded |
| CHANGEHUMNAME | act | 0x58597c | 改名 | recorded |
| CHANGEHUMNAMEFILE | act | 0x5859a4 | — | semantics-TBD |
| STOPSCREENEFFECT | act | 0x5859d4 | 停止屏幕特效 | recorded |
| FILTERGLOBALMSG | act | 0x585a04 | 过滤全局消息 | recorded |
| SETCUSTOMITEMPROGRESSBAR | act | 0x585a30 | 设自定义物品进度条 | recorded |
| GETCUSTOMITEMPROGRESSBAR | act | 0x585a70 | 取自定义物品进度条 | recorded |
| SETCUSTOMITEMPROGRESSBARVALUE | act | 0x585ab0 | 设进度条值 | recorded |
| GETCUSTOMITEMPROGRESSBARVALUE | act | 0x585af8 | 取进度条值 | recorded |
| SETCUSTOMITEMTEXT | act | 0x585b40 | 设自定义物品文本 | recorded |
| GETCUSTOMITEMTEXT | act | 0x585b70 | 取自定义物品文本 | recorded |
| SETCUSTOMITEMTEXTCOLOR | act | 0x585ba0 | 设文本颜色 | recorded |
| GETCUSTOMITEMTEXTCOLOR | act | 0x585bdc | 取文本颜色 | recorded |
| SETCUSTOMITEMVALUE | act | 0x585c18 | 设自定义物品值 | recorded |
| GETCUSTOMITEMVALUE | act | 0x585c4c | 取自定义物品值 | recorded |
| SETCUSTOMITEMABIL | act | 0x585c80 | 设自定义物品属性 | recorded |
| GETCUSTOMITEMABIL | act | 0x585cb0 | 取自定义物品属性 | recorded |
| LOCKUPDATEABIL | act | 0x585ce0 | 锁定属性更新 | recorded |
| UPDATEABIL | act | 0x585d0c | 更新属性 | recorded |
| LOCKUPDATEITEM | act | 0x585d30 | 锁定物品更新 | recorded |
| UPDATEITEM | act | 0x585d5c | 更新物品 | recorded |
| GIVEONITEM | act | 0x585d80 | 给予身上物品 | recorded |
| LINKPICKUPITEM | act | 0x585da4 | 关联拾取物品 | recorded |
| LINKGIVEITEM | act | 0x585dd0 | 关联给予物品 | recorded |
| CLOSEITEMFLUTE | act | 0x585df8 | 关闭打孔 | recorded |
| KILLMONBURSTRATE | act | 0x585e24 | 杀怪爆率 | recorded |
| GETHUMVAR | act | 0x585e54 | 取人物变量 | recorded |
| SETHUMVAR | act | 0x585e74 | 设人物变量 | recorded |
| EXTRACTSTRING | act | 0x585e94 | 拆分字符串 | recorded |
| CLEARSCREENEFFECT | act | 0x585ebc | 清除屏幕特效 | recorded |
| EXITGAME | act | 0x585eec | 退出游戏 | recorded |
| GETDBITEMFIELDVALUE | act | 0x585f0c | 取物品库字段 | recorded |
| LOOPGOTO | act | 0x585f40 | 循环跳转 | recorded |
| CLEARLINKITEM | act | 0x585f60 | 清除关联物品 | recorded |
| GETALLCUSTOMITEMVALUE | act | 0x585f88 | 取全部自定义值 | recorded |
| GETITEMSTONEINFO | act | 0x585fc0 | 取宝石信息 | recorded |
| READCONFIGFILEITEM | act | 0x585ff0 | 读 INI 项 | recorded |
| WRITECONFIGFILEITEM | act | 0x586024 | 写 INI 项 | recorded |
| SETSLAVEATTACKHUMPOWERRATE | act | 0x586058 | 设宝宝攻击倍率 | recorded |
| OPENHUMDLG | act | 0x58609c | 打开人物框 | recorded |
| OPENHERODLG | act | 0x5860c0 | 打开英雄框 | recorded |
| ADDNUMBERBUTTON | act | 0x5860e4 | 加数字按钮 | recorded |
| DELNUMBERBUTTON | act | 0x586110 | 删数字按钮 | recorded |
| CHANGEHERONAME | act | 0x58613c | 英雄改名 | recorded |
| DELCONFIGFILEITEM | act | 0x586168 | 删 INI 项 | recorded |
| DELCONFIGFILESECTION | act | 0x586198 | 删 INI 节 | recorded |
| PARAM5 | act | 0x5861d0 | 参数槽 5 | recorded |
| PARAM6 | act | 0x5861ec | 参数槽 6 | recorded |
| PARAM7 | act | 0x586208 | 参数槽 7 | recorded |
| PARAM8 | act | 0x586224 | 参数槽 8 | recorded |
| PARAM9 | act | 0x586240 | 参数槽 9 | recorded |
| SETBIGSTORAGECOUNT | act | 0x58625c | 设大仓库页数 | recorded |
| GETBIGSTORAGECOUNT | act | 0x586290 | 取大仓库页数 | recorded |
| GIVEGAMEPET | act | 0x5862c4 | 给予宠物 | recorded |
| CLEARGAMEPETMAGIC | act | 0x5862e8 | 清宠物技能 | recorded |
| GAMEPETCHANGEEXP | act | 0x586318 | 宠物经验 | recorded |
| SETINSURANCECOUNTXX | act | 0x586348 | 设保险箱数 | recorded |
| GETINSURANCECOUNTXX | act | 0x58637c | 取保险箱数 | recorded |
| SETITEMLOOKS | act | 0x5863b0 | 设物品外观 | recorded |
| SETITEMSHAPE | act | 0x5863d8 | — | semantics-TBD |
| CREATEHEROEX | act | 0x586400 | — | semantics-TBD |
| RECTMAPEFFECT | act | 0x586428 | — | semantics-TBD |
| GETITEMFROM | act | 0x586450 | — | semantics-TBD |
| SETITEMFROM | act | 0x586474 | — | semantics-TBD |
| ITEMADDSTONE | act | 0x586498 | — | semantics-TBD |
| ITEMDELSTONE | act | 0x5864c0 | — | semantics-TBD |
| ITEMOFFSTONE | act | 0x5864e8 | — | semantics-TBD |
| CLEARVARP | act | 0x586510 | — | semantics-TBD |
| ADDHUMNEWVALUE | act | 0x586530 | — | semantics-TBD |
| EXITNATION | act | 0x58655c | — | semantics-TBD |
| SETNATIONKING | act | 0x586580 | — | semantics-TBD |
| SETNATIONNAME | act | 0x5865a8 | — | semantics-TBD |
| SETNATIONVALUE | act | 0x5865d0 | — | semantics-TBD |
| AUTOUSEMAGIC | act | 0x5865fc | — | semantics-TBD |
| STOPAUTOUSEMAGIC | act | 0x586624 | — | semantics-TBD |
| VERIFYCODE | act | 0x586654 | — | semantics-TBD |
| STOPCOLLECT | act | 0x586678 | — | semantics-TBD |
| GETNPCNAME | act | 0x58669c | — | semantics-TBD |
| RELEASEMAGIC | act | 0x5866c0 | — | semantics-TBD |
| RELEASEMAGICEX | act | 0x5866e8 | — | semantics-TBD |
| READCACHECONFIGFILEITEM | act | 0x586714 | — | semantics-TBD |
| WRITECACHECONFIGFILEITEM | act | 0x586750 | — | semantics-TBD |
| DELCACHECONFIGFILEITEM | act | 0x586790 | — | semantics-TBD |
| DELCACHECONFIGFILESECTION | act | 0x5867cc | — | semantics-TBD |
| ADDMIRRORMAP | act | 0x58680c | — | semantics-TBD |
| DELMIRRORMAP | act | 0x586834 | — | semantics-TBD |
| GETMIRRORMAPNAME | act | 0x58685c | — | semantics-TBD |
| GETMIRRORMAPTIME | act | 0x58688c | — | semantics-TBD |
| SETMIRRORMAPTIME | act | 0x5868bc | — | semantics-TBD |
| DELMAPEFFECT | act | 0x5868ec | — | semantics-TBD |
| PLAYMUSICEX | act | 0x586914 | — | semantics-TBD |
| CHANGESLAVEAPPR | act | 0x586938 | — | semantics-TBD |
| CHANGESLAVEABILITY | act | 0x586964 | — | semantics-TBD |
| RECALCSLAVEABILITY | act | 0x586998 | — | semantics-TBD |
| REPAIRALL | act | 0x5869cc | — | semantics-TBD |
| SETNEXTDAMAGE | act | 0x5869ec | — | semantics-TBD |
| RANGEHARM | act | 0x586a14 | — | semantics-TBD |
| RANGEHARMEX | act | 0x586a34 | — | semantics-TBD |
| CANCELHEROFORCEPEACEMODE | act | 0x586a58 | — | semantics-TBD |
| DECADDANGRYVALUETIME | act | 0x586a98 | — | semantics-TBD |
| SETBLASTHITRATE | act | 0x586ad0 | — | semantics-TBD |
| OPENURL | act | 0x586afc | — | semantics-TBD |
| SHOWCLIENTBUFF | act | 0x586b18 | — | semantics-TBD |
| SETMOBILENUMBER | act | 0x586b44 | — | semantics-TBD |
| SETMOBILEBIND | act | 0x586b70 | — | semantics-TBD |
| SENDMOBILEVERIFYCODE | act | 0x586b98 | — | semantics-TBD |
| OPENSTORATGE | act | 0x586bd0 | — | semantics-TBD |
| DOTAUNT | act | 0x586bf8 | — | semantics-TBD |
| DELETEGROUPMENBER | act | 0x586c14 | — | semantics-TBD |
| EXITGROUP | act | 0x586c44 | — | semantics-TBD |
| GIVEIDX | act | 0x586c64 | — | semantics-TBD |
| GETDBIDXITEMFIELDVALUE | act | 0x586c80 | — | semantics-TBD |
| OPENAUCTIONVIEW | act | 0x586cbc | — | semantics-TBD |
| LOADMONITEMS | act | 0x586ce8 | — | semantics-TBD |
| RESETMONITEMS | act | 0x586d10 | — | semantics-TBD |
| RESETALLMONITEMS | act | 0x586d38 | — | semantics-TBD |
| GETDBMONSTERFIELDVALUE | act | 0x586d68 | — | semantics-TBD |
| MOVEMONTO | act | 0x586da4 | — | semantics-TBD |
| RECALLMOBEX2 | act | 0x586dc4 | — | semantics-TBD |
| SETGUARDIANLEVELINFO | act | 0x586dec | — | semantics-TBD |
| SETGUARDIANLEVELBATCHINFO | act | 0x586e24 | — | semantics-TBD |
| STARTGUARDIANLEVEL | act | 0x586e64 | — | semantics-TBD |
| SETREBORN | act | 0x586e98 | — | semantics-TBD |
| SENDMOVEHINTMSG | act | 0x586eb8 | — | semantics-TBD |
| GETRANKNAMEBYNO | act | 0x586ee4 | — | semantics-TBD |
| GETRANKNOBYNAME | act | 0x586f10 | — | semantics-TBD |
| ENDLOOP | act | 0x586f3c | — | semantics-TBD |
| GETITEMSTONECOUNT | act | 0x586f58 | — | semantics-TBD |
| GETSTONECOUNT | act | 0x586f88 | — | semantics-TBD |
| SHOWCUSTOMBUTTON | act | 0x586fb0 | — | semantics-TBD |
| CALCPERCENT | act | 0x586fe0 | — | semantics-TBD |
| TEXTREPLACE | act | 0x587004 | — | semantics-TBD |
| TEXTSPLIT | act | 0x587028 | — | semantics-TBD |
| TEXTLENGTH | act | 0x587048 | — | semantics-TBD |
| TEXTCOPY | act | 0x58706c | — | semantics-TBD |
| TEXTPOS | act | 0x58708c | — | semantics-TBD |
| TEXTLENGTHW | act | 0x5870a8 | — | semantics-TBD |
| TEXTCOPYW | act | 0x5870cc | — | semantics-TBD |
| TEXTPOSW | act | 0x5870ec | — | semantics-TBD |
| GETBAGITEMCOUNT | act | 0x58710c | — | semantics-TBD |
| WRITELINE | act | 0x587138 | — | semantics-TBD |
| INSERTLINE | act | 0x587158 | — | semantics-TBD |
| GETMAPHUMANCOUNT | act | 0x58717c | — | semantics-TBD |
| GETMAPMONCOUNT | act | 0x5871ac | — | semantics-TBD |
| CLEARVAR | act | 0x5871d8 | — | semantics-TBD |
| CONVERTSKILL | act | 0x5871f8 | — | semantics-TBD |
| KILLMAPMON | act | 0x587220 | — | semantics-TBD |
| ADDDLG | act | 0x587244 | — | semantics-TBD |
| ADDDLGEX | act | 0x587260 | — | semantics-TBD |
| DELDLG | act | 0x587280 | — | semantics-TBD |
| TAKEBAGITEMEX | act | 0x58729c | — | semantics-TBD |
| GETUPGRADECOUNT | act | 0x5872c4 | — | semantics-TBD |
| SETSKILLPOWER | act | 0x5872f0 | 设技能威力 | recorded |
| GETSKILLPOWER | act | 0x587318 | — | semantics-TBD |
| OPENGAMEPETDLG | act | 0x587340 | — | semantics-TBD |
| SETGAMEPETATTACKHUMPOWERRATE | act | 0x58736c | — | semantics-TBD |
| EXTBAGPAGECOUNT | act | 0x5873b4 | — | semantics-TBD |
| EXTBAGOPENITEMCOUNT | act | 0x5873e0 | — | semantics-TBD |
| OPENCLIENTDLG | act | 0x587414 | — | semantics-TBD |
| ADDARRBUTTON | act | 0x58743c | — | semantics-TBD |
| DELARRBUTTON | act | 0x587464 | — | semantics-TBD |
| CHANGEGAMEPETLEVEL | act | 0x58748c | — | semantics-TBD |
| CHANGEGAMEPETABILITY | act | 0x5874c0 | — | semantics-TBD |
| RECALCGAMEPETABILITY | act | 0x5874f8 | — | semantics-TBD |
| GETGAMEPETABILITY | act | 0x587530 | — | semantics-TBD |
| GETGAMEPETABILITYEX | act | 0x587560 | — | semantics-TBD |
| CHANGEGAMEPETNAME | act | 0x587594 | — | semantics-TBD |
| CHANGEGAMEPETAPPR | act | 0x5875c4 | — | semantics-TBD |
| GAMEPETTOBAG | act | 0x5875f4 | — | semantics-TBD |
| GETGAMEPETLISTCOUNT | act | 0x58761c | — | semantics-TBD |
| GETRECALGAMEPETINDEX | act | 0x587650 | — | semantics-TBD |
| CHANGEGAMEPETEGGABIL | act | 0x587688 | — | semantics-TBD |
| GETGAMEPETEGGABIL | act | 0x5876c0 | — | semantics-TBD |
| RECALLGAMEPET | act | 0x5876f0 | — | semantics-TBD |
| OPENGAMEPETBAG | act | 0x587718 | — | semantics-TBD |
| SETGAMEPETENABLEPICK | act | 0x587744 | — | semantics-TBD |
| SETARRBUFF | act | 0x58777c | — | semantics-TBD |
| CLOSEARRBUFF | act | 0x5877a0 | — | semantics-TBD |
| SHOWARRBUFF | act | 0x5877c8 | — | semantics-TBD |
| SETCUSTOMITEMVALUEEX | act | 0x5877ec | — | semantics-TBD |
| GETCUSTOMITEMVALUEEX | act | 0x587824 | — | semantics-TBD |
| GETITEMFIELDVALUE | act | 0x58785c | — | semantics-TBD |
| SETITEMFIELDVALUE | act | 0x58788c | — | semantics-TBD |
| SCATTERMONITEMS | act | 0x5878bc | — | semantics-TBD |
| SHOWFASHION | act | 0x5878e8 | — | semantics-TBD |
| ADDGAMEPETMAGIC | act | 0x58790c | — | semantics-TBD |
| DELGAMEPETMAGIC | act | 0x587938 | — | semantics-TBD |
| ADDMAXWEIGHT | act | 0x587964 | — | semantics-TBD |
| CHANGENGPOINT | act | 0x58798c | — | semantics-TBD |
| CHANGEMONABILITY | act | 0x5879b4 | — | semantics-TBD |
| RECALCMONABILITY | act | 0x5879e4 | — | semantics-TBD |
| SETSKILLDECCD | act | 0x587a14 | — | semantics-TBD |
| GETSKILLDECCD | act | 0x587a3c | — | semantics-TBD |
| GETSKILLCD | act | 0x587a64 | — | semantics-TBD |
| SETSKILLITEMVALUE | act | 0x587a88 | — | semantics-TBD |
| GETSKILLITEMVALUE | act | 0x587ab8 | — | semantics-TBD |
| GETMAGICINFO | act | 0x587ae8 | — | semantics-TBD |
| GETALLCUSTOMITEMVALUEBYTEXTLINE | act | 0x587b10 | — | semantics-TBD |
| RETAKEGAMEPET | act | 0x587b5c | — | semantics-TBD |
| DELETEGAMEPET | act | 0x587b84 | — | semantics-TBD |
| GAMEPETSETATTACKOPTION | act | 0x587bac | — | semantics-TBD |
| OPENADDSELLPLAYERDLG | act | 0x587be8 | — | semantics-TBD |
| BREAKADDSELLPLAYER | act | 0x587c20 | — | semantics-TBD |
| GETSELLPLAYERCOUNT | act | 0x587c54 | — | semantics-TBD |
| DELSELLPLAYER | act | 0x587c88 | — | semantics-TBD |
| OPENDELSELLPLAYERDLG | act | 0x587cb0 | — | semantics-TBD |
| OPENSELLPLAYERSHOPDLG | act | 0x587ce8 | — | semantics-TBD |
| OPENAUTODROPITEMTOBAG | act | 0x587d20 | — | semantics-TBD |
| CLOSEAUTODROPITEMTOBAG | act | 0x587d58 | — | semantics-TBD |
| OPENAUTOPICKITEM | act | 0x587d94 | — | semantics-TBD |
| CLOSEAUTOPICKITEM | act | 0x587dc4 | — | semantics-TBD |
| FORCEPICKITEM | act | 0x587df4 | — | semantics-TBD |
| BREAKGAMEPETTRAININGMAGIC | act | 0x587e1c | — | semantics-TBD |
| GETGAMEPETMAGICCOUNT | act | 0x587e5c | — | semantics-TBD |
| GETGAMEPETMAGICINFO | act | 0x587e94 | — | semantics-TBD |
| GIVEGAMEPETMAGIC | act | 0x587ec8 | — | semantics-TBD |
| GIVEGAMEPETEX | act | 0x587ef8 | — | semantics-TBD |
| LINKBAGITEM | act | 0x587f20 | — | semantics-TBD |
| DELLINKITEM | act | 0x587f44 | — | semantics-TBD |
| GETCACHERANDOMTEXT | act | 0x587f68 | — | semantics-TBD |
| SELFMAPEFFECT | act | 0x587f9c | — | semantics-TBD |
| SETGUILDMASTER | act | 0x587fc4 | — | semantics-TBD |
| SETSECRETMODE | act | 0x587ff0 | — | semantics-TBD |
| CHANGEAPPR | act | 0x588018 | — | semantics-TBD |
| GETSKILLKEY | act | 0x58803c | — | semantics-TBD |
| SETSKILLKEY | act | 0x588060 | — | semantics-TBD |
| SETITEMADDBYTE | act | 0x588084 | — | semantics-TBD |
| SETITEMADDINT | act | 0x5880b0 | — | semantics-TBD |
| SETITEMADDTEXT | act | 0x5880d8 | — | semantics-TBD |
| GETITEMADDBYTE | act | 0x588104 | — | semantics-TBD |
| GETITEMADDINT | act | 0x588130 | — | semantics-TBD |
| GETITEMADDTEXT | act | 0x588158 | — | semantics-TBD |
| STRUCKDAMAGEABSORB | act | 0x588184 | — | semantics-TBD |
| PROTECTHP | act | 0x5881b8 | — | semantics-TBD |
| ENABLEUSECLIENTPICKITEMS | act | 0x5881d8 | — | semantics-TBD |
| SETSLAVEBODYCOLOR | act | 0x588218 | — | semantics-TBD |
| CHANGEMAPMONNAME | act | 0x588248 | — | semantics-TBD |
| CHANGEMAPMONAPPR | act | 0x588278 | — | semantics-TBD |
| GETMAPHUMCLONECOUNT | act | 0x5882a8 | — | semantics-TBD |
| StopDropItem | act | 0x5882dc | — | semantics-TBD |
| MonDropItems | act | 0x588304 | — | semantics-TBD |
| MonDropItemsEx | act | 0x58832c | — | semantics-TBD |
| ChangeDamageValue | act | 0x588358 | — | semantics-TBD |
| GetMultiRandomText | act | 0x588388 | — | semantics-TBD |
| GetMultiRandomNumber | act | 0x5883bc | — | semantics-TBD |
| StopMagic | act | 0x5883f4 | — | semantics-TBD |
| GetMapHumCount | act | 0x588414 | — | semantics-TBD |
| AddHPPerEx | act | 0x588440 | — | semantics-TBD |
| AddMpperEx | act | 0x588464 | — | semantics-TBD |
| MoveMapMonToPos | act | 0x588488 | — | semantics-TBD |
| GetObjectAbilityEx | act | 0x5884b4 | — | semantics-TBD |
| PreviewMonDropItem | act | 0x5884e8 | — | semantics-TBD |
| ChangeAccountInfo | act | 0x58851c | — | semantics-TBD |
| SetSlaveAttackHumPowerRateEx | act | 0x58854c | — | semantics-TBD |
| GetSlaveAttackHumPowerRate | act | 0x588594 | — | semantics-TBD |
| SetGamePetAttackHumPowerRateEx | act | 0x5885d8 | — | semantics-TBD |
| GetGamePetAttackHumPowerRate | act | 0x588624 | — | semantics-TBD |
| GetRankLevelByNo | act | 0x58866c | — | semantics-TBD |
| GetRankLevelByName | act | 0x58869c | — | semantics-TBD |
| StopM2MakeMon | act | 0x5886d0 | — | semantics-TBD |
| ChangeMapMonNameEx | act | 0x5886f8 | — | semantics-TBD |
| StopTeleport | act | 0x58872c | — | semantics-TBD |
| SetThrowItemFrom | act | 0x588754 | — | semantics-TBD |
| PreviewMonDropItemRefresh | act | 0x588784 | — | semantics-TBD |
| ClearSkillCD | act | 0x5887c4 | — | semantics-TBD |
| StopHumanJoinGuild | act | 0x5887ec | — | semantics-TBD |
| HumanDropUseItem | act | 0x588820 | — | semantics-TBD |
| while | act | 0x588850 | — | semantics-TBD |
| endwhile | act | 0x588868 | — | semantics-TBD |
| SetAngryValue | act | 0x588888 | — | semantics-TBD |
| UpOrDownHorse | act | 0x5888b0 | — | semantics-TBD |
| CopyFile | act | 0x5888d8 | — | semantics-TBD |
| StopSound | act | 0x5888f8 | — | semantics-TBD |
| GetGuildMemberCount | act | 0x588918 | — | semantics-TBD |
| GetItemCount | act | 0x58894c | — | semantics-TBD |
| HideModeEx | act | 0x588974 | — | semantics-TBD |
| ChangeSlaveAbilityEx | act | 0x588998 | — | semantics-TBD |
| Formulation | act | 0x5889d0 | — | semantics-TBD |
| StopTakeOff | act | 0x5889f4 | — | semantics-TBD |
| StopTakeOn | act | 0x588a18 | — | semantics-TBD |
| StopShopItem | act | 0x588a3c | — | semantics-TBD |
| BagItemToStorage | act | 0x588a64 | — | semantics-TBD |
| BagItemToStorageIdx | act | 0x588a94 | — | semantics-TBD |
| BagItemToStorageMakeIndex | act | 0x588ac8 | — | semantics-TBD |
| ExchangeLineText | act | 0x588b08 | — | semantics-TBD |
| CacheExchangeLineText | act | 0x588b38 | — | semantics-TBD |
| TakePosW | act | 0x588b70 | — | semantics-TBD |
| Return | act | 0x588b90 | — | semantics-TBD |
| SetMiniMapRange | act | 0x588bac | — | semantics-TBD |
| GetListVarIndex | act | 0x588bd8 | — | semantics-TBD |
| GetListVarCount | act | 0x588c04 | — | semantics-TBD |
| GetListMaxVar | act | 0x588c30 | — | semantics-TBD |
| GetListMinVar | act | 0x588c58 | — | semantics-TBD |
| ReverseList | act | 0x588c80 | — | semantics-TBD |
| SortList | act | 0x588ca4 | — | semantics-TBD |
| SetSpaceMotaebo | act | 0x588cc4 | — | semantics-TBD |
| SetTempDBMode | act | 0x588cf0 | — | semantics-TBD |
| SetSkill58AttackCount | act | 0x588d18 | — | semantics-TBD |
| AddCacheNameList | act | 0x588d50 | — | semantics-TBD |
| DelCacheNameList | act | 0x588d80 | — | semantics-TBD |
| ClearCacheNameList | act | 0x588db0 | — | semantics-TBD |
| GetTextLineCount | act | 0x588de4 | — | semantics-TBD |
| ExtractStringEx | act | 0x588e14 | — | semantics-TBD |
| OpenAutoUsePickItem | act | 0x588e40 | — | semantics-TBD |
| CloseAutoUsePickItem | act | 0x588e74 | — | semantics-TBD |
| PrintUseTime | act | 0x588eac | — | semantics-TBD |
| RandomSplit | act | 0x588ed4 | — | semantics-TBD |
| StartEscort | act | 0x588ef8 | — | semantics-TBD |
| MoveToEscort | act | 0x588f1c | — | semantics-TBD |
| MoveEscortToSelf | act | 0x588f44 | — | semantics-TBD |
| GiveUpEscort | act | 0x588f74 | — | semantics-TBD |
| EscortFinish | act | 0x588f9c | — | semantics-TBD |
| StopExitGuild | act | 0x588fc4 | — | semantics-TBD |
| ChangeBody | act | 0x588fec | — | semantics-TBD |
| .txt | directive | 0x6a5a30 | — | semantics-TBD |
| [Exception] HookLoadScriptFile | directive | 0x6a5a48 | — | semantics-TBD |
| @HOME | directive | 0x6a5ac4 | — | semantics-TBD |
| @main | directive | 0x6a5adc | — | semantics-TBD |
| #IF | directive | 0x6a5af4 | — | semantics-TBD |
| #ACT | directive | 0x6a5b08 | — | semantics-TBD |
| #ELSEACT | directive | 0x6a5b20 | — | semantics-TBD |
| #OR | directive | 0x6a5b40 | — | semantics-TBD |
| {Quest | directive | 0x6a5b5c | — | semantics-TBD |
| {~Quest | directive | 0x6a5b7c | — | semantics-TBD |
| #RAND | directive | 0x6a5ba0 | — | semantics-TBD |
| [goods] | directive | 0x6a5bb8 | — | semantics-TBD |
| TRUE | directive | 0x6a5bd8 | — | semantics-TBD |
| #SAY | directive | 0x6a5bf0 | — | semantics-TBD |
| #ELSESAY | directive | 0x6a5c08 | — | semantics-TBD |
| Market_Def\ | directive | 0x6a5f8c | — | semantics-TBD |
| Npc_def\ | directive | 0x6a5fd8 | — | semantics-TBD |
| .\Envir\Market_Saved\ | directive | 0x6a6278 | — | semantics-TBD |
| .sav | directive | 0x6a62b0 | — | semantics-TBD |
| .\Envir\Market_Prices\ | directive | 0x6a64b8 | — | semantics-TBD |
| .prc | directive | 0x6a64f4 | — | semantics-TBD |
