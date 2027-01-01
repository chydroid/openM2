//! M2 → 客户端 `SM_` 下行编码（据证实现，不臆造 ident）。
//!
//! 证据（`M2Server_unpacked.exe` VA）：
//! - `MakeMsg`（`0x71d260`）逐字确证 16 字节头布局与 `openm2_proto::MessageHeader`
//!   一致：`[+0]=recog(QWORD 低32)`、`[+8]=ident(dx)`、`[+0xa]=w_a(r9w)`、
//!   `[+0xc]=w_b(栈+0x28)`、`[+0xe]=w_c(栈+0x30)`。
//! - 下行入队 `0xd62cb0`：`r8w → rec+0`（ident）、`r9 → rec+0x8`、栈5 → `rec+0x10`、
//!   栈6 → `rec+0x18`（与 `cm.rs` 上行槽位映射同构）。
//! - 聊天下行 `SM_SAY`（`ProcessSayMsg 0xbb4f20` → `0xbd8c22`）：`d64550` 内部 ident
//!   `0x4e63`、`r8=0`、`r9=颜色字节`、栈1=全局默认色（`[+0x8f5a]`）、正文 GBK；经
//!   TMethod handler `0xc539b0`（注册槽 `obj+0xd2898`，注册点 `0xbbca02..0xbbca18`）
//!   重映射出线为**线上 `0x28`**（见 `say_frame` 证据）。
//! - 客户端链路文本一律 GBK（`0x4e63..0x4e6c` 为放行区间起点，见 `m2.md` §`0xbab520`）。

use openm2_proto::MessageHeader;

/// `SM_SAY`（线上 `0x28`）：聊天下行（`ProcessSayMsg` 广播）。
///
/// 注意：原版 `d64550` 入队侧用的是内部 ident `0x4e63`，经 handler `0xc539b0`
/// 重映射出线为 `0x28`（`m2.md` §10）；本常量为线上 ident。
pub const SM_SAY: u16 = 0x28;

/// `SM_MOVE`（`0x6e` = 110）：移动下行（走/跑/攻击处理器共用发送器 `0xc92180`）。
pub const SM_MOVE: u16 = 0x6e;

/// `SM_RECALL` 线协议 ident（`0x320` = 800）：拉回/召回下行。
///
/// 生产者以内部 ident `0x4ea1` 调 `d64550`（`MoveToHome`/`MoveRandomToHome`/
/// `RecallHuman 0xbed470`），经 TMethod 注册表 handler `0xc5a610`（注册槽
/// `obj+0x84278+(0x4ea1-1)*0x10 = obj+0xd2c78`，注册点 `0xbbd48b..0xbbd4a1`）
/// 重映射出线：`cmp WORD[rec],0x4ea1` 命中时 `mov ax,0x320`（`0xc5a629`），
/// 未命中走 `0x326`（`0xc5a65e`）；字段 `recog=[rec+0x28]`、`w_a=w_b=w_c=0`
/// （`0xc5a62d..0xc5a644`）。客户端语义名为 SM_RECALL 对应线上 `0x320`。
pub const SM_RECALL: u16 = 0x320;

/// 内部 ident `0x4ea1`（`d64550` 生产者侧）；经 handler `0xc5a610` 重映射为线上
/// [`SM_RECALL`]（`0x320`）。未命中分支出线 `0x326`。
pub const SM_RECALL_INTERNAL: u16 = 0x4ea1;

/// `SM_HEAR_COLOR`（线上 `0x589`）：听聊天颜色变更下行
/// （`RefHearMsgColor 0xbab280` 经 `0xd64550` 发送，内部 ident `0x4ed4`）。
pub const SM_HEAR_COLOR: u16 = 0x589;

/// 内部 ident `0x4ed4`（`d64550` 生产者侧）；经 handler `0xc5c740` 重映射为线上
/// [`SM_HEAR_COLOR`]（`0x589`）。
pub const SM_HEAR_COLOR_INTERNAL: u16 = 0x4ed4;

/// `SM_SYSMSG`（线上 `0x64`）：系统提示下行（`SysMsg` 家族经 `0xd62cb0` 直接入队，
/// 内部 ident `0x4e66`）。
pub const SM_SYSMSG: u16 = 0x64;

/// `SM_ADD_MAGIC`（`0xd2` = 210）：学习魔法下行（`SendAddMagic 0xbdde20`）。
pub const SM_ADD_MAGIC: u16 = 0xd2;

/// `SM_DEL_MAGIC`（`0xd4` = 212）：删除魔法下行（`SendDelMagic 0xbddf30`）。
pub const SM_DEL_MAGIC: u16 = 0xd4;

/// `SM_UPDATE_ITEM_DURA`（`0x2855` = 10325）：物品持久度下行
/// （`SendUpdateItemDura 0xbda370`）。
pub const SM_UPDATE_ITEM_DURA: u16 = 0x2855;

/// `SM_UPDATE_ITEM_DURA_MAX`（`0x2856` = 10326）：物品持久度上限下行
/// （`SendUpdateItemDuraMax 0xbda400`）。
pub const SM_UPDATE_ITEM_DURA_MAX: u16 = 0x2856;

/// `SM_UPDATE_ITEM`（`0xcb` = 203）：物品更新下行（`SendUpdateItem 0xbda0f0`）。
pub const SM_UPDATE_ITEM: u16 = 0xcb;

/// `SM_UPDATE_ITEM_NAME`（`0x2853` = 10323）：物品名称下行
/// （`SendUpdateItemName 0xbda1d0`）。
pub const SM_UPDATE_ITEM_NAME: u16 = 0x2853;

/// `SM_UPDATE_ITEM_PROPERTY_TEXT`（`0x2862` = 10338）：物品属性文本下行
/// （`SendUpdateItemPropertyText 0xbdaa30`）。
pub const SM_UPDATE_ITEM_PROPERTY_TEXT: u16 = 0x2862;

/// `SM_MISSION_NPC`（`0x52c` = 1324）：任务 NPC 列表下行
/// （`SendMissionNPC 0xbcd0f0`）。
pub const SM_MISSION_NPC: u16 = 0x52c;

/// `SM_UNBIND_LIST`（`0x548` = 1352）：解绑列表下行（`SendUnbindList 0xbceed0`）。
pub const SM_UNBIND_LIST: u16 = 0x548;

/// `SM_USE_ICONS`（`0x56d` = 1389）：图标列表下行（`SendUseIcons 0xbd01a0`）。
pub const SM_USE_ICONS: u16 = 0x56d;

/// `SM_USE_EFFECTS`（`0x56f` = 1391）：特效列表下行（`SendUseEffects 0xbd0380`）。
pub const SM_USE_EFFECTS: u16 = 0x56f;

/// `SM_CLIENT_BLACK_MODULES`（`0x5b0` = 1456）：客户端黑名单模块下行
/// （`SendClientBlackModules 0xbcf730`）。
pub const SM_CLIENT_BLACK_MODULES: u16 = 0x5b0;

/// `SM_BOX_ITEMS`（`0x535` = 1333）：箱子物品列表下行（`GetBoxItems 0xbcc460`）。
pub const SM_BOX_ITEMS: u16 = 0x535;

/// `SM_GAME_PET_LIST`（`0x2807` = 10247）：宠物列表下行（`SendGamePetList 0xc8f340`）。
pub const SM_GAME_PET_LIST: u16 = 0x2807;

/// `SM_ADD_GAME_PET`（`0x2808` = 10248）：新增宠物下行（`SendAddGamePet 0xc8f5b0`）。
pub const SM_ADD_GAME_PET: u16 = 0x2808;

/// `SM_ADD_PET_ITEM`（`0x280e` = 10254）：新增宠物物品下行
/// （`SendAddPetItem 0xc900b0`）。
pub const SM_ADD_PET_ITEM: u16 = 0x280e;

/// `SM_UPDATE_FENG_HAO`（`0x22eb` = 8939）：封号更新下行
/// （`SendUpdateFengHao 0xc8eab0`）。
pub const SM_UPDATE_FENG_HAO: u16 = 0x22eb;

/// `SM_UPDATE_CUSTOM_ITEM_STATUS`（`0x298a` = 10634）：自定义物品状态下行
/// （`SendUpdateCustomItemStatus 0xc8ecc0`）。
pub const SM_UPDATE_CUSTOM_ITEM_STATUS: u16 = 0x298a;

/// `SM_INPUT_BOX_FILTER_LIST`（`0x297e` = 10622）：输入框过滤列表下行
/// （`SendInputBoxFilterList 0xbcef90`）。
pub const SM_INPUT_BOX_FILTER_LIST: u16 = 0x297e;

/// `SM_JEWELRY_BOX`（`0x22c9` = 8905）：首饰盒下行（`SendJewelryBox 0xc8da30`）。
pub const SM_JEWELRY_BOX: u16 = 0x22c9;

/// `SM_UPDATE_GOD_BLESS`（`0x22e4` = 8932）：神赐更新下行
/// （`SendUpdateGodBless 0xc8ddc0`）。
pub const SM_UPDATE_GOD_BLESS: u16 = 0x22e4;

/// `SM_OPEN_GOD_BLESS_ITEM`（`0x22e5` = 8933）：打开神赐物品下行
/// （`SendOpenGodBlessItem 0xc8e230`）。
pub const SM_OPEN_GOD_BLESS_ITEM: u16 = 0x22e5;

/// `SM_ADD_FENG_HAO_ITEM`（`0x22ec` = 8940）：新增封号物品下行
/// （`SendAddFengHaoItem 0xc8e470`）。
pub const SM_ADD_FENG_HAO_ITEM: u16 = 0x22ec;

/// `SM_DEL_FENG_HAO_ITEM`（`0x22ee` = 8942）：删除封号物品下行
/// （`SendDelFengHaoItem 0xc8e540`）。
pub const SM_DEL_FENG_HAO_ITEM: u16 = 0x22ee;

/// `SM_UPDATE_PET_ITEM`（`0x280d` = 10253）：宠物物品更新下行
/// （`SendUpdatePetItem 0xc90000`）。
pub const SM_UPDATE_PET_ITEM: u16 = 0x280d;

/// `SM_UPDATE_PET_ABILITY_EX`（`0x280a` = 10250）：宠物能力扩展更新下行
/// （`SendUpdatePetAbilityEx 0xc90310`）。
pub const SM_UPDATE_PET_ABILITY_EX: u16 = 0x280a;

/// `SM_EFFECT_IMAGE_LIST`（`0x277e` = 10110）：特效图片列表下行
/// （`SendEffectImageList 0xbcce20`）。
pub const SM_EFFECT_IMAGE_LIST: u16 = 0x277e;

/// `SM_CLIENT_MODULES`（`0x2778` = 10104）：客户端模块列表下行
/// （`SendClientModules 0xbcd1e0`）。
pub const SM_CLIENT_MODULES: u16 = 0x2778;

/// `SM_CUSTOM_MONSTER_CONFIG`（`0x2779` = 10105）：自定义怪物配置下行
/// （`SendCustomMonsterConfig 0xbcdd80`）。
pub const SM_CUSTOM_MONSTER_CONFIG: u16 = 0x2779;

/// `SM_CUSTOM_MAGIC_CONFIG`（`0x2780` = 10112）：自定义魔法配置下行
/// （`SendCustomMagicConfig 0xbce0a0`）。
pub const SM_CUSTOM_MAGIC_CONFIG: u16 = 0x2780;

/// `SM_CUSTOM_NPC_CONFIG`（`0x2783` = 10115）：自定义 NPC 配置下行
/// （`SendCustomNpcConfig 0xbce3c0`）。
pub const SM_CUSTOM_NPC_CONFIG: u16 = 0x2783;

/// `SM_CLIENT_ITEM_EFFECT_LIST`（`0x2785` = 10117）：客户端物品特效列表下行
/// （`SendClientItemEffectList 0xbce6e0`）。
pub const SM_CLIENT_ITEM_EFFECT_LIST: u16 = 0x2785;

/// `SM_PILLAR_OF_LIGHT_EFFECT_LIST`（`0x2310` = 8976）：光柱特效列表下行
/// （`SendPillarOfLightEffectList 0xbce9f0`）。
pub const SM_PILLAR_OF_LIGHT_EFFECT_LIST: u16 = 0x2310;

/// `SM_HINT_BG_EFFECT_LIST`（`0x3035` = 12341）：提示背景特效列表下行
/// （`SendHintBGEffectList 0xbceb90`）。
pub const SM_HINT_BG_EFFECT_LIST: u16 = 0x3035;

/// `SM_ENABLED_AUCTION_ITEM_LIST`（`0x230f` = 8975）：启用拍卖物品列表下行
/// （`SendEnabledAuctionItemList 0xbced30`）。
pub const SM_ENABLED_AUCTION_ITEM_LIST: u16 = 0x230f;

/// `SM_GAME_PET_BAG_ITEM_LIST`（`0x2810` = 10256）：宠物背包物品列表下行
/// （`SendGamePetBagItemList 0xc8fe30`）。
pub const SM_GAME_PET_BAG_ITEM_LIST: u16 = 0x2810;

/// `SM_GROUP_MEMBERS`（`0x29b` = 667）：组队成员列表下行
/// （`SendGroupMembers 0xbd5d20`）。
pub const SM_GROUP_MEMBERS: u16 = 0x29b;

/// `SM_EFFECT_IMAGE_LIST_2`（`0x549` = 1353）：特效图片列表下行第二变体
/// （`SendEffectImageList 0xbcce20` @0xbccf2e）。
pub const SM_EFFECT_IMAGE_LIST_2: u16 = 0x549;

/// `SM_CLIENT_MODULES_2`（`0x5af` = 1455）：客户端模块列表下行第二变体
/// （`SendClientModules 0xbcd1e0` @0xbcd348）。
pub const SM_CLIENT_MODULES_2: u16 = 0x5af;

/// `SM_CUSTOM_MONSTER_CONFIG_2`（`0x22f1` = 8945）：自定义怪物配置下行第二变体
/// （`SendCustomMonsterConfig 0xbcdd80` @0xbcdea0）。
pub const SM_CUSTOM_MONSTER_CONFIG_2: u16 = 0x22f1;

/// `SM_CUSTOM_MAGIC_CONFIG_2`（`0x230a` = 8970）：自定义魔法配置下行第二变体
/// （`SendCustomMagicConfig 0xbce0a0` @0xbce1c0）。
pub const SM_CUSTOM_MAGIC_CONFIG_2: u16 = 0x230a;

/// `SM_CUSTOM_NPC_CONFIG_2`（`0x230c` = 8972）：自定义 NPC 配置下行第二变体
/// （`SendCustomNpcConfig 0xbce3c0` @0xbce4e0）。
pub const SM_CUSTOM_NPC_CONFIG_2: u16 = 0x230c;

/// `SM_CLIENT_ITEM_EFFECT_LIST_2`（`0x230e` = 8974）：客户端物品特效列表下行第二变体
/// （`SendClientItemEffectList 0xbce6e0` @0xbce800）。
pub const SM_CLIENT_ITEM_EFFECT_LIST_2: u16 = 0x230e;

