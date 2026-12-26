//! 注册字段校验策略（P1-T05；负值码对齐 login.md §3.1，FUN_0055e174 证据）。
//!
//! 净室：按规格文档的校验语义独立实现，不翻译反编译代码。
//! P1 覆盖已确证码：-2/-22/-4/-5/-6/-18/-19/-20/-21 与字符集 -7；
//! -8..-17 的逐字段细分待 Q5 闭环后补（login.md §8）。

use crate::config::LoginConfig;

/// 注册请求字段（对应 CM_ADDNEWUSER 正文拆分）。
#[derive(Debug, Clone)]
pub struct Registration<'a> {
    pub account: &'a str,
    pub password: &'a str,
    pub quiz1: &'a str,
    pub answer1: &'a str,
    pub quiz2: &'a str,
    pub answer2: &'a str,
}

/// 账号/口令合法字符集（ASCII 字母数字下划线；LFM2 客户端输入域）。
fn charset_ok(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

fn all_same_char(s: &str) -> bool {
    let mut it = s.chars();
    match it.next() {
        Some(first) => it.all(|c| c == first),
        None => false,
    }
}

/// 校验注册字段；失败返回负值码（经 505 返回，login.md §3.1）。
pub fn validate_registration(cfg: &LoginConfig, reg: &Registration<'_>) -> Result<(), i32> {
    // 长度下限
    if reg.account.len() < 4 {
        return Err(-2);
    }
    if reg.password.len() < 3 {
        return Err(-22);
    }
    // 字符集（-7：账号；其余字段细分待 Q5）
    if !charset_ok(reg.account)
        || !charset_ok(reg.password)
        || !charset_ok(reg.quiz1)
        || !charset_ok(reg.answer1)
        || !charset_ok(reg.quiz2)
        || !charset_ok(reg.answer2)
    {
        return Err(-7);
    }
    // 口令==账号（开关 DisableIDSamePassword）
    if cfg.disable_id_same_password && reg.password.eq_ignore_ascii_case(reg.account) {
        return Err(-4);
    }
    // 密保答案==账号（开关 DisableQuizSameAnswer；-5/-6 对应两组）
    if cfg.disable_quiz_same_answer {
        if reg.answer1.eq_ignore_ascii_case(reg.account) {
            return Err(-5);
        }
        if reg.answer2.eq_ignore_ascii_case(reg.account) {
            return Err(-6);
        }
    }
    // 口令构成限制（各自独立开关）
    if cfg.disable_password_same_chr && all_same_char(reg.password) {
        return Err(-18);
    }
    if cfg.disable_password_all_num && reg.password.bytes().all(|b| b.is_ascii_digit()) {
        return Err(-19);
    }
    if cfg.disable_password_all_letter && reg.password.bytes().all(|b| b.is_ascii_alphabetic()) {
        return Err(-20);
    }
    Ok(())
}

/// 禁用词检查（-21）；列表由配置注入，P1 默认空。
pub fn check_banned_words(words: &[String], reg: &Registration<'_>) -> Result<(), i32> {
    let fields = [
        reg.account,
        reg.password,
        reg.quiz1,
        reg.answer1,
        reg.quiz2,
        reg.answer2,
    ];
    for w in words {
        if w.is_empty() {
            continue;
        }
        if fields.iter().any(|f| f.contains(w.as_str())) {
            return Err(-21);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reg<'a>() -> Registration<'a> {
        Registration {
            account: "tester01",
            password: "pass123",
            quiz1: "quizone",
            answer1: "answerone",
            quiz2: "quiztwo",
            answer2: "answertwo",
        }
    }

    fn all_on() -> LoginConfig {
        LoginConfig {
            disable_id_same_password: true,
            disable_quiz_same_answer: true,
            disable_password_same_chr: true,
            disable_password_all_num: true,
            disable_password_all_letter: true,
            ..Default::default()
        }
    }

    #[test]
    fn valid_registration_passes() {
        assert_eq!(validate_registration(&all_on(), &reg()), Ok(()));
    }

    #[test]
    fn length_limits() {
        let mut r = reg();
        r.account = "abc";
        assert_eq!(validate_registration(&all_on(), &r), Err(-2));
        r.account = "tester01";
        r.password = "ab";
        assert_eq!(validate_registration(&all_on(), &r), Err(-22));
    }

    #[test]
    fn charset_rejected() {
        let mut r = reg();
        r.account = "bad name";
        assert_eq!(validate_registration(&all_on(), &r), Err(-7));
        r.account = "tester01";
        r.answer1 = "有中文";
        assert_eq!(validate_registration(&all_on(), &r), Err(-7));
    }

    #[test]
    fn same_as_account_switches() {
        let mut r = reg();
        r.password = "Tester01";
        assert_eq!(validate_registration(&all_on(), &r), Err(-4));
        // 开关关闭则放行（长度/构成仍合法）
        let off = LoginConfig::default();
        assert_eq!(validate_registration(&off, &r), Ok(()));
        r.password = "pass123";
        r.answer1 = "tester01";
        assert_eq!(validate_registration(&all_on(), &r), Err(-5));
        r.answer1 = "answerone";
        r.answer2 = "TESTER01";
        assert_eq!(validate_registration(&all_on(), &r), Err(-6));
    }

    #[test]
    fn password_composition_switches() {
        let mut r = reg();
        r.password = "aaaaaaa";
        assert_eq!(validate_registration(&all_on(), &r), Err(-18));
        r.password = "1234567";
        assert_eq!(validate_registration(&all_on(), &r), Err(-19));
        r.password = "abcdefg";
        assert_eq!(validate_registration(&all_on(), &r), Err(-20));
        // 混合放行
        r.password = "abc1234";
        assert_eq!(validate_registration(&all_on(), &r), Ok(()));
        // 各开关独立：只开纯数字限制时纯字母放行
        let only_num = LoginConfig {
            disable_password_all_num: true,
            ..Default::default()
        };
        r.password = "abcdefg";
        assert_eq!(validate_registration(&only_num, &r), Ok(()));
    }

    #[test]
    fn banned_words() {
        let words = vec!["admin".to_string(), "gm01".to_string()];
        let mut r = reg();
        assert_eq!(check_banned_words(&words, &r), Ok(()));
        r.account = "admin001";
        assert_eq!(check_banned_words(&words, &r), Err(-21));
        r.account = "tester01";
        r.quiz2 = "gm01";
        assert_eq!(check_banned_words(&words, &r), Err(-21));
        assert_eq!(check_banned_words(&[], &r), Ok(()));
    }
}
