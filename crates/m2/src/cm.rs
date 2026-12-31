//! LFM2 客户端上行 `CM_` 业务消息（`w_a=5` 内嵌 `MessageHeader`）→ `EngineMsg` 映射。
//!
//! 证据（`M2Server_unpacked.exe` VA）：
//! - M2 收包 `w_a=5` 分支（`0xda69c4..0xda6a6c`）把 16 字节小端 `MessageHeader` 原样交
//!   `ProcessUserMessage`（`0xb06920`），`ident` 取 `hdr+8`（`WORD [hdr+8]`）。
//! - 入队构造函数 `0xd62cb0` 记录槽位映射（`rbp` 在 `sub rsp,0x50` 后建立）：`r8w` → `rec+0`（ident），
//!   `r9` → `rec+0x8`（`d62d8d`），栈第 5 参 `[rsp+0x20]` → `rec+0x10`（`d62d9c`），栈第 6 参
//!   `[rsp+0x28]` → `rec+0x18`（`d62dab`）。
//! - 顶层 `ProcessUserMessage`（`0xb06920`）不同 `ident` 落入的入队块参数装载顺序不同，必须逐块核对：
//!   - `3010/3009` 块 `0xb0737d` 与 `3012` 块 `0xb06ed9`：`r9=[hdr+0xc]=w_b`、栈 5=`w_a`、栈 6=`w_c`，调用 `0xd63340`
//!     （其 `0xd6376f..0xd637bb` 原样转发给 `0xd62cb0`），故 `rec+0x8=w_b`、`rec+0x10=w_a`、`rec+0x18=w_c`。
//!   - `1003/1004` 块 `0xb07143`：调用 `0xbab7f0` 组装 TMethod 局部消息（`lea rdx,[rbp+0x48]` 交 VMT+0x110
//!     → `0xbab390` → handler），布局为 `rec+0x8=r9=w_c`、`rec+0x10=栈5=QWORD[hdr](recog)`、
//!     `rec+0x18=栈6=w_a`、`rec+0x20=栈7=w_b`（`0xbab82f..0xbab854`）。
//!   - `1001` 等默认块 `0xb07d5a` 直调 `0xd62cb0`：`rec+0x8=w_c`、`rec+0x10=recog`、`rec+0x18=w_a`。
//! - 业务 handler 读取端证据：
//!   - `walk_3010`（`0xbedcc0`，`[走路超速]`）：读 `rec+0x10` 与 `rec+0x18` 为目标 X/Y
//!     （`0xbedd58`、`0xbedd60`），读 `rec+0x8` 为方向参数（`0xbedd68`）交 `0xbeda80`；
//!     `0xbeda80` 校验方向值 `<= 7`（`0xbedaa3 cmp eax,7; ja` 拒绝），位掩码表 `0xbedcb0` 为 `0xff`。
//!   - `run_3012`（`0xbf04d0`，`[跑步复位]`）：同样读 `rec+0x10`、`rec+0x18`、`rec+0x8`
//!     （`0xbf056d..0xbf0582`）。
//!   - `takeoff_1004`（`0xc02060`，`@TakeOff`/`@BeginTakeOff`）：读 `rec+0x18` 低字节作装备槽索引
//!     （`0xc020f1 movzx rax,BYTE PTR [rax+0x18]`），经 `0xb07143` 路径该字段即 `w_a`。
//!   - `attack_3009`（`0xbf28d0..0xbf292d`，`[攻击超速]`）：读 `rec+0x10`/`rec+0x18` 作目标 X/Y
//!     （`0xbf28fd`/`0xbf2905`）交 `0xbf21a0`，经 `0xb0737d` 块对应 `w_a`/`w_c`。
//!   - `pickup_1001`（`0xbfdbd0`，`@PickUpItem`）：`0xbfdd17..0xbfddb2` 读取自身对象坐标
//!     `TPlayObject+0x34/+0x38` 在地图上寻址地面物品，不使用消息头坐标。
//!   - `equip_1003`（`0xbff760`，`@BeginTakeOn`）：`0xbff962..0xbff996` 读 `rec+0x18` 字节作背包槽位
//!     （`0xbff936` 先校验该字节 `<= 0x1f`，即 32 格背包）、`rec+0x10` 的 `DWORD` 作物品序列号
//!     （`0xbffa08` 与背包项序列号字段比较）。经 `0xb07143` 块对应 `w_a & 0xff` 与 `recog`。
//!   - `drop_1000`（`0xbfcb20`，`@DropItem`）：经默认块 `0xb07d5a` 入队，读 `rec+0x10`（`recog`）
//!     在 `0xbfcfa9` 与背包项序列号字段匹配定位物品，读 `rec+0x18`（`w_a`）到 `edi` 作丢弃数量；
//!     `0xbfd0ad` 起当 `count <= 0` 或 `count >= 堆叠数` 时跳整件丢弃分支 `0xbfd495`，否则在
//!     `0xbfd1ca` 扣减 `sub [item+0x43], edi`。另有 3 秒丢弃间隔检查（`0xbfcf48 cmp 0xbb8`）。
//!
//! OpenM2 `w_a=5` 内嵌 `MessageHeader` 对应关系：走/跑 `w_a`=目标 X、`w_c`=目标 Y、`w_b` 低字节为方向
//! （强制 `0..=7`）；卸下装备槽取 `w_a & 0xff`（低字节，且小于 `SLOT_COUNT`）；攻击 `w_a`/`w_c` 为
//! 目标坐标交引擎 `AttackAt` 解析 `MobId`；拾取由引擎 `PickUpHere` 按玩家当前位置查找地面物品；
//! 穿戴以 `recog`（非负，转 `u64`）作为引擎物品实例 ID 投递 `EngineMsg::Equip`，背包槽位校验 `< 32`；
//! 丢弃 `CM_DROP=1000` 以 `recog` 作实例 ID、`w_a` 作数量投递 `EngineMsg::Drop`（`0` 表示整件丢弃）。

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use std::time::Instant;

use openm2_core::{Direction, EntityId};
use openm2_proto::{MessageHeader, SessionMessageFrame};

use crate::backend_lfm2::BackendHub;
use crate::chat::ChatChannel;
use crate::engine::{EngineEvent, EngineHandle, EngineMsg};
use crate::item::SLOT_COUNT;
use crate::speed::MoveKind;