/// `SM_UPDATE_GOD_BLESS_2`（`0x22e3` = 8931）：神赐更新下行第二变体
/// （`SendUpdateGodBless 0xc8ddc0` @0xc8dfaa）。
pub const SM_UPDATE_GOD_BLESS_2: u16 = 0x22e3;

/// `SM_DEL_FENG_HAO_ITEM_2`（`0x22ed` = 8941）：删除封号物品下行第二变体
/// （`SendDelFengHaoItem 0xc8e540` @0xc8e8f3）。
pub const SM_DEL_FENG_HAO_ITEM_2: u16 = 0x22ed;

/// `SM_UPDATE_CUSTOM_ITEMS_2`（`0x298c` = 10636）：自定义物品更新下行第二变体
/// （`SendUpdateCustomItems 0xc8ef20` @0xc8f24b）。
pub const SM_UPDATE_CUSTOM_ITEMS_2: u16 = 0x298c;

/// UTF-8 → GBK 字节（链路正文编码；不可映射字符丢弃，与原版宽松行为一致）。
pub fn gbk_encode(text: &str) -> Vec<u8> {
    let (bytes, _, _) = encoding_rs::GBK.encode(text);
    bytes.into_owned()
}

/// GBK 字节 → UTF-8（`replacement` 容错解码）。
pub fn gbk_decode(bytes: &[u8]) -> String {
    let (text, _, _) = encoding_rs::GBK.decode(bytes);
    text.into_owned()
}

/// 全局默认聊天色：全内存 dump 解引用 `[0x169d5a8]`（指针 `0x1629ee8`）读
/// `[ptr+0x8f5a]` = `255`（`0xbd8c3d` 的 `movzx rax, BYTE PTR [rax+0x8f5a]`）。
pub const DEFAULT_CHAT_COLOR: u8 = 255;

/// `SysMsg` 四类默认颜色对（前景色, 背景色）：全内存 dump 解引用 `[0x169d5a8]`
/// 后按 [`SYSMSG_COLOR_PAIRS`] 偏移读取（`+0x8f65/+0x8f66`、`+0x8f67/+0x8f68`、
/// `+0x8f6f/+0x8f70`、`+0x8f69/+0x8f6a`）。
pub const DEFAULT_SYSMSG_COLORS: [(u8, u8); 4] =
    [(0xdb, 0xff), (0xff, 0xfc), (0xfc, 0xff), (0xff, 0x38)];

/// 构造 `SM_SAY`（线上 `0x28`）下行消息头 + GBK 正文。
///
/// 证据（`m2.md` §8/§10）：`ProcessSayMsg 0xbd8c22..0xbd8c64` 调
/// `d64550(rcx=接收者, edx=0x4e63, r8=0, r9=颜色字节, 栈1=全局默认色
/// `BYTE[[0x169d5a8]+0x8f5a]`, 栈2=0, 栈3=GBK 正文, 栈4=0)`；记录 `+0x28=接收者`。
/// 经 TMethod handler `0xc539b0`（注册槽 `obj+0x84278+(0x4e63-1)*0x10 = obj+0xd2898`，
/// 注册点 `0xbbca02..0xbbca18`）逐字 `0xc539c3..0xc53a27`：
/// - `MakeMsg(dx=0x28, r8=[rec+0x28]→recog, r9=BYTE[rec+0x10]|BYTE[rec+0x18]<<8→w_a,
///   [rsp+0x20]=0→w_b, [rsp+0x28]=1→w_c)`，正文指针 `[rec+0x40]` 入队；
///   即线上 `w_a = 颜色 | 默认色<<8`、`w_b=0`、`w_c=1`。
pub fn say_frame(recog: i32, color: u8, default_color: u8, text: &str) -> (MessageHeader, Vec<u8>) {
    let header = MessageHeader {
        recog,
        param: 0,
        ident: SM_SAY,
        w_a: u16::from(color) | (u16::from(default_color) << 8),
        w_b: 0,
        w_c: 1,
    };
    (header, gbk_encode(text))
}

/// 构造 `SM_MOVE`（`0x6e`）移动下行消息头，无正文。
///
/// 证据（`0xc92180`）：`MakeMsg(dx=0x6e, r8=[obj+0x34]→recog, r9=0→w_a,
/// [rsp+0x20]=1→w_b, [rsp+0x28]=[obj+0x3c]→w_c 为方向字节)`。
pub fn move_frame(recog: i32, dir: u8) -> (MessageHeader, Vec<u8>) {
    let header = MessageHeader {
        recog,
        param: 0,
        ident: SM_MOVE,
        w_a: 0,
        w_b: 1,
        w_c: u16::from(dir),
    };
    (header, Vec::new())
}

/// 构造 `SM_RECALL`（线上 `0x320`）拉回下行消息头，无正文。
///
/// 证据（`RecallHuman 0xbed470` @0xbed528）：`d64550(rcx=对象, edx=0x4ea1,
/// r8..r9=0, 栈参数全零)`；经 handler `0xc5a610` 重映射出线 `0x320`
/// （`m2.md` §10），recog 由调用方给（对应 `[rec+0x28]`）。
pub fn recall_frame(recog: i32) -> (MessageHeader, Vec<u8>) {
    let header = MessageHeader {
        recog,
        param: 0,
        ident: SM_RECALL,
        w_a: 0,
        w_b: 0,
        w_c: 0,
    };
    (header, Vec::new())
}

/// 构造 `SM_HEAR_COLOR`（`0x4ed4`）颜色变更下行消息头，无正文。
///
/// 证据（`RefHearMsgColor 0xbab280..0xbab2be`）：`d64550(rcx=对象, edx=0x4ed4,
/// r8=[obj+0x831aa] 颜色字节, r9=对象, 栈参数全零)`。
/// 入队侧已逐字闭合（`m2.md` §10）：`d64550` 通用分支把 `r8` 放 `d62cb0` 的 `r9`
/// （记录 `+0x8`）、`r9` 放记录 `+0x10`，故记录为 `+0x0=0x4ed4`、`+0x8=颜色`、
/// `+0x10=对象指针`、`+0x18/+0x20=0`、`+0x40=0`。
/// 入队侧另有第二生产点 `0xbe5e29`（`mov r8d,0x4ed4`，带
/// `[obj+0x831aa]==0xff` 跳过守卫，直接调 `d62cb0`），实参一致，二次印证记录布局。
/// 记录→16 字节头已逐字闭合（`m2.md` §10，TMethod 分派表链路）：
/// - 注册表 `obj+0x84278`，槽位 `(ident-1)*0x10`，共 `0x7530` 项
///   （构造器 `0xbb89bd..0xbb89cd`）；`0x4ed4` 槽位 `obj+0xd2fa8`，
///   注册点 `0xbbda52..0xbbda68` 写入 `[槽]=0xc5c740`、`[槽+8]=管理器对象`。
/// - 动态分派器 `0xbab390..0xbab48a`：校验 `0 < WORD[rec+0x0] <= 0x7530`，
///   取槽 `[rcx+0xd0]+ident*16+0x84268`，`rcx=[槽+8]`、`rdx=记录`、`r8=附加参`，
///   `call [槽]`（`0xbab422..0xbab431`）。
/// - 处理器 `0xc5c740..0xc5c773`：`mov ax,0x589`、`r8=[rdx+0x10]`（recog）、
///   `movzx r9,WORD[rdx+0x8]`（w_a）、`[rsp+0x20]/[rsp+0x28]=0`、`[rsp+0x30]=0`
///   → `call 0xbaacb0`（客户端下行直发器）。
///
/// 即内部 `0x4ed4` 出线为**线上 `0x589`**，字段 `recog=[rec+0x10]`、
/// `w_a=WORD[rec+0x8]`（颜色）、`w_b=w_c=0`、无正文。
///
/// 记录进入分派的入口 `0xbab570..0xbab7a9` 逐字段读 `rec+0x0/+0x8/+0x10/+0x18/
/// +0x20/+0x28/+0x38/+0x40`（与 `d62cb0` 80B 记录布局一致），先过放行检查
/// `0xbab520`，再走 `0xbab390`；未命中处理器时回退 `0xd23540`。
///
/// 唯一保留项：`d62cb0` 记录 → `0xbab570` 的传递链基于布局吻合 + 表几何吻合推断
/// （`0xbab570` 经函数指针表进入、无静态调用点），故本函数仍**不接线**，
/// 待线上 `0x589` 客户端语义实机抓包对照后决定。
pub fn hear_color_frame(recog: i32, color: u8) -> (MessageHeader, Vec<u8>) {
    let header = MessageHeader {
        recog,
        param: 0,
        ident: SM_HEAR_COLOR,
        w_a: u16::from(color),
        w_b: 0,
        w_c: 0,
    };
    (header, Vec::new())
}

/// `0x4e86`（内部 ident）的下行编码：出线为**线上 `0x17`（23）**，正文 20 字节。
///
/// 证据（`m2.md` §10）：`0x4e86` 是 `d64550` 调用点中最高频的 ident（46 处），
/// 注册槽 `obj+0x84278+(0x4e86-1)*0x10 = obj+0xd2ac8`，注册点 `0xbbd15b..0xbbd175`
/// 写入 `[槽]=0xc59140`、`[槽+8]=管理器对象`；处理器 `0xc59140..0xc59239` 逐字：
/// - 守卫 `[rec+0x20]==0` 时跳过（记录无附加对象指针则不发，`0xc59163..0xc59168`）；
/// - `MakeMsg(rcx=&hdr, dx=0x17, r8=[rec+0x28], r9=WORD[rec+0x10],
///   [rsp+0x20]=WORD[rec+0x18], [rsp+0x28]=BYTE[obj+0x3c])`（`0xc591a0..0xc591d9`）；
/// - 正文 0x14=20 字节由 `0x71d330` 打包：`[obj+0x34] DWORD`、`[obj+0x38] DWORD`、
///   `[rec+0x8] DWORD`、对象指针 `QWORD`（`0xc591f5..0xc59200`）；头 `movs` 拷入
///   `[obj+0x908]`（`0xc591de..0xc591f1`），经 `VMT+0x2b8` 入队（`0xc5921e`）。
///
/// 故本函数据证复刻该 16 字节头 + 20 字节正文布局；客户端对 `0x17` 的 UI 语义
/// 未命名，**不接线**，待实机抓包对照后决定。
pub fn ident_0x4e86_frame(
    recog: i32,
    w_a: u16,
    w_b: u16,
    w_c: u16,
    body20: [u8; 20],
) -> (MessageHeader, Vec<u8>) {
    let header = MessageHeader {
        recog,
        param: 0,
        ident: 0x17,
        w_a,
        w_b,
        w_c,
    };
    (header, body20.to_vec())
}

/// `0x4e63`（内部 ident）的下行编码：出线为**线上 `0x28`（40）**。
///
/// 证据（`m2.md` §10）：注册槽 `obj+0xd2898` → handler `0xc539b0`
/// （注册点 `0xbbca02..0xbbca18`）；处理器逐字 `0xc539c3..0xc53a27`：
/// `MakeMsg(dx=0x28, r8=[rec+0x28]→recog,
/// r9=BYTE[rec+0x10] | BYTE[rec+0x18]<<8→w_a, [rsp+0x20]=0→w_b,
/// [rsp+0x28]=1→w_c)`，正文指针 `[rec+0x40]` 经 `VMT+0x2b8` 入队。
/// 客户端语义未命名，**不接线**。
pub fn ident_0x4e63_frame(recog: i32, w_a: u16, body: &[u8]) -> (MessageHeader, Vec<u8>) {
    let header = MessageHeader {
        recog,
        param: 0,
        ident: 0x28,
        w_a,
        w_b: 0,
        w_c: 1,
    };
    (header, body.to_vec())
}

/// `0x4e83`（内部 ident）的下行编码：出线为**线上 `0x14`（20）**，正文 20 字节。
///
/// 证据（`m2.md` §10）：注册槽 `obj+0xd2a98` → handler `0xc58e80`
/// （注册点 `0xbbd108..0xbbd11e`）；处理器逐字 `0xc58e9f..0xc58f00`：
/// `MakeMsg(dx=0x14, r8=[rec+0x28]→recog, r9=WORD[rec+0x10]→w_a,
/// [rsp+0x20]=WORD[rec+0x18]→w_b,
/// [rsp+0x28]=BYTE[rec+0x8] | BYTE[[rec+0x28]+0x6a0]<<8→w_c)`；
/// 正文 0x14=20B 由 VMT+0x80 返回值（4B）+ `[[rec+0x28]+0x198]`（4B）+
/// `[rec+0x20]`（4B）+ 计数前缀拼成（`0xc58f2b..0xc58f95`）。
/// 客户端语义未命名，**不接线**。
pub fn ident_0x4e83_frame(
    recog: i32,
    w_a: u16,
    w_b: u16,
    w_c: u16,
    body20: [u8; 20],
) -> (MessageHeader, Vec<u8>) {
    let header = MessageHeader {
        recog,
        param: 0,
        ident: 0x14,
        w_a,
        w_b,
        w_c,
    };
    (header, body20.to_vec())
}

/// `0x4f0a`（内部 ident）的下行编码：出线为**线上 `0x22dd`（8925）**。
///
/// 证据（`m2.md` §10）：注册槽 `obj+0xd3308` → handler `0xc57ca0`
/// （注册点 `0xbe053..0xbe069`）；处理器逐字 `0xc57cb3..0xc57cd8`：
/// `MakeMsg(dx=0x22dd, r8=[rec+0x28]→recog, r9=WORD[rec+0x8]→w_a,
/// [rsp+0x20]=WORD[rec+0x10]→w_b, [rsp+0x28]=WORD[rec+0x18]→w_c)`，
/// 正文指针 `[rec+0x40]` 直接经 `VMT+0x2b8` 入队（`0xc57cf6..0xc57cfd`）。
/// 客户端语义未命名，**不接线**。
pub fn ident_0x4f0a_frame(
    recog: i32,
    w_a: u16,
    w_b: u16,
    w_c: u16,
    body: &[u8],
) -> (MessageHeader, Vec<u8>) {
    let header = MessageHeader {
        recog,
        param: 0,
        ident: 0x22dd,
        w_a,
        w_b,
        w_c,
    };
    (header, body.to_vec())
}

/// `0x4eea`（内部 ident）的下行编码：出线为**线上 `0x5b1`（1457）**。
///
/// 证据（`m2.md` §10）：注册槽 `obj+0xd3108` → handler `0xc5d370`
/// （注册点 `0xbbdced`/`0xbbdcfc`）；处理器仅 12 条指令，逐字
/// `0xc5d374..0xc5d398`：`mov ax,0x5b1`、`r8=[rec+0x10]`（recog）、
/// `xor r9,r9`（w_a=0）、`[rsp+0x20]=0`（w_b=0）、`[rsp+0x28]=0`（w_c=0）、
/// `rdx=[rec+0x40]`（正文指针）→ `call 0xbaacb0`。
/// 客户端语义未命名，**不接线**。
pub fn ident_0x4eea_frame(recog: i32, body: &[u8]) -> (MessageHeader, Vec<u8>) {
    let header = MessageHeader {
        recog,
        param: 0,
        ident: 0x5b1,
        w_a: 0,
        w_b: 0,
        w_c: 0,
    };
    (header, body.to_vec())
}

