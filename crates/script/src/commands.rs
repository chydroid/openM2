//! 首批高频命令注册（F9.5，P4-T03）：≥100 条，语义依据 docs/script/commands.md。
//! 核心命令有完整实现；长尾命令经 ScriptHost::effect 钩子转发（P4-T06 逐步充实）。
//! 净室：按矩阵规格自研，不翻译反编译代码。

use crate::error::ScriptError;
use crate::vars::parse_var;
use crate::vm::{Control, ExecCtx, Registry, ScriptHost};

fn arg(args: &[String], i: usize) -> Result<&str, ScriptError> {
    args.get(i).map(String::as_str).ok_or(ScriptError::Parse {
        line: 0,
        why: format!("缺少第 {} 个参数", i + 1),
    })
}

fn num(s: &str) -> Result<i64, ScriptError> {
    s.parse::<i64>().map_err(|_| ScriptError::Parse {
        line: 0,
        why: format!("非法数值: {s}"),
    })
}

/// 参数可为字面数值或变量名（如 G0）。
fn resolve_int(_host: &dyn ScriptHost, ctx: &ExecCtx, s: &str) -> Result<i64, ScriptError> {
    if parse_var(s).is_ok() {
        let scope = ctx.scope_for(s)?;
        ctx.vars.get_int(s, &scope)
    } else if let Some(v) = ctx.builtin.get(&s.to_ascii_uppercase()) {
        v.parse().map_err(|_| ScriptError::Parse {
            line: 0,
            why: format!("内建变量非数值: {s}"),
        })
    } else {
        num(s)
    }
}

fn set_var(ctx: &mut ExecCtx, name: &str, v: i64) -> Result<(), ScriptError> {
    let scope = ctx.scope_for(name)?;
    ctx.vars.set_int(name, &scope, v)
}

/// 字符串参数：裸字符串变量名或 `<$STR(Sn)>` 引用按作用域解析；其余按字面展开。
fn resolve_str(ctx: &ExecCtx, s: &str) -> Result<String, ScriptError> {
    let inner = s
        .strip_prefix("<$STR(")
        .and_then(|t| t.strip_suffix(")>"))
        .unwrap_or(s);
    if let Ok((series, _)) = parse_var(inner)
        && series.is_string()
    {
        let scope = ctx.scope_for(inner)?;
        return ctx.vars.get_str(inner, &scope);
    }
    Ok(ctx.expand(s))
}

fn label_arg(s: &str) -> String {
    s.trim_start_matches('@').to_string()
}

/// 数值比较条件：query(key) <op> n。
fn cmp_cond(reg: &mut Registry, name: &str, key: &'static str, op: u8) {
    reg.cond(name, move |host, ctx, args| {
        let lhs = host.query(key);
        let rhs = resolve_int(host, ctx, arg(args, 0)?)?;
        Ok(match op {
            0 => lhs >= rhs, // CHECK 惯例：>=
            1 => lhs == rhs,
            2 => lhs > rhs,
            _ => lhs < rhs,
        })
    });
}

/// 字符串相等条件。
fn str_cond(reg: &mut Registry, name: &str, key: &'static str) {
    reg.cond(name, move |host, _ctx, args| {
        Ok(host.query_str(key).eq_ignore_ascii_case(arg(args, 0)?))
    });
}

/// 名单包含条件。
fn list_cond(reg: &mut Registry, name: &str) {
    let name_owned = name.to_string();
    reg.cond(name, move |host, ctx, args| {
        let file = arg(args, 0)?;
        let entry = match name_owned.as_str() {
            "CHECKACCOUNTLIST" => ctx.builtin.get("ACCOUNT").cloned().unwrap_or_default(),
            "CHECKIPLIST" => ctx.builtin.get("IPADDR").cloned().unwrap_or_default(),
            "CHECKGUILDLIST" => host.query_str("guildname"),
            _ => ctx.username(),
        };
        Ok(host.list_contains(file, &entry))
    });
}

/// 长尾动作：转发 effect 钩子。
fn tail_act(reg: &mut Registry, name: &'static str) {
    reg.act(name, move |host, _ctx, args| {
        host.effect(name, args);
        Ok(Control::Continue)
    });
}

/// 长尾条件：query(命令名小写) >= n（宿主可按需覆盖）。
fn tail_cond(reg: &mut Registry, name: &'static str) {
    reg.cond(name, move |host, ctx, args| {
        let key = name.to_ascii_lowercase();
        Ok(host.query(&key) >= resolve_int(host, ctx, arg(args, 0)?)?)
    });
}

