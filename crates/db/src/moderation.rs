//! 名字过滤 / 拒绝列表 / 禁言封禁开关组（P3-T02，F7.9/F7.10）。
//!
//! 净室：列表文件**格式**参考 LFM2（每行一条，`#`/`;` 注释，空行忽略；
//! 见 D:\MirServer\DBServer\FilterNewHumanNameString.txt 等，仅格式不复制数据）。
//! 内容为 OpenM2 自建 ASCII 测试数据；正式 GBK 词表由 import 边界转 UTF-8（§2.5）。
//! 本模块纯逻辑无 IO：列表文本由调用方读入（文件路径解析属 platform/import 层）。

use std::collections::HashSet;

/// 解析列表文本：每行一条，trim，忽略空行与 `#`/`;` 注释，统一小写。
fn parse_lines(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#') && !l.starts_with(';'))
        .map(|l| l.to_ascii_lowercase())
        .collect()
}

/// 名字过滤器（F7.9）：建角/排行名字含任一过滤词即拒绝（大小写不敏感子串）。
/// 对应 LFM2 FilterNewHumanNameString / FilterRankingNameString 两组词表。
#[derive(Debug, Clone, Default)]
pub struct NameFilter {
    new_human: Vec<String>,
    ranking: Vec<String>,
}

impl NameFilter {
    /// 从两组词表文本构建（任一组可为空串）。
    pub fn from_lists(new_human: &str, ranking: &str) -> Self {
        Self {
            new_human: parse_lines(new_human),
            ranking: parse_lines(ranking),
        }
    }

    fn hits(words: &[String], name: &str) -> bool {
        let lower = name.to_ascii_lowercase();
        words.iter().any(|w| lower.contains(w.as_str()))
    }

    /// 建角名检查：true=拒绝。
    pub fn blocks_new_human(&self, name: &str) -> bool {
        Self::hits(&self.new_human, name)
    }

    /// 排行榜名检查：true=拒绝（如 GM/管理类称号不得上榜）。
    pub fn blocks_ranking(&self, name: &str) -> bool {
        Self::hits(&self.ranking, name)
    }

    pub fn is_empty(&self) -> bool {
        self.new_human.is_empty() && self.ranking.is_empty()
    }
}

/// 拒绝列表组（F7.10）：账号/角色名/IP/IP 段/机器码。
/// 对应 LFM2 DenyAccountList / DenyChrNameList / DenyIPAddrList /
/// DenyIPLocalList / DenyMachineIDList（Mir200/Envir）与网关 BlockIPList。
#[derive(Debug, Clone, Default)]
pub struct DenyLists {
    accounts: HashSet<String>,
    chr_names: HashSet<String>,
    ips: HashSet<String>,
    /// IP 段前缀（DenyIPLocalList 语义：如 `10.0.` 匹配整段）。
    ip_prefixes: Vec<String>,
    machine_ids: HashSet<String>,
}

impl DenyLists {
    pub fn from_lists(
        accounts: &str,
        chr_names: &str,
        ips: &str,
        ip_local: &str,
        machine_ids: &str,
    ) -> Self {
        Self {
            accounts: parse_lines(accounts).into_iter().collect(),
            chr_names: parse_lines(chr_names).into_iter().collect(),
            ips: parse_lines(ips).into_iter().collect(),
            ip_prefixes: parse_lines(ip_local),
            machine_ids: parse_lines(machine_ids).into_iter().collect(),
        }
    }

    pub fn denies_account(&self, name: &str) -> bool {
        self.accounts.contains(&name.to_ascii_lowercase())
    }

    pub fn denies_chr_name(&self, name: &str) -> bool {
        self.chr_names.contains(&name.to_ascii_lowercase())
    }

    /// IP 检查：精确表 + 段前缀表（大小写不敏感；IPv4 文本比较）。
    pub fn denies_ip(&self, ip: &str) -> bool {
        self.denies_ip_exact(ip) || self.denies_ip_prefix(ip)
    }

    /// 仅精确表（DenyIPAddrList 开关独立控制）。
    pub fn denies_ip_exact(&self, ip: &str) -> bool {
        self.ips.contains(&ip.to_ascii_lowercase())
    }