/// `0x4eeb`（内部 ident）的下行编码：出线为**线上 `0x5e1`（1505）**。
///
/// 证据（`m2.md` §10）：注册槽 `obj+0xd3118` → handler `0xc5d3b0`
/// （注册点 `0xbbdd0a`/`0xbbdd19`）；处理器逐字 `0xc5d3b4..0xc5d3e6`：
/// `r8w=0x5e1`、`r9=[rec+0x28]`（recog）、`r10=WORD[rec+0x10]`（w_a）、
/// `[rsp+0x20]=DWORD[rec+0x10]>>16`（w_b）、`[rsp+0x28]=0`（w_c）、
/// `[rsp+0x30]=0`（无正文）→ `call 0xbaacb0`。
/// 客户端语义未命名，**不接线**。
pub fn ident_0x4eeb_frame(recog: i32, w_a: u16, w_b: u16) -> (MessageHeader, Vec<u8>) {
    let header = MessageHeader {
        recog,
        param: 0,
        ident: 0x5e1,
        w_a,
        w_b,
        w_c: 0,
    };
    (header, Vec::new())
}

/// `0x4e84`（内部 ident）的下行编码：出线为**线上 `0x15`（21）**。
///
/// 证据（`m2.md` §10）：注册槽 `obj+0xd2aa8` → handler `0xc59010`
/// （注册点 `0xbbd125`/`0xbbd134`）；处理器逐字 `0xc5901e..0xc5906a`：
/// `r9w=0x15`、`r8=[rec+0x28]`（recog）、`r9=WORD[rec+0x10]`（w_a）、
/// `[rsp+0x20]=WORD[rec+0x18]`（w_b）、
/// `[rsp+0x28]=BYTE[rec+0x8] | BYTE[[rec+0x28]+0x6a0]<<8`（w_c）→ `call 0x71d260`；
/// 入队 `VMT+0x2b8` 且 `r8=0`（无正文）。
/// 客户端语义未命名，**不接线**。
pub fn ident_0x4e84_frame(recog: i32, w_a: u16, w_b: u16, w_c: u16) -> (MessageHeader, Vec<u8>) {
    let header = MessageHeader {
        recog,
        param: 0,
        ident: 0x15,
        w_a,
        w_b,
        w_c,
    };
    (header, Vec::new())
}

/// `0x4e00..0x4fff` 区间单一 `0xbaacb0` / 直接 `MakeMsg` 型 TMethod handler 的
/// 已闭合「内部 ident → 线上 ident」重映射表（逐字证据见 `m2.md` §10）。
/// 客户端语义未命名者仅登记协议映射，不接线。
pub const TME_SHORT_WIRE_REMAP: &[(u16, u16)] = &[
    // 全表逐行机器核验（`.sinocode/verify_short_wires.py`：handler 函数体内
    // 所有发送点的 ident 装载一致且等于表标注值；注释为 handler VA）。
    // --- 0x4e00 段 ---
    (0x4e20, 0x11),
    (0x4e21, 0xa),
    (0x4e22, 0xb), // 0xc4fb50
    (0x4e24, 0xd), // 0xc4fc00
    (0x4e25, 0x5), // 0xc4fcb0
    (0x4e26, 0xe),
    (0x4e27, 0xf),    // 0xc4fdf0
    (0x4e28, 0x10),   // 0xc4fe60
    (0x4e29, 0x12),   // 0xc4fed0
    (0x4e2a, 0x13),   // 0xc4ff40
    (0x4e2b, 0x18),   // 0xc50050
    (0x4e2d, 0x8),    // 0xc50160
    (0x4e2e, 0x19),   // 0xc50270
    (0x4e2f, 0x1a),   // 0xc503f0
    (0x4e30, 0x2b),   // 0xc50460
    (0x4e31, 0x38),   // 0xc502e0
    (0x4e32, 0x45e),  // 0xc504d0
    (0x4e33, 0x45f),  // 0xc50540
    (0x4e34, 0x460),  // 0xc505b0
    (0x4e35, 0x42),   // 0xc50620
    (0x4e36, 0xa6),   // 0xc50690
    (0x4e38, 0x238d), // 0xc50700
    (0x4e39, 0x238e), // 0xc50770
    (0x4e3a, 0x238f), // 0xc507e0
    // 0x4e51/0x4e52/0x4e56/0x4e61 经 dx 实参通道逐字复核为多分支 handler，
    // 已迁入 BOUNDARY_SCAN_WIRE_REMAP（.sinocode/verify_dx_channel.py）。
    (0x4e55, 0x2a), // 0xc54830
    (0x4e59, 0x11), // 0xc55200
    (0x4e5a, 0xa),  // 0xc4eeb0
    (0x4e5b, 0x2987),
    (0x4e5d, 0x1c), // 0xc55270
    (0x4e5e, 0x2987),
    (0x4e60, 0x34), // 0xc57100
    (0x4e62, 0x2e), // 0xc575e0
    (0x4e63, 0x28),
    (0x4e64, 0x67),   // 0xc53a40
    (0x4e65, 0x66),   // 0xc53ad0
    (0x4e66, 0x64),   // 0xc53b60
    (0x4e67, 0x64),   // 0xc53d00
    (0x4e68, 0x68),   // 0xc53d90
    (0x4e69, 0x49c),  // 0xc54130
    (0x4e6a, 0x49d),  // 0xc542d0
    (0x4e6b, 0x49e),  // 0xc543b0
    (0x4e6c, 0x63),   // 0xc53fe0
    (0x4e6d, 0x283),  // 0xc53e20
    (0x4e6e, 0x62),   // 0xc8acc0
    (0x4e6f, 0x61),   // 0xc8ad30
    (0x4e70, 0x60),   // 0xc8ae10
    (0x4e71, 0x262),  // 0xc576b0
    (0x4e72, 0x263),  // 0xc576f0
    (0x4e77, 0x22e0), // 0xc57810
    (0x4e7a, 0x27d),  // 0xc58610
    (0x4e7b, 0x27e),
    (0x4e7e, 0x21),  // 0xc58b80
    (0x4e80, 0x28d), // 0xc58d30
    (0x4e81, 0x28e), // 0xc58df0
    (0x4e83, 0x14),
    (0x4e84, 0x15),
    (0x4e85, 0x16),
    (0x4e86, 0x17),
    (0x4e8c, 0x324),
    (0x4e8e, 0x44c), // 0xc59a10
    (0x4e90, 0x450), // 0xc59be0
    (0x4e91, 0xc),   // 0xc51010
    (0x4e92, 0x2cc), // 0xc59d80
    (0x4e93, 0x1b),
    (0x4e96, 0x2ff), // 0xc5a030
    (0x4ea1, 0x320),
    (0x4ea4, 0x28c), // 0xc5a780
    (0x4ea5, 0x287),
    (0x4ea6, 0x288),
    (0x4ea7, 0x289),
    (0x4ea8, 0x2c9),
    (0x4ead, 0x4b0), // 0xc5aa90
    (0x4eaf, 0x2fa),
    (0x4eb0, 0x2fb),
    (0x4eb1, 0x2fc),
    (0x4eb6, 0x27f),  // 0xc5ad00
    (0x4ebc, 0x1f42), // 0xc5ae70
    (0x4ebe, 0x53b),  // 0xc5aee0
    (0x4ec3, 0x5b7),
    (0x4ec4, 0x5b8),  // 0xc5b060
    (0x4ec5, 0x1f44), // 0xc5b1c0
    (0x4ec6, 0x53f),  // 0xc5b230
    (0x4eca, 0x54b),  // 0xc5b440
    (0x4ece, 0x570),
    (0x4ed1, 0x570),
    (0x4ed2, 0x571),
    (0x4ed3, 0x575), // 0xc5c670
    (0x4ed5, 0x58b), // 0xc54500
    (0x4edb, 0x595), // 0xc5c8b0
    (0x4edf, 0x59d), // 0xc5ca00
    (0x4ee0, 0x59e), // 0xc5cab0
    (0x4ee1, 0x59f), // 0xc5cb30
    (0x4ee3, 0x5ab), // 0xc5cbb0
    (0x4ee4, 0x5a3), // 0xc5cc20
    (0x4ee6, 0x5a5),
    (0x4ee7, 0x5a6),
    (0x4ee8, 0x5aa),
    (0x4ee9, 0x5ac),
    (0x4eea, 0x5b1),
    (0x4eeb, 0x5e1),
    (0x4eec, 0x5eb),  // 0xc57890
    (0x4eed, 0x5ec),  // 0xc57d10
    (0x4eee, 0x5ed),  // 0xc57e30
    (0x4eef, 0x5ee),  // 0xc58170
    (0x4ef1, 0x5f1),  // 0xc57920
    (0x4ef2, 0x5f2),  // 0xc57990
    (0x4efb, 0x22bb), // 0xc57bc0
    (0x4efc, 0x22c5), // 0xc57c30
    (0x4efd, 0x22c6), // 0xc8a8f0
    (0x4efe, 0x22c7), // 0xc8aa70
    (0x4eff, 0x22c8), // 0xc8aa00
    // --- 0x4f00 段 ---
    (0x4f01, 0x22d0), // 0xc8aae0
    (0x4f06, 0x5e3),  // 0xc5cd20
    (0x4f07, 0x5e4),  // 0xc5cec0
    (0x4f08, 0x5e2),  // 0xc5cf70
    (0x4f09, 0x22dc), // 0xc5d020
    (0x4f0a, 0x22dd),
    (0x4f0b, 0x22e2), // 0xc540c0
    (0x4f15, 0x2305), // 0xc5d670
    (0x4f17, 0x230b), // 0xc587a0
    (0x4f19, 0x23e8),
    (0x4f1b, 0x2774),
    (0x4f1c, 0x2775), // 0xc5d700
    (0x4f1e, 0x27f9), // 0xc5b4e0
    (0x4f1f, 0x27fa), // 0xc5b8b0
    (0x4f20, 0xa),
    (0x4f21, 0x27fc), // 0xc5b580
    (0x4f23, 0x35),
    (0x4f24, 0x2801), // 0xc5b930
    (0x4f25, 0x2802), // 0xc5b9a0
    (0x4f26, 0x2803), // 0xc58030
    (0x4f27, 0x2804), // 0xc58100
    (0x4f29, 0x230d), // 0xc5cdf0
    (0x4f2a, 0x64),   // 0xc53c70
    (0x4f2b, 0x49e),  // 0xc54420
    (0x4f2c, 0x63),   // 0xc54050
    (0x4f2d, 0x61),   // 0xc8ada0
    (0x4f2e, 0x60),   // 0xc8ae80
    (0x4f2f, 0x49d),  // 0xc54340
    (0x4f32, 0x2824), // 0xc5ba10
    (0x4f33, 0x2827), // 0xc57a00
    (0x4f34, 0x2828), // 0xc5ba80
    (0x4f35, 0x282a), // 0xc5bdc0
    (0x4f36, 0x283a), // 0xc54490
    (0x4f37, 0x283c), // 0xc5be90
    (0x4f4a, 0x283d), // 0xc5bf00
    (0x4f4b, 0x283e), // 0xc5bf70
    (0x4f4c, 0x2840), // 0xc54200
    (0x4f4d, 0x2843), // 0xc5b830
    (0x4f4e, 0x6e),   // 0xc5a190
    (0x4fb1, 0x2844),
    (0x4fb2, 0x2845), // 0xc57450
    (0x4fb3, 0x71),   // 0xc50850
    (0x4fb4, 0x73),   // 0xc508c0
    (0x4fb5, 0x2846),
    (0x4fb6, 0x2847), // 0xc5c060
    (0x4fb7, 0x2848), // 0xc5c0d0
    (0x4fb9, 0x284b), // 0xc5c180
    (0x4fba, 0x284c), // 0xc5c1f0
    (0x4fbb, 0x2850), // 0xc5c280
    (0x4fbc, 0x2851), // 0xc5c2f0
    (0x4fbd, 0x2852), // 0xc5c410
    (0x4fbf, 0x28ac), // 0xc57ea0
    (0x4fc0, 0x28ad), // 0xc57fc0
    (0x4fc1, 0x28af), // 0xc57a70
    (0x4fc2, 0x28b0), // 0xc57ae0
    (0x4fc3, 0x28b1), // 0xc57b50
    (0x4fc4, 0x28b2),
    (0x4fc5, 0x297f),
    (0x4fc7, 0x5a7),
    (0x4fc8, 0x5a8),
    (0x4fc9, 0x3032), // 0xc5c590
    (0x4fcb, 0x3033), // 0xc5c600
    (0x4fce, 0x555),  // 0xc53eb0
    (0x4fd5, 0x14df), // 0xc5a200
    (0x4fd6, 0x8c),   // 0xc509a0
    (0x4fd7, 0x8e),   // 0xc50a10
    (0x4fd8, 0x90),   // 0xc50a80
    (0x4fd9, 0x94),   // 0xc50b90
    (0x4fda, 0x95),   // 0xc50ca0
    (0x4fdb, 0x97),   // 0xc50da0
    (0x4fe2, 0x2989), // 0xc5a420
    // dx 实参通道单站点矛盾项：表标注系旧启发式误读，下列为逐字反汇编
    // 实测 dx 常量（独占 handler、单 call 0xbaacb0、装载至调用无 dx 改写）。
    (0x4e57, 0x290),  // 0xc55130
    (0x4e76, 0x26e),  // 0xc577c0
    (0x4e78, 0x279),  // 0xc58240
    (0x4e7d, 0x280),  // 0xc58b30
    (0x4e7f, 0x282),  // 0xc58ce0
    (0x4e82, 0x291),  // 0xc58e30
    (0x4e87, 0x2f0),  // 0xc59260
    (0x4e95, 0x44f),  // 0xc59f30
    (0x4eab, 0x29d),  // 0xc5a970
    (0x4eb5, 0x2fe),  // 0xc5acc0
    (0x4ebb, 0x451),  // 0xc5ae40
    (0x4ed7, 0x591),  // 0xc5c7c0
    (0x4edd, 0x599),  // 0xc5c990
    (0x4fcf, 0x2308), // 0xc53f80
    (0x4fd0, 0x556),  // 0xc53fb0
    (0x4fd3, 0x14db), // 0xc59720
    // 第二批单站点矛盾项（eax 桥接逐字复核：`mov ax,imm` → `mov edx,eax` →
    // `call 0xbaacb0`；装载至桥接间无 eax 改写、桥接至调用间无 edx 改写）。
    // 表标注值系旧启发式误读（无桥接的 r9w/r8w 立即数是 w_a），按实测 dx 登记。
    (0x4e73, 0x264),  // 0xc57730
    (0x4e74, 0x266),  // 0xc57770
    (0x4e89, 0x322),  // 0xc596e0
    (0x4e8b, 0x325),  // 0xc597c0
    (0x4e8f, 0x44d),  // 0xc59ba0
    (0x4e97, 0x284),  // 0xc5a2b0
    (0x4e9a, 0x285),  // 0xc5a4f0
    (0x4e9b, 0x286),  // 0xc5a530
    (0x4e9d, 0x2c8),  // 0xc5a570
    (0x4e9e, 0x2bc),  // 0xc5a5b0
    (0x4ea3, 0x28b),  // 0xc5a740
    (0x4ea9, 0x2ed),  // 0xc5a8f0
    (0x4eaa, 0x29f),  // 0xc5a930
    (0x4eac, 0x29e),  // 0xc5aa50
    (0x4eb7, 0x28f),  // 0xc5ad40
    (0x4eb8, 0x29a),  // 0xc5ad80
    (0x4eb9, 0x2fd),  // 0xc5adc0
    (0x4eba, 0x44e),  // 0xc5ae00
    (0x4ec2, 0x5d8),  // 0xc5afb0
    (0x4ec8, 0x554),  // 0xc5b340
    (0x4ec9, 0x54a),  // 0xc5b400
    (0x4ecb, 0x559),  // 0xc5b620
    (0x4ecd, 0x56c),  // 0xc5b670
    (0x4ecf, 0x56e),  // 0xc5b6d0
    (0x4ed4, 0x589),  // 0xc5c740
    (0x4ed6, 0x590),  // 0xc5c780
    (0x4ed8, 0x592),  // 0xc5c7f0
    (0x4ed9, 0x593),  // 0xc5c830
    (0x4eda, 0x594),  // 0xc5c870
    (0x4ede, 0x59c),  // 0xc5c9c0
    (0x4ee5, 0x5a4),  // 0xc5cc60
    (0x4f02, 0x22d8), // 0xc5cca0
    (0x4f03, 0x22d9), // 0xc5cce0
    (0x4f0d, 0x22f2), // 0xc5d470
    (0x4f0e, 0x22f3), // 0xc5d4b0
    (0x4f0f, 0x22f4), // 0xc5d4f0
    (0x4f10, 0x22f5), // 0xc5d530
    (0x4f11, 0x22f6), // 0xc5d570
    (0x4f12, 0x22f7), // 0xc5d5b0
    (0x4f13, 0x22f8), // 0xc5d5f0
    (0x4f14, 0x22ff), // 0xc5d630
    (0x4f1d, 0x27d8), // 0xc5b3c0
    (0x4f31, 0x2823), // 0xc5b380
    (0x4fcc, 0x2985), // 0xc5a0f0
    (0x4fcd, 0x2986), // 0xc5a270
    (0x4fd4, 0x14dc), // 0xc59770
    (0x4fdf, 0x2988), // 0xc5a3a0
    (0x4fe0, 0x298b), // 0xc5a3e0
];