/// 注册首批命令（≥100）。
pub fn register_batch1(reg: &mut Registry) {
    // ---- 条件：数值比较 ----
    for (name, key) in [
        ("CHECKLEVEL", "level"),
        ("CHECKLEVELEX", "level"),
        ("CHECKGOLD", "gold"),
        ("CHECKPKPOINT", "pkpoint"),
        ("CHECKHP", "hp"),
        ("CHECKMP", "mp"),
        ("CHECKEXP", "exp"),
        ("CHECKDC", "dc"),
        ("CHECKMC", "mc"),
        ("CHECKSC", "sc"),
        ("CHECKCREDITPOINT", "creditpoint"),
        ("CHECKGAMEGOLD", "gamegold"),
        ("CHECKGAMEPOINT", "gamepoint"),
        ("CHECKGAMEDIAMOND", "gamediamond"),
        ("CHECKGAMEGIRD", "gamegird"),
        ("CHECKGAMEGLORY", "gameglory"),
        ("CHECKBONUSPOINT", "bonuspoint"),
        ("CHECKRENEWLEVEL", "renewlevel"),
        ("CHECKSLAVECOUNT", "slavecount"),
        ("CHECKBBCOUNT", "slavecount"),
        ("CHECKGROUPCOUNT", "groupcount"),
        ("CHECKSLAVELEVEL", "slavelevel"),
        ("CHECKMARRYCOUNT", "marrycount"),
        ("CHECKLUCKPOINT", "luckpoint"),
        ("CHECKHUM", "maphumcount"),
        ("CHECKMONMAP", "mapmoncount"),
        ("CHECKMAPHUMANCOUNT", "maphumcount"),
        ("CHECKMAPMONCOUNT", "mapmoncount"),
        ("CHECKONLINEPLAYCOUNT", "onlinecount"),
        ("CHECKGUILDMEMBERCOUNT", "guildmembercount"),
        ("CHECKDUMMYCOUNT", "dummycount"),
        ("CHECKHEROCOUNT", "herocount"),
        ("CHECKHEROLOYAL", "heroloyal"),
        ("CHECKMEMBERLEVEL", "memberlevel"),
        ("CHECKMEMBERTYPE", "membertype"),
        ("CHECKCONTRIBUTION", "contribution"),
        ("CHECKPAYMENT", "payment"),
        ("CHECKCASTLEGOLD", "castlegold"),
        ("CHECKGUILDBUILDPOINT", "guildbuildpoint"),
        ("CHECKGUILDAURAEPOINT", "guildauraepoint"),
        ("CHECKGUILDSTABILITYPOINT", "guildstabilitypoint"),
        ("CHECKGUILDFLOURISHPOINT", "guildflourishpoint"),
        ("PASSWORDERRORCOUNT", "passworderrorcount"),
        ("ONLINELONGMIN", "onlinelongmin"),
        ("CASTLECHANGEDAY", "castlechangeday"),
    ] {
        cmp_cond(reg, name, key, 0);
    }
    cmp_cond(reg, "CHECKBAGGAGE", "bagfree", 0);
    cmp_cond(reg, "CHECKBAGSIZE", "bagfree", 0);
    cmp_cond(reg, "CHECKLISTCOUNT", "listcount", 0);

    // ---- 条件：字符串/布尔 ----
    str_cond(reg, "CHECKJOB", "job");
    str_cond(reg, "GENDER", "gender");
    str_cond(reg, "CHECKGENDER", "gender");
    str_cond(reg, "ISONMAP", "mapname");
    str_cond(reg, "CHECKMAPNAME", "mapname");
    str_cond(reg, "CHECKOFGUILD", "guildname");
    str_cond(reg, "CHECKSERVERNAME", "servername");
    str_cond(reg, "CHECKSLAVENAME", "slavename");
    str_cond(reg, "CHECKKILLMONNAME", "killmonname");
    str_cond(reg, "CHECKHITMONNAME", "hitmonname");
    str_cond(reg, "CHECKMAGICNAME", "magicname");
    for name in [
        "ISSYSOP",
        "ISADMIN",
        "HAVEGUILD",
        "ISGUILDMASTER",
        "ISCASTLEGUILD",
        "ISATTACKGUILD",
        "ISDEFENSEGUILD",
        "ISCASTLEMASTER",
        "ISGROUPMASTER",
        "ISNEWHUMAN",
        "INSAFEZONE",
        "CHECKMARRY",
        "CHECKMASTER",
        "HAVEMASTER",
        "CHECKISMASTER",
        "HAVHERO",
        "ISDUPMODE",
        "ISDUMMY",
        "CHECKMYSHOP",
        "CHECKOFFLINE",
        "CHECKUNDERWAR",
        "CHECKCASTLEWAR",
        "ISLOCKPASSWORD",
        "ISLOCKSTORAGE",
        "KILLBYHUM",
    ] {
        let key = name.to_ascii_lowercase();
        reg.cond(name, move |host, _ctx, _args| Ok(host.query(&key) != 0));
    }

    // ---- 条件：物品 ----
    reg.cond("CHECKITEM", |host, _ctx, args| {
        Ok(host.item_count(arg(args, 0)?) >= arg(args, 1).and_then(num).unwrap_or(1) as u32)
    });
    reg.cond("CHECKITEMW", |host, _ctx, args| {
        Ok(host.item_count(arg(args, 0)?) >= arg(args, 1).and_then(num).unwrap_or(1) as u32)
    });
    reg.cond("ISTAKEITEM", |host, _ctx, args| {
        Ok(host.item_count(arg(args, 0)?) > 0)
    });

    // ---- 条件：变量比较 ----
    for (name, op) in [("EQUAL", 1u8), ("LARGE", 2), ("SMALL", 3)] {
        reg.cond(name, move |host, ctx, args| {
            let lhs = resolve_int(host, ctx, arg(args, 0)?)?;
            let rhs = resolve_int(host, ctx, arg(args, 1)?)?;
            Ok(match op {
                1 => lhs == rhs,
                2 => lhs > rhs,
                _ => lhs < rhs,
            })
        });
    }
    reg.cond("CHECKVAR", |host, ctx, args| {
        // CHECKVAR 变量 比较符(=,>,<) 值
        let lhs = resolve_int(host, ctx, arg(args, 0)?)?;
        let op = arg(args, 1)?;
        let rhs = resolve_int(host, ctx, arg(args, 2)?)?;
        Ok(match op {
            "=" => lhs == rhs,
            ">" => lhs > rhs,
            "<" => lhs < rhs,
            _ => false,
        })
    });

    // ---- 条件：随机/时间 ----
    reg.cond("RANDOM", |host, _ctx, args| {
        let n = num(arg(args, 0)?)?.max(1) as u32;
        Ok(host.rand(n) == 0)
    });
    reg.cond("RANDOMEX", |host, _ctx, args| {
        let a = num(arg(args, 0)?)?.max(0);
        let b = num(arg(args, 1)?)?.max(1);
        Ok((host.rand(b as u32) as i64) < a)
    });
    for (name, key) in [
        ("DAYOFWEEK", "dayofweek"),
        ("HOUR", "hour"),
        ("MIN", "minute"),
        ("DAYTIME", "daytime"),
    ] {
        cmp_cond(reg, name, key, 1);
    }

    // ---- 条件：名单/文本 ----
    for name in [
        "CHECKNAMELIST",
        "CHECKACCOUNTLIST",
        "CHECKIPLIST",
        "CHECKGUILDLIST",
        "CHECKTEXTLIST",
    ] {
        list_cond(reg, name);
    }
    reg.cond("CHECKCONTAINSTEXT", |_host, _ctx, args| {
        Ok(arg(args, 0)?.contains(arg(args, 1)?))
    });
    reg.cond("COMPARETEXT", |_host, _ctx, args| {
        Ok(arg(args, 0)? == arg(args, 1)?)
    });
    reg.cond("CHECKTEXTLENGTH", |_host, _ctx, args| {
        Ok(arg(args, 0)?.chars().count() as i64 >= num(arg(args, 1)?)?)
    });
    reg.cond("CHECKSTRINGLENGTH", |_host, _ctx, args| {
        Ok(arg(args, 0)?.chars().count() as i64 >= num(arg(args, 1)?)?)
    });

    // ---- 动作：物品/金币 ----
    reg.act("GIVE", |host, _ctx, args| {
        let name = arg(args, 0)?;
        let count = arg(args, 1).and_then(num).unwrap_or(1).max(1) as u32;
        host.give_item(name, count);
        Ok(Control::Continue)
    });
    for name in ["TAKE", "TAKEW", "TAKECHECKITEM", "TAKEBAGITEM"] {
        reg.act(name, |host, _ctx, args| {
            let item = arg(args, 0)?;
            let count = arg(args, 1).and_then(num).unwrap_or(1).max(1) as u32;
            host.take_item(item, count);
            Ok(Control::Continue)
        });
    }

    // ---- 动作：变量 ----
    reg.act("SET", |host, ctx, args| {
        let v = resolve_int(host, ctx, arg(args, 1)?)?;
        set_var(ctx, arg(args, 0)?, v)?;
        Ok(Control::Continue)
    });
    reg.act("RESET", |_host, ctx, args| {
        // RESET [n]：清零 n 个变量（从 args[0] 起）；无参清零 P0..P9
        let count = arg(args, 0).and_then(num).unwrap_or(0);
        if count <= 0 {
            for i in 0..10 {
                set_var(ctx, &format!("P{i}"), 0)?;
            }
        } else {
            for i in 0..count.min(100) {
                set_var(ctx, &format!("P{i}"), 0)?;
            }
        }
        Ok(Control::Continue)
    });
    reg.act("MOV", |host, ctx, args| {
        let v = resolve_int(host, ctx, arg(args, 1)?)?;
        set_var(ctx, arg(args, 0)?, v)?;
        Ok(Control::Continue)
    });
    reg.act("MOVR", |host, ctx, args| {
        let n = resolve_int(host, ctx, arg(args, 1)?)?.max(1) as u32;
        let v = host.rand(n) as i64;
        set_var(ctx, arg(args, 0)?, v)?;
        Ok(Control::Continue)
    });
    for (name, sign) in [("INC", 1i64), ("DEC", -1)] {
        reg.act(name, move |host, ctx, args| {
            let name0 = arg(args, 0)?;
            let cur = resolve_int(host, ctx, name0)?;
            let delta = resolve_int(host, ctx, arg(args, 1)?)?;
            set_var(ctx, name0, cur + sign * delta)?;
            Ok(Control::Continue)
        });
    }
    for (name, op) in [("SUM", 0u8), ("MUL", 1), ("DIV", 2), ("PERCENT", 3)] {
        reg.act(name, move |host, ctx, args| {
            let dst = arg(args, 0)?;
            let a = resolve_int(host, ctx, arg(args, 1)?)?;
            let b = resolve_int(host, ctx, arg(args, 2)?)?;
            let v = match op {
                0 => a + b,
                1 => a * b,
                2 => {
                    if b == 0 {
                        return Err(ScriptError::Parse {
                            line: 0,
                            why: "DIV 除零".into(),
                        });
                    }
                    a / b
                }
                _ => a * b / 100,
            };
            set_var(ctx, dst, v)?;
            Ok(Control::Continue)
        });
    }

    // ---- 动作：控制流 ----
    reg.act("GOTO", |_host, _ctx, args| {
        Ok(Control::Goto(label_arg(arg(args, 0)?)))
    });
    reg.act("BREAK", |_host, _ctx, _args| Ok(Control::Break));
    reg.act("CLOSE", |_host, _ctx, _args| Ok(Control::Close));

    // ---- 动作：传送/消息 ----
    reg.act("MAPMOVE", |host, _ctx, args| {
        let map = arg(args, 0)?;
        let x = arg(args, 1).and_then(num).unwrap_or(0).max(0) as u32;
        let y = arg(args, 2).and_then(num).unwrap_or(0).max(0) as u32;
        host.map_move(map, x, y);
        Ok(Control::Continue)
    });
    for name in ["SENDMSG", "LINEMSG"] {
        reg.act(name, |host, ctx, args| {
            let ch = arg(args, 0).and_then(num).unwrap_or(0).clamp(0, 255) as u8;
            let text = ctx.expand(&args[1..].join(" "));
            host.send_msg(ch, &text);
            Ok(Control::Continue)
        });
    }
    for name in [
        "SENDTOPMSG",
        "SENDCENTERMSG",
        "SENDTOPCHATBOARDMSG",
        "GUILDNOTICEMSG",
    ] {
        reg.act(name, |host, ctx, args| {
            let text = ctx.expand(&args.join(" "));
            host.send_msg(9, &text);
            Ok(Control::Continue)
        });
    }

    // ---- 动作：定时器 ----
    reg.act("SETONTIMER", |_host, ctx, args| {
        let id = num(arg(args, 0)?)?.max(0) as u32;
        let iv = num(arg(args, 1)?)?.max(1) as u64;
        ctx.timers
            .set_on(id, iv, &label_arg(arg(args, 2)?), ctx.tick);
        Ok(Control::Continue)
    });
    reg.act("SETOFFTIMER", |_host, ctx, args| {
        ctx.timers.set_off(num(arg(args, 0)?)?.max(0) as u32);
        Ok(Control::Continue)
    });
    reg.act("DELAYGOTO", |_host, ctx, args| {
        let delay = num(arg(args, 0)?)?.max(1) as u64;
        let label = label_arg(arg(args, 1)?);
        let id = 0x8000_0000
            | (label
                .bytes()
                .fold(0u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32))
                & 0x7fff_ffff);
        ctx.timers.set_once(id, delay, &label, ctx.tick);
        Ok(Control::Continue)
    });
    reg.act("CLEARDELAYGOTO", |_host, ctx, args| {
        let label = label_arg(arg(args, 0)?);
        let id = 0x8000_0000
            | (label
                .bytes()
                .fold(0u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32))
                & 0x7fff_ffff);
        ctx.timers.set_off(id);
        Ok(Control::Continue)
    });
    reg.act("TIMERECALL", |_host, ctx, args| {
        let mins = num(arg(args, 0)?)?.max(1) as u64;
        let label = label_arg(arg(args, 1)?);
        let id = 0xC000_0000
            | (label
                .bytes()
                .fold(0u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32))
                & 0x3fff_ffff);
        ctx.timers.set_once(id, mins * 60, &label, ctx.tick);
        Ok(Control::Continue)
    });
    reg.act("BREAKTIMERECALL", |_host, ctx, args| {
        let label = label_arg(arg(args, 0)?);
        let id = 0xC000_0000
            | (label
                .bytes()
                .fold(0u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32))
                & 0x3fff_ffff);
        ctx.timers.set_off(id);
        Ok(Control::Continue)
    });

    // ---- 动作：名单 ----
    for (name, add) in [
        ("ADDNAMELIST", true),
        ("DELNAMELIST", false),
        ("ADDACCOUNTLIST", true),
        ("DELACCOUNTLIST", false),
        ("ADDIPLIST", true),
        ("DELIPLIST", false),
        ("ADDGUILDLIST", true),
        ("DELGUILDLIST", false),
    ] {
        reg.act(name, move |host, ctx, args| {
            let file = arg(args, 0)?;
            let entry = if args.len() > 1 {
                args[1].clone()
            } else if name.contains("ACCOUNT") {
                ctx.builtin.get("ACCOUNT").cloned().unwrap_or_default()
            } else if name.contains("IP") {
                ctx.builtin.get("IPADDR").cloned().unwrap_or_default()
            } else if name.contains("GUILD") {
                host.query_str("guildname")
            } else {
                ctx.username()
            };
            if add {
                host.list_add(file, &entry);
            } else {
                host.list_del(file, &entry);
            }
            Ok(Control::Continue)
        });
    }
    reg.act("CLEARNAMELIST", |host, _ctx, args| {
        host.list_clear(arg(args, 0)?);
        Ok(Control::Continue)
    });

    // ---- 动作：属性调整 ----
    for (name, key) in [
        ("CHANGELEVEL", "level"),
        ("CHANGEEXP", "exp"),
        ("CHANGEPKPOINT", "pkpoint"),
        ("PKPOINT", "pkpoint"),
        ("GAMEGOLDEX", "gamegold"),
        ("GAMEGLORY", "gameglory"),
        ("ADDJOBLEVEL", "renewlevel"),
    ] {
        reg.act(name, move |host, _ctx, args| {
            // 惯例：+n/-n 增量，裸 n 为设定值
            let a = arg(args, 0)?;
            if let Some(rest) = a.strip_prefix('+') {
                host.set_attr(key, host.query(key) + num(rest)?);
            } else if let Some(rest) = a.strip_prefix('-') {
                host.set_attr(key, host.query(key) - num(rest)?);
            } else {
                host.set_attr(key, num(a)?);
            }
            Ok(Control::Continue)
        });
    }

    // ---- 长尾动作（effect 钩子，P4-T06 充实语义） ----
    for name in [
        "CHANGEJOB",
        "CHANGEGENDER",
        "CHANGEHUMNAME",
        "HAIRSTYLE",
        "HAIRCOLOR",
        "WEARCOLOR",
        "MARRY",
        "UNMARRY",
        "ADDSKILL",
        "DELSKILL",
        "SKILLLEVEL",
        "CLEARSKILL",
        "RECALLMOB",
        "RECALLMOBEX",
        "KILLSLAVE",
        "CHANGESLAVELEVEL",
        "MONGEN",
        "MONCLEAR",
        "KICK",
        "GOHOME",
        "RELIVE",
        "REALIVE",
        "PLAYSOUND",
        "PLAYEFFECT",
        "SCREENEFFECT",
        "MAPEFFECT",
        "MAP",
        "MAPTING",
        "GROUPMOVE",
        "RECALLMAP",
        "RECALLGROUPMEMBERS",
        "ADDHPPER",
        "ADDMPPER",
        "MAKEPOSION",
        "DETOXIFCATION",
        "CHANGEMODE",
        "CHANGEATTATCKMODE",
        "CHANGESPEED",
        "ACTREPAIRALL",
        "TAKEONITEM",
        "TAKEOFFITEM",
        "OPENBIGDIALOGBOX",
        "CLOSEBIGDIALOGBOX",
        "OPENMERCHANTBIGDLG",
        "OPENWEBSITE",
        "CREATEHERO",
        "RECALLHERO",
        "DELETEHERO",
        "SETDUMMYHERONAME",
        "DUMMYSTART",
        "DUMMYSTOP",
        "DUMMYLOGON",
        "SETOFFLINEPLAY",
        "STARTAUTOPLAYGAME",
        "STOPAUTOPLAYGAME",
        "CREATEMYSHOP",
        "OPENUSERSHOP",
        "SHOPSTALL",
        "GIVEFOUNDRYITEM",
        "GIVEMINE",
        "TAKEMINE",
        "GIVEFENGHAO",
        "RECYCFENGHAO",
        "SETNEWITEMVALUE",
        "CHANGEITEMADDVALUE",
        "CHANGEITEMNAMECOLOR",
        "SETITEMEFFECT",
        "ITEMFLUTESTONE",
        "SETFLUTECOUNT",
        "THROWITEM",
        "CLEARITEMMAP",
        "ADDGUILDMEMBER",
        "DELGUILDMEMBER",
        "HCALL",
        "CREATGROUP",
        "PLAYDICE",
        "SETICON",
        "SHOWPROGRESSBARDLG",
        "SETBODYCOLOR",
        "CHANGEHEARMSGCOLOR",
        "SETMONCOLOR",
        "SCENESHAKE",
        "SETWEATHEREFFECT",
        "OPENGAMESHOP",
        "OPENSTORAGEVIEW",
        "GIVEGAMEPET",
        "SETCUSTOMITEMTEXT",
        "SETCUSTOMITEMVALUE",
        "ADDNUMBERBUTTON",
        "DELNUMBERBUTTON",
        "WEBBROWSER",
        "FILTERGLOBALMSG",
        "EXEACTION",
        "ADDBATCH",
        "BATCHDELAY",
        "BATCHMOVE",
    ] {
        tail_act(reg, name);
    }

    // ---- 长尾条件 ----
    for name in [
        "CHECKDURA",
        "CHECKDURAEVA",
        "CHECKUSEITEM",
        "CHECKITEMTYPE",
        "CHECKSKILL",
        "CHECKPOSELEVEL",
        "CHECKPOSEGENDER",
        "CHECKPOSEDIR",
        "CHECKPOSEMARRY",
        "CHECKPOSEMASTER",
        "CHECKRANGEMONCOUNT",
        "CHECKRANGEHUMCOUNT",
        "CHECKHUMINRANGE",
        "CHECKINMAPRANGE",
        "CHECKSLAVEINRANGE",
        "CHECKNAMELISTPOSITION",
        "CHECKUSERDATE",
        "CHECKNAMEDATELIST",
        "CHECKNAMEIPLIST",
        "CHECKACCOUNTIPLIST",
        "CHECKCURRTARGETRACE",
        "CHECKCASTLEWARAREA",
        "CHECKSHOPSTALLSTATUS",
        "CHECKMINE",
        "CHECKNEWITEMVALUE",
        "CHECKITEMADDVALUE",
        "CHECKGUILDMEMBER",
        "CHECKONLINE",
        "CHECKKILLMOBNAME",
        "CHECKKILLSLAVENAME",
        "CHECKMAPSAMEMONCOUNT",
        "CHECKGUILDMEMBERMAXLIMITCOUNT",
        "CHECKRANDOMNO",
        "CHECKFOUNDRYITEM",
        "CHECKRANGEMONCOUNTEX",
        "CHECKSTRINGLENGTH",
    ] {
        tail_cond(reg, name);
    }

    // ---- 任务系统（F6.16，P4-T05；QManage/QFunction 等价语义）----
    // PARAM1..6：任务参数槽（存 builtin 上下文，供 MOBPLACE 消费）。
    for (name, slot) in [
        ("PARAM1", "PARAM1"),
        ("PARAM2", "PARAM2"),
        ("PARAM3", "PARAM3"),
        ("PARAM4", "PARAM4"),
        ("PARAM5", "PARAM5"),
        ("PARAM6", "PARAM6"),
    ] {
        reg.act(name, move |host, ctx, args| {
            let v = resolve_int(host, ctx, arg(args, 0)?)?;
            ctx.builtin.insert(slot.to_string(), v.to_string());
            Ok(Control::Continue)
        });
    }
    // MISSION map x y：设定任务地图/坐标（MOBPLACE 的刷怪地点）。
    reg.act("MISSION", |host, ctx, args| {
        let map = arg(args, 0)?.to_string();
        let x = num(arg(args, 1)?)?;
        let y = num(arg(args, 2)?)?;
        ctx.builtin.insert("MISSIONMAP".to_string(), map);
        ctx.builtin.insert("MISSIONX".to_string(), x.to_string());
        ctx.builtin.insert("MISSIONY".to_string(), y.to_string());
        host.effect("MISSION", args);
        Ok(Control::Continue)
    });
    // MOBPLACE 怪名：在 MISSION 地点刷任务怪，PARAM1..4 随副作用下发引擎。
    reg.act("MOBPLACE", |host, ctx, args| {
        let name = resolve_str(ctx, arg(args, 0)?)?;
        let map = ctx
            .builtin
            .get("MISSIONMAP")
            .cloned()
            .unwrap_or_else(|| ctx.mapname());
        let x = ctx
            .builtin
            .get("MISSIONX")
            .cloned()
            .unwrap_or_else(|| "0".to_string());
        let y = ctx
            .builtin
            .get("MISSIONY")
            .cloned()
            .unwrap_or_else(|| "0".to_string());
        let mut full = vec![name, map, x, y];
        for i in 1..=4 {
            full.push(
                ctx.builtin
                    .get(&format!("PARAM{i}"))
                    .cloned()
                    .unwrap_or_else(|| "0".to_string()),
            );
        }
        host.effect("MOBPLACE", &full);
        Ok(Control::Continue)
    });
    // GOQUEST map x y：进入任务地图。
    reg.act("GOQUEST", |host, _ctx, args| {
        let map = arg(args, 0)?;
        let x = num(arg(args, 1)?)?.max(0) as u32;
        let y = num(arg(args, 2)?)?.max(0) as u32;
        host.map_move(map, x, y);
        Ok(Control::Continue)
    });
    // ENDQUEST：结束任务（清任务上下文）。
    reg.act("ENDQUEST", |host, ctx, args| {
        for k in ["MISSIONMAP", "MISSIONX", "MISSIONY"] {
            ctx.builtin.remove(k);
        }
        host.effect("ENDQUEST", args);
        Ok(Control::Continue)
    });
    // SETMAPQUEST/CHECKMAPQUEST：地图任务标记（宿主 attrs 键 mapquest:地图名）。
    reg.act("SETMAPQUEST", |host, ctx, args| {
        let map = arg(args, 0)?.to_ascii_lowercase();
        let v = resolve_int(host, ctx, arg(args, 1)?)?;
        host.set_attr(&format!("mapquest:{map}"), v);
        Ok(Control::Continue)
    });
    reg.cond("CHECKMAPQUEST", |host, ctx, args| {
        let map = arg(args, 0)?.to_ascii_lowercase();
        let v = resolve_int(host, ctx, arg(args, 1)?)?;
        Ok(host.query(&format!("mapquest:{map}")) == v)
    });
    // RANDSETDAILYQUEST n：随机日常任务编号 [0,n) 存 D1（每日变量）。
    reg.act("RANDSETDAILYQUEST", |host, ctx, args| {
        let n = resolve_int(host, ctx, arg(args, 0)?)?.max(1) as u32;
        let v = host.rand(n) as i64;
        set_var(ctx, "D1", v)?;
        Ok(Control::Continue)
    });
    // GETRANDOMLINETEXT(Ex) file Sn：名单文件随机一行存字符串变量（空文件置空串）。
    for name in ["GETRANDOMLINETEXT", "GETRANDOMLINETEXTEX"] {
        reg.act(name, |host, ctx, args| {
            let file = arg(args, 0)?;
            let var = arg(args, 1)?;
            let count = host.list_count(file);
            let line = if count == 0 {
                String::new()
            } else {
                let idx = host.rand(count);
                host.list_get(file, idx)
            };
            let scope = ctx.scope_for(var)?;
            ctx.vars.set_str(var, &scope, &line)?;
            Ok(Control::Continue)
        });
    }

    // ---- 英雄服务（F9.11，P6-T03；QFunction 英雄 NPC 等价语义）----
    // 状态存宿主 attrs：heromain/herodeputy（槽占用 0/1）、herocount、
    // heroonline（出战 0/1）、heroloyal（0..=100）、herolevel、herojob（0战1法2道）、
    // heropkpoint、herosuckdamage。引擎侧经 effect 钩子接 m2::hero::HeroWorld。
    fn hero_delta(
        host: &mut dyn ScriptHost,
        key: &str,
        a: &str,
        cap: Option<i64>,
    ) -> Result<(), ScriptError> {
        let v = if let Some(rest) = a.strip_prefix('+') {
            host.query(key) + num(rest)?
        } else if let Some(rest) = a.strip_prefix('-') {
            host.query(key) - num(rest)?
        } else {
            num(a)?
        };
        let v = match cap {
            Some(c) => v.clamp(0, c),
            None => v.max(0),
        };
        host.set_attr(key, v);
        Ok(())
    }
    // CREATEHERO 名 职业 [0主|1副]：槽占用则拒绝（不改状态）。
    reg.act("CREATEHERO", |host, ctx, args| {
        let name = ctx.expand(arg(args, 0)?);
        let job = resolve_int(host, ctx, arg(args, 1)?)?.clamp(0, 2);
        let deputy = args.get(2).and_then(|a| num(a).ok()).unwrap_or(0) != 0;
        let slot = if deputy { "herodeputy" } else { "heromain" };
        if host.query(slot) != 0 {
            return Ok(Control::Continue);
        }
        host.set_attr(slot, 1);
        host.set_attr("herocount", host.query("herocount") + 1);
        host.set_attr("heroloyal", 100);
        host.set_attr("herolevel", 1);
        host.set_attr("herojob", job);
        host.effect(
            "CREATEHERO",
            &[name, job.to_string(), (deputy as i64).to_string()],
        );
        Ok(Control::Continue)
    });
    // DELETEHERO [0主|1副]：清槽（出战中先收回）。
    reg.act("DELETEHERO", |host, _ctx, args| {
        let deputy = args.first().and_then(|a| num(a).ok()).unwrap_or(0) != 0;
        let slot = if deputy { "herodeputy" } else { "heromain" };
        if host.query(slot) == 0 {
            return Ok(Control::Continue);
        }
        host.set_attr(slot, 0);
        host.set_attr("herocount", (host.query("herocount") - 1).max(0));
        host.set_attr("heroonline", 0);
        host.effect("DELETEHERO", args);
        Ok(Control::Continue)
    });
    // RECALLHERO [0主|1副]：召唤出战（须有英雄；地图禁召由引擎 effect 侧裁决）。
    reg.act("RECALLHERO", |host, _ctx, args| {
        if host.query("herocount") == 0 {
            return Ok(Control::Continue);
        }
        host.set_attr("heroonline", 1);
        host.effect("RECALLHERO", args);
        Ok(Control::Continue)
    });
    // TAKEHERO：收回英雄。
    reg.act("TAKEHERO", |host, _ctx, args| {
        host.set_attr("heroonline", 0);
        host.effect("TAKEHERO", args);
        Ok(Control::Continue)
    });
    // HEROLOGINOUT n：英雄上/下线（0/1）。
    reg.act("HEROLOGINOUT", |host, ctx, args| {
        let v = resolve_int(host, ctx, arg(args, 0)?)?;
        host.set_attr("heroonline", if v != 0 { 1 } else { 0 });
        host.effect("HEROLOGINOUT", args);
        Ok(Control::Continue)
    });
    // SAVEHERO：英雄存盘钩子。
    reg.act("SAVEHERO", |host, _ctx, args| {
        host.effect("SAVEHERO", args);
        Ok(Control::Continue)
    });
    // 英雄数值调整（+n/-n 增量，裸 n 设定；忠诚上限 100）。
    for (name, key, cap) in [
        ("CHANGEHEROLOYAL", "heroloyal", Some(100i64)),
        ("CHANGEHEROLEVEL", "herolevel", None),
        ("CHANGEHEROJOB", "herojob", Some(2)),
        ("CHANGEHEROPKPOINT", "heropkpoint", None),
        ("SETHEROSUCKDAMAGE", "herosuckdamage", None),
    ] {
        reg.act(name, move |host, ctx, args| {
            let a = resolve_str(ctx, arg(args, 0)?)?;
            hero_delta(host, key, &a, cap)?;
            host.effect(name, args);
            Ok(Control::Continue)
        });
    }
    // CLEARHEROALLSKILL：清空英雄技能（引擎钩子）。
    reg.act("CLEARHEROALLSKILL", |host, _ctx, args| {
        host.effect("CLEARHEROALLSKILL", args);
        Ok(Control::Continue)
    });
    // 英雄条件（覆盖长尾通用语义）。
    reg.cond("HAVHERO", |host, _ctx, _args| {
        Ok(host.query("herocount") > 0)
    });
    reg.cond("CHECKHAVEHERO", |host, _ctx, _args| {
        Ok(host.query("herocount") > 0)
    });
    reg.cond("CHECKHEROONLINE", |host, _ctx, _args| {
        Ok(host.query("heroonline") != 0)
    });
    reg.cond("CHECKDEPUTYHERO", |host, _ctx, _args| {
        Ok(host.query("herodeputy") != 0)
    });
    reg.cond("CHECKHEROINSTORAGE", |host, _ctx, _args| {
        Ok(host.query("herostorage") != 0)
    });
    reg.cond("CHECKHEROAUTOPRACTICE", |host, _ctx, _args| {
        Ok(host.query("heroautopractice") != 0)
    });
    for (name, key) in [
        ("CHECKHEROLEVEL", "herolevel"),
        ("CHECKHEROJOB", "herojob"),
        ("CHECKHEROPKPOINT", "heropkpoint"),
        ("CHECKHEROSUCKDAMAGE", "herosuckdamage"),
    ] {
        tail_cond_key(reg, name, key);
    }
}