/// `CM_HIT`（`0xbc1`）：攻击（含 `[攻击超速]`、`[攻击复位]`）。
pub const CM_HIT: u16 = 3009;
/// `CM_WALK`（`0xbc2`）：走路（含 `[走路超速]`、`[走路复位]`）。
pub const CM_WALK: u16 = 3010;
/// `CM_RUN`（`0xbc4`）：跑步（含 `[跑步复位]`）。
pub const CM_RUN: u16 = 3012;
/// `CM_TAKE_OFF`（`0x3ec`）：卸下装备（`@TakeOff` / `@TakeOffEx`）。
pub const CM_TAKE_OFF: u16 = 1004;
/// `CM_PICK_UP`（`0x3e9`）：拾取地面物品（`@PickUpItem`）。
pub const CM_PICK_UP: u16 = 1001;
/// `CM_EQUIP`（`0x3eb`）：穿戴装备（`@BeginTakeOn`）。
pub const CM_EQUIP: u16 = 1003;
/// `CM_DROP`（`0x3e8`）：丢弃背包物品（`@DropItem`）。
pub const CM_DROP: u16 = 1000;
/// `CM_TURN`（`0xbc3`，3011）：转向/移动变体（`@Walk`，handler `0xbeee10`）。
///
/// 槽位已由 `tmethod` 表钉死；上行记录字段已逐字闭合（`m2.md` §4）：
/// `rec+0x10/+0x18`=目标 X/Y、`rec+0x30`=限速豁免布尔开关（非方向字节，
/// `0xbee729 jne 0xbee9e8` 直跳接受路径）、`rec+0x34`=上行计时基准双字
/// （与 `[player+0x47e4c]` 比较做限速）。下行链路：主下行帧经通用直发器
/// `0xbaacb0` 发出 `0x6e(recog=0xbc6d00 位域, w_a=1, w_b=1, w_c=0)`，与
/// `SM_MOVE` 广播帧（`w_c=方向`）布局不同——`0xbc6d00` 四字节是可见性/状态
/// 标志位域，方向不经该帧下发，故 Turn 不投递引擎。
pub const CM_TURN: u16 = 3011;
/// `CM_MOUNT_RUN`（`0xbc5`）：马上跑（handler `0xbf1360`，`[马跑步超速]`，见 `m2.md` §173）。
///
/// 槽位由 `tmethod` 表钉死；引擎暂无坐骑系统，暂不投递。
pub const CM_MOUNT_RUN: u16 = 3013;
/// `CM_SAY`（`0x40d`）：聊天发言（`ProcessSayMsg` 广播）。
pub const CM_SAY: u16 = 1037;
/// `CM_NPC_INPUT`（`0x3f3`）：NPC 对话框输入（handler `0xc081b0`，含
/// `ClientMerchantDlgSelect`/`@@InputString`/`@@InputInteger`）。
///
/// 据证不是聊天（`m2.md` §174）：正文走 NPC 对话框输入路径，OpenM2 无对应子系统，
/// 暂不投递。
pub const CM_NPC_INPUT: u16 = 1011;
/// `CM_SCRIPT_QUERY`（`0xbd6`）：脚本/状态查询（handler `0xc18a10`，顶层块 `0xb076be`
/// 把文本负载原样入队，经 `0xa42780` 按首字符 `@` 分流 GM 命令或 `VMT+0x138`）。
///
/// 据证不是普通聊天（`m2.md` §175），暂不投递。
pub const CM_SCRIPT_QUERY: u16 = 3030;
/// `CM_GROUP_CLOSE`（`0x3fa`）：退出编队（handler `0xc097c0`，`@GroupClose`）。
///
/// `0xc097c0` 为 `ret` 桩；真实状态更新体 `0xc097d0..0xc098ec` 无发送点。
/// 组体系功能，引擎无组队系统，暂不投递。
pub const CM_GROUP_CLOSE: u16 = 1018;
/// `CM_GROUP_START`（`0x3fc`）：创建/加入组队（handler `0xc09990`，
/// `@StartGroup`/`@GroupCreate`）。
///
/// 据证出线集合 `{0x295,0x294,0x2842}`（m2.md §10），分支条件已逐字闭合：
/// `0xc09a0b` 已在队伍态（`[obj+0x778]!=0`）发 `0x295(recog=-1)`，建组成功发
/// `0x294(recog=0)`，`0xc09dec` 为无参直接 `MakeMsg` 帧。
pub const CM_GROUP_START: u16 = 1020;
/// `CM_GROUP_ADD`（`0x3fd`）：邀请入队（handler `0xc09f70`，`@GroupAddMember`）。
///
/// 据证出线集合 `{0x298,0x296,0x2842}`（m2.md §10），分支条件已逐字闭合：
/// `0xc09feb` 已在队伍态发 `0x298(recog=-1)`，邀请成功发 `0x296(recog=0)`，
/// `0xc0a3b8` 为无参直接 `MakeMsg` 帧。
pub const CM_GROUP_ADD: u16 = 1021;
/// `CM_GROUP_DEL`（`0x3fe`）：移出队伍（handler `0xc0a520`，`@GroupDelMember`）。
///
/// 据证出线集合 `{0x299,0x297}`（m2.md §10），分支条件已逐字闭合：
/// 非队长 `0xc0a58f`、查名为空 `0xc0a5c4`、校验失败 `0xc0a607` 分别发
/// `0x299(recog=-1/-2/-3)`，成功 `0xc0a656` 发 `0x297(recog=0)`。
pub const CM_GROUP_DEL: u16 = 1022;
/// `CM_QUERY_STATE`（`0x52`）：状态查询族（handler `0xc19f60`，
/// `@QueryUserState`/`@QueryUserHeroState`/`@QueryPlayMonsterState`）。
pub const CM_QUERY_STATE: u16 = 82;
/// `CM_BUY_SHOP_ITEM`（`0x5f`）：商铺购买（handler `0xc1ace0`，`@BuyShopItem`、
/// 「购买商铺物品-扣费」）。
pub const CM_BUY_SHOP_ITEM: u16 = 95;
/// `CM_BOX_RECEIVE`（`0x65`）：宝箱奖励领取（handler `0xc21090`，`@GetBoxsItem`、
/// 「恭喜：获得经验值:%d」）。
pub const CM_BOX_RECEIVE: u16 = 101;
/// `CM_CONSIGN_SELL`（`0x66`）：出售元宝寄售物品（handler `0xc224f0`）。
pub const CM_CONSIGN_SELL: u16 = 102;
/// `CM_CONSIGN_BUY`（`0x67`）：购买元宝寄售物品（handler `0xc23120`）。
pub const CM_CONSIGN_BUY: u16 = 103;
/// `CM_CONSIGN_CANCEL`（`0x68`）：取消/取回元宝寄售（handler `0xc23b50`）。
pub const CM_CONSIGN_CANCEL: u16 = 104;
/// `CM_STACK_MERGE`（`0x69`）：物品叠加（handler `0xc24290`，「叠加源减数量」）。
pub const CM_STACK_MERGE: u16 = 105;
/// `CM_STACK_MERGE_EX`（`0x6a`）：叠加变体（handler `0xc24a70`，含「新物品」分支）。
pub const CM_STACK_MERGE_EX: u16 = 106;
/// `CM_MY_SHOP_QUERY`（`0x6d`）：个人商店查询（handler `0xc25ca0`，`@QueryMyShopFail`）。
pub const CM_MY_SHOP_QUERY: u16 = 109;
/// `CM_SHOP_ITEM_UP`（`0x77`）：店铺仓库上架（handler `0xc29a20`，`@BeginShopItemUp`）。
pub const CM_SHOP_ITEM_UP: u16 = 119;
/// `CM_SHOP_ITEM_DOWN`（`0x78`）：店铺下架回仓（handler `0xc2bc40`，`@BeginShopItemDown`）。
pub const CM_SHOP_ITEM_DOWN: u16 = 120;
/// `CM_SHOP_ITEM_MOVE`（`0x79`）：店铺物品移入出售（handler `0xc2e4b0`，上/下架双向）。
pub const CM_SHOP_ITEM_MOVE: u16 = 121;
/// `CM_SHOP_STALL`（`0x7b`）：个人商店摆摊（handler `0xc313e0`，`@ShopStall`）。
pub const CM_SHOP_STALL: u16 = 123;
/// `CM_BUY_USER_ITEM`（`0x7c`）：个人商店购买（handler `0xc31a80`，`@BuyUserItem`）。
pub const CM_BUY_USER_ITEM: u16 = 124;
/// `CM_SELL_WITHDRAW`（`0x7d`）：个人商店取款（handler `0xc34ed0`，`@SellUserItemWithdrawals`）。
pub const CM_SELL_WITHDRAW: u16 = 125;
/// `CM_USE_PLUGIN`（`0x7e`）：插件使用（handler `0xc35a70`，`@UsePlugin`）。
pub const CM_USE_PLUGIN: u16 = 126;
/// `CM_UPGRADE_DLG`（`0x7f`）：升级对话框（handler `0xc39630`，`@UpgradeDlgItem`）。
pub const CM_UPGRADE_DLG: u16 = 127;
/// 中段具语义槽位常量（`m2_cm_strings_report.txt` + `m2_cm_table.txt` 双证）。
/// 组体系/英雄/摆摊/升级/饮酒/寻路/按钮回调等，引擎均无对应子系统。
pub const CM_ITEM_CHALLENGE: u16 = 135; // 0x87 @0xc3b420 @Challenge
pub const CM_ITEM_UPGRADE: u16 = 136; // 0x88 @0xc3ceb0 @ItemUpgrade
pub const CM_HELP: u16 = 137; // 0x89 @0xc41a90 @Help
pub const CM_PLAY_DRINK: u16 = 138; // 0x8a @0xc41af0 ~PlayDrink_*
pub const CM_PLAY_DRINK_EX: u16 = 141; // 0x8d @0xc42240 ~PlayDrink_*
pub const CM_GET_HERO: u16 = 142; // 0x8e @0xc42900 @GetHeroOk/@GetHeroBak
pub const CM_HERO_PULSE: u16 = 145; // 0x91 @0xc42ac0 @HeroPulse/@Pulse
pub const CM_HERO_CULTIVATE: u16 = 146; // 0x92 @0xc42e40 @Hero修炼/@经络修炼
pub const CM_COMBO_SKILL: u16 = 147; // 0x93 @0xc43230 连击技冷却
pub const CM_HERO_BAG_TO_HERO: u16 = 153; // 0x99 @0xc44d10 人物背包->英雄背包
pub const CM_HERO_BAG_TO_PLAYER: u16 = 154; // 0x9a @0xc45270 英雄背包->人物背包
pub const CM_HERO_EQUIP: u16 = 155; // 0x9b @0xc459b0 @HeroBeginTakeOn/@HeroTakeOff
pub const CM_HERO_TAKE_OFF: u16 = 156; // 0x9c @0xc47d60 @HeroBeginTakeOff/@HeroTakeOffEx
pub const CM_HERO_USE_ITEM: u16 = 157; // 0x9d @0xc48e60 英雄使用物品
pub const CM_HERO_TARGET: u16 = 158; // 0x9e @0xc4abe0 TPlayObject::ClientHeroTarget
pub const CM_HERO_UNION_SKILL: u16 = 160; // 0xa0 @0xc4cb70 英雄未学习合击技能
pub const CM_START_MY_SHOP: u16 = 163; // 0xa3 @0xc5dd80 @StartMyShop/@ShopStall
pub const CM_STOP_MY_SHOP: u16 = 164; // 0xa4 @0xc5e340 @StopMyShop/@ShopStall
pub const CM_HERO_BUY_USER_ITEM: u16 = 165; // 0xa5 @0xc5f0f0 @HeroM2BuyUserItem
pub const CM_HERO_SHOP_ITEM_UP: u16 = 166; // 0xa6 @0xc602a0 @BeginHeroM2ItemUp
pub const CM_CLIENT_CALLBACK: u16 = 167; // 0xa7 @0xc61c40 @ButtonClick/@FindPath*
pub const CM_USE_ITEM_EX: u16 = 170; // 0xaa / 1006 @0xc03200 使用物品/随机传送
pub const CM_BUTTON_CLICK: u16 = 171; // 0xab @0xc61f00 @ButtonClick
pub const CM_FIND_PATH: u16 = 173; // 0xad @0xc623c0 @FindPathBegin/Stop/End
pub const CM_RUNGATE_FILTER: u16 = 174; // 0xae @0xc35d10 @RungateMsgFilter/@CheckSpeed
pub const CM_USE_ITEM_1006: u16 = 1006; // 0x3ee @0xc03200 与 170 同 handler
/// 具名子系统槽位（`m2_cm_strings_report.txt` + `m2_cm_table.txt` 双证，均 Deferred）。
pub const CM_USER_BUY_ITEM: u16 = 1014; // 0x3f6 / 5277 @0xc090e0 ClientUserBuyItem
pub const CM_USER_GET_DETAIL_ITEM: u16 = 1015; // 0x3f7 @0xc09310 ClientUserGetDetailItem
pub const CM_DEAL_TRY: u16 = 1025; // 0x401 @0xc0aaf0 @BeginDealTry
pub const CM_DEAL_ADD: u16 = 1026; // 0x402 @0xc0b010 交易物品/仓库
pub const CM_DEAL_LOG: u16 = 1030; // 0x406 @0xc0b950 交易日志
pub const CM_STORAGE_ADD: u16 = 1031; // 0x407 @0xc0c790 人物背包->仓库
pub const CM_STORAGE_DEL: u16 = 1032; // 0x408 @0xc0d7d0 仓库->人物背包/开锁改密
pub const CM_GUILD_NOTICE: u16 = 1034; // 0x40a @0xc115b0 <Notice>/<KillGuilds>
pub const CM_GUILD_JOIN: u16 = 1038; // 0x40e @0xc12a10 @JoinGuild
pub const CM_GUILD_EXIT: u16 = 1039; // 0x40f @0xc13410 @ExitGuild
pub const CM_GUILD_MANAGE: u16 = 1040; // 0x410 @0xc13cc0 行会封号/加入
pub const CM_USE_ATTR_POINT: u16 = 1043; // 0x413 @0xc17a40 使用属性点
pub const CM_RIDE_MOUNT: u16 = 5002; // 0x138a @0xc62580 坐骑准备/恢复
pub const CM_RIDE_INVITE: u16 = 5003; // 0x138b @0xc62b10 变身状态邀请
pub const CM_UP_HORSE: u16 = 5004; // 0x138c @0xc62fb0 @UpHorse
pub const CM_SHOW_FASHION: u16 = 5013; // 0x1395 @0xc6a1e0 @ShowFashion
pub const CM_ITEM_INTO_BOX: u16 = 5014; // 0x1396 @0xc6a3f0 @ItemIntoBox
pub const CM_ITEM_OUT_BOX: u16 = 5015; // 0x1397 @0xc6aa90 @ItemOutBox
pub const CM_GODBLESS_UPGRADE: u16 = 5112; // 0x13f8 @0xc6af30 @GodBlessUpgradeClick
pub const CM_ACTIVE_TITLE: u16 = 5114; // 0x13fa @0xc77f90 @ActiveTitle_
pub const CM_AUTO_ONLINE: u16 = 5115; // 0x13fb @0xc5d780 @StopAutoOnline/@StartAutoOnline
pub const CM_UP_HORSE_EX: u16 = 5122; // 0x1402 @0xc79f70 @UpHorse
pub const CM_STORAGE_DEL_EX: u16 = 5123; // 0x1403 @0xc0ec20 仓库->人物背包/开锁改密
pub const CM_STORAGE_ADD_EX: u16 = 5124; // 0x1404 @0xc102b0 人物背包->仓库
/// 尾段具名子系统槽位（`m2_cm_strings_report.txt` + `m2_cm_table.txt` 双证，均 Deferred）。
pub const CM_OPEN_STORAGE: u16 = 5125; // 0x1405 @0xc10090 @OpenStoratge
pub const CM_BAG_REFRESH: u16 = 5126; // 0x1406 @0xc1a840 包裹刷新成功
pub const CM_TIMED_ITEM_TAKE_ON: u16 = 5219; // 0x1463 @0xc73810 限时物品穿戴
pub const CM_TIMED_ITEM_TAKE_OFF: u16 = 5220; // 0x1464 @0xc76780 限时物品卸下
pub const CM_CLOSED_CUSTOM_ITEM_CLICK: u16 = 5221; // 0x1465 @0xc77c90 @ClosedCustomItemClick
pub const CM_GUILD_JOIN_EX: u16 = 5228; // 0x146c @0xc12f40 @JoinGuild
pub const CM_GUILD_JOIN_APPLY: u16 = 5235; // 0x1473 @0xc14a20 行会满员/申请加入
pub const CM_GUILD_JOIN_REJECT: u16 = 5236; // 0x1474 @0xc157b0 申请加入被拒绝
pub const CM_GUILD_KICK: u16 = 5247; // 0x147f @0xc15b20 @DelGuildMemBefore/@ExitGuild
pub const CM_NUMBER_BUTTON_CLICK: u16 = 5253; // 0x1485 @0xc61ff0 @NumberButtonClick
pub const CM_SLAVE_TARGET: u16 = 5254; // 0x1486 @0xc4dbe0 ClientSlaveTarget
pub const CM_PET_RECALL: u16 = 5259; // 0x148b @0xc35f70 @GamePetRetake/@GamePetRecall
pub const CM_PET_RETAKE: u16 = 5261; // 0x148d @0xc369a0 @GamePetRetake
pub const CM_PET_BAG_ADD: u16 = 5262; // 0x148e @0xc37f50 物品禁止放入宠物背包
pub const CM_PET_BAG_STACK: u16 = 5264; // 0x1490 @0xc38490 宠物背包叠加
pub const CM_PET_ADD_MAGIC: u16 = 5265; // 0x1491 @0xc37110 @GamePetAddMagic
pub const CM_VERIFY_FAIL: u16 = 5270; // 0x1496 @0xc7a300 @VerifyFail
pub const CM_VERIFY_REFRESH: u16 = 5271; // 0x1497 @0xc7a460 刷新验证码
pub const CM_CHECK_PLUGIN: u16 = 5274; // 0x149a @0xc35bc0 @CheckPlugin
pub const CM_MOBILE_VERIFY_SEND: u16 = 5275; // 0x149b @0xc7a930 @MobileVerifyCodeInterval
pub const CM_MOBILE_VERIFY_OK: u16 = 5276; // 0x149c @0xc7ab30 @MobileVerifyCodeOK
pub const CM_AUCTION_BROADCAST: u16 = 5281; // 0x14a1 @0xc7b7f0 拍卖行广播扣费
pub const CM_AUCTION_ADD: u16 = 5282; // 0x14a2 @0xc7c290 拍卖行上架
pub const CM_AUCTION_RETRIEVE: u16 = 5285; // 0x14a5 @0xc7d440 @BeginRetrievedAuctionItem
/// 字符串报告中有明确子系统/脚本语义的剩余槽位（`m2_cm_strings_report.txt` 双证，均 Deferred）。
pub const CM_BAG_REFRESH_81: u16 = 81; // 0x51 @0xc1a3e0 包裹刷新成功
pub const CM_BOX_KEY_QUERY: u16 = 99; // 0x63 @0xc208b0 %key/%box
pub const CM_ITEM_COMPOSE: u16 = 107; // 0x6b @0xc25460 源物品/新物品
pub const CM_ITEM_EXCHANGE: u16 = 108; // 0x6c @0xc25940 源物品
pub const CM_OPERATION_BLOCKED: u16 = 110; // 0x6e @0xc26710 当前无法进行此操作
pub const CM_PERSONAL_SHOP_ADD: u16 = 113; // 0x71 @0xc27d20 临时数据模式下禁用个人商店
pub const CM_OPERATION_BLOCKED_122: u16 = 122; // 0x7a @0xc26550 当前无法进行此操作
pub const CM_COMMAND_BLOCKED: u16 = 1009; // 0x3f1 @0xc1aa40 禁止使用此命令
pub const CM_OPEN_SNDA_CASKET: u16 = 5005; // 0x138d @0xc63570 @OpenSndacasket
pub const CM_TAKE_ON_OFF_5007: u16 = 5007; // 0x138f @0xc63710 @BeginTakeOff/@BeginTakeOn
pub const CM_TAKE_OFF_5008: u16 = 5008; // 0x1390 @0xc65870 @BeginTakeOff/@TakeOff
pub const CM_HERO_TAKE_ON_OFF_5010: u16 = 5010; // 0x1392 @0xc669e0 @HeroBeginTakeOff
pub const CM_HERO_TAKE_OFF_5011: u16 = 5011; // 0x1393 @0xc68e10 @HeroBeginTakeOff
pub const CM_SKILL_LEVEL_EX: u16 = 5017; // 0x1399 @0xc785e0 @SkillLevelEx
pub const CM_HERO_SKILL_LEVEL_EX: u16 = 5018; // 0x139a @0xc786d0 @HeroSkillLevelEx
pub const CM_GODBLESS_ITEM_CLICK: u16 = 5109; // 0x13f5 @0xc6b130 @GodBlessItemClick
pub const CM_TAKE_ON_OFF_5110: u16 = 5110; // 0x13f6 @0xc6e000 @BeginTakeOff/@BeginTakeOn
pub const CM_TAKE_ON_OFF_5111: u16 = 5111; // 0x13f7 @0xc72220 @BeginTakeOff/@BeginTakeOn
pub const CM_ACTION_LOG_CLICK: u16 = 5113; // 0x13f9 @0xc77f20 @ActionLogClick
pub const CM_REMOVE_STONE_ITEM: u16 = 5118; // 0x13fe @0xc79460 @RemoveStoneItem
pub const CM_QUERY_DB_ITEM_IDX: u16 = 5119; // 0x13ff @0xc7a050 非法请求查询数据库物品Idx
pub const CM_AUCTION_DISABLED: u16 = 5284; // 0x14a4 @0xc7d110 临时数据模式下禁用拍卖
pub const CM_AUCTION_CROSS_REGION: u16 = 5286; // 0x14a6 @0xc7de90 跨区时禁用拍卖
pub const CM_TIMED_ITEM_NOTICE: u16 = 5291; // 0x14ab @0xc82050 限时物品开始计时
pub const CM_GUARDIAN_LEVEL_CLICK: u16 = 5292; // 0x14ac @0xc82a30 @GuardinaLevelClick1/2
pub const CM_TEAM_INVITE_REPLY: u16 = 5293; // 0x14ad @0xc82b30 组队失败/未响应/已加入队伍
pub const CM_CUSTOM_BUTTON_CLICK: u16 = 5308; // 0x14bc @0xc83200 @CustomButtonClick
pub const CM_DLG_BUTTON_CLICK: u16 = 5311; // 0x14bf @0xc836e0 @DlgButtonClick
pub const CM_ITEM_DISAPPEAR: u16 = 5312; // 0x14c0 @0xc38a70 低于指定价格/丢弃消失
pub const CM_CLOSED_BAG_ITEM_CLICK: u16 = 5313; // 0x14c1 @0xc837c0 @ClosedBagItemClick
pub const CM_ARR_BUTTON_CLICK: u16 = 5315; // 0x14c3 @0xc620f0 @ArrButtonClick
pub const CM_CLIENT_BUFF_CLICK: u16 = 5316; // 0x14c4 @0xc621e0 @ClientBuffClick
pub const CM_ARR_BUFF_CLICK: u16 = 5317; // 0x14c5 @0xc622d0 @ArrBuffClick
pub const CM_BEFORE_PLAYER_SELLING: u16 = 5324; // 0x14cc @0xc83d50 @BeforePlayerSelling
pub const CM_PLAYER_SELL_REJECT: u16 = 5325; // 0x14cd @0xc847d0 拒绝了你的角色出售委托请求
pub const CM_QUERY_SELL_PLAYER_INFO: u16 = 5331; // 0x14d3 @0xc85ca0 ClientQuerySellPlayerInfo
pub const CM_BEGIN_BUY_USER: u16 = 5332; // 0x14d4 @0xc89790 @BeginBuyUser
pub const CM_GAME_PET_SELECT: u16 = 5334; // 0x14d6 @0xc8a0f0 @GamePetSelect
pub const CM_STDMODE_SHOW: u16 = 5335; // 0x14d7 @0xc8a200 @StdmodeShow
pub const CM_COLLECT_MON: u16 = 5336; // 0x14d8 @0xc8aef0 @CollectMon
pub const CM_CLIENT_CLOSE: u16 = 5338; // 0x14da @0xc8b300 DoClientClose
pub const CM_SHOP_GAIN_ITEM: u16 = 9002; // 0x232a @0xc1ba40 获得购买商铺物品
pub const CM_BEGIN_GIVE_SHOP_ITEM: u16 = 9006; // 0x232e @0xc1dcf0 @BeginGiveShopItem
pub const CM_ACTIVE_TITLE_UPDATE: u16 = 20063; // 0x4e5f @0xc556a0 @ActiveTitle_（响应线上 ident 0x33，见 m2.md §10）
pub const CM_AUCTION_BID_BUY: u16 = 5287; // 0x14a7 @0xc7f700 @BeginAuctionItemBidBuy/拍卖行
pub const CM_AUCTION_BID_SELL: u16 = 5288; // 0x14a8 @0xc7f700 与 5287 同 handler
pub const CM_QUERY_SELL_PLAYER_NAME: u16 = 5330; // 0x14d2 @0xc858b0 %name
pub const CM_QUERY_ITEM_COUNT: u16 = 5333; // 0x14d5 @0xc89d80 %count
pub const CM_SET_UI_FONT: u16 = 20272; // 0x4f30 @0xc5baf0 微软雅黑
pub const CM_MAGIC_SHIELD_STRUCT: u16 = 20258; // 0x4f22 @0xc52a50 ServerSendMagicshieldStruc