/// 按内部 ident 查已闭合的线上 ident（仅覆盖上表登记项）。
pub fn tme_short_wire_ident(internal: u16) -> Option<u16> {
    TME_SHORT_WIRE_REMAP
        .iter()
        .find(|(id, _)| *id == internal)
        .map(|(_, wire)| *wire)
}

/// 边界感知扫描 + 字段级复核已闭合的内部 ident → 线协议 ident 集合
/// （多分支 handler 只登记出线集合，不臆造单一映射；证据见 `m2.md` §10）。
///
/// 证据要点（VA 均为逐字反汇编）：
/// - `0x70→{0x55b}`（`0xc27c42`）、`0x71→{0x55c}`（`0xc2832c`，帧槽交叉验证）；
/// - `0x81→{0x577}`（`0xc3a076`）、`0x9b→{0x5c2,0x5c1}`（13 处发送点，
///   `0xc459b0..0xc47934`）、`0x9c→{0x5c4}`（`0xc4851a`）；
/// - `0x3e9→{0x3031}`（2 处）、`0x406→{0x2af}`（2 处）、`0x40d→{0x2f4}`
///   （`0xc12826` 直接 `MakeMsg`）、`0x13fe→{0x2300}`、`0x149f→{0x2830}`、
///   `0x14ab→{0x283f}`（2 处）、`0x1480→{0x27f5,0x27ea}`（4+1 处）；
/// - 组队族多分支：`0x3fc→{0x295,0x294,0x2842}`、`0x3fd→{0x298,0x296,0x2842}`、
///   `0x3fe→{0x299,0x297}`、`0x1473→{0x27e9,0x27e5,0x27e6}`（错误码经 `recog`）。
pub const BOUNDARY_SCAN_WIRE_REMAP: &[(u16, &[u16])] = &[
    (0x70, &[0x55b]),
    (0x71, &[0x55c]),
    (0x81, &[0x577]),
    (0x9b, &[0x5c2, 0x5c1]),
    (0x9c, &[0x5c4]),
    (0x3e9, &[0x3031]),
    (0x406, &[0x2af]),
    (0x40d, &[0x2f4]),
    (0x13fe, &[0x2300]),
    (0x1473, &[0x27e9, 0x27e5, 0x27e6]),
    (0x1480, &[0x27f5, 0x27ea]),
    (0x149f, &[0x2830]),
    (0x14ab, &[0x283f]),
    // dx 实参通道逐字段复核新增（.sinocode/verify_dx_channel.py，全部发送点
    // 的 dx 实参逐字一致）：单分支 5 条 + 由短表迁入的多分支 4 条。
    (0x13ff, &[0x2301]),                                 // 0xc7a050 sites=1
    (0x147b, &[0x27f0]),                                 // 0xc17010 sites=2
    (0x14a2, &[0x2833]),                                 // 0xc7c290 sites=14
    (0x14a4, &[0x2836]),                                 // 0xc7d110 sites=5
    (0x14a6, &[0x2837]),                                 // 0xc7de90 sites=6
    (0x4e51, &[0x22, 0x20]),                             // 0xc55350 sites=2
    (0x4e52, &[0x1e, 0x33, 0x52d]),                      // 0xc55610 sites=3
    (0x4e56, &[0x2d, 0x34, 0x2f0, 0x5ba, 0x5bb, 0x5ce]), // 0xc549d0 sites=6
    (0x4e61, &[0x35, 0x2845]),                           // 0xc57260 sites=2
    // 独占多分支 handler 第二批（dx 通道逐站点复核，表标注值均在实测
    // dx 集合内；handler 均独占、边界 push rbp..int3 完整）。
    (0x50, &[0x2a, 0x323]),                // 0xbfc9d0 sites=2
    (0x67, &[0x542, 0x543]),               // 0xc23120 sites=5
    (0x6b, &[0x550, 0x551]),               // 0xc25460 sites=2
    (0x6c, &[0x552, 0x55a, 0x566, 0x567]), // 0xc25940 sites=4
    (0x77, &[0x560, 0x561]),               // 0xc29a20 sites=25
    (0x78, &[0x561, 0x562, 0x563]),        // 0xc2bc40 sites=27
    (0x79, &[0x561, 0x563, 0x564, 0x565]), // 0xc2e4b0 sites=29
    (0x7c, &[0x561, 0x568, 0x569]),        // 0xc31a80 sites=17
    (0x409, &[0x2c6, 0x2c7]),              // 0xc11300 sites=3
    (0x14a5, &[0x2835, 0x2837]),           // 0xc7d440 sites=20
    (0x4e54, &[0x2c, 0x5cf]),              // 0xc545d0 sites=4
    (0x4e5f, &[0x33, 0x52d]),              // 0xc556a0 sites=2
    (0x4e79, &[0x27a, 0x575, 0x28b3]),     // 0xc58270 sites=3
    (0x4f22, &[0x1f, 0x28, 0x35]),         // 0xc52a50 sites=4
    (0x4f30, &[0x2821, 0x282a]),           // 0xc5baf0 sites=2
    // eax 桥接扩展复核新增的 2 条独占多分支 handler
    // （.sinocode/verify_dx_channel.py，逐站点 dx 证据链闭合）。
    (0x4ef0, &[0x5ef, 0x279]), // 0xc581e0 sites=2
    (0x4fd1, &[0x280c, 0x6e]), // 0xc5a130 sites=2
    (0x3fc, &[0x295, 0x294, 0x2842]),
    (0x3fd, &[0x298, 0x296, 0x2842]),
    (0x3fe, &[0x299, 0x297]),
    // `baacb0-scan` 标注全量机器复核通过的行（`.sinocode/verify_scan_wires.py`：
    // int3 边界内 `call 0xbaacb0` 前最近的 ident 装载与表标注逐字一致；62 行中
    // 15 行已登记，47 行为以下增量）。注：其余 82 行标注存在 ret 桩/边界偏差，
    // 不登记。
    (0x64, &[0x537]),
    (0x6a, &[0x54f]),
    (0x7d, &[0x304]),
    (0x7f, &[0x56a, 0x56b]),
    (0x80, &[0x56b]),
    (0x82, &[0x579]),
    (0x83, &[0x57b]),
    (0x86, &[0x57b, 0x581, 0x582, 0x584]),
    (0x87, &[0x585]),
    (0x8f, &[0x598]),
    (0x99, &[0x5b2, 0x5b3]),
    (0x9a, &[0x5b4, 0x5b5]),
    (0xa3, &[0x304]),
    (0xa7, &[0x5db, 0x5dc]),
    (0x3f1, &[0x58a]),
    (0x401, &[0x2a2]),
    (0x405, &[0x2a6, 0x2ac, 0x2ad, 0x2ae]),
    (0x40e, &[0x2f5, 0x2f6]),
    (0x40f, &[0x2f7, 0x2f8]),
    (0x1396, &[0x22d4, 0x22d5]),
    (0x1397, &[0x22d6, 0x22d7]),
    (0x13fc, &[0x22fb]),
    (0x1405, &[0x282c]),
    (0x146b, &[0x27da]),
    (0x146c, &[0x2f5, 0x2f6]),
    (0x146e, &[0x27db, 0x27dc]),
    (0x146f, &[0x27de, 0x27df]),
    (0x1470, &[0x27e0, 0x27e1]),
    (0x1471, &[0x27e2, 0x27e3]),
    (0x1474, &[0x27e7, 0x27e8]),
    (0x1475, &[0x27ea]),
    (0x1476, &[0x27eb]),
    (0x1477, &[0x27ec]),
    (0x1478, &[0x27ed]),
    (0x1479, &[0x27ee]),
    (0x147a, &[0x27ef]),
    (0x147c, &[0x27f1]),
    (0x147d, &[0x27f2]),
    (0x147e, &[0x27f3]),
    (0x148e, &[0x2811, 0x2812]),
    (0x148f, &[0x2813, 0x2814]),
    (0x1490, &[0x2815, 0x2816]),
    (0x149e, &[0x282e]),
    (0x14aa, &[0x283b]),
    (0x14ad, &[0x294, 0x296]),
    (0x14cf, &[0x2972]),
    (0x14d4, &[0x2974]),
    // 全表严格核验新增（`.sinocode/verify_full_wires.py`：handler 函数体内所有
    // 发送点的 ident 装载一致且等于表标注值；注释为 handler VA）。
    (0x51, &[0xc9]),     // 0xc1a3e0
    (0x63, &[0x536]),    // 0xc208b0
    (0xa4, &[0x23ea]),   // 0xc5e340（3 处发送点均 mov dx,0x23ea）
    (0x1401, &[0x2304]), // 0xc7a240
    (0x1472, &[0x27e4]), // 0xc146e0
    (0x14a0, &[0x2831]), // 0xc7b4c0
    (0x14a9, &[0x2839]), // 0xc81590
    (0x14cd, &[0x296f]), // 0xc847d0
    (0x232a, &[0x232c]), // 0xc1ba40
    (0x232e, &[0x2330]), // 0xc1dcf0
    // baacb0-scan 标注中独占单发送点项的 dx 实参通道逐字复核新增：
    // handler 独占（表中唯一 ident）、单一发送点、装载至调用间无 dx 改写。
    (0x5f, &[0x2329]),   // 0xc1ace0
    (0xbc1, &[0x6e]),    // 0xbf2860
    (0xbc2, &[0x6e]),    // 0xbedcc0
    (0xbc9, &[0x6e]),    // 0xbfbd60
    (0x138a, &[0x2302]), // 0xc62580
    (0x13fa, &[0x22ef]), // 0xc77f90
    (0x13fb, &[0x22fa]), // 0xc5d780
    (0x14a1, &[0x2832]), // 0xc7b7f0
    // dx 通道全表复核后唯一剩余的独占多分支 handler（MULTI 桶清空）：
    // 0xc5a6b0 两处 r8w 常量 → edx 桥接直发，均 call 0xbaacb0。
    (0x4ea2, &[0x28a, 0x282d]), // 0xc5a6b0 sites=2
];

/// 按内部 ident 查边界扫描已闭合的线上 ident 集合（仅覆盖上表登记项）。
pub fn boundary_scan_wire_idents(internal: u16) -> Option<&'static [u16]> {
    BOUNDARY_SCAN_WIRE_REMAP
        .iter()
        .find(|(id, _)| *id == internal)
        .map(|(_, wires)| *wires)
}

/// `SysMsg` 颜色配置对（据证：`sysmsg_impl.txt` @0xd6cc61..0xd6cd8d，全局配置区
/// `0x169d5a8` 内偏移）：(前景色偏移, 背景色偏移) 按提示类别取不同配置对。
pub const SYSMSG_COLOR_PAIRS: &[(u32, u32)] = &[
    (0x8f65, 0x8f66),
    (0x8f67, 0x8f68),
    (0x8f6f, 0x8f70),
    (0x8f69, 0x8f6a),
];

/// 复刻 `0xd6c8e0` 的 `SysMsg` 前置开关与 `type2` 前缀串选择。
///
/// 证据（`sysmsg_impl.txt` @0xd6c993..0xd6cc2d）：
/// - `[obj+0x91c]` 或 `[obj+0x9e0]` 任一非零 → 跳到 `0xd6cdb5` 直接返回，不发送；
/// - 全局标志 `[0x169d5a8+0x12242]` 为 0 → 跳到 `0xd6cc2d`，不加前缀；
/// - 否则按 `type2 = [rbp+0x4f]` 选择前缀串配置偏移（1..=7 对应下表），
///   其余取值不加前缀。前缀串经 `0x4132c0`/`0x4135b0`/`0x412960` 拼到正文前。
pub fn sysmsg_prefix_offset(prefix_enabled: bool, type2: u8) -> Option<u32> {
    if !prefix_enabled {
        return None;
    }
    Some(match type2 {
        1 => 0x12470,
        2 => 0x12490,
        3 => 0x12478,
        4 => 0x124a0,
        5 => 0x12498,
        6 => 0x124a8,
        7 => 0x124b0,
        _ => return None,
    })
}