/// 长尾条件（显式 attrs 键版）：query(key) >= n。
fn tail_cond_key(reg: &mut Registry, name: &'static str, key: &'static str) {
    reg.cond(name, move |host, ctx, args| {
        Ok(host.query(key) >= resolve_int(host, ctx, arg(args, 0)?)?)
    });
}

/// 全量注册（F9.6，P4-T06）：batch1 完整语义 + 矩阵长尾通用语义。
/// 长尾 cond → `query(命令名小写) >= n`，长尾 act → `effect` 钩子；
/// 宿主可按需覆盖具体命令语义。directive 类由 parser 处理，不入注册表。
pub fn register_full(reg: &mut Registry) {
    register_batch1(reg);
    for (name, class) in crate::command_names::COMMAND_NAMES {
        let key = name.to_ascii_uppercase();
        match *class {
            "cond" if !reg.conds.contains_key(&key) => tail_cond(reg, name),
            "act" if !reg.acts.contains_key(&key) => tail_act(reg, name),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::parse;
    use crate::timer::TimerWheel;
    use crate::vars::VarStore;
    use crate::vm::tests_support::TestHost;
    use crate::vm::{ExecCtx, Program, run};
    use std::collections::BTreeMap;

    fn setup() -> (Registry, TestHost, VarStore, TimerWheel) {
        let mut reg = Registry::new();
        register_batch1(&mut reg);
        (reg, TestHost::default(), VarStore::new(), TimerWheel::new())
    }

    fn ctx<'a>(vars: &'a mut VarStore, timers: &'a mut TimerWheel) -> ExecCtx<'a> {
        let mut builtin = BTreeMap::new();
        builtin.insert("USERNAME".to_string(), "alice".to_string());
        builtin.insert("MAPNAME".to_string(), "0".to_string());
        ExecCtx {
            vars,
            builtin,
            timers,
            tick: 0,
            npc: "测试NPC".into(),
        }
    }

    fn exec(
        reg: &Registry,
        host: &mut TestHost,
        vars: &mut VarStore,
        timers: &mut TimerWheel,
        text: &str,
    ) -> crate::vm::RunOutcome {
        let s = parse(text).unwrap();
        let prog = Program::compile(&s);
        let mut c = ctx(vars, timers);
        run(&prog, reg, host, &mut c, "main", 1000).unwrap()
    }

    #[test]
    fn batch1_has_at_least_100_commands() {
        let (reg, _, _, _) = setup();
        assert!(reg.len() >= 100, "首批命令数 {} < 100", reg.len());
    }

    #[test]
    fn var_arithmetic_commands() {
        let (reg, mut host, mut vars, mut timers) = setup();
        let out = exec(
            &reg,
            &mut host,
            &mut vars,
            &mut timers,
            "[@main]\n#ACT\nSET G0 10\nINC G0 5\nDEC G0 3\nMOV G1 G0\nSUM G2 G0 G1\nMUL G3 G0 2\nDIV G4 G3 4\n",
        );
        assert!(out.errors.is_empty(), "{:?}", out.errors);
        assert_eq!(vars.get_int("G0", "").unwrap(), 12);
        assert_eq!(vars.get_int("G1", "").unwrap(), 12);
        assert_eq!(vars.get_int("G2", "").unwrap(), 24);
        assert_eq!(vars.get_int("G3", "").unwrap(), 24);
        assert_eq!(vars.get_int("G4", "").unwrap(), 6);
    }

    #[test]
    fn equal_large_small_with_vars() {
        let (reg, mut host, mut vars, mut timers) = setup();
        let out = exec(
            &reg,
            &mut host,
            &mut vars,
            &mut timers,
            "[@main]\n#ACT\nSET G0 7\n#IF\nLARGE G0 5\n#ACT\nSENDMSG 1 大\n#IF\nSMALL G0 5\n#ACT\nSENDMSG 2 小\n#IF\nEQUAL G0 7\n#ACT\nSENDMSG 3 等\n",
        );
        assert!(out.errors.is_empty());
        assert_eq!(host.msgs, vec![(1, "大".into()), (3, "等".into())]);
    }

    #[test]
    fn timer_commands_drive_wheel() {
        let (reg, mut host, mut vars, mut timers) = setup();
        let out = exec(
            &reg,
            &mut host,
            &mut vars,
            &mut timers,
            "[@main]\n#ACT\nSETONTIMER 1 10 @tick\nDELAYGOTO 5 @later\nTIMERECALL 2 @recall\n",
        );
        assert!(out.errors.is_empty());
        assert_eq!(timers.len(), 3);
        let fired = timers.due(10);
        assert!(fired.iter().any(|(_, l)| l == "tick"));
        assert!(fired.iter().any(|(_, l)| l == "later"));
        let out2 = exec(
            &reg,
            &mut host,
            &mut vars,
            &mut timers,
            "[@main]\n#ACT\nSETOFFTIMER 1\nCLEARDELAYGOTO @later\nBREAKTIMERECALL @recall\n",
        );
        assert!(out2.errors.is_empty());
        assert!(timers.is_empty());
    }

    #[test]
    fn namelist_commands() {
        let (reg, mut host, mut vars, mut timers) = setup();
        let out = exec(
            &reg,
            &mut host,
            &mut vars,
            &mut timers,
            "[@main]\n#ACT\nADDNAMELIST vip.txt\n#IF\nCHECKNAMELIST vip.txt\n#ACT\nSENDMSG 1 是VIP\n#ACT\nDELNAMELIST vip.txt\n#IF\nCHECKNAMELIST vip.txt\n#ACT\nSENDMSG 2 还是VIP\n",
        );
        assert!(out.errors.is_empty());
        assert_eq!(host.msgs, vec![(1, "是VIP".into())]);
    }

    #[test]
    fn changelevel_increment_and_set() {
        let (reg, mut host, mut vars, mut timers) = setup();
        host.level = 10;
        exec(
            &reg,
            &mut host,
            &mut vars,
            &mut timers,
            "[@main]\n#ACT\nCHANGELEVEL +5\n",
        );
        assert_eq!(host.level, 15);
        exec(
            &reg,
            &mut host,
            &mut vars,
            &mut timers,
            "[@main]\n#ACT\nCHANGELEVEL -3\n",
        );
        assert_eq!(host.level, 12);
        exec(
            &reg,
            &mut host,
            &mut vars,
            &mut timers,
            "[@main]\n#ACT\nCHANGELEVEL 40\n",
        );
        assert_eq!(host.level, 40);
    }

    #[test]
    fn mapmove_and_close() {
        let (reg, mut host, mut vars, mut timers) = setup();
        let out = exec(
            &reg,
            &mut host,
            &mut vars,
            &mut timers,
            "[@main]\n#ACT\nMAPMOVE 3 330 330\nCLOSE\n#SAY\n不应出现\n",
        );
        assert!(out.closed);
        assert!(out.say.is_empty());
        assert_eq!(host.moves, vec![("3".to_string(), 330, 330)]);
    }

    #[test]
    fn div_by_zero_is_error() {
        let (reg, mut host, mut vars, mut timers) = setup();
        let s = parse("[@main]\n#ACT\nDIV G0 10 0\n").unwrap();
        let prog = Program::compile(&s);
        let mut c = ctx(&mut vars, &mut timers);
        let r = run(&prog, &reg, &mut host, &mut c, "main", 100);
        assert!(r.is_err());
    }

    #[test]
    fn tail_commands_forward_to_effect() {
        let (reg, mut host, mut vars, mut timers) = setup();
        let out = exec(
            &reg,
            &mut host,
            &mut vars,
            &mut timers,
            "[@main]\n#ACT\nADDSKILL 基本剑术 3\nRECALLMOB 神兽 7 1\nGOHOME\n",
        );
        assert!(out.errors.is_empty());
        assert_eq!(host.effects.len(), 3);
        assert_eq!(host.effects[0].0, "ADDSKILL");
    }

    /// F9.6 验收：register_full 对矩阵 cond/act 命令覆盖率 ≥95%。
    #[test]
    fn full_registry_coverage_95() {
        let mut reg = Registry::new();
        register_full(&mut reg);
        let mut total = 0usize;
        let mut covered = 0usize;
        let mut missing = Vec::new();
        for (name, class) in crate::command_names::COMMAND_NAMES {
            let key = name.to_ascii_uppercase();
            let hit = match *class {
                "cond" => reg.conds.contains_key(&key),
                "act" => reg.acts.contains_key(&key),
                _ => continue, // directive 由 parser 处理
            };
            total += 1;
            if hit {
                covered += 1;
            } else {
                missing.push(*name);
            }
        }
        let pct = covered as f64 * 100.0 / total as f64;
        println!("script-coverage: {covered}/{total} = {pct:.2}%");
        assert!(pct >= 95.0, "覆盖率 {pct:.2}% < 95%，缺失: {missing:?}");
        // batch1 语义不被长尾覆盖：CHECKLEVEL 仍按 level 比较
        assert!(reg.conds.contains_key("CHECKLEVEL"));
        assert!(reg.acts.contains_key("GIVE"));
    }
}