    /// 仅段前缀表（DenyIPLocalList 开关独立控制）。
    pub fn denies_ip_prefix(&self, ip: &str) -> bool {
        let lower = ip.to_ascii_lowercase();
        self.ip_prefixes
            .iter()
            .any(|p| lower.starts_with(p.as_str()))
    }

    pub fn denies_machine(&self, id: &str) -> bool {
        self.machine_ids.contains(&id.to_ascii_lowercase())
    }

    pub fn is_empty(&self) -> bool {
        self.accounts.is_empty()
            && self.chr_names.is_empty()
            && self.ips.is_empty()
            && self.ip_prefixes.is_empty()
            && self.machine_ids.is_empty()
    }
}

/// 禁言/封禁开关组（F7.10）：LFM2 配置组语义全映射，默认全开（安全侧）。
/// 键名对应 Mir200 !Setup.txt / DBServer dbsrc.ini 的过滤开关族。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModerationSwitches {
    /// 建角名字过滤开关（FilterNewHumanName）。
    pub filter_new_human_name: bool,
    /// 排行榜名字过滤开关（FilterRankingName）。
    pub filter_ranking_name: bool,
    /// 账号拒绝列表开关（DenyAccountList）。
    pub deny_account: bool,
    /// 角色名拒绝列表开关（DenyChrNameList）。
    pub deny_chr_name: bool,
    /// IP 拒绝列表开关（DenyIPAddrList）。
    pub deny_ip: bool,
    /// IP 段拒绝列表开关（DenyIPLocalList）。
    pub deny_ip_local: bool,
    /// 机器码拒绝列表开关（DenyMachineIDList）。
    pub deny_machine_id: bool,
    /// 禁言列表开关（DisableSendMsgList：名单内角色禁止发言）。
    pub disable_send_msg: bool,
}

impl Default for ModerationSwitches {
    fn default() -> Self {
        Self {
            filter_new_human_name: true,
            filter_ranking_name: true,
            deny_account: true,
            deny_chr_name: true,
            deny_ip: true,
            deny_ip_local: true,
            deny_machine_id: true,
            disable_send_msg: true,
        }
    }
}

///  moderation 门面：开关组 + 词表 + 拒绝列表 + 禁言名单的组合判定。
#[derive(Debug, Clone, Default)]
pub struct Moderation {
    pub switches: ModerationSwitches,
    pub names: NameFilter,
    pub deny: DenyLists,
    /// DisableSendMsgList：禁言角色名集合（小写）。
    muted_names: HashSet<String>,
}

impl Moderation {
    pub fn new(switches: ModerationSwitches, names: NameFilter, deny: DenyLists) -> Self {
        Self {
            switches,
            names,
            deny,
            muted_names: HashSet::new(),
        }
    }

    /// 加载禁言名单文本（DisableSendMsgList 格式）。
    pub fn with_muted_names(mut self, text: &str) -> Self {
        self.muted_names = parse_lines(text).into_iter().collect();
        self
    }

    /// 建角名是否被拒（开关 + 词表 + 角色名拒绝列表）。
    pub fn rejects_new_name(&self, name: &str) -> bool {
        (self.switches.filter_new_human_name && self.names.blocks_new_human(name))
            || (self.switches.deny_chr_name && self.deny.denies_chr_name(name))
    }

    /// 排行名是否被拒。
    pub fn rejects_ranking_name(&self, name: &str) -> bool {
        self.switches.filter_ranking_name && self.names.blocks_ranking(name)
    }

    /// 登录是否被拒（账号/IP/机器码拒绝列表；machine_id 空串=未提供，跳过）。
    pub fn rejects_login(&self, account: &str, ip: &str, machine_id: &str) -> bool {
        (self.switches.deny_account && self.deny.denies_account(account))
            || (self.switches.deny_ip && self.deny.denies_ip_exact(ip))
            || (self.switches.deny_ip_local && self.deny.denies_ip_prefix(ip))
            || (self.switches.deny_machine_id
                && !machine_id.is_empty()
                && self.deny.denies_machine(machine_id))
    }