/// 复刻 `0xd6c993..0xd6c9b5` 的发送抑制条件：对象两标志任一非零则跳过整段 SysMsg。
pub fn sysmsg_suppressed(flag_91c: bool, flag_9e0: bool) -> bool {
    flag_91c || flag_9e0
}

/// 按原版 SysMsg 分类字节选颜色配置对（返回 [`SYSMSG_COLOR_PAIRS`] 的索引）。
///
/// 证据（`sysmsg_impl.txt` @0xd6cc2d..0xd6cdb4）：
/// - `type1 = [rbp+0x4e]`：`==1` → pair 0（0xd6cc46），`==2` → pair 1（0xd6cca1）；
/// - 其余分支再查 `type2 = [rbp+0x4f]`：`==6` → pair 2（0xd6cd06），否则 → pair 3（0xd6cd5e）。
pub fn sysmsg_color_pair_index(type1: u8, type2: u8) -> usize {
    match type1 {
        1 => 0,
        2 => 1,
        _ => {
            if type2 == 6 {
                2
            } else {
                3
            }
        }
    }
}

/// 构造 `SM_SYSMSG`（线上 `0x64`）系统提示下行：`w_a`=前景色|背景色<<8、
/// `w_b=0`、`w_c=1`，正文为 GBK 文本。
///
/// 证据（`sysmsg_impl.txt` @0xd6cc46）：`0xd62cb0(rcx=对象, rdx=对象, r8=0x4e66, r9=0,
/// 栈5=前景色[0x169d5a8+0x8f65]，栈6=背景色[+0x8f66]，栈7=0，栈8=文本指针)`；
/// 颜色随提示类别取不同配置对（+0x8f67/+0x8f68、+0x8f6f/+0x8f70、+0x8f69/+0x8f6a）。
/// 经 TMethod handler `0xc53b60` 逐字 `0xc53ba6..0xc53c2d` 重映射出线：
/// `MakeMsg(dx=0x64, r8=[rec+0x28]→recog, r9=BYTE[rec+0x10]|BYTE[rec+0x18]<<8→w_a,
/// [rsp+0x20]=WORD[rec+0x8]→w_b, [rsp+0x28]=1→w_c)`；因 `rec+0x8` 来自 `r9=0`，
/// 故线上 `w_b=0`、`w_c=1`，`recog` 为接收对象指针（OpenM2 无对象指针，恒传 0）。
pub fn sysmsg_frame(fg_color: u8, bg_color: u8, text: &str) -> (MessageHeader, Vec<u8>) {
    let header = MessageHeader {
        recog: 0,
        param: 0,
        ident: SM_SYSMSG,
        w_a: u16::from(fg_color) | (u16::from(bg_color) << 8),
        w_b: 0,
        w_c: 1,
    };
    (header, gbk_encode(text))
}

/// 构造 `SM_ADD_MAGIC`（`0xd2`）学习魔法下行，无正文。
///
/// 证据（`SendAddMagic 0xbdde20` @0xbddeab..0xbddec7）：`MakeMsg(dx=0xd2,
/// r9=0→w_a, [rsp+0x20]=0→w_b, [rsp+0x28]=1→w_c)`；`r8`（recog）来源未钉死，
/// 由调用方传入。
pub fn add_magic_frame(recog: i32) -> (MessageHeader, Vec<u8>) {
    let header = MessageHeader {
        recog,
        param: 0,
        ident: SM_ADD_MAGIC,
        w_a: 0,
        w_b: 0,
        w_c: 1,
    };
    (header, Vec::new())
}

/// 构造 `SM_DEL_MAGIC`（`0xd4`）删除魔法下行，无正文。
///
/// 证据（`SendDelMagic 0xbddf30` @0xbde25c..0xbde27d）：`MakeMsg(dx=0xd4,
/// r8=WORD[r13+0x9]→recog 魔法类型, r9w=BYTE[r13+0x8]→w_a 等级字节,
/// [rsp+0x20]=0→w_b, [rsp+0x28]=1→w_c)`。
pub fn del_magic_frame(recog: i32, level: u8) -> (MessageHeader, Vec<u8>) {
    let header = MessageHeader {
        recog,
        param: 0,
        ident: SM_DEL_MAGIC,
        w_a: u16::from(level),
        w_b: 0,
        w_c: 1,
    };
    (header, Vec::new())
}

/// 构造 `SM_UPDATE_ITEM_DURA`（`0x2855`）物品持久度下行，无正文。
///
/// 证据（`SendUpdateItemDura 0xbda370` @0xbda396..0xbda3c2）：`MakeMsg(dx=0x2855,
/// r8=0x709340(...) 返回值→recog, r9d=esi→w_a, [rsp+0x20]=r13w→w_b,
/// [rsp+0x28]=0→w_c)`；`r13w` 由 `r13b<<1 | dil` 组装，`r13=0` 故等于调用方
/// `r9b`。字段语义（当前/上限）未钉死，按原版字面保留。
pub fn update_item_dura_frame(recog: i32, w_a: u16, w_b: u16) -> (MessageHeader, Vec<u8>) {
    let header = MessageHeader {
        recog,
        param: 0,
        ident: SM_UPDATE_ITEM_DURA,
        w_a,
        w_b,
        w_c: 0,
    };
    (header, Vec::new())
}

/// 构造 `SM_UPDATE_ITEM_DURA_MAX`（`0x2856`）物品持久度上限下行，无正文。
///
/// 证据（`SendUpdateItemDuraMax 0xbda400` @0xbda426..0xbda452）：与
/// `0xbda370` 同构，仅 `dx=0x2856`。
pub fn update_item_dura_max_frame(recog: i32, w_a: u16, w_b: u16) -> (MessageHeader, Vec<u8>) {
    let header = MessageHeader {
        recog,
        param: 0,
        ident: SM_UPDATE_ITEM_DURA_MAX,
        w_a,
        w_b,
        w_c: 0,
    };
    (header, Vec::new())
}

/// 构造 `SM_UPDATE_ITEM`（`0xcb`）物品更新下行，无正文。
///
/// 证据（`SendUpdateItem 0xbda0f0` @0xbda16f..0xbda18e）：`MakeMsg(dx=0xcb,
/// r8=rbx→recog, r9=0(xor r9,r9 @0xbda17a)→w_a=0, [rsp+0x20]=movzx di,dil→w_b,
/// [rsp+0x28]=1→w_c)`；`di` 语义未钉死，按原版字面放入 `w_b`。
pub fn update_item_frame(recog: i32, w_b: u8) -> (MessageHeader, Vec<u8>) {
    let header = MessageHeader {
        recog,
        param: 0,
        ident: SM_UPDATE_ITEM,
        w_a: 0,
        w_b: u16::from(w_b),
        w_c: 1,
    };
    (header, Vec::new())
}

/// 构造 `SM_UPDATE_ITEM_NAME`（`0x2853`）物品名称下行，无正文。
///
/// 证据（`SendUpdateItemName 0xbda1d0` @0xbda20b..0xbda23f）：`MakeMsg(dx=0x2853,
/// r8=[rbp+0x48](r8d 入参)→recog, r9w=[rbp+0x46](dx 入参)→w_a,
/// [rsp+0x20]=al(0x4114c0 返回低字节)→w_b, [rsp+0x28]=0→w_c)`。
pub fn update_item_name_frame(recog: i32, w_a: u16, w_b: u8) -> (MessageHeader, Vec<u8>) {
    let header = MessageHeader {
        recog,
        param: 0,
        ident: SM_UPDATE_ITEM_NAME,
        w_a,
        w_b: u16::from(w_b),
        w_c: 0,
    };
    (header, Vec::new())
}

/// 构造 `SM_UPDATE_ITEM_PROPERTY_TEXT`（`0x2862`）物品属性文本下行，无正文。
///
/// 证据（`SendUpdateItemPropertyText 0xbdaa30` @0xbdaa5b..0xbdaa8f）：与
/// `0xbda1d0` 同构（`0x4114e0` 代替 `0x4114c0`），仅 `dx=0x2862`。
pub fn update_item_property_text_frame(recog: i32, w_a: u16, w_b: u8) -> (MessageHeader, Vec<u8>) {
    let header = MessageHeader {
        recog,
        param: 0,
        ident: SM_UPDATE_ITEM_PROPERTY_TEXT,
        w_a,
        w_b: u16::from(w_b),
        w_c: 0,
    };
    (header, Vec::new())
}

/// 构造带列表/配置正文的下行帧（头字段据证，正文由调用方提供；原版正文序列化
/// 按列表类型经 `0xbaaa60(r8=正文缓冲)` 下发，此处不臆造条目布局）。
fn list_frame(
    ident: u16,
    recog: i32,
    w_a: u16,
    w_b: u16,
    w_c: u16,
    body: &[u8],
) -> (MessageHeader, Vec<u8>) {
    let header = MessageHeader {
        recog,
        param: 0,
        ident,
        w_a,
        w_b,
        w_c,
    };
    (header, body.to_vec())
}

/// `SM_MISSION_NPC`（`0x52c`）头据 `SendMissionNPC 0xbcd0f0` @0xbcd13d..0xbcd160：
/// `r8=QWORD[rax]→recog`、`r9=0→w_a`、`[rsp+0x20]=0→w_b`、`[rsp+0x28]=1→w_c`。
pub fn mission_npc_frame(recog: i32, body: &[u8]) -> (MessageHeader, Vec<u8>) {
    list_frame(SM_MISSION_NPC, recog, 0, 0, 1, body)
}

/// `SM_UNBIND_LIST`（`0x548`）头据 `SendUnbindList 0xbceed0` @0xbcef24..0xbcef4d：
/// `r9d=eax→w_a`、`[rsp+0x20]=0→w_b`、`[rsp+0x28]=ax→w_c`（同一 `ax` 值低 16 位）。
pub fn unbind_list_frame(recog: i32, count: u16, body: &[u8]) -> (MessageHeader, Vec<u8>) {
    list_frame(SM_UNBIND_LIST, recog, count, 0, count, body)
}

/// `SM_USE_ICONS`（`0x56d`）头据 `SendUseIcons 0xbd01a0` @0xbd0320..0xbd033b：
/// `r8=rbx→recog`、`r9d=DWORD[rbp+0x3c]→w_a`、`[rsp+0x20]=0→w_b`、`[rsp+0x28]=di→w_c`。
pub fn use_icons_frame(recog: i32, w_a: u16, w_c: u16, body: &[u8]) -> (MessageHeader, Vec<u8>) {
    list_frame(SM_USE_ICONS, recog, w_a, 0, w_c, body)
}

/// `SM_USE_EFFECTS`（`0x56f`）头据 `SendUseEffects 0xbd0380` @0xbd04fd..0xbd0525：
/// `r8=QWORD[rbp+0x190b8]→recog`、`r9w=WORD[rbp+0x60]→w_a`、
/// `[rsp+0x20]=0→w_b`、`[rsp+0x28]=ax→w_c`。
pub fn use_effects_frame(recog: i32, w_a: u16, w_c: u16, body: &[u8]) -> (MessageHeader, Vec<u8>) {
    list_frame(SM_USE_EFFECTS, recog, w_a, 0, w_c, body)
}

/// `SM_CLIENT_BLACK_MODULES`（`0x5b0`）头据 `SendClientBlackModules 0xbcf730`
/// @0xbcf83e..0xbcf859：`r9=0→w_a`、`[rsp+0x20]=0→w_b`、`[rsp+0x28]=ax→w_c`。
pub fn client_black_modules_frame(recog: i32, w_c: u16, body: &[u8]) -> (MessageHeader, Vec<u8>) {
    list_frame(SM_CLIENT_BLACK_MODULES, recog, 0, 0, w_c, body)
}

/// `SM_BOX_ITEMS`（`0x535`）头据 `GetBoxItems 0xbcc460` @0xbcc649..0xbcc665：
/// `r8d=[rbp+0x44]→recog`、`r9d=eax→w_a`、`[rsp+0x20]=0→w_b`、`[rsp+0x28]=0→w_c`。
pub fn box_items_frame(recog: i32, w_a: u16, body: &[u8]) -> (MessageHeader, Vec<u8>) {
    list_frame(SM_BOX_ITEMS, recog, w_a, 0, 0, body)
}

/// `SM_GAME_PET_LIST`（`0x2807`）头据 `SendGamePetList 0xc8f340` @0xc8f51c..0xc8f535：
/// `r8d=esi→recog`、`r9d=eax→w_a`、`[rsp+0x20]=0→w_b`、`[rsp+0x28]=ax→w_c`。
pub fn game_pet_list_frame(
    recog: i32,
    w_a: u16,
    w_c: u16,
    body: &[u8],
) -> (MessageHeader, Vec<u8>) {
    list_frame(SM_GAME_PET_LIST, recog, w_a, 0, w_c, body)
}

/// `SM_ADD_GAME_PET`（`0x2808`）头据 `SendAddGamePet 0xc8f5b0` @0xc8f66e..0xc8f688：
/// `r9w=0x11f→w_a`、`[rsp+0x20]=0→w_b`、`[rsp+0x28]=0→w_c`。
pub fn add_game_pet_frame(recog: i32, body: &[u8]) -> (MessageHeader, Vec<u8>) {
    list_frame(SM_ADD_GAME_PET, recog, 0x11f, 0, 0, body)
}

/// `SM_ADD_PET_ITEM`（`0x280e`）头据 `SendAddPetItem 0xc900b0` @0xc9010d..0xc90125：
/// `r8=rbx→recog`、`r9=0→w_a`、`[rsp+0x20]=0→w_b`、`[rsp+0x28]=1→w_c`。
pub fn add_pet_item_frame(recog: i32, body: &[u8]) -> (MessageHeader, Vec<u8>) {
    list_frame(SM_ADD_PET_ITEM, recog, 0, 0, 1, body)
}

/// `SM_UPDATE_FENG_HAO`（`0x22eb`）头据 `SendUpdateFengHao 0xc8eab0` @0xc8ec20..0xc8ec44：
/// `r9d=eax→w_a`、`[rsp+0x20]=ax→w_b`、`[rsp+0x28]=ax→w_c`（同一 `ax` 值）。
pub fn update_feng_hao_frame(recog: i32, value: u16, body: &[u8]) -> (MessageHeader, Vec<u8>) {
    list_frame(SM_UPDATE_FENG_HAO, recog, value, value, value, body)
}

/// `SM_UPDATE_CUSTOM_ITEM_STATUS`（`0x298a`）头据 `SendUpdateCustomItemStatus 0xc8ecc0`
/// @0xc8ee30..0xc8ee57：`r8d=[rbp+0x74]→recog`、`r9w=[rbp+0x5c]→w_a`、
/// `[rsp+0x20]=ax→w_b`、`[rsp+0x28]=ax→w_c`。
pub fn update_custom_item_status_frame(
    recog: i32,
    w_a: u16,
    w_b: u16,
    body: &[u8],
) -> (MessageHeader, Vec<u8>) {
    list_frame(SM_UPDATE_CUSTOM_ITEM_STATUS, recog, w_a, w_b, w_b, body)
}