/// `CM_` 上行消息映射结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CmOutcome {
    /// 可投递给引擎的已确证消息。
    Engine(EngineMsg),
    /// `ident` 已取证，但目标对象 ID 解析或实机字段仍需补证，暂不投递。
    Deferred(&'static str),
    /// 非本模块覆盖的 `ident`（由调用方交其它业务层或按原版默认分支忽略）。
    Unhandled,
    /// 已覆盖 `ident` 但头参数非法（如方向字节 > 7、装备槽越界）。
    Rejected(&'static str),
}

/// 解析 `w_a=5` 业务帧为 `EngineMsg` 映射结果；`entity` 为该会话句柄绑定的玩家实体 ID。
pub fn decode_session_message(
    entity: EntityId,
    sm: &SessionMessageFrame,
    now_ms: u64,
) -> CmOutcome {
    decode_engine_msg_with_payload(entity, &sm.header, &sm.payload, now_ms)
}

/// 按 `ident` 映射单条 `CM_` 消息头；`now_ms` 由调用方注入单调时钟（用于 `SpeedDetector`）。
pub fn decode_engine_msg(entity: EntityId, header: &MessageHeader, now_ms: u64) -> CmOutcome {
    decode_engine_msg_with_payload(entity, header, &[], now_ms)
}

/// 同 [`decode_engine_msg`]，并携带消息头之后的负载（聊天正文等）。
pub fn decode_engine_msg_with_payload(
    entity: EntityId,
    header: &MessageHeader,
    payload: &[u8],
    now_ms: u64,
) -> CmOutcome {
    match header.ident {
        CM_WALK | CM_RUN => {
            // 原版 0xbeda80 要求方向值 0..=7，越界直接拒绝执行。
            let Some(dir) = u8::try_from(header.w_b).ok().and_then(Direction::from_u8) else {
                return CmOutcome::Rejected("direction-out-of-range");
            };
            let kind = if header.ident == CM_WALK {
                MoveKind::Walk
            } else {
                MoveKind::Run
            };
            CmOutcome::Engine(EngineMsg::Move {
                id: entity,
                dir,
                kind,
                now_ms,
            })
        }
        CM_TAKE_OFF => {
            // 0xb07143 -> 0xbab7f0 路径下 rec+0x18 装载自 w_a（非 w_c）。
            let slot = usize::from(header.w_a & 0xff);
            if slot >= SLOT_COUNT {
                return CmOutcome::Rejected("equip-slot-out-of-range");
            }
            CmOutcome::Engine(EngineMsg::TakeOff { id: entity, slot })
        }
        CM_HIT => CmOutcome::Engine(EngineMsg::AttackAt {
            id: entity,
            x: i32::from(header.w_a),
            y: i32::from(header.w_c),
        }),
        CM_PICK_UP => CmOutcome::Engine(EngineMsg::PickUpHere { id: entity, now_ms }),
        CM_EQUIP => {
            // equip_1003（0xbff760）：rec+0x18 字节（w_a & 0xff）<= 0x1f 背包槽位，
            // rec+0x10 DWORD（QWORD[hdr] 低 32 位即 recog）为物品序列号。
            let bag_slot = header.w_a & 0xff;
            if bag_slot > 0x1f || header.recog < 0 {
                return CmOutcome::Rejected("bag-slot-or-item-invalid");
            }
            CmOutcome::Engine(EngineMsg::Equip {
                id: entity,
                instance: header.recog as u64,
            })
        }
        CM_DROP => {
            if header.recog < 0 {
                return CmOutcome::Rejected("item-instance-negative");
            }
            CmOutcome::Engine(EngineMsg::Drop {
                id: entity,
                instance: header.recog as u64,
                count: u32::from(header.w_a),
                now_ms,
            })
        }
        CM_NPC_INPUT => CmOutcome::Deferred("npc-dialog-unsupported"),
        CM_SCRIPT_QUERY => CmOutcome::Deferred("script-query-unsupported"),
        CM_TURN => {
            // 上行字段 rec+0x30/0x34 与主下行帧 0x6e(recog=标志位域, w_a=1,
            // w_b=1, w_c=0) 均已逐字闭合（m2.md §4）；方向不经此帧下发，
            // 引擎无对应状态同步，保守不投递。
            CmOutcome::Deferred("turn-downlink-no-direction")
        }
        CM_MOUNT_RUN => CmOutcome::Deferred("mount-run-unsupported"),
        CM_GROUP_CLOSE => CmOutcome::Deferred("group-unsupported"),
        CM_GROUP_START => CmOutcome::Deferred("group-unsupported"),
        CM_GROUP_ADD => CmOutcome::Deferred("group-unsupported"),
        CM_GROUP_DEL => CmOutcome::Deferred("group-unsupported"),
        // 低 ident 段：状态查询/商铺/宝箱/寄售/叠加合成/个人商店/插件/升级族——
        // 语义据 m2_cm_strings_report.txt 闭合，但引擎无对应子系统，暂不投递。
        CM_QUERY_STATE | CM_BUY_SHOP_ITEM | CM_BOX_RECEIVE | CM_CONSIGN_SELL | CM_CONSIGN_BUY
        | CM_CONSIGN_CANCEL | CM_STACK_MERGE | CM_STACK_MERGE_EX | CM_MY_SHOP_QUERY
        | CM_SHOP_ITEM_UP | CM_SHOP_ITEM_DOWN | CM_SHOP_ITEM_MOVE | CM_SHOP_STALL
        | CM_BUY_USER_ITEM | CM_SELL_WITHDRAW | CM_USE_PLUGIN | CM_UPGRADE_DLG => {
            CmOutcome::Deferred("subsystem-unsupported")
        }
        // 中段具语义槽位：装备强化/挑战、帮助、饮酒、英雄体系、摆摊、按钮回调、
        // 寻路、RunGate 过滤等，引擎均无对应子系统，暂不投递。
        CM_ITEM_CHALLENGE
        | CM_ITEM_UPGRADE
        | CM_HELP
        | CM_PLAY_DRINK
        | CM_PLAY_DRINK_EX
        | CM_GET_HERO
        | CM_HERO_PULSE
        | CM_HERO_CULTIVATE
        | CM_COMBO_SKILL
        | CM_HERO_BAG_TO_HERO
        | CM_HERO_BAG_TO_PLAYER
        | CM_HERO_EQUIP
        | CM_HERO_TAKE_OFF
        | CM_HERO_USE_ITEM
        | CM_HERO_TARGET
        | CM_HERO_UNION_SKILL
        | CM_START_MY_SHOP
        | CM_STOP_MY_SHOP
        | CM_HERO_BUY_USER_ITEM
        | CM_HERO_SHOP_ITEM_UP
        | CM_CLIENT_CALLBACK
        | CM_USE_ITEM_EX
        | CM_BUTTON_CLICK
        | CM_FIND_PATH
        | CM_RUNGATE_FILTER
        | CM_USE_ITEM_1006 => CmOutcome::Deferred("subsystem-unsupported"),
        // 具名子系统槽位：交易/仓库/行会/坐骑/时装/装箱/称号/挂机等，引擎无对应子系统。
        CM_USER_BUY_ITEM
        | CM_USER_GET_DETAIL_ITEM
        | CM_DEAL_TRY
        | CM_DEAL_ADD
        | CM_DEAL_LOG
        | CM_STORAGE_ADD
        | CM_STORAGE_DEL
        | CM_GUILD_NOTICE
        | CM_GUILD_JOIN
        | CM_GUILD_EXIT
        | CM_GUILD_MANAGE
        | CM_USE_ATTR_POINT
        | CM_RIDE_MOUNT
        | CM_RIDE_INVITE
        | CM_UP_HORSE
        | CM_SHOW_FASHION
        | CM_ITEM_INTO_BOX
        | CM_ITEM_OUT_BOX
        | CM_GODBLESS_UPGRADE
        | CM_ACTIVE_TITLE
        | CM_AUTO_ONLINE
        | CM_UP_HORSE_EX
        | CM_STORAGE_DEL_EX
        | CM_STORAGE_ADD_EX => CmOutcome::Deferred("subsystem-unsupported"),
        // 尾段具名槽位：仓库开启/包裹刷新/限时物品/行会申请/宠物/验证码/拍卖行等。
        CM_OPEN_STORAGE
        | CM_BAG_REFRESH
        | CM_TIMED_ITEM_TAKE_ON
        | CM_TIMED_ITEM_TAKE_OFF
        | CM_CLOSED_CUSTOM_ITEM_CLICK
        | CM_GUILD_JOIN_EX
        | CM_GUILD_JOIN_APPLY
        | CM_GUILD_JOIN_REJECT
        | CM_GUILD_KICK
        | CM_NUMBER_BUTTON_CLICK
        | CM_SLAVE_TARGET
        | CM_PET_RECALL
        | CM_PET_RETAKE
        | CM_PET_BAG_ADD
        | CM_PET_BAG_STACK
        | CM_PET_ADD_MAGIC
        | CM_VERIFY_FAIL
        | CM_VERIFY_REFRESH
        | CM_CHECK_PLUGIN
        | CM_MOBILE_VERIFY_SEND
        | CM_MOBILE_VERIFY_OK
        | CM_AUCTION_BROADCAST
        | CM_AUCTION_ADD
        | CM_AUCTION_RETRIEVE => CmOutcome::Deferred("subsystem-unsupported"),
        // 字符串报告具语义的剩余槽位：合成/个人商店/脚本按钮/宝石/寄售/商铺/称号等。
        CM_BAG_REFRESH_81
        | CM_BOX_KEY_QUERY
        | CM_ITEM_COMPOSE
        | CM_ITEM_EXCHANGE
        | CM_OPERATION_BLOCKED
        | CM_PERSONAL_SHOP_ADD
        | CM_OPERATION_BLOCKED_122
        | CM_COMMAND_BLOCKED
        | CM_OPEN_SNDA_CASKET
        | CM_TAKE_ON_OFF_5007
        | CM_TAKE_OFF_5008
        | CM_HERO_TAKE_ON_OFF_5010
        | CM_HERO_TAKE_OFF_5011
        | CM_SKILL_LEVEL_EX
        | CM_HERO_SKILL_LEVEL_EX
        | CM_GODBLESS_ITEM_CLICK
        | CM_TAKE_ON_OFF_5110
        | CM_TAKE_ON_OFF_5111
        | CM_ACTION_LOG_CLICK
        | CM_REMOVE_STONE_ITEM
        | CM_QUERY_DB_ITEM_IDX
        | CM_AUCTION_DISABLED
        | CM_AUCTION_CROSS_REGION
        | CM_TIMED_ITEM_NOTICE
        | CM_GUARDIAN_LEVEL_CLICK
        | CM_TEAM_INVITE_REPLY
        | CM_CUSTOM_BUTTON_CLICK
        | CM_DLG_BUTTON_CLICK
        | CM_ITEM_DISAPPEAR
        | CM_CLOSED_BAG_ITEM_CLICK
        | CM_ARR_BUTTON_CLICK
        | CM_CLIENT_BUFF_CLICK
        | CM_ARR_BUFF_CLICK
        | CM_BEFORE_PLAYER_SELLING
        | CM_PLAYER_SELL_REJECT
        | CM_QUERY_SELL_PLAYER_INFO
        | CM_BEGIN_BUY_USER
        | CM_GAME_PET_SELECT
        | CM_STDMODE_SHOW
        | CM_COLLECT_MON
        | CM_CLIENT_CLOSE
        | CM_SHOP_GAIN_ITEM
        | CM_BEGIN_GIVE_SHOP_ITEM
        | CM_ACTIVE_TITLE_UPDATE
        | CM_AUCTION_BID_BUY
        | CM_AUCTION_BID_SELL
        | CM_QUERY_SELL_PLAYER_NAME
        | CM_QUERY_ITEM_COUNT
        | CM_SET_UI_FONT
        | CM_MAGIC_SHIELD_STRUCT => CmOutcome::Deferred("subsystem-unsupported"),
        CM_SAY => {
            // 1037 handler（0xc12300）：正文为 GBK 文本，位于消息头之后的负载。
            let text = crate::sm::gbk_decode(payload);
            if text.is_empty() {
                return CmOutcome::Rejected("chat-empty");
            }
            CmOutcome::Engine(EngineMsg::Chat {
                from: entity,
                channel: ChatChannel::Say,
                text,
                target: None,
                now_ms,
            })
        }
        _ => CmOutcome::Unhandled,
    }
}

/// 会话自动绑定实体的 ID 基数：避开引擎自身 `alloc_entity()` 的 1..N 序列。
const SESSION_ENTITY_BASE: u64 = 1_000_000_000;

/// 会话句柄 ↔ 引擎玩家实体绑定桥：把已绑定会话的 `w_a=5` 上行帧映射为非阻塞引擎消息投递。
///
/// 未绑定会话直接忽略（不臆造进图地图或坐标）；连接断开时清理绑定并投递 `EngineMsg::Leave`。
pub struct CmSessionBridge {
    engine: EngineHandle,
    started: Instant,
    bindings: Mutex<HashMap<i32, EntityId>>,
    next_session_entity: Mutex<u64>,
    /// target → 当前可见它的 watcher 集合（由引擎 AoiEvent::Appear/Disappear 维护，
    /// 用于移动/聊天等下行向视野内其他会话扇出）。
    watchers: Mutex<HashMap<EntityId, HashSet<EntityId>>>,
}

impl CmSessionBridge {
    pub fn new(engine: EngineHandle) -> Self {
        Self {
            engine,
            started: Instant::now(),
            bindings: Mutex::new(HashMap::new()),
            next_session_entity: Mutex::new(0),
            watchers: Mutex::new(HashMap::new()),
        }
    }

    /// `w_a=1` 会话登记后自动绑定实体并投递 `EngineMsg::Enter`（地图/落点由调用方提供）。
    /// 会话已绑定或投递失败时不留悬空绑定。
    pub fn bind_session_open(
        &self,
        session_handle: i32,
        map: &str,
        at: openm2_core::MapPoint,
    ) -> Option<EntityId> {
        if self.bound_entity(session_handle).is_some() {
            return None;
        }
        let id = {
            let mut next = self.next_session_entity.lock().unwrap();
            let id = EntityId(SESSION_ENTITY_BASE + *next);
            *next += 1;
            id
        };
        self.bind(session_handle, id);
        if self
            .engine
            .try_send(EngineMsg::Enter {
                id,
                map: map.to_string(),
                at,
            })
            .is_err()
        {
            self.unbind(session_handle);
            return None;
        }
        Some(id)
    }

    pub fn bind(&self, session_handle: i32, entity: EntityId) {
        self.bindings.lock().unwrap().insert(session_handle, entity);
    }

    pub fn unbind(&self, session_handle: i32) -> Option<EntityId> {
        self.bindings.lock().unwrap().remove(&session_handle)
    }

    pub fn bound_entity(&self, session_handle: i32) -> Option<EntityId> {
        self.bindings.lock().unwrap().get(&session_handle).copied()
    }

    /// 当前可见 `target` 的 watcher 实体集合（由 AoiEvent 维护；供测试与扇出查询）。
    pub fn watchers_of(&self, target: EntityId) -> Vec<EntityId> {
        let mut out: Vec<EntityId> = self
            .watchers
            .lock()
            .unwrap()
            .get(&target)
            .map(|s| s.iter().copied().collect())
            .unwrap_or_default();
        out.sort();
        out
    }

    /// 实体离场后清理 AOI 视图：移除它作为 target 的条目，以及它在所有 watcher 集合中的残留，
    /// 避免陈旧观察者在后续移动扇出中收到已离场实体的消息。
    fn clear_watchers_for(&self, id: EntityId) {
        let mut watchers = self.watchers.lock().unwrap();
        watchers.remove(&id);
        watchers.retain(|_, set| {
            set.remove(&id);
            !set.is_empty()
        });
    }

    pub fn now_ms(&self) -> u64 {
        self.started.elapsed().as_millis() as u64
    }

    /// 处理一条已认证会话上行消息；返回是否向引擎投递了 `EngineMsg`。
    pub fn on_message(&self, sm: &SessionMessageFrame) -> bool {
        let entity = match self.bound_entity(sm.session_handle) {
            Some(e) => e,
            None => return false,
        };
        if let CmOutcome::Engine(msg) = decode_session_message(entity, sm, self.now_ms()) {
            return self.engine.try_send(msg).is_ok();
        }
        false
    }

    /// 按引擎实体 ID 反查绑定的会话句柄。
    pub fn session_for_entity(&self, entity: EntityId) -> Option<i32> {
        self.bindings
            .lock()
            .unwrap()
            .iter()
            .find(|(_, e)| **e == entity)
            .map(|(h, _)| *h)
    }

    /// 连接断开时清理这些会话句柄的绑定，并对已绑定实体发送 `Leave`。
    pub fn on_disconnect(&self, session_handles: &[i32]) {
        for h in session_handles {
            if let Some(id) = self.unbind(*h) {
                let _ = self.engine.try_send(EngineMsg::Leave { id });
            }
        }
    }

    /// 处理引擎下行事件：累计超速踢线（`Kicked`，引擎内实体已移除）时立即解绑本地会话，
    /// 并通过 `BackendHub::close_session` 下发 `w_a=2` 通知网关关闭对应客户端连接。
    /// 后续 RunGate 上行 `w_a=2` 会清理后端路由；实体已离场，`Leave` 无需重复投递。
    pub fn on_engine_event(&self, hub: &BackendHub, ev: &EngineEvent) {
        match ev {
            EngineEvent::Kicked { id, .. } => {
                if let Some(session_handle) = self.session_for_entity(*id) {
                    self.unbind(session_handle);
                    hub.close_session(session_handle);
                }
                self.clear_watchers_for(*id);
            }
            EngineEvent::Left { id } => self.clear_watchers_for(*id),
            EngineEvent::Chat(d) => {
                // 聊天扇出：按 recipients 逐个会话下发 SM_SAY（线上 0x28，GBK 正文）。
                // 原版 ProcessSayMsg @0xbd8c22..0xbd8c64 调 d64550(edx=0x4e63, r8=0,
                // r9=颜色字节, 栈1=全局默认色 255, 栈2=0, 栈3=正文)，经 handler 0xc539b0
                // 重映射出线：w_a=颜色|默认色<<8、w_b=0、w_c=1、recog=[rec+0x28]（接收者对象）。
                // 引擎事件未携带逐收听者颜色，color 传 0；recog 无对象指针可传，传 0。
                let (header, body) =
                    crate::sm::say_frame(0, 0, crate::sm::DEFAULT_CHAT_COLOR, &d.text);
                for id in &d.recipients {
                    if let Some(h) = self.session_for_entity(*id) {
                        hub.send_to_session(h, &header, &body);
                    }
                }
            }
            EngineEvent::Aoi(crate::aoi::AoiEvent::Appear { watcher, target }) => {
                self.watchers
                    .lock()
                    .unwrap()
                    .entry(*target)
                    .or_default()
                    .insert(*watcher);
            }
            EngineEvent::Aoi(crate::aoi::AoiEvent::Disappear { watcher, target }) => {
                // 单次持锁：先移除再清理空集，避免重入 std::sync::Mutex 死锁。
                let mut watchers = self.watchers.lock().unwrap();
                if let Some(set) = watchers.get_mut(target) {
                    set.remove(watcher);
                    if set.is_empty() {
                        watchers.remove(target);
                    }
                }
            }
            EngineEvent::Moved { id, dir, .. } => {
                // 移动扇出：移动者自身回执 + 视野内其他绑定会话（recog=移动者实体）。
                let (header, body) = crate::sm::move_frame(id.0 as i32, dir.as_u8());
                let extra: Vec<EntityId> = self
                    .watchers
                    .lock()
                    .unwrap()
                    .get(id)
                    .map(|s| s.iter().copied().collect())
                    .unwrap_or_default();
                if let Some(h) = self.session_for_entity(*id) {
                    hub.send_to_session(h, &header, &body);
                }
                for w in extra {
                    if let Some(h) = self.session_for_entity(w) {
                        hub.send_to_session(h, &header, &body);
                    }
                }
            }
            EngineEvent::SpeedSendBack { id, .. } => {
                // 超速回退：对应原版 RecallHuman/MoveToHome 的 SM_RECALL（线上 0x320；
                // 内部 d64550 ident 0x4ea1 经 handler 0xc5a610 重映射）。
                if let Some(h) = self.session_for_entity(*id) {
                    let (header, body) = crate::sm::recall_frame(id.0 as i32);
                    hub.send_to_session(h, &header, &body);
                }
            }
            EngineEvent::MoveRejected { id, reason } | EngineEvent::ChatRejected { id, reason } => {
                // 拒绝提示：SM_SYSMSG（线上 0x64；sysmsg_impl.txt @0xd6cc46：0xd62cb0(r8=0x4e66,
                // r9=0, 栈5=前景色, 栈6=背景色, 栈7=0, 栈8=GBK 文本)，经 handler 0xc53b60
                // 重映射出线：w_a=前景|背景<<8、w_b=0、w_c=1）；颜色取默认颜色对 pair0
                // （全内存 dump 实测 [0x169d5a8+0x8f65/0x8f66] = (0xdb, 0xff)）。
                if let Some(h) = self.session_for_entity(*id) {
                    let (fg, bg) = crate::sm::DEFAULT_SYSMSG_COLORS[0];
                    let (header, body) = crate::sm::sysmsg_frame(fg, bg, reason);
                    hub.send_to_session(h, &header, &body);
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 防回归：`CM_` 上行 ident 不得重复登记（撞号说明槽位表取证有误）。
    /// 直接解析源文件常量行，后续新增常量自动纳入检查，无需手工维护清单。
    #[test]
    fn cm_ident_constants_are_unique() {
        let src = include_str!("cm.rs");
        let mut seen: std::collections::HashMap<u16, &str> = std::collections::HashMap::new();
        for line in src.lines() {
            let line = line.trim();
            let Some(rest) = line.strip_prefix("pub const CM_") else {
                continue;
            };
            let (name, value) = rest
                .split_once(": u16 = ")
                .unwrap_or_else(|| panic!("unrecognized CM constant line: {line}"));
            let value = value
                .split("//")
                .next()
                .unwrap_or("")
                .trim()
                .trim_end_matches(';')
                .trim();
            let parsed = if let Some(hex) = value.strip_prefix("0x") {
                u16::from_str_radix(hex, 16)
            } else {
                value.parse::<u16>()
            };
            let ident = parsed.unwrap_or_else(|_| panic!("bad CM ident literal: {line}"));
            if let Some(prev) = seen.insert(ident, name) {
                panic!("duplicate CM ident 0x{ident:x}: CM_{prev} vs CM_{name}");
            }
        }
        assert!(
            seen.len() > 100,
            "expected >100 CM constants, got {}",
            seen.len()
        );
    }

    fn hdr(ident: u16, w_a: u16, w_b: u16, w_c: u16) -> MessageHeader {
        MessageHeader {
            ident,
            w_a,
            w_b,
            w_c,
            ..MessageHeader::default()
        }
    }

    #[test]
    fn npc_input_and_script_query_map_to_deferred() {
        // 据证不是聊天（m2.md §174/§175），落 Deferred 不投递引擎。
        assert_eq!(
            decode_engine_msg(EntityId(7), &hdr(CM_NPC_INPUT, 0, 0, 0), 1234),
            CmOutcome::Deferred("npc-dialog-unsupported")
        );
        assert_eq!(
            decode_engine_msg(EntityId(7), &hdr(CM_SCRIPT_QUERY, 0, 0, 0), 1234),
            CmOutcome::Deferred("script-query-unsupported")
        );
    }

    #[test]
    fn string_evidenced_misc_slots_map_to_deferred() {
        // 字符串报告具明确子系统/脚本语义的槽位（合成/个人商店/按钮脚本/宝石/
        // 寄售/商铺/称号等，m2_cm_strings_report.txt 双证），引擎无对应子系统。
        const IDS: &[u16] = &[
            CM_BAG_REFRESH_81,
            CM_BOX_KEY_QUERY,
            CM_ITEM_COMPOSE,
            CM_ITEM_EXCHANGE,
            CM_OPERATION_BLOCKED,
            CM_PERSONAL_SHOP_ADD,
            CM_OPERATION_BLOCKED_122,
            CM_COMMAND_BLOCKED,
            CM_OPEN_SNDA_CASKET,
            CM_TAKE_ON_OFF_5007,
            CM_TAKE_OFF_5008,
            CM_HERO_TAKE_ON_OFF_5010,
            CM_HERO_TAKE_OFF_5011,
            CM_SKILL_LEVEL_EX,
            CM_HERO_SKILL_LEVEL_EX,
            CM_GODBLESS_ITEM_CLICK,
            CM_TAKE_ON_OFF_5110,
            CM_TAKE_ON_OFF_5111,
            CM_ACTION_LOG_CLICK,
            CM_REMOVE_STONE_ITEM,
            CM_QUERY_DB_ITEM_IDX,
            CM_AUCTION_DISABLED,
            CM_AUCTION_CROSS_REGION,
            CM_TIMED_ITEM_NOTICE,
            CM_GUARDIAN_LEVEL_CLICK,
            CM_TEAM_INVITE_REPLY,
            CM_CUSTOM_BUTTON_CLICK,
            CM_DLG_BUTTON_CLICK,
            CM_ITEM_DISAPPEAR,
            CM_CLOSED_BAG_ITEM_CLICK,
            CM_ARR_BUTTON_CLICK,
            CM_CLIENT_BUFF_CLICK,
            CM_ARR_BUFF_CLICK,
            CM_BEFORE_PLAYER_SELLING,
            CM_PLAYER_SELL_REJECT,
            CM_QUERY_SELL_PLAYER_INFO,
            CM_BEGIN_BUY_USER,
            CM_GAME_PET_SELECT,
            CM_STDMODE_SHOW,
            CM_COLLECT_MON,
            CM_CLIENT_CLOSE,
            CM_SHOP_GAIN_ITEM,
            CM_BEGIN_GIVE_SHOP_ITEM,
            CM_ACTIVE_TITLE_UPDATE,
            CM_AUCTION_BID_BUY,
            CM_AUCTION_BID_SELL,
            CM_QUERY_SELL_PLAYER_NAME,
            CM_QUERY_ITEM_COUNT,
            CM_SET_UI_FONT,
            CM_MAGIC_SHIELD_STRUCT,
        ];
        for ident in IDS {
            assert_eq!(
                decode_engine_msg(EntityId(7), &hdr(*ident, 0, 0, 0), 1234),
                CmOutcome::Deferred("subsystem-unsupported"),
                "{ident:#x} should be deferred"
            );
        }
    }

    #[test]
    fn tail_ident_subsystem_slots_map_to_deferred() {
        // 据证为仓库/限时物品/行会申请/宠物/验证码/拍卖行槽位
        //（m2_cm_strings_report.txt + m2_cm_table.txt 双证），引擎无对应子系统。
        const IDS: &[u16] = &[
            CM_OPEN_STORAGE,
            CM_BAG_REFRESH,
            CM_TIMED_ITEM_TAKE_ON,
            CM_TIMED_ITEM_TAKE_OFF,
            CM_CLOSED_CUSTOM_ITEM_CLICK,
            CM_GUILD_JOIN_EX,
            CM_GUILD_JOIN_APPLY,
            CM_GUILD_JOIN_REJECT,
            CM_GUILD_KICK,
            CM_NUMBER_BUTTON_CLICK,
            CM_SLAVE_TARGET,
            CM_PET_RECALL,
            CM_PET_RETAKE,
            CM_PET_BAG_ADD,
            CM_PET_BAG_STACK,
            CM_PET_ADD_MAGIC,
            CM_VERIFY_FAIL,
            CM_VERIFY_REFRESH,
            CM_CHECK_PLUGIN,
            CM_MOBILE_VERIFY_SEND,
            CM_MOBILE_VERIFY_OK,
            CM_AUCTION_BROADCAST,
            CM_AUCTION_ADD,
            CM_AUCTION_RETRIEVE,
        ];
        for ident in IDS {
            assert_eq!(
                decode_engine_msg(EntityId(7), &hdr(*ident, 0, 0, 0), 1234),
                CmOutcome::Deferred("subsystem-unsupported"),
                "{ident:#x} should be deferred"
            );
        }
    }

    #[test]
    fn named_subsystem_slots_map_to_deferred() {
        // 交易/仓库/行会/坐骑/时装/装箱/称号/挂机/属性点等具名槽位
        //（m2_cm_strings_report.txt + m2_cm_table.txt 双证），引擎无对应子系统。
        const IDS: &[u16] = &[
            CM_USER_BUY_ITEM,
            CM_USER_GET_DETAIL_ITEM,
            CM_DEAL_TRY,
            CM_DEAL_ADD,
            CM_DEAL_LOG,
            CM_STORAGE_ADD,
            CM_STORAGE_DEL,
            CM_GUILD_NOTICE,
            CM_GUILD_JOIN,
            CM_GUILD_EXIT,
            CM_GUILD_MANAGE,
            CM_USE_ATTR_POINT,
            CM_RIDE_MOUNT,
            CM_RIDE_INVITE,
            CM_UP_HORSE,
            CM_SHOW_FASHION,
            CM_ITEM_INTO_BOX,
            CM_ITEM_OUT_BOX,
            CM_GODBLESS_UPGRADE,
            CM_ACTIVE_TITLE,
            CM_AUTO_ONLINE,
            CM_UP_HORSE_EX,
            CM_STORAGE_DEL_EX,
            CM_STORAGE_ADD_EX,
        ];
        for ident in IDS {
            assert_eq!(
                decode_engine_msg(EntityId(7), &hdr(*ident, 0, 0, 0), 1234),
                CmOutcome::Deferred("subsystem-unsupported"),
                "{ident:#x} should be deferred"
            );
        }
    }

    #[test]
    fn mid_ident_subsystem_slots_map_to_deferred() {
        // 据证为强化/挑战/饮酒/英雄/摆摊/回调/寻路/过滤族（m2_cm_table.txt
        // 135..174 与 1006，字符串报告双证），引擎无对应子系统，不投递。
        const IDS: &[u16] = &[
            CM_ITEM_CHALLENGE,
            CM_ITEM_UPGRADE,
            CM_HELP,
            CM_PLAY_DRINK,
            CM_PLAY_DRINK_EX,
            CM_GET_HERO,
            CM_HERO_PULSE,
            CM_HERO_CULTIVATE,
            CM_COMBO_SKILL,
            CM_HERO_BAG_TO_HERO,
            CM_HERO_BAG_TO_PLAYER,
            CM_HERO_EQUIP,
            CM_HERO_TAKE_OFF,
            CM_HERO_USE_ITEM,
            CM_HERO_TARGET,
            CM_HERO_UNION_SKILL,
            CM_START_MY_SHOP,
            CM_STOP_MY_SHOP,
            CM_HERO_BUY_USER_ITEM,
            CM_HERO_SHOP_ITEM_UP,
            CM_CLIENT_CALLBACK,
            CM_USE_ITEM_EX,
            CM_BUTTON_CLICK,
            CM_FIND_PATH,
            CM_RUNGATE_FILTER,
            CM_USE_ITEM_1006,
        ];
        for ident in IDS {
            assert_eq!(
                decode_engine_msg(EntityId(7), &hdr(*ident, 0, 0, 0), 1234),
                CmOutcome::Deferred("subsystem-unsupported"),
                "{ident:#x} should be deferred"
            );
        }
    }

    #[test]
    fn low_ident_subsystem_slots_map_to_deferred() {
        // 据证为状态查询/商铺/宝箱/寄售/叠加/个人商店/插件/升级族
        //（m2_cm_strings_report.txt @0x52..0x7f），引擎无对应子系统，不投递。
        const IDS: &[u16] = &[
            CM_QUERY_STATE,
            CM_BUY_SHOP_ITEM,
            CM_BOX_RECEIVE,
            CM_CONSIGN_SELL,
            CM_CONSIGN_BUY,
            CM_CONSIGN_CANCEL,
            CM_STACK_MERGE,
            CM_STACK_MERGE_EX,
            CM_MY_SHOP_QUERY,
            CM_SHOP_ITEM_UP,
            CM_SHOP_ITEM_DOWN,
            CM_SHOP_ITEM_MOVE,
            CM_SHOP_STALL,
            CM_BUY_USER_ITEM,
            CM_SELL_WITHDRAW,
            CM_USE_PLUGIN,
            CM_UPGRADE_DLG,
        ];
        for ident in IDS {
            assert_eq!(
                decode_engine_msg(EntityId(7), &hdr(*ident, 0, 0, 0), 1234),
                CmOutcome::Deferred("subsystem-unsupported"),
                "{ident:#x} should be deferred"
            );
        }
    }

    #[test]
    fn group_slots_map_to_deferred() {
        // 据证为组队消息（@GroupClose/@StartGroup/@GroupAddMember/@GroupDelMember），
        // 引擎无组队系统，不投递（m2_cm_strings_report.txt / m2.md §4）。
        for ident in [CM_GROUP_CLOSE, CM_GROUP_START, CM_GROUP_ADD, CM_GROUP_DEL] {
            assert_eq!(
                decode_engine_msg(EntityId(7), &hdr(ident, 0, 0, 0), 1234),
                CmOutcome::Deferred("group-unsupported"),
                "{ident:#x} should be deferred"
            );
        }
    }

    #[test]
    fn turn_and_mount_run_slots_map_to_deferred() {
        // 槽位已据 tmethod/m2.md 钉死，上行字段已逐字闭合，但主下行帧不携带
        // 方向、引擎无状态同步 -> Deferred 不投递。
        assert_eq!(
            decode_engine_msg(EntityId(7), &hdr(CM_TURN, 120, 3, 88), 1234),
            CmOutcome::Deferred("turn-downlink-no-direction")
        );
        assert_eq!(
            decode_engine_msg(EntityId(7), &hdr(CM_MOUNT_RUN, 120, 3, 88), 1234),
            CmOutcome::Deferred("mount-run-unsupported")
        );
    }

    #[test]
    fn walk_and_run_map_to_timed_move_with_direction() {
        let id = EntityId(7);
        for (ident, kind) in [(CM_WALK, MoveKind::Walk), (CM_RUN, MoveKind::Run)] {
            for raw_dir in 0u16..8 {
                let out = decode_engine_msg(id, &hdr(ident, 120, raw_dir, 88), 1234);
                assert_eq!(
                    out,
                    CmOutcome::Engine(EngineMsg::Move {
                        id,
                        dir: Direction::ALL[raw_dir as usize],
                        kind,
                        now_ms: 1234,
                    })
                );
            }
            assert_eq!(
                decode_engine_msg(id, &hdr(ident, 120, 8, 88), 1234),
                CmOutcome::Rejected("direction-out-of-range")
            );
        }
    }

    #[test]
    fn take_off_uses_low_byte_of_w_a_and_checks_slot_count() {
        let id = EntityId(9);
        // w_a=0x0103（低字节 3 有效，高字节忽略），w_c 不同不影响槽位。
        assert_eq!(
            decode_engine_msg(id, &hdr(CM_TAKE_OFF, 0x0103, 0, 0xffff), 0),
            CmOutcome::Engine(EngineMsg::TakeOff { id, slot: 3 })
        );
        assert_eq!(
            decode_engine_msg(id, &hdr(CM_TAKE_OFF, SLOT_COUNT as u16, 0, 0), 0),
            CmOutcome::Rejected("equip-slot-out-of-range")
        );
        assert_eq!(
            decode_engine_msg(id, &hdr(CM_TAKE_OFF, 0x0100 | 0x0d, 0, 0), 0),
            CmOutcome::Rejected("equip-slot-out-of-range")
        );
    }

    #[test]
    fn attack_and_pickup_map_to_engine_coordinate_queries() {
        let id = EntityId(1);
        assert_eq!(
            decode_engine_msg(id, &hdr(CM_HIT, 120, 7, 88), 500),
            CmOutcome::Engine(EngineMsg::AttackAt { id, x: 120, y: 88 })
        );
        assert_eq!(
            decode_engine_msg(id, &hdr(CM_PICK_UP, 0xffff, 0, 0), 777),
            CmOutcome::Engine(EngineMsg::PickUpHere { id, now_ms: 777 })
        );
    }

    #[test]
    fn equip_maps_recog_to_instance_and_checks_bag_slot() {
        let id = EntityId(1);
        assert_eq!(
            decode_engine_msg(
                id,
                &MessageHeader {
                    recog: 1234,
                    ..hdr(CM_EQUIP, 0x1f, 5, 10)
                },
                0
            ),
            CmOutcome::Engine(EngineMsg::Equip { id, instance: 1234 })
        );
        assert_eq!(
            decode_engine_msg(
                id,
                &MessageHeader {
                    recog: 10,
                    ..hdr(CM_EQUIP, 0x20, 0, 0)
                },
                0
            ),
            CmOutcome::Rejected("bag-slot-or-item-invalid")
        );
        assert_eq!(
            decode_engine_msg(
                id,
                &MessageHeader {
                    recog: -1,
                    ..hdr(CM_EQUIP, 1, 0, 0)
                },
                0
            ),
            CmOutcome::Rejected("bag-slot-or-item-invalid")
        );
        assert_eq!(
            decode_engine_msg(id, &hdr(2001, 0, 0, 0), 0),
            CmOutcome::Unhandled
        );
    }

    #[test]
    fn drop_maps_recog_and_count_and_rejects_negative_recog() {
        let id = EntityId(5);
        assert_eq!(
            decode_engine_msg(
                id,
                &MessageHeader {
                    recog: 42,
                    ..hdr(CM_DROP, 3, 0, 0)
                },
                900
            ),
            CmOutcome::Engine(EngineMsg::Drop {
                id,
                instance: 42,
                count: 3,
                now_ms: 900,
            })
        );
        assert_eq!(
            decode_engine_msg(
                id,
                &MessageHeader {
                    recog: 42,
                    ..hdr(CM_DROP, 0, 0, 0)
                },
                0
            ),
            CmOutcome::Engine(EngineMsg::Drop {
                id,
                instance: 42,
                count: 0,
                now_ms: 0,
            })
        );
        assert_eq!(
            decode_engine_msg(
                id,
                &MessageHeader {
                    recog: -1,
                    ..hdr(CM_DROP, 1, 0, 0)
                },
                0
            ),
            CmOutcome::Rejected("item-instance-negative")
        );
    }

    #[test]
    fn say_maps_gbk_payload_to_engine_chat() {
        let id = EntityId(3);
        let out = decode_engine_msg_with_payload(
            id,
            &hdr(CM_SAY, 0, 0, 0),
            &crate::sm::gbk_encode("你好"),
            42,
        );
        assert_eq!(
            out,
            CmOutcome::Engine(EngineMsg::Chat {
                from: id,
                channel: ChatChannel::Say,
                text: "你好".to_string(),
                target: None,
                now_ms: 42,
            })
        );
        // 空正文拒绝
        assert_eq!(
            decode_engine_msg_with_payload(id, &hdr(CM_SAY, 0, 0, 0), &[], 0),
            CmOutcome::Rejected("chat-empty")
        );
    }

    #[tokio::test]
    async fn chat_event_fans_out_say_frames_to_bound_sessions() {
        let mut maps = crate::map::MapSet::default();
        maps.insert(
            crate::map::Map::parse("0", "OPENM2MAP 8 8\n........\n........\n........\n........\n........\n........\n........\n........\n")
                .unwrap(),
        );
        let mut engine = crate::engine::Engine::new(maps);
        let a = engine.alloc_entity();
        let b = engine.alloc_entity();
        for id in [a, b] {
            engine.handle(EngineMsg::Enter {
                id,
                map: "0".into(),
                at: openm2_core::MapPoint::new(1, 1),
            });
        }
        let (handle, mut out_rx, _task) = crate::engine::spawn(engine, 16, 16);
        let bridge = CmSessionBridge::new(handle);
        bridge.bind(7, a);
        bridge.bind(8, b);
        // 通过引擎产生 Chat 事件，再走 on_engine_event 扇出。
        assert!(bridge.on_message(&SessionMessageFrame {
            session_handle: 7,
            session_slot: 1,
            gate_slot: 0,
            header: hdr(CM_SAY, 0, 0, 0),
            payload: crate::sm::gbk_encode("hi"),
        }));
        let ev = out_rx.recv().await.expect("chat event");
        let EngineEvent::Chat(d) = &ev else {
            panic!("expected Chat event, got {ev:?}");
        };
        assert_eq!(d.text, "hi");
        assert_eq!(d.from, a);
        assert!(d.recipients.contains(&a) && d.recipients.contains(&b));

        // 两个绑定会话均挂真实测试路由，校验 SM_SAY 实际扇出到每个接收者。
        let hub = BackendHub::default();
        let (tx_a, mut rx_a) = tokio::sync::mpsc::unbounded_channel::<Vec<u8>>();
        let (tx_b, mut rx_b) = tokio::sync::mpsc::unbounded_channel::<Vec<u8>>();
        hub.register_route_for_test(7, 0, tx_a);
        hub.register_route_for_test(8, 0, tx_b);
        bridge.on_engine_event(&hub, &ev);
        for rx in [&mut rx_a, &mut rx_b] {
            let frame = rx
                .try_recv()
                .expect("recipient session should receive SM_SAY");
            assert_eq!(&frame[8..10], &0u16.to_le_bytes());
            let down = openm2_proto::MessageHeader::from_bytes(&frame[20..36]).unwrap();
            assert_eq!(down.ident, crate::sm::SM_SAY);
            assert_eq!(down.ident, 0x28);
            assert_eq!(down.recog, 0);
            assert_eq!(down.w_a, (crate::sm::DEFAULT_CHAT_COLOR as u16) << 8);
            assert_eq!(down.w_b, 0);
            assert_eq!(down.w_c, 1);
            assert_eq!(&frame[36..], crate::sm::gbk_encode("hi").as_slice());
        }

        // 无路由时扇出不 panic（空 BackendHub）。
        let empty_hub = BackendHub::default();
        bridge.on_engine_event(&empty_hub, &ev);
        drop(bridge);
    }

    #[tokio::test]
    async fn moved_event_sends_sm_move_to_mover_session() {
        let mut maps = crate::map::MapSet::default();
        maps.insert(
            crate::map::Map::parse("0", "OPENM2MAP 8 8\n........\n........\n........\n........\n........\n........\n........\n........\n")
                .unwrap(),
        );
        let mut engine = crate::engine::Engine::new(maps);
        let a = engine.alloc_entity();
        engine.handle(EngineMsg::Enter {
            id: a,
            map: "0".into(),
            at: openm2_core::MapPoint::new(1, 1),
        });
        let (handle, mut out_rx, _task) = crate::engine::spawn(engine, 16, 16);
        let bridge = CmSessionBridge::new(handle);
        bridge.bind(7, a);
        // 走一步产生 Moved 事件。
        assert!(bridge.on_message(&SessionMessageFrame {
            session_handle: 7,
            session_slot: 1,
            gate_slot: 0,
            header: hdr(CM_WALK, 120, 2, 88),
            payload: Vec::new(),
        }));
        let ev = out_rx.recv().await.expect("moved event");
        assert!(matches!(ev, EngineEvent::Moved { .. }), "got {ev:?}");
        // 无路由时回执不 panic（BackendHub 为空）。
        let hub = BackendHub::default();
        bridge.on_engine_event(&hub, &ev);
        drop(bridge);
    }

    #[tokio::test]
    async fn moved_event_fans_out_sm_move_to_watcher_session() {
        use openm2_proto::MessageHeader as DownHeader;
        use tokio::sync::mpsc;

        let mut maps = crate::map::MapSet::default();
        maps.insert(
            crate::map::Map::parse("0", "OPENM2MAP 8 8\n........\n........\n........\n........\n........\n........\n........\n........\n")
                .unwrap(),
        );
        let mut engine = crate::engine::Engine::new(maps);
        let a = engine.alloc_entity();
        let b = engine.alloc_entity();
        engine.handle(EngineMsg::Enter {
            id: a,
            map: "0".into(),
            at: openm2_core::MapPoint::new(1, 1),
        });
        engine.handle(EngineMsg::Enter {
            id: b,
            map: "0".into(),
            at: openm2_core::MapPoint::new(2, 1),
        });
        let (handle, mut out_rx, _task) = crate::engine::spawn(engine, 16, 16);
        let bridge = CmSessionBridge::new(handle);
        bridge.bind(7, a);
        bridge.bind(8, b);
        // 建立相互视野（watcher a / target b）。
        let hub = BackendHub::default();
        bridge.on_engine_event(
            &hub,
            &EngineEvent::Aoi(crate::aoi::AoiEvent::Appear {
                watcher: a,
                target: b,
            }),
        );
        assert_eq!(bridge.watchers_of(b), vec![a]);

        // watcher 会话 8 挂一条测试路由，接收下行帧。
        let (tx, mut rx) = mpsc::unbounded_channel::<Vec<u8>>();
        hub.register_route_for_test(8, 0, tx);

        // b 走一步，a 作为 watcher 应收到 recog=b 的 SM_MOVE。
        bridge.on_engine_event(
            &hub,
            &EngineEvent::Moved {
                id: b,
                from: openm2_core::MapPoint::new(2, 1),
                to: openm2_core::MapPoint::new(3, 1),
                dir: openm2_core::Direction::Right,
            },
        );
        let frame = rx.recv().await.expect("watcher down frame");
        // 外层：word1=gate_slot(0)，正文 = 16B MessageHeader（外层头 20 字节）。
        assert_eq!(&frame[8..10], &0u16.to_le_bytes());
        let down = DownHeader::from_bytes(&frame[20..36]).expect("inner header");
        assert_eq!(down.ident, crate::sm::SM_MOVE);
        assert_eq!(down.recog, b.0 as i32);
        // 引擎也可能推送其他事件，清空队列避免悬挂。
        while out_rx.try_recv().is_ok() {}
        drop(bridge);
    }

    #[tokio::test]
    async fn speed_send_back_event_is_no_panic_without_routes() {
        // 无路由时 SM_RECALL 回执不 panic；绑定路由后校验实际下发 SM_RECALL 头字段。
        let (_handle, _out_rx, _task) = crate::engine::spawn(
            crate::engine::Engine::new(crate::map::MapSet::default()),
            8,
            8,
        );
        let bridge = CmSessionBridge::new(_handle);
        let ev = EngineEvent::SpeedSendBack {
            id: EntityId(21),
            at: openm2_core::MapPoint::new(3, 4),
        };
        let hub = BackendHub::default();
        bridge.on_engine_event(&hub, &ev);
        assert_eq!(bridge.session_for_entity(EntityId(21)), None);

        bridge.bind(21, EntityId(21));
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<Vec<u8>>();
        hub.register_route_for_test(21, 0, tx);
        bridge.on_engine_event(&hub, &ev);
        let frame = rx
            .try_recv()
            .expect("bound session should receive SM_RECALL");
        let down = openm2_proto::MessageHeader::from_bytes(&frame[20..36]).unwrap();
        assert_eq!(down.ident, crate::sm::SM_RECALL);
        assert_eq!(down.ident, 0x320);
        assert_eq!(down.recog, 21);
        assert_eq!((down.w_a, down.w_b, down.w_c), (0, 0, 0));
        drop(bridge);
    }

    #[tokio::test]
    async fn rejected_events_send_hint_without_routes() {
        // 拒绝原因经 SM_SAY 通道下发；无路由时不 panic，有绑定会话走 session_for_entity 分支。
        let mut maps = crate::map::MapSet::default();
        maps.insert(
            crate::map::Map::parse("0", "OPENM2MAP 8 8\n........\n........\n........\n........\n........\n........\n........\n........\n")
                .unwrap(),
        );
        let mut engine = crate::engine::Engine::new(maps);
        let entity = engine.alloc_entity();
        engine.handle(EngineMsg::Enter {
            id: entity,
            map: "0".into(),
            at: openm2_core::MapPoint::new(1, 1),
        });
        let (handle, _out_rx, _task) = crate::engine::spawn(engine, 8, 8);
        let bridge = CmSessionBridge::new(handle);
        bridge.bind(11, entity);
        let hub = BackendHub::default();
        bridge.on_engine_event(
            &hub,
            &EngineEvent::MoveRejected {
                id: entity,
                reason: "blocked",
            },
        );
        bridge.on_engine_event(
            &hub,
            &EngineEvent::ChatRejected {
                id: entity,
                reason: "muted",
            },
        );
        bridge.on_engine_event(
            &hub,
            &EngineEvent::MoveRejected {
                id: EntityId(999),
                reason: "not-in-world",
            },
        );

        // 挂上真实路由后逐条校验下发内容，且未绑定实体不发送。
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<Vec<u8>>();
        hub.register_route_for_test(11, 0, tx);
        bridge.on_engine_event(
            &hub,
            &EngineEvent::MoveRejected {
                id: entity,
                reason: "blocked",
            },
        );
        bridge.on_engine_event(
            &hub,
            &EngineEvent::ChatRejected {
                id: entity,
                reason: "muted",
            },
        );
        bridge.on_engine_event(
            &hub,
            &EngineEvent::MoveRejected {
                id: EntityId(999),
                reason: "not-in-world",
            },
        );
        for reason in ["blocked", "muted"] {
            let frame = rx.try_recv().expect("rejected hint frame");
            let down = openm2_proto::MessageHeader::from_bytes(&frame[20..36]).unwrap();
            assert_eq!(down.ident, crate::sm::SM_SYSMSG);
            assert_eq!(down.ident, 0x64);
            let (fg, bg) = crate::sm::DEFAULT_SYSMSG_COLORS[0];
            assert_eq!(down.w_a, fg as u16 | ((bg as u16) << 8));
            assert_eq!(down.w_b, 0);
            assert_eq!(down.w_c, 1);
            assert_eq!(&frame[36..], crate::sm::gbk_encode(reason).as_slice());
        }
        assert!(
            rx.try_recv().is_err(),
            "unbound entity must not emit hint frames"
        );
        drop(bridge);
    }

    #[tokio::test]
    async fn session_bridge_routes_only_bound_sessions_and_leaves_on_disconnect() {
        let mut maps = crate::map::MapSet::default();
        maps.insert(
            crate::map::Map::parse("0", "OPENM2MAP 8 8\n........\n........\n........\n........\n........\n........\n........\n........\n")
                .unwrap(),
        );
        let mut engine = crate::engine::Engine::new(maps);
        let entity = engine.alloc_entity();
        engine.handle(EngineMsg::Enter {
            id: entity,
            map: "0".into(),
            at: openm2_core::MapPoint::new(1, 1),
        });
        let (handle, mut out_rx, _task) = crate::engine::spawn(engine, 16, 16);
        let bridge = CmSessionBridge::new(handle);
        let sm = |ident: u16| SessionMessageFrame {
            session_handle: 42,
            session_slot: 1,
            gate_slot: 0,
            header: hdr(ident, 2, 2, 2),
            payload: Vec::new(),
        };
        assert!(!bridge.on_message(&sm(CM_WALK)));
        bridge.bind(42, entity);
        assert!(bridge.on_message(&sm(CM_WALK)));
        let ev = out_rx.recv().await;
        assert!(ev.is_some());
        bridge.on_disconnect(&[42]);
        assert_eq!(bridge.bound_entity(42), None);
        assert!(!bridge.on_message(&sm(CM_WALK)));
        drop(bridge);
    }

    #[tokio::test]
    async fn left_and_kicked_clear_stale_watchers() {
        let (handle, _out_rx, _task) = crate::engine::spawn(
            crate::engine::Engine::new(crate::map::MapSet::default()),
            8,
            8,
        );
        let bridge = CmSessionBridge::new(handle);
        let hub = BackendHub::default();
        let a = EntityId(31);
        let b = EntityId(32);
        let appear =
            |watcher, target| EngineEvent::Aoi(crate::aoi::AoiEvent::Appear { watcher, target });

        bridge.on_engine_event(&hub, &appear(a, b));
        bridge.on_engine_event(&hub, &appear(b, a));
        assert_eq!(bridge.watchers_of(b), vec![a]);
        assert_eq!(bridge.watchers_of(a), vec![b]);

        // Left：同时清掉它作为 target 的条目与它作为 watcher 的残留。
        bridge.on_engine_event(&hub, &EngineEvent::Left { id: a });
        assert!(bridge.watchers_of(a).is_empty());
        assert!(bridge.watchers_of(b).is_empty());

        // Kicked：同样清理残留，避免后续移动扇出发给已离场实体。
        bridge.on_engine_event(&hub, &appear(a, b));
        assert_eq!(bridge.watchers_of(b), vec![a]);
        bridge.on_engine_event(
            &hub,
            &EngineEvent::Kicked {
                id: a,
                reason: "over-speed",
            },
        );
        assert!(bridge.watchers_of(b).is_empty());
    }
}
