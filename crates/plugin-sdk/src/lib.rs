//! openm2-plugin-sdk：WASM 插件 C ABI（F9.14/F9.15/F9.16，P4-T08）。
//!
//! ABI v1（wasm32，线性内存共享 UTF-8 字符串）：
//! - 插件导出：`openm2_abi_version() -> i32`（必须 = 1）、
//!   `openm2_subscriptions() -> i32`（事件位掩码）、
//!   `openm2_on_event(kind: i32, ptr: i32, len: i32) -> i32`（1=已处理）。
//! - 宿主导入（模块名 `openm2`）：`query(ptr,len)->i64`、`add_gold(i64)`、
//!   `give_item(ptr,len,count)->i32`、`send_msg(channel,ptr,len)`、`log(ptr,len)`。
//! - 事件 payload：UTF-8，`\t` 分隔字段（见 [`encode_payload`]/[`parse_payload`]）。
//!
//! 本 crate 无第三方依赖，可直接编译到 wasm32-unknown-unknown 供插件使用。

/// ABI 版本号。
///
/// 版本化策略：主版本号变更代表不兼容变更（导出/导入签名或 payload 格式变化），
/// 宿主只加载 `MIN_ABI_VERSION..=ABI_VERSION` 范围内的插件；v1 内新事件类型必须
/// 以新增导入/新增事件位的方式追加，不得改变已有语义。
pub const ABI_VERSION: i32 = 1;

/// 宿主可加载的最小 ABI 版本。
pub const MIN_ABI_VERSION: i32 = 1;

/// 插件声明的 ABI 版本是否可被当前宿主加载（v1 内兼容窗口）。
pub const fn is_compatible(found: i32) -> bool {
    found >= MIN_ABI_VERSION && found <= ABI_VERSION
}

/// 事件类型（F9.16：登录/升级/击杀/交易）。
pub const EVENT_LOGIN: i32 = 1;
pub const EVENT_LEVELUP: i32 = 2;
pub const EVENT_KILL: i32 = 3;
pub const EVENT_TRADE: i32 = 4;

/// 订阅位掩码。
pub const SUB_LOGIN: i32 = 1 << 0;
pub const SUB_LEVELUP: i32 = 1 << 1;
pub const SUB_KILL: i32 = 1 << 2;
pub const SUB_TRADE: i32 = 1 << 3;
pub const SUB_ALL: i32 = SUB_LOGIN | SUB_LEVELUP | SUB_KILL | SUB_TRADE;

/// 事件 kind → 订阅位。
pub const fn sub_bit(kind: i32) -> i32 {
    match kind {
        EVENT_LOGIN => SUB_LOGIN,
        EVENT_LEVELUP => SUB_LEVELUP,
        EVENT_KILL => SUB_KILL,
        EVENT_TRADE => SUB_TRADE,
        _ => 0,
    }
}

/// 事件名（日志/面板用）。
pub const fn event_name(kind: i32) -> &'static str {
    match kind {
        EVENT_LOGIN => "login",
        EVENT_LEVELUP => "levelup",
        EVENT_KILL => "kill",
        EVENT_TRADE => "trade",
        _ => "unknown",
    }
}

/// payload 编码：字段以 `\t` 连接（字段内不得含 `\t`）。
pub fn encode_payload(fields: &[&str]) -> String {
    fields.join("\t")
}

/// payload 解码。
pub fn parse_payload(payload: &str) -> Vec<&str> {
    if payload.is_empty() {
        Vec::new()
    } else {
        payload.split('\t').collect()
    }
}

/// 插件侧导出宏（wasm32 Rust 插件用；WAT 插件手写同名导出即可）。
///
/// ```ignore
/// openm2_plugin_sdk::openm2_plugin! {
///     subscriptions: SUB_LEVELUP,
///     on_event: |kind, payload| { /* 调用宿主导入 */ 1 }
/// }
/// ```
#[macro_export]
macro_rules! openm2_plugin {
    (subscriptions: $subs:expr, on_event: $handler:expr) => {
        #[no_mangle]
        pub extern "C" fn openm2_abi_version() -> i32 {
            $crate::ABI_VERSION
        }
        #[no_mangle]
        pub extern "C" fn openm2_subscriptions() -> i32 {
            $subs
        }
        #[no_mangle]
        pub extern "C" fn openm2_on_event(kind: i32, ptr: i32, len: i32) -> i32 {
            let handler: fn(i32, &str) -> i32 = $handler;
            // 插件侧从线性内存读取 payload（wasm32 指针即线性地址）。
            let payload = unsafe {
                let slice = core::slice::from_raw_parts(ptr as *const u8, len as usize);
                core::str::from_utf8_unchecked(slice)
            };
            handler(kind, payload)
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn payload_roundtrip() {
        let p = encode_payload(&["张三", "35", "1000"]);
        assert_eq!(parse_payload(&p), vec!["张三", "35", "1000"]);
        assert!(parse_payload("").is_empty());
        assert_eq!(parse_payload("solo"), vec!["solo"]);
    }

    #[test]
    fn sub_bits_cover_all_events() {
        for k in [EVENT_LOGIN, EVENT_LEVELUP, EVENT_KILL, EVENT_TRADE] {
            assert_ne!(sub_bit(k), 0);
            assert_eq!(SUB_ALL & sub_bit(k), sub_bit(k));
        }
        assert_eq!(sub_bit(99), 0);
        assert_eq!(event_name(EVENT_KILL), "kill");
        assert_eq!(event_name(99), "unknown");
    }

    #[test]
    fn abi_version_window() {
        assert!(is_compatible(ABI_VERSION));
        assert!(is_compatible(1));
        assert!(!is_compatible(0));
        assert!(!is_compatible(-1));
        assert!(!is_compatible(ABI_VERSION + 1));
        assert!(!is_compatible(99));
    }

    #[test]
    fn bits_are_distinct() {
        let bits = [SUB_LOGIN, SUB_LEVELUP, SUB_KILL, SUB_TRADE];
        for (i, a) in bits.iter().enumerate() {
            for b in &bits[i + 1..] {
                assert_eq!(a & b, 0);
            }
        }
    }
}