/// `SM_INPUT_BOX_FILTER_LIST`（`0x297e`）头据 `SendInputBoxFilterList 0xbcef90`
/// @0xbcf038..0xbcf04e：`r9d=ebx→w_a`、`[rsp+0x20]=0→w_b`、`[rsp+0x28]=ax→w_c`。
pub fn input_box_filter_list_frame(
    recog: i32,
    w_a: u16,
    w_c: u16,
    body: &[u8],
) -> (MessageHeader, Vec<u8>) {
    list_frame(SM_INPUT_BOX_FILTER_LIST, recog, w_a, 0, w_c, body)
}

/// `SM_JEWELRY_BOX`（`0x22c9`）头据 `SendJewelryBox 0xc8da30` @0xc8dbb3..0xc8dbed：
/// `r8w` 由 `BYTE[rbp+0x3f]<<8 | r8w` 组装→recog、`r9d=eax→w_a`、
/// `[rsp+0x20]=ax→w_b`、`[rsp+0x28]=si→w_c`。
pub fn jewelry_box_frame(
    recog: i32,
    w_a: u16,
    w_b: u16,
    w_c: u16,
    body: &[u8],
) -> (MessageHeader, Vec<u8>) {
    list_frame(SM_JEWELRY_BOX, recog, w_a, w_b, w_c, body)
}

/// `SM_UPDATE_GOD_BLESS`（`0x22e4`）头据 `SendUpdateGodBless 0xc8ddc0`
/// @0xc8de61..0xc8de96：`r9w=0xc→w_a`、`[rsp+0x20]=0→w_b`、`[rsp+0x28]=0→w_c`。
pub fn update_god_bless_frame(recog: i32, body: &[u8]) -> (MessageHeader, Vec<u8>) {
    list_frame(SM_UPDATE_GOD_BLESS, recog, 0xc, 0, 0, body)
}

/// `SM_OPEN_GOD_BLESS_ITEM`（`0x22e5`）头据 `SendOpenGodBlessItem 0xc8e230`
/// @0xc8e251..0xc8e27f：`r9d=r13d(入参 r9d)→w_a`、`[rsp+0x20]=0→w_b`、`[rsp+0x28]=0→w_c`。
pub fn open_god_bless_item_frame(recog: i32, w_a: u16, body: &[u8]) -> (MessageHeader, Vec<u8>) {
    list_frame(SM_OPEN_GOD_BLESS_ITEM, recog, w_a, 0, 0, body)
}

/// `SM_ADD_FENG_HAO_ITEM`（`0x22ec`）头据 `SendAddFengHaoItem 0xc8e470`
/// @0xc8e4d6..0xc8e4f7：`r9w=0x873→w_a`、`[rsp+0x20]=di→w_b`、`[rsp+0x28]=0→w_c`。
pub fn add_feng_hao_item_frame(recog: i32, w_b: u16, body: &[u8]) -> (MessageHeader, Vec<u8>) {
    list_frame(SM_ADD_FENG_HAO_ITEM, recog, 0x873, w_b, 0, body)
}

/// `SM_DEL_FENG_HAO_ITEM`（`0x22ee`）头据 `SendDelFengHaoItem 0xc8e540`
/// @0xc8e740..0xc8e75f：`r9=0→w_a`、`[rsp+0x20]=ax→w_b`、`[rsp+0x28]=0→w_c`。
pub fn del_feng_hao_item_frame(recog: i32, w_b: u16, body: &[u8]) -> (MessageHeader, Vec<u8>) {
    list_frame(SM_DEL_FENG_HAO_ITEM, recog, 0, w_b, 0, body)
}

/// `SM_UPDATE_PET_ITEM`（`0x280d`）头据 `SendUpdatePetItem 0xc90000`
/// @0xc9005d..0xc90075：`r8=rbx→recog`、`r9=0→w_a`、`[rsp+0x20]=0→w_b`、`[rsp+0x28]=1→w_c`。
pub fn update_pet_item_frame(recog: i32, body: &[u8]) -> (MessageHeader, Vec<u8>) {
    list_frame(SM_UPDATE_PET_ITEM, recog, 0, 0, 1, body)
}

/// `SM_UPDATE_PET_ABILITY_EX`（`0x280a`）头据 `SendUpdatePetAbilityEx 0xc90310`
/// @0xc904f1..0xc90511：`r9w=0xb8→w_a`、`[rsp+0x20]=ax→w_b`、`[rsp+0x28]=0→w_c`。
pub fn update_pet_ability_ex_frame(recog: i32, w_b: u16, body: &[u8]) -> (MessageHeader, Vec<u8>) {
    list_frame(SM_UPDATE_PET_ABILITY_EX, recog, 0xb8, w_b, 0, body)
}

/// `SM_GAME_PET_BAG_ITEM_LIST`（`0x2810`）头据 `SendGamePetBagItemList 0xc8fe30`
/// @0xc8ff68..0xc8ff7e：`r8d=edi→recog`、`r9d=eax→w_a`、`[rsp+0x20]=0→w_b`、
/// `[rsp+0x28]=bx→w_c`。
pub fn game_pet_bag_item_list_frame(
    recog: i32,
    w_a: u16,
    w_c: u16,
    body: &[u8],
) -> (MessageHeader, Vec<u8>) {
    list_frame(SM_GAME_PET_BAG_ITEM_LIST, recog, w_a, 0, w_c, body)
}

/// `SendEffectImageList`（`0x277e`）头据 `0xbcce20` @0xbccec8..0xbccede：
/// `r9=0→w_a`、`[rsp+0x20]=0→w_b`、`[rsp+0x28]=si→w_c`。
pub fn effect_image_list_frame(recog: i32, w_c: u16, body: &[u8]) -> (MessageHeader, Vec<u8>) {
    list_frame(SM_EFFECT_IMAGE_LIST, recog, 0, 0, w_c, body)
}

/// `SM_CLIENT_MODULES`（`0x2778`）头据 `SendClientModules 0xbcd1e0` @0xbcd2b9..0xbcd2cd：
/// `r9d=r13d→w_a`、`[rsp+0x20]=ax→w_b`、`[rsp+0x28]=si→w_c`。
pub fn client_modules_frame(
    recog: i32,
    w_a: u16,
    w_b: u16,
    w_c: u16,
    body: &[u8],
) -> (MessageHeader, Vec<u8>) {
    list_frame(SM_CLIENT_MODULES, recog, w_a, w_b, w_c, body)
}

/// 五个「`r9w=WORD[rax]→w_a`、`w_b=ax`、`w_c=si`」同构配置/列表帧
/// （`0x2779/0x2780/0x2783/0x2785/0x2310/0x3035/0x230f`，反汇编
/// `0xbcde28..0xbcde50`、`0xbce148..0xbce170`、`0xbce468..0xbce490`、
/// `0xbce788..0xbce7b0`、`0xbcea56..0xbcea7e`、`0xbcebf6..0xbcec1e`、
/// `0xbced96..0xbcedbe`）。
pub fn config_list_frame(
    ident: u16,
    recog: i32,
    w_a: u16,
    w_b: u16,
    w_c: u16,
    body: &[u8],
) -> (MessageHeader, Vec<u8>) {
    list_frame(ident, recog, w_a, w_b, w_c, body)
}

/// `SendUpdateCustomItems`（`0x298a`）头据 `0xc8ef20` @0xc8f09f..0xc8f0c6：
/// `r9w=[rbp+0x5c]→w_a`、`[rsp+0x20]=ax→w_b`、`[rsp+0x28]=ax→w_c`（与
/// `update_custom_item_status_frame` 同 ident，字段来源不同）。
pub fn update_custom_items_frame(
    recog: i32,
    w_a: u16,
    w_b: u16,
    body: &[u8],
) -> (MessageHeader, Vec<u8>) {
    list_frame(SM_UPDATE_CUSTOM_ITEM_STATUS, recog, w_a, w_b, w_b, body)
}

/// `SM_GROUP_MEMBERS`（`0x29b`）头据 `SendGroupMembers 0xbd5d20` @0xbd6169..0xbd6185：
/// `r9=0→w_a`、`[rsp+0x20]=0→w_b`、`[rsp+0x28]=0→w_c`。
pub fn group_members_frame(recog: i32, body: &[u8]) -> (MessageHeader, Vec<u8>) {
    list_frame(SM_GROUP_MEMBERS, recog, 0, 0, 0, body)
}

/// `SM_EFFECT_IMAGE_LIST_2`（`0x549`）头据 `0xbcce20` @0xbccf2e..0xbccf44：
/// `r9=0→w_a`、`[rsp+0x20]=0→w_b`、`[rsp+0x28]=si→w_c`。
pub fn effect_image_list_2_frame(recog: i32, w_c: u16, body: &[u8]) -> (MessageHeader, Vec<u8>) {
    list_frame(SM_EFFECT_IMAGE_LIST_2, recog, 0, 0, w_c, body)
}

/// `SM_CLIENT_MODULES_2`（`0x5af`）头据 `0xbcd1e0` @0xbcd348..0xbcd35c：
/// `r9d=r13d→w_a`、`[rsp+0x20]=ax→w_b`、`[rsp+0x28]=si→w_c`。
pub fn client_modules_2_frame(
    recog: i32,
    w_a: u16,
    w_b: u16,
    w_c: u16,
    body: &[u8],
) -> (MessageHeader, Vec<u8>) {
    list_frame(SM_CLIENT_MODULES_2, recog, w_a, w_b, w_c, body)
}

/// `SM_UPDATE_GOD_BLESS_2`（`0x22e3`）头据 `0xc8ddc0` @0xc8dfaa..0xc8dfe7：
/// `r8w` 由 `BYTE[rbp+0x47]<<8 | r8w` 组装→recog、`r9d=eax→w_a`、
/// `[rsp+0x20]=ax→w_b`、`[rsp+0x28]=si→w_c`。
pub fn update_god_bless_2_frame(
    recog: i32,
    w_a: u16,
    w_b: u16,
    w_c: u16,
    body: &[u8],
) -> (MessageHeader, Vec<u8>) {
    list_frame(SM_UPDATE_GOD_BLESS_2, recog, w_a, w_b, w_c, body)
}

/// `SM_DEL_FENG_HAO_ITEM_2`（`0x22ed`）头据 `0xc8e540` @0xc8e8f3..0xc8e917：
/// `r9d=[rbp+0x48]→w_a`、`[rsp+0x20]=ax→w_b`、`[rsp+0x28]=0→w_c`。
pub fn del_feng_hao_item_2_frame(
    recog: i32,
    w_a: u16,
    w_b: u16,
    body: &[u8],
) -> (MessageHeader, Vec<u8>) {
    list_frame(SM_DEL_FENG_HAO_ITEM_2, recog, w_a, w_b, 0, body)
}

/// `SM_UPDATE_CUSTOM_ITEMS_2`（`0x298c`）头据 `0xc8ef20` @0xc8f24b..0xc8f272：
/// `r9w=[rbp+0x58]→w_a`、`[rsp+0x20]=ax→w_b`、`[rsp+0x28]=ax→w_c`。
pub fn update_custom_items_2_frame(
    recog: i32,
    w_a: u16,
    w_b: u16,
    body: &[u8],
) -> (MessageHeader, Vec<u8>) {
    list_frame(SM_UPDATE_CUSTOM_ITEMS_2, recog, w_a, w_b, w_b, body)
}

/// 复刻 `0xbab520` 预过滤（`m2.md` §`0xbab570`）：返回原版 al 值，命中放行
/// 集合返回 false（0），其余返回 true（1）。
///
/// 证据（逐字反汇编 `0xbab520..0xbab569`）：命中集合 = `0x4e63..=0x4e6c`、
/// `0x4e6e`、`0x4ecb..=0x4ecc`、`0x4f0b`、`0x4f2a`；入口 `mov al,1`，命中路径
/// `xor rax,rax`。注：`m2.md` 原记 `0x4e6d/0x4f0c/0x4f2b` 与反汇编差 1，以本函
/// 数（即反汇编）为准。调用点（`0xbab682/0xbab697`）位于本地 `SendMsg` 分发器
/// `0xbab390`（按 ident 查 `[obj+0xd0]+ident*16+0x84268` 处理表）之前，实参为
/// `WORD [rbp+0x70]` 即待分发消息的 ident——该预检约束的是 **RM 记录消息的本地
/// 分发路径**，不适用于客户端 `SM_` 下行帧（`0xd64550` 直发不经此处），故仅作
/// 据证常量保留，不接入下行编码。
pub fn bab520_precheck(ident: u16) -> bool {
    let d = u32::from(ident);
    if d >= 0x4ecb {
        let d2 = d - 0x4ecb;
        !(d2 < 2 || d2 == 0x40 || d2 == 0x5f)
    } else {
        let delta = d.wrapping_sub(0x4e63);
        !(delta < 0xa || delta == 0xb)
    }
}

/// 复刻 `0xd62cb0` 的「强制发送 ident 集合」（`d62cb0_dis.txt` @0xd62cfd..0xd62d46）。
///
/// 原版先按对象标志 `[obj+0x91c]`/`[obj+0x9e0]` 初始化发送标志（正常对象为 1，
/// 带标志对象为 0）；为 0 时仅当 `ident` 命中本集合才把发送标志置 1，否则丢弃。
/// 集合 = `{0x4e50, 0x4e53, 0x4e63, 0x4e98}` ∪ `0x7531..=0x7544`。
/// 例如 `SM_SAY(0x4e63)` 在集合内，而 `SM_SYSMSG(0x4e66)` 不在（仅正常对象发送）。
pub fn d62cb0_priority_ident(ident: u16) -> bool {
    let d = u32::from(ident);
    d == 0x4e50 || d == 0x4e53 || d == 0x4e63 || d == 0x4e98 || (0x7531..=0x7544).contains(&d)
}