    /// 角色是否被禁言（名单开关 + 名单命中；到期时间由 db 列另行判定）。
    pub fn is_muted_name(&self, chr_name: &str) -> bool {
        self.switches.disable_send_msg && self.muted_names.contains(&chr_name.to_ascii_lowercase())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn name_filter_two_groups_case_insensitive() {
        let f = NameFilter::from_lists("# comment\nadmin\n; semi\ngm\n\n", "GM\nrank-ban\n");
        assert!(f.blocks_new_human("xAdminY"));
        assert!(f.blocks_new_human("GM01"));
        assert!(!f.blocks_new_human("hero"));
        assert!(f.blocks_ranking("gm01"));
        assert!(f.blocks_ranking("Rank-Ban"));
        assert!(!f.blocks_ranking("admin")); // 建角词不影响排行组
        assert!(!f.is_empty());
        assert!(NameFilter::default().is_empty());
        assert!(!NameFilter::default().blocks_new_human("admin"));
    }

    #[test]
    fn deny_lists_exact_and_prefix() {
        let d = DenyLists::from_lists(
            "BadAcc\n",
            "BadChr\n",
            "1.2.3.4\n",
            "10.0.\n192.168.1.\n",
            "MACHINE-X\n",
        );
        assert!(d.denies_account("badacc"));
        assert!(!d.denies_account("goodacc"));
        assert!(d.denies_chr_name("BADCHR"));
        assert!(d.denies_ip("1.2.3.4"));
        assert!(d.denies_ip("10.0.99.7")); // 段前缀
        assert!(d.denies_ip("192.168.1.250"));
        assert!(!d.denies_ip("10.1.0.1"));
        assert!(d.denies_machine("machine-x"));
        assert!(!d.denies_machine("machine-y"));
        assert!(DenyLists::default().is_empty());
    }

    #[test]
    fn switches_gate_each_list_independently() {
        let names = NameFilter::from_lists("admin", "gm");
        let deny = DenyLists::from_lists("badacc", "badchr", "1.2.3.4", "10.0.", "m-x");
        let all_on = Moderation::new(ModerationSwitches::default(), names.clone(), deny.clone())
            .with_muted_names("MutedGuy\n");
        assert!(all_on.rejects_new_name("admin01"));
        assert!(all_on.rejects_new_name("badchr"));
        assert!(all_on.rejects_ranking_name("gm01"));
        assert!(all_on.rejects_login("badacc", "9.9.9.9", ""));
        assert!(all_on.rejects_login("ok", "1.2.3.4", ""));
        assert!(all_on.rejects_login("ok", "10.0.0.1", ""));
        assert!(all_on.rejects_login("ok", "9.9.9.9", "m-x"));
        assert!(!all_on.rejects_login("ok", "9.9.9.9", "")); // 空机器码跳过
        assert!(all_on.is_muted_name("mutedguy"));
        assert!(!all_on.is_muted_name("hero"));

        // 逐项关闭：对应检查放行，其余仍生效
        let off = ModerationSwitches {
            filter_new_human_name: false,
            filter_ranking_name: false,
            deny_account: false,
            deny_chr_name: false,
            deny_ip: false,
            deny_ip_local: false,
            deny_machine_id: false,
            disable_send_msg: false,
        };
        let none = Moderation::new(off, names, deny).with_muted_names("MutedGuy\n");
        assert!(!none.rejects_new_name("admin01"));
        assert!(!none.rejects_new_name("badchr"));
        assert!(!none.rejects_ranking_name("gm01"));
        assert!(!none.rejects_login("badacc", "1.2.3.4", "m-x"));
        assert!(!none.is_muted_name("mutedguy"));

        // 单开 IP 段：精确 IP 关、段开 → 段仍拒
        let only_local = ModerationSwitches {
            deny_ip: false,
            deny_ip_local: true,
            ..ModerationSwitches::default()
        };
        let m = Moderation::new(
            only_local,
            NameFilter::default(),
            DenyLists::from_lists("", "", "1.2.3.4", "10.0.", ""),
        );
        assert!(m.rejects_login("ok", "10.0.0.1", ""));
        assert!(!m.rejects_login("ok", "1.2.3.4", ""));
    }
}