/// 解析听聊天颜色字节（`0xbab240`）：`now_ms < expire_ms` 时取对象自身颜色
/// `[obj+0x831aa]`，否则回退全局默认 `[0x169d5a8+0x8f59]`。
pub fn resolve_hear_color(now_ms: u32, expire_ms: u32, own_color: u8, default_color: u8) -> u8 {
    if now_ms < expire_ms {
        own_color
    } else {
        default_color
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 防回归：已取证的 `SM_` ident 不得重复登记（撞号说明新帧取证有误）。
    /// 直接解析源文件常量行，后续新增常量自动纳入检查，无需手工维护清单。
    #[test]
    fn sm_ident_constants_are_unique() {
        let src = include_str!("sm.rs");
        let mut seen: std::collections::HashMap<u16, &str> = std::collections::HashMap::new();
        for line in src.lines() {
            let line = line.trim();
            let Some(rest) = line.strip_prefix("pub const SM_") else {
                continue;
            };
            let (name, value) = rest
                .split_once(": u16 = ")
                .unwrap_or_else(|| panic!("unrecognized SM constant line: {line}"));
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
            let ident = parsed.unwrap_or_else(|_| panic!("bad SM ident literal: {line}"));
            if let Some(prev) = seen.insert(ident, name) {
                panic!("duplicate SM ident 0x{ident:x}: SM_{prev} vs SM_{name}");
            }
        }
        assert!(
            seen.len() > 40,
            "expected >40 SM constants, got {}",
            seen.len()
        );
    }

    #[test]
    fn say_header_matches_wire_0x28_layout() {
        let (h, body) = say_frame(0, 3, DEFAULT_CHAT_COLOR, "hi");
        let b = h.to_bytes();
        assert_eq!(&b[0..4], &[0, 0, 0, 0]);
        assert_eq!(h.ident, SM_SAY);
        assert_eq!(h.ident, 0x28);
        // 线上 w_a = 颜色 | 默认色<<8（handler 0xc539b0 @0xc539c3..0xc539e5）。
        assert_eq!(h.w_a, 3 | ((DEFAULT_CHAT_COLOR as u16) << 8));
        assert_eq!(h.w_b, 0);
        assert_eq!(h.w_c, 1);
        assert_eq!(h.param, 0);
        assert_eq!(body, b"hi");
        assert_eq!(
            DEFAULT_SYSMSG_COLORS,
            [(219, 255), (255, 252), (252, 255), (255, 56)]
        );
    }

    #[test]
    fn move_header_matches_0xc92180_makemsg_args() {
        let (h, body) = move_frame(0x11223344, 5);
        assert_eq!(h.ident, SM_MOVE);
        assert_eq!(h.recog, 0x11223344);
        assert_eq!(h.w_a, 0);
        assert_eq!(h.w_b, 1);
        assert_eq!(h.w_c, 5);
        assert!(body.is_empty());
    }

    #[test]
    fn recall_header_matches_0xbed528_send_args() {
        let (h, body) = recall_frame(0x11223344);
        assert_eq!(h.ident, SM_RECALL);
        assert_eq!(h.recog, 0x11223344);
        assert_eq!((h.w_a, h.w_b, h.w_c), (0, 0, 0));
        assert!(body.is_empty());
    }

    #[test]
    fn hear_color_header_matches_0xbab280_send_args() {
        let (h, body) = hear_color_frame(0x11223344, 0xf2);
        assert_eq!(h.ident, SM_HEAR_COLOR);
        assert_eq!(h.recog, 0x11223344);
        assert_eq!(h.w_a, 0xf2);
        assert_eq!((h.param, h.w_b, h.w_c), (0, 0, 0));
        assert!(body.is_empty());
    }

    #[test]
    fn ident_0x4e86_frame_matches_0xc59140_makemsg_args() {
        let body = [
            0x10, 0x00, 0x00, 0x00, // [obj+0x34]
            0x20, 0x00, 0x00, 0x00, // [obj+0x38]
            0x01, 0x00, 0x00, 0x00, // [rec+0x8]
            0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0xff, 0x00, 0x01, // [rec+0x20] 对象指针
        ];
        let (h, b) = ident_0x4e86_frame(0x55667788, 199, 200, 0x3c, body);
        assert_eq!(h.ident, 0x17);
        assert_eq!(h.recog, 0x55667788);
        assert_eq!((h.param, h.w_a, h.w_b, h.w_c), (0, 199, 200, 0x3c));
        assert_eq!(b, body);
        assert_eq!(b.len(), 0x14);
    }

    #[test]
    fn tmethod_high_freq_frames_match_0xc539b0_0xc58e80_0xc57ca0() {
        // 0x4e63 -> 0x28, w_b=0, w_c=1
        let (h, b) = ident_0x4e63_frame(0x11223344, 0x07 | 0x03 << 8, &[0xaa, 0xbb]);
        assert_eq!(h.ident, 0x28);
        assert_eq!(h.recog, 0x11223344);
        assert_eq!((h.param, h.w_a, h.w_b, h.w_c), (0, 0x0307, 0, 1));
        assert_eq!(b, [0xaa, 0xbb]);

        // 0x4e83 -> 0x14, 20-byte body
        let body20 = [0x5a; 20];
        let (h, b) = ident_0x4e83_frame(0x55667788, 199, 200, 0x0201, body20);
        assert_eq!(h.ident, 0x14);
        assert_eq!(h.recog, 0x55667788);
        assert_eq!((h.param, h.w_a, h.w_b, h.w_c), (0, 199, 200, 0x0201));
        assert_eq!(b, body20);

        // 0x4f0a -> 0x22dd
        let (h, b) = ident_0x4f0a_frame(0x19aabbcc, 11, 22, 33, &[0x01, 0x02, 0x03]);
        assert_eq!(h.ident, 0x22dd);
        assert_eq!(h.recog, 0x19aabbcc);
        assert_eq!((h.param, h.w_a, h.w_b, h.w_c), (0, 11, 22, 33));
        assert_eq!(b, [0x01, 0x02, 0x03]);
    }

    #[test]
    fn hear_color_resolution_matches_0xbab240() {
        // now < expire → 取对象自身颜色
        assert_eq!(resolve_hear_color(100, 200, 0xf2, 0x01), 0xf2);
        // now >= expire → 回退全局默认
        assert_eq!(resolve_hear_color(200, 200, 0xf2, 0x01), 0x01);
        assert_eq!(resolve_hear_color(300, 200, 0xf2, 0x01), 0x01);
    }

    #[test]
    fn sysmsg_header_matches_wire_0x64_layout() {
        let (h, body) = sysmsg_frame(0xf2, 0x10, "拒绝");
        assert_eq!(h.ident, SM_SYSMSG);
        assert_eq!(h.ident, 0x64);
        assert_eq!(h.recog, 0);
        // 线上 w_a = 前景 | 背景<<8（handler 0xc53b60 @0xc53ba6..0xc53bd4）。
        assert_eq!(h.w_a, 0xf2 | (0x10 << 8));
        assert_eq!(h.w_b, 0);
        assert_eq!(h.w_c, 1);
        assert_eq!(h.param, 0);
        assert_eq!(body, gbk_encode("拒绝"));
    }

    #[test]
    fn sysmsg_prefix_offset_matches_0xd6c8e0_branches() {
        // 全局标志关闭 → 无前缀
        assert_eq!(sysmsg_prefix_offset(false, 1), None);
        // type2 1..=7 → 对应配置偏移（@0xd6cb6f/0xd6ca82/0xd6cb20/0xd6ca33/0xd6cad1/0xd6cbaf/0xd6cbef）
        assert_eq!(sysmsg_prefix_offset(true, 1), Some(0x12470));
        assert_eq!(sysmsg_prefix_offset(true, 2), Some(0x12490));
        assert_eq!(sysmsg_prefix_offset(true, 3), Some(0x12478));
        assert_eq!(sysmsg_prefix_offset(true, 4), Some(0x124a0));
        assert_eq!(sysmsg_prefix_offset(true, 5), Some(0x12498));
        assert_eq!(sysmsg_prefix_offset(true, 6), Some(0x124a8));
        assert_eq!(sysmsg_prefix_offset(true, 7), Some(0x124b0));
        // 区间外（0、>7）不加前缀
        assert_eq!(sysmsg_prefix_offset(true, 0), None);
        assert_eq!(sysmsg_prefix_offset(true, 8), None);
    }

    #[test]
    fn sysmsg_suppressed_matches_0xd6c993_checks() {
        assert!(sysmsg_suppressed(true, false));
        assert!(sysmsg_suppressed(false, true));
        assert!(sysmsg_suppressed(true, true));
        assert!(!sysmsg_suppressed(false, false));
    }

    #[test]
    fn add_magic_header_matches_0xbdde20_makemsg_args() {
        let (h, body) = add_magic_frame(0x11223344);
        assert_eq!(h.ident, SM_ADD_MAGIC);
        assert_eq!(h.recog, 0x11223344);
        assert_eq!((h.w_a, h.w_b, h.w_c), (0, 0, 1));
        assert!(body.is_empty());
    }

    #[test]
    fn del_magic_header_matches_0xbde25c_makemsg_args() {
        let (h, body) = del_magic_frame(0x11223344, 7);
        assert_eq!(h.ident, SM_DEL_MAGIC);
        assert_eq!(h.recog, 0x11223344);
        assert_eq!(h.w_a, 7);
        assert_eq!((h.w_b, h.w_c), (0, 1));
        assert!(body.is_empty());
    }

    #[test]
    fn update_item_dura_headers_match_0xbda370_0xbda400() {
        let (h, body) = update_item_dura_frame(0x11223344, 0x1234, 0x5678);
        assert_eq!(h.ident, SM_UPDATE_ITEM_DURA);
        assert_eq!(h.recog, 0x11223344);
        assert_eq!((h.w_a, h.w_b, h.w_c), (0x1234, 0x5678, 0));
        assert!(body.is_empty());

        let (h2, body2) = update_item_dura_max_frame(0x11223344, 0x1234, 0x5678);
        assert_eq!(h2.ident, SM_UPDATE_ITEM_DURA_MAX);
        assert_eq!((h2.w_a, h2.w_b, h2.w_c), (0x1234, 0x5678, 0));
        assert!(body2.is_empty());
    }

    #[test]
    fn update_item_frames_match_makemsg_args() {
        let (h, body) = update_item_frame(0x11223344, 7);
        assert_eq!(h.ident, SM_UPDATE_ITEM);
        assert_eq!(h.recog, 0x11223344);
        assert_eq!((h.w_a, h.w_b, h.w_c), (0, 7, 1));
        assert!(body.is_empty());

        let (h2, body2) = update_item_name_frame(0x11223344, 0x1234, 0x9);
        assert_eq!(h2.ident, SM_UPDATE_ITEM_NAME);
        assert_eq!((h2.w_a, h2.w_b, h2.w_c), (0x1234, 0x9, 0));
        assert!(body2.is_empty());

        let (h3, body3) = update_item_property_text_frame(0x11223344, 0x1234, 0x9);
        assert_eq!(h3.ident, SM_UPDATE_ITEM_PROPERTY_TEXT);
        assert_eq!((h3.w_a, h3.w_b, h3.w_c), (0x1234, 0x9, 0));
        assert!(body3.is_empty());
    }

    #[test]
    fn list_frames_match_makemsg_args() {
        let (h, b) = mission_npc_frame(0x11223344, &[1, 2, 3]);
        assert_eq!(h.ident, SM_MISSION_NPC);
        assert_eq!((h.recog, h.w_a, h.w_b, h.w_c), (0x11223344, 0, 0, 1));
        assert_eq!(b, vec![1, 2, 3]);

        let (h, _) = unbind_list_frame(0x11223344, 7, &[]);
        assert_eq!(h.ident, SM_UNBIND_LIST);
        assert_eq!((h.w_a, h.w_b, h.w_c), (7, 0, 7));

        let (h, _) = use_icons_frame(0x11223344, 0x1234, 0x56, &[]);
        assert_eq!(h.ident, SM_USE_ICONS);
        assert_eq!(
            (h.recog, h.w_a, h.w_b, h.w_c),
            (0x11223344, 0x1234, 0, 0x56)
        );

        let (h, _) = use_effects_frame(0x11223344, 0x1234, 0x56, &[]);
        assert_eq!(h.ident, SM_USE_EFFECTS);
        assert_eq!(
            (h.recog, h.w_a, h.w_b, h.w_c),
            (0x11223344, 0x1234, 0, 0x56)
        );

        let (h, _) = client_black_modules_frame(0x11223344, 9, &[]);
        assert_eq!(h.ident, SM_CLIENT_BLACK_MODULES);
        assert_eq!((h.w_a, h.w_b, h.w_c), (0, 0, 9));
    }

    #[test]
    fn pet_and_box_frames_match_makemsg_args() {
        let (h, _) = box_items_frame(0x11223344, 0x1234, &[]);
        assert_eq!(h.ident, SM_BOX_ITEMS);
        assert_eq!((h.recog, h.w_a, h.w_b, h.w_c), (0x11223344, 0x1234, 0, 0));

        let (h, _) = game_pet_list_frame(0x11223344, 0x1234, 0x56, &[]);
        assert_eq!(h.ident, SM_GAME_PET_LIST);
        assert_eq!(
            (h.recog, h.w_a, h.w_b, h.w_c),
            (0x11223344, 0x1234, 0, 0x56)
        );

        let (h, _) = add_game_pet_frame(0x11223344, &[]);
        assert_eq!(h.ident, SM_ADD_GAME_PET);
        assert_eq!((h.w_a, h.w_b, h.w_c), (0x11f, 0, 0));

        let (h, _) = add_pet_item_frame(0x11223344, &[]);
        assert_eq!(h.ident, SM_ADD_PET_ITEM);
        assert_eq!((h.recog, h.w_a, h.w_b, h.w_c), (0x11223344, 0, 0, 1));

        let (h, _) = update_feng_hao_frame(0x11223344, 0x1234, &[]);
        assert_eq!(h.ident, SM_UPDATE_FENG_HAO);
        assert_eq!((h.w_a, h.w_b, h.w_c), (0x1234, 0x1234, 0x1234));

        let (h, _) = update_custom_item_status_frame(0x11223344, 0x1234, 0x56, &[]);
        assert_eq!(h.ident, SM_UPDATE_CUSTOM_ITEM_STATUS);
        assert_eq!(
            (h.recog, h.w_a, h.w_b, h.w_c),
            (0x11223344, 0x1234, 0x56, 0x56)
        );
    }

    #[test]
    fn god_bless_fenghao_pet_frames_match_makemsg_args() {
        let (h, _) = input_box_filter_list_frame(0x11223344, 0x1234, 0x56, &[]);
        assert_eq!(h.ident, SM_INPUT_BOX_FILTER_LIST);
        assert_eq!((h.w_a, h.w_b, h.w_c), (0x1234, 0, 0x56));

        let (h, _) = jewelry_box_frame(0x11223344, 0x12, 0x34, 0x56, &[]);
        assert_eq!(h.ident, SM_JEWELRY_BOX);
        assert_eq!(
            (h.recog, h.w_a, h.w_b, h.w_c),
            (0x11223344, 0x12, 0x34, 0x56)
        );

        let (h, _) = update_god_bless_frame(0x11223344, &[]);
        assert_eq!(h.ident, SM_UPDATE_GOD_BLESS);
        assert_eq!((h.w_a, h.w_b, h.w_c), (0xc, 0, 0));

        let (h, _) = open_god_bless_item_frame(0x11223344, 0x1234, &[]);
        assert_eq!(h.ident, SM_OPEN_GOD_BLESS_ITEM);
        assert_eq!((h.w_a, h.w_b, h.w_c), (0x1234, 0, 0));

        let (h, _) = add_feng_hao_item_frame(0x11223344, 0x56, &[]);
        assert_eq!(h.ident, SM_ADD_FENG_HAO_ITEM);
        assert_eq!((h.w_a, h.w_b, h.w_c), (0x873, 0x56, 0));

        let (h, _) = del_feng_hao_item_frame(0x11223344, 0x56, &[]);
        assert_eq!(h.ident, SM_DEL_FENG_HAO_ITEM);
        assert_eq!((h.w_a, h.w_b, h.w_c), (0, 0x56, 0));

        let (h, _) = update_pet_item_frame(0x11223344, &[]);
        assert_eq!(h.ident, SM_UPDATE_PET_ITEM);
        assert_eq!((h.recog, h.w_a, h.w_b, h.w_c), (0x11223344, 0, 0, 1));

        let (h, _) = update_pet_ability_ex_frame(0x11223344, 0x56, &[]);
        assert_eq!(h.ident, SM_UPDATE_PET_ABILITY_EX);
        assert_eq!((h.w_a, h.w_b, h.w_c), (0xb8, 0x56, 0));
    }

    #[test]
    fn config_and_effect_list_frames_match_makemsg_args() {
        let (h, _) = game_pet_bag_item_list_frame(0x11223344, 0x1234, 0x56, &[]);
        assert_eq!(h.ident, SM_GAME_PET_BAG_ITEM_LIST);
        assert_eq!((h.w_a, h.w_b, h.w_c), (0x1234, 0, 0x56));

        let (h, _) = effect_image_list_frame(0x11223344, 0x56, &[]);
        assert_eq!(h.ident, SM_EFFECT_IMAGE_LIST);
        assert_eq!((h.w_a, h.w_b, h.w_c), (0, 0, 0x56));

        let (h, _) = client_modules_frame(0x11223344, 0x12, 0x34, 0x56, &[]);
        assert_eq!(h.ident, SM_CLIENT_MODULES);
        assert_eq!((h.w_a, h.w_b, h.w_c), (0x12, 0x34, 0x56));

        let (h, _) = config_list_frame(SM_CUSTOM_MONSTER_CONFIG, 0x11223344, 0x12, 0x34, 0x56, &[]);
        assert_eq!(h.ident, SM_CUSTOM_MONSTER_CONFIG);
        assert_eq!((h.w_a, h.w_b, h.w_c), (0x12, 0x34, 0x56));

        let (h, _) = update_custom_items_frame(0x11223344, 0x12, 0x34, &[]);
        assert_eq!(h.ident, SM_UPDATE_CUSTOM_ITEM_STATUS);
        assert_eq!((h.w_a, h.w_b, h.w_c), (0x12, 0x34, 0x34));
    }

    #[test]
    fn second_variant_frames_match_makemsg_args() {
        let (h, _) = group_members_frame(0x11223344, &[]);
        assert_eq!(h.ident, SM_GROUP_MEMBERS);
        assert_eq!((h.w_a, h.w_b, h.w_c), (0, 0, 0));

        let (h, _) = effect_image_list_2_frame(0x11223344, 0x56, &[]);
        assert_eq!(h.ident, SM_EFFECT_IMAGE_LIST_2);
        assert_eq!((h.w_a, h.w_b, h.w_c), (0, 0, 0x56));

        let (h, _) = client_modules_2_frame(0x11223344, 0x12, 0x34, 0x56, &[]);
        assert_eq!(h.ident, SM_CLIENT_MODULES_2);
        assert_eq!((h.w_a, h.w_b, h.w_c), (0x12, 0x34, 0x56));

        let (h, _) = update_god_bless_2_frame(0x11223344, 0x12, 0x34, 0x56, &[]);
        assert_eq!(h.ident, SM_UPDATE_GOD_BLESS_2);
        assert_eq!((h.w_a, h.w_b, h.w_c), (0x12, 0x34, 0x56));

        let (h, _) = del_feng_hao_item_2_frame(0x11223344, 0x12, 0x34, &[]);
        assert_eq!(h.ident, SM_DEL_FENG_HAO_ITEM_2);
        assert_eq!((h.w_a, h.w_b, h.w_c), (0x12, 0x34, 0));

        let (h, _) = update_custom_items_2_frame(0x11223344, 0x12, 0x34, &[]);
        assert_eq!(h.ident, SM_UPDATE_CUSTOM_ITEMS_2);
        assert_eq!((h.w_a, h.w_b, h.w_c), (0x12, 0x34, 0x34));
    }

    #[test]
    fn bab520_precheck_matches_disassembly() {
        // 命中集合返回 false(0)。
        for allowed in [0x4e63u16, 0x4e6c, 0x4e6e, 0x4ecb, 0x4ecc, 0x4f0b, 0x4f2a] {
            assert!(!bab520_precheck(allowed), "{allowed:#x} should pass");
        }
        // 区间外/边界外返回 true(1)，含 u16 下溢边界（<0x4e63 不得误判）。
        for rejected in [0x6eu16, 0x4e62, 0x4e6d, 0x4ecd, 0x4f0c, 0x4f2b, 0xffff] {
            assert!(bab520_precheck(rejected), "{rejected:#x} should reject");
        }
    }

    #[test]
    fn d62cb0_priority_ident_matches_disassembly() {
        for ident in [0x4e50u16, 0x4e53, 0x4e63, 0x4e98, 0x7531, 0x7544] {
            assert!(
                d62cb0_priority_ident(ident),
                "{ident:#x} should be priority"
            );
        }
        for ident in [0x6eu16, 0x4e51, 0x4e66, 0x4e97, 0x4e99, 0x7530, 0x7545] {
            assert!(
                !d62cb0_priority_ident(ident),
                "{ident:#x} should not be priority"
            );
        }
    }

    #[test]
    fn sysmsg_color_pairs_match_sysmsg_impl_evidence() {
        // 四组 (前景, 背景) 偏移对，逐字对照 sysmsg_impl.txt 中 0xd6cc61..0xd6cd8d 的
        // 8 处 movzx 读取（同一集合在 0xd6d278..0xd6d39b 重复出现）。
        assert_eq!(
            SYSMSG_COLOR_PAIRS,
            &[
                (0x8f65, 0x8f66),
                (0x8f67, 0x8f68),
                (0x8f6f, 0x8f70),
                (0x8f69, 0x8f6a)
            ]
        );
    }

    #[test]
    fn sysmsg_color_pair_index_matches_d6cc2d_branches() {
        assert_eq!(sysmsg_color_pair_index(1, 0), 0);
        assert_eq!(sysmsg_color_pair_index(2, 6), 1); // type1 优先，忽略 type2
        assert_eq!(sysmsg_color_pair_index(0, 6), 2);
        assert_eq!(sysmsg_color_pair_index(0, 0), 3);
        assert_eq!(sysmsg_color_pair_index(3, 5), 3);
        // 所有索引都能落到已取证的配置对上。
        for i in 0..4 {
            assert!(
                SYSMSG_COLOR_PAIRS
                    .get(sysmsg_color_pair_index(1, i as u8))
                    .is_some()
            );
        }
    }

    #[test]
    fn ident_0x4eea_frame_matches_c5d370_handler() {
        // handler 0xc5d370：线上 0x5b1，recog=[rec+0x10]，w_a=w_b=w_c=0，正文 [rec+0x40]。
        let (h, body) = ident_0x4eea_frame(0x11223344, &[1, 2, 3]);
        assert_eq!(h.ident, 0x5b1);
        assert_eq!(h.recog, 0x11223344);
        assert_eq!((h.w_a, h.w_b, h.w_c), (0, 0, 0));
        assert_eq!(body, vec![1, 2, 3]);
    }

    #[test]
    fn ident_0x4eeb_frame_matches_c5d3b0_handler() {
        // handler 0xc5d3b0：线上 0x5e1，recog=[rec+0x28]，w_a=WORD[rec+0x10]，
        // w_b=DWORD[rec+0x10]>>16，w_c=0，无正文。
        let (h, body) = ident_0x4eeb_frame(0x11223344, 0x1234, 0x5678);
        assert_eq!(h.ident, 0x5e1);
        assert_eq!(h.recog, 0x11223344);
        assert_eq!((h.w_a, h.w_b, h.w_c), (0x1234, 0x5678, 0));
        assert!(body.is_empty());
    }

    #[test]
    fn ident_0x4e84_frame_matches_c59010_handler() {
        // handler 0xc59010：线上 0x15，recog=[rec+0x28]，w_a=WORD[rec+0x10]，
        // w_b=WORD[rec+0x18]，w_c=BYTE[rec+0x8]|BYTE[[rec+0x28]+0x6a0]<<8，无正文。
        let (h, body) = ident_0x4e84_frame(0x11223344, 0x1234, 0x5678, 0x9abc);
        assert_eq!(h.ident, 0x15);
        assert_eq!(h.recog, 0x11223344);
        assert_eq!((h.w_a, h.w_b, h.w_c), (0x1234, 0x5678, 0x9abc));
        assert!(body.is_empty());
    }

    #[test]
    fn tme_short_wire_remap_matches_handler_evidence() {
        // 逐字证据见 m2.md §10：每个 handler 都是单一 0xbaacb0 直发器，
        // 线上 ident 由 mov ax/dx,imm 给出。
        for (internal, wire) in TME_SHORT_WIRE_REMAP {
            assert_eq!(tme_short_wire_ident(*internal), Some(*wire));
        }
        assert_eq!(TME_SHORT_WIRE_REMAP.len(), 246);
        // 边界扫描闭合映射：逐行校验并保持计数，防手工增删漂移。
        assert_eq!(BOUNDARY_SCAN_WIRE_REMAP.len(), 108);
        for (internal, wires) in BOUNDARY_SCAN_WIRE_REMAP {
            assert_eq!(boundary_scan_wire_idents(*internal), Some(*wires));
            assert!(!wires.is_empty());
        }
        // 未登记项不得臆造映射；已闭合项核对具体线协议值。
        assert_eq!(boundary_scan_wire_idents(0x71), Some(&[0x55c][..]));
        assert_eq!(boundary_scan_wire_idents(0x72), None);
        assert_eq!(tme_short_wire_ident(0x4e50), None);
        assert_eq!(tme_short_wire_ident(0x4e63), Some(0x28));
        // 多分支 handler 迁入边界表后，短表查询必须落空、边界表返回全集。
        assert_eq!(tme_short_wire_ident(0x4e51), None);
        assert_eq!(tme_short_wire_ident(0x4e56), None);
        assert_eq!(boundary_scan_wire_idents(0x4e51), Some(&[0x22, 0x20][..]));
        assert_eq!(
            boundary_scan_wire_idents(0x4e56),
            Some(&[0x2d, 0x34, 0x2f0, 0x5ba, 0x5bb, 0x5ce][..])
        );
        assert_eq!(boundary_scan_wire_idents(0x4e61), Some(&[0x35, 0x2845][..]));
        assert_eq!(
            boundary_scan_wire_idents(0x4e52),
            Some(&[0x1e, 0x33, 0x52d][..])
        );
        assert_eq!(boundary_scan_wire_idents(0x14a6), Some(&[0x2837][..]));
        assert_eq!(boundary_scan_wire_idents(0x13ff), Some(&[0x2301][..]));
        // 第二批独占多分支 handler 的出线集合抽查。
        assert_eq!(boundary_scan_wire_idents(0x77), Some(&[0x560, 0x561][..]));
        assert_eq!(
            boundary_scan_wire_idents(0x4e79),
            Some(&[0x27a, 0x575, 0x28b3][..])
        );
        assert_eq!(
            boundary_scan_wire_idents(0x14a5),
            Some(&[0x2835, 0x2837][..])
        );
        assert_eq!(
            boundary_scan_wire_idents(0x4f30),
            Some(&[0x2821, 0x282a][..])
        );
        assert_eq!(tme_short_wire_ident(0x4e86), Some(0x17));
        assert_eq!(tme_short_wire_ident(0x4ea5), Some(0x287));
        assert_eq!(tme_short_wire_ident(0x4f20), Some(0xa));
        // 单站点矛盾项以逐字实测 dx 常量登记（表标注旧启发式误读已弃用）。
        assert_eq!(tme_short_wire_ident(0x4e7f), Some(0x282));
        assert_eq!(tme_short_wire_ident(0x4e76), Some(0x26e));
        assert_eq!(tme_short_wire_ident(0x4fcf), Some(0x2308));
        assert_eq!(tme_short_wire_ident(0x4fd3), Some(0x14db));
        // 第二批 eax 桥接单站点矛盾项抽查（跨 0x2xx/0x5xx/0x2xxx 段）。
        assert_eq!(tme_short_wire_ident(0x4e73), Some(0x264));
        assert_eq!(tme_short_wire_ident(0x4ec2), Some(0x5d8));
        assert_eq!(tme_short_wire_ident(0x4f14), Some(0x22ff));
        assert_eq!(tme_short_wire_ident(0x4fe0), Some(0x298b));
        // 第三批 eax 桥接单站点矛盾项（表旧值 0x22e0/0x14/0x1b/0x1f42/0x5e3 已弃用；
        // 逐字证据：`mov ax,imm` → `mov edx,eax` → `call 0xbaacb0`，装载至调用间无改写）。
        assert_eq!(tme_short_wire_ident(0x4e71), Some(0x262));
        assert_eq!(tme_short_wire_ident(0x4e72), Some(0x263));
        assert_eq!(tme_short_wire_ident(0x4e81), Some(0x28e));
        assert_eq!(tme_short_wire_ident(0x4e92), Some(0x2cc));
        assert_eq!(tme_short_wire_ident(0x4eb6), Some(0x27f));
        assert_eq!(tme_short_wire_ident(0x4ee4), Some(0x5a3));
        // 共享 handler 0xc5a360 上的 0x4e99/0x4e9c 按纪律不归因，不得臆造。
        assert_eq!(tme_short_wire_ident(0x4e99), None);
        assert_eq!(tme_short_wire_ident(0x4e9c), None);
        // eax 桥接复核新增的独占多分支。
        assert_eq!(boundary_scan_wire_idents(0x4ef0), Some(&[0x5ef, 0x279][..]));
        assert_eq!(boundary_scan_wire_idents(0x4fd1), Some(&[0x280c, 0x6e][..]));
        // baacb0-scan 独占单站点项抽查。
        assert_eq!(boundary_scan_wire_idents(0xbc1), Some(&[0x6e][..]));
        assert_eq!(boundary_scan_wire_idents(0x5f), Some(&[0x2329][..]));
        assert_eq!(boundary_scan_wire_idents(0x14a1), Some(&[0x2832][..]));
        assert_eq!(boundary_scan_wire_idents(0x14a0), Some(&[0x2831][..]));
        // MULTI 桶清空后唯一的独占多分支项抽查。
        assert_eq!(
            boundary_scan_wire_idents(0x4ea2),
            Some(&[0x28a, 0x282d][..])
        );
    }

    #[test]
    fn gbk_roundtrip_and_ascii_passthrough() {
        assert_eq!(gbk_encode("hi"), b"hi");
        assert_eq!(gbk_decode(b"hi"), "hi");
        let enc = gbk_encode("你说");
        assert_eq!(enc.len(), 4); // 两个汉字 = 4 GBK 字节
        assert_eq!(gbk_decode(&enc), "你说");
        // 无效 GBK 序列容错处理：不 panic，返回合法 UTF-8 字符串（可能为空）。
        let bad = gbk_decode(&[0xff, 0xfe]);
        assert!(bad.chars().all(|c| c != '\u{0}'));
    }
}
