# OpenM2 FEATURES 功能矩阵（唯一需求源）

> 格式（详细规划 §10.1）：`- [ ] F<n>.<m> 描述 | tests: <测试名列表或 —> | <任务ID>`。
> 规则：`[x]`（已验收）必须带非空 tests 且 CI 能定位到通过的测试；由 `cargo run -p xtask -- features-check` 机械校验。
> 依据：路线规划 §1 功能矩阵（F1–F13）+ 详细规划 §9 任务表。全部初始未验收；tests 列写规划测试名，未定则 —。
> 净室纪律（§1.3）：不复制 LFM2 二进制/密钥/版权素材/脚本原文；测试语料自写等价样例。

## F1 总控/进程编排（GameCenter → openm2-center）

- [x] F1.1 进程拉起（gate/login/db/m2/log 编排） | tests: center::supervisor::tests（spawn/退避）, topology::tests::one_click_zone_expansion | P1-T08
- [x] F1.2 健康检查与心跳上报 | tests: center::supervisor::tests::tcp_health_probe, metrics::tests::health_report_aggregation | P1-T08
- [x] F1.3 kill 进程自动拉活 | tests: center::supervisor::tests::killed_process_is_restarted（PID 判别） | P1-T08, P3-T05
- [x] F1.4 多区配置（GateList.ini / DBPort0..8 语义映射） | tests: center::topology::tests::gate_list_semantic_mapping, valid_multizone_topology | P3-T05
- [x] F1.5 端口拓扑自检（SelGate 5100 vs M2 GatePort 5000 差异对齐） | tests: center::topology::tests（detects_port_conflict/detects_bad_index/topology_json_roundtrip） | P3-T05
- [x] F1.6 端口冲突启动报错 | tests: center::topology::tests::occupied_port_detected_at_startup；main --topology 违规 exit 2 | P3-T05
- [x] F1.7 一键开区流程（拓扑→服务清单展开） | tests: center::topology::tests::one_click_zone_expansion | P3-T05
- [x] F1.8 UI 总控面板（进程启停/健康/多区切换/拓扑图） | tests: ui::control_panel::tests::rows_dots_and_toggle_buttons_exist, ui::control_panel::tests::stop_press_marks_down_and_updates_summary, ui::control_panel::tests::degraded_scene_db_down | P2-T11, P3-T06
- [x] F1.9 Prometheus 指标与健康上报（exposition 生成；admin-api /metrics 路由 P3-T06 接线） | tests: center::metrics::tests（exposition_format/label_escaping） | P3-T05
- [x] F1.10 进程优雅停机与退出存盘联动 | tests: m2::save::tests::periodic_flush_and_shutdown_flush | P2-T08

## F2 账号认证（LoginSrv → openm2-login）

- [x] F2.1 注册（EnableMakingID 开关） | tests: login::service::tests::register_login_flow, login::service::tests::registration_disabled_and_validation | P1-T05
- [x] F2.2 登录认证（argon2 校验） | tests: login::service::tests::register_login_flow, login::service::tests::unknown_account_and_ban, db::password::tests::hash_verify_roundtrip | P1-T05
- [x] F2.3 修改密码 | tests: login::service::tests::change_password_flow, db::account::tests::change_password_and_l2 | P1-T05
- [x] F2.4 二级密码 | tests: login::service::tests::l2_password_flow, db::account::tests::change_password_and_l2 | P1-T05
- [x] F2.5 密保问答 | tests: login::service::tests::getback_password_flow | P1-T05
- [x] F2.6 密码策略开关组（长度/复杂度/试错锁定） | tests: login::service::tests::wrong_password_counts_to_lockout, login::service::tests::registration_disabled_and_validation, login::service::tests::rate_limit_3000ms | P1-T05
- [x] F2.7 账号解锁（UnLockAccount 语义） | tests: db::account::tests::login_record_error_count_ban（unlock 后 ban_until 归零） | P1-T05
- [x] F2.8 实名认证 URL 对接 | tests: login::certification::tests::config_maps_ten_keys, build_request_get_and_appcode_header, judge_dot_path_both_fields, verify_full_flow_and_guards（样本 Logsrv.ini 10 键映射 + GET/APPCODE 头构造 + result.res 点路径判定；可插拔 CertTransport 不内置端点/凭据；login.md §10） | P1-T05
- [x] F2.9 防沉迷标记与开关 | tests: login::addiction::tests::switch_off_always_disabled, login::addiction::tests::thresholds_boundary, login::addiction::tests::config_switch_maps_from_ini（LoginOk.addiction 接线；净室自定分级，阈值标注） | P1-T05
- [x] F2.10 封禁到期与解封 | tests: login::service::tests::unknown_account_and_ban, db::account::tests::login_record_error_count_ban | P3-T02
- [x] F2.11 注册/最后登录 IP+时间记录 | tests: db::account::tests::login_record_error_count_ban, db::account::tests::create_get_verify_delete | P1-T05
- [x] F2.12 Logsrv.ini 前 40 开关逐项映射 | tests: login::config::tests::switch_matrix_first40（39 键全落点，ControlPassword 不导入；端口/地址/布尔/数值四组矩阵） | P1-T05
- [x] F2.13 ControlPassword 监控口令（:3000，不内置出厂值，配置提供；等价文本协议，原 wire 实连延后） | tests: admin-api::legacy::tests::auth_state_machine, admin-api::legacy::tests::tcp_roundtrip | P1-T05, P3-T08
- [x] F2.14 IDS 端口 :5600 与 M2 联动 | tests: login::ids::tests（6 例：certify/check/封禁/在线数汇总/坏行/洪水）+ replay/login/ids_0001_certify_online, ids_0002_errors（diff=0）；login.md §8 | P1-T05
- [x] F2.15 import-accounts 旧库迁移（强制首登改密，ADR） | tests: db::import_accounts::tests::import_forces_first_login_change, db::import_accounts::tests::import_idempotent_second_run, db::import_accounts::tests::packed_ip_conversion（旧 SQLite Account 表→argon2id 重哈希+must_change_pw=1；禁用/重名/无效跳过；CLI openm2-db import-accounts 真实样本 ApexID.DB 冒烟通过） | P1-T05
- [x] F2.16 远程账号管理协议兼容层（等价协议 v0，docs/protocol/remote-admin.md；原工具实连验收延后） | tests: admin_api_legacy_account_tests | P3-T08
- [x] F2.17 UI 账号管理页（查询/封禁/改密操作位；批量与真实数据接线 P3 后续） | tests: ui::account_admin::tests（3 项）+ headless accounts.png/accounts_tree.json | P3-T06
- [x] F2.18 admin-api 账号查询端点 + OpenAPI 契约 | tests: admin_api::tests::account_view_sanitized, admin_api::tests::account_not_found_404, admin_api::tests::bearer_auth_enforced, admin_api::tests::openapi_contract_matches_response | P1-T11

## F3 登录网关（LoginGate → openm2-gate --mode login）

- [x] F3.1 客户端 :7000 接入与帧转发 → LoginSrv :5500（实机回放语料延后） | tests: gate::login::tests::greeting_27_chars_with_wave, gate::login::tests::version_check_501_502, gate::login::tests::register_then_login_over_tcp, gate::forward::tests::forward_echo_roundtrip | P1-T06
- [x] F3.2 CC 防御（连接频率限制） | tests: gate::login::tests::cc_burst_disconnects, net::rate::tests::token_bucket_burst_and_refill | P1-T06
- [x] F3.3 每 IP 连接数/速率限制 | tests: gate::login::tests::per_ip_cap_rejects_second, net::listener::tests::per_ip_cap_rejects_and_releases, net::rate::tests::ip_limiter_cap_and_release | P1-T06
- [x] F3.4 封包尺寸检查 | tests: gate::guard::tests::packet_size_limit, gate::forward::tests::kick_over_packet_size | P1-T06
- [x] F3.5 Config.ini [login] 开关组映射 | tests: login::config::tests::parse_lfm2_style_ini, login::config::tests::case_insensitive_and_comments, login::config::tests::defaults_are_safe_side | P1-T06, P1-T10
- [x] F3.6 断线清理与会话回收 | tests: gate::forward::tests::null_session_timeout, net::session::tests::backpressure_disconnect_on_full | P1-T06
- [x] F3.7 背压策略（bounded channel 满断连） | tests: net::session::tests::backpressure_disconnect_on_full, net::session::tests::backpressure_drop_oldest | P1-T03
- [x] F3.8 1k 连接压测不崩 | tests: net::stress::thousand_connections_echo_no_crash（1000 并发连接各发一帧收 echo 全成功 + 0 拒绝；P1-T03 5652c76） | P1-T03

## F4 角色网关（SelGate → openm2-gate --mode sel）

- [x] F4.1 客户端 :7100 接入与转发 → M2 :5100（sel 模式透明转发；实机回放延后） | tests: gate::forward::tests::forward_echo_roundtrip, gate::forward::tests::null_session_timeout | P2-T03
- [x] F4.2 sel 消息族转发（选角/建角/删角；透明转发+语义在 m2 sel） | tests: gate::forward::tests::forward_echo_roundtrip, m2::sel::tests::create_query_select_flow, m2::sel::tests::delete_then_select_fails | P2-T02, P2-T03
- [x] F4.3 多分组（SelGates_iocp 语义）配置 | tests: gate::config::tests::gate_sel_group_tests（Count+编号组 ServerAddr{i}/ServerPort{i}/GatePort{i}，缺键回落基础组；LoginGate 内嵌 Count 同构） | P2-T03
- [x] F4.4 Config.ini [sel] 开关组映射 | tests: gate::config::tests::gate_sel_switch_tests（真实 SelGate 样本出厂态；[Integer]/[Method] 全落点；CLI --ini GBK 回退，sel 模式 7100 监听连通冒烟通过） | P2-T03
- [x] F4.5 sel 链路限速/封包检查 | tests: gate::guard::tests::packet_size_limit, gate::guard::tests::blocklist_exact_and_prefix, net::rate::tests::token_bucket_burst_and_refill | P2-T03

## F5 游戏网关/反外挂（RunGate → openm2-gate --mode run）

- [x] F5.1 双向版本握手（Lfm2Compat「不配套」校验 + ClientPassWord 配置口令） | tests: proto::compat_tests, proto::replay_handshake（tests/replay/run/handshake_*.jsonl）, proto::handshake::tests::version_check_boundary, proto::handshake::tests::state_walks_to_streaming, proto::handshake::tests::state_rejects_skip_and_backtrack | P2-T02
- [x] F5.2 ClientPassWord 口令校验（配置提供，不内置 haom2） | tests: proto::handshake::tests::client_password_from_config_only | P2-T02
- [x] F5.3 Open 握手模式（版本协商，默认） | tests: proto::handshake::tests::default_mode_is_open, proto::handshake::tests::state_walks_to_streaming | P1-T02
- [x] F5.4 客户端 :7000 接入与转发 → M2 :5000（run 模式复用 forward；实机回放延后） | tests: gate::forward::tests::forward_echo_roundtrip, gate::forward::tests::kick_over_packet_size | P2-T03
- [x] F5.5 速度检测（加速外挂踢除） | tests: m2::speed::tests::walk_pacing, m2::speed::tests::run_faster_than_walk_and_kick_after_strikes, m2::speed::tests::clock_rewind_is_violation_and_forget_resets, m2::engine::tests::overspeed_sendback_then_kick | P2-T03, P2-T06
- [x] F5.6 封包尺寸上限检查 | tests: gate::guard::tests::packet_size_limit, gate::forward::tests::kick_over_packet_size | P2-T03
- [x] F5.7 封包频率上限 | tests: net::rate::tests::token_bucket_burst_and_refill, net::rate::tests::unlimited_bucket_always_passes | P2-T03
- [x] F5.8 每 IP 连接数上限 | tests: net::listener::tests::per_ip_cap_rejects_and_releases, net::listener::tests::total_cap_rejects, net::rate::tests::ip_limiter_zero_means_unlimited | P2-T03
- [x] F5.9 聊天过滤（WordFilter.txt 等价词表） | tests: m2::chat::tests::filter_masks_case_insensitive_and_keeps_length, m2::chat::tests::filter_overlapping_and_multibyte_safe, m2::engine::tests::chat_channels_and_filter | P2-T03, P2-T07
- [x] F5.10 Config.ini [Switch] 组语义逐项映射 | tests: gate::config::tests::gate_run_switch_matrix_tests（六开关全翻转/独立性/门控阈值；RunGate 节同构；BlockIPMethod 0/1） | P2-T03
- [x] F5.11 网关↔M2 连接池与重连 | tests: gate::backend::tests::gate_backend_pool_tests, gate::backend::tests::pool_start_fails_when_upstream_down, gate::backend::tests::pool_reconnect_backoff_capped（N 槽轮转/指数退避封顶重连/断开回调清路由；ForwardGate 接入后 forward 4 项回归绿） | P2-T03
- [x] F5.12 UI 网关监控页（连接/IP/封禁/限速热调/封包统计） | tests: ui::gate_monitor::tests::cards_dots_stats_exist, ui::gate_monitor::tests::total_connections_sum, ui::gate_monitor::tests::flood_scene_updates_stats | P2-T11, P3-T06
- [ ] F5.13 混合部署互通（OpenM2 网关 ↔ LFM2 M2；规划 P2-T10 deferred：依赖 sel/run 线 REA 证据，当前以黄金回放 + 同库 e2e 替代，实机互通待证据与用户窗口） | tests: xtask replay（tests/replay/login/0001_greeting.jsonl）, bot::e2e::e2e_p2_demo_login_to_save | P2-T10

## F6 游戏主引擎（M2Server → openm2-m2）

- [x] F6.1 EngineMsg 单 actor 消息泵 | tests: m2::engine::tests::actor_pump_end_to_end, m2::engine::tests::tick_counts | P2-T04
- [x] F6.2 地图加载（MapInfo 语义）与传送（目标校验；跨图经 Leave+Enter，专用传送消息延后） | tests: m2::map::tests::parse_and_walkable, m2::map::tests::teleport_target_validation, m2::engine::tests::enter_walk_leave_flow | P2-T04
- [x] F6.3 AOI 视野广播 | tests: m2::engine::tests::occupied_tile_rejected_and_aoi_events | P2-T04
- [x] F6.4 选角/建角/删角 | tests: m2::sel::tests::create_query_select_flow, m2::sel::tests::validation_rejections, m2::sel::tests::delete_then_select_fails, db::character::tests::soft_delete_frees_name_and_slot | P2-T05
- [x] F6.5 行走/跑步/转向 + 坐标校验 | tests: m2::engine::tests::enter_walk_leave_flow, m2::engine::tests::walk_rejections, m2::engine::tests::timed_move_run_and_turn | P2-T06
- [x] F6.6 聊天频道（私聊/行会/队伍/世界） | tests: m2::engine::tests::chat_channels_and_filter, m2::chat::tests::filter_masks_case_insensitive_and_keeps_length | P2-T07
- [x] F6.7 怪物刷新（MonGen 规则） | tests: m2::mob::tests::mongen_spawns_to_count_within_radius, m2::mob::tests::blocked_tiles_respected, m2::mob::tests::deterministic_same_seed | P4-T04
- [x] F6.8 怪物 AI/巡逻/主动攻击 | tests: m2::mob::tests::patrol_stays_near_home, m2::mob::tests::aggressive_chase_and_attack, m2::mob::tests::passive_ignores_player, m2::mob::tests::kill_and_respawn, m2::engine::tests::mob_kill_flow_via_engine | P4-T04
- [x] F6.9 战斗公式/命中/伤害（参数可配） | tests: m2::combat::tests::damage_floor_zero, m2::combat::tests::lucky_takes_hi, m2::combat::tests::deterministic_same_seed, m2::combat::tests::dmg_bounded, m2::combat::tests::physical_boost_adds_power, m2::engine::tests::attack_drop_pickup_flow | P5-T02
- [x] F6.10 技能/魔法（StdMagic 语义） | tests: m2::combat::tests::spell_damage_and_heal, m2::combat::tests::shield_absorb_overflow, m2::combat::tests::magic_table_sane, m2::engine::tests::spell_shield_heal_flow | P5-T02
- [x] F6.11 物品/装备/穿戴 | tests: m2::item::tests::equip_and_aggregate, m2::item::tests::wear_and_repair, m2::item::tests::aggregate_into_combat_attrs, m2::engine::tests::equip_takeoff_flow | P5-T03
- [x] F6.12 耐久/极品属性/强化 | tests: m2::item::tests::superior_deterministic, m2::item::tests::repair_invariant, m2::item::tests::aggregate_monotonic | P5-T03
- [x] F6.13 掉落与拾取 | tests: m2::item::tests::drop_chance_boundaries, m2::item::tests::ground_ownership_and_ttl, m2::engine::tests::attack_drop_pickup_flow | P5-T03
- [x] F6.14 交易（玩家↔玩家） | tests: m2::social::tests::stall_trade_flow, bot::combat_trade::tests::trade_bot_full_flow | P5-T03
- [x] F6.15 NPC 对话/商店（MerChant） | tests: script::scenarios::tests::tavern_buy_success_and_fail, script::scenarios::tests::shop_open_listing, script::scenarios::tests::shop_buy_and_accounting, script::scenarios::tests::shop_buy_without_listing | P4-T05
- [x] F6.16 任务系统（QManage/QFunction） | tests: script::scenarios::tests::quest_level_gate, script::scenarios::tests::quest_accept_and_spawn_flow, script::scenarios::tests::quest_finish_reward_and_gate, script::scenarios::tests::quest_daily_random_in_range | P4-T05
- [x] F6.17 组队 | tests: m2::social::tests::group_lifecycle, m2::social::tests::group_full_and_self_target, m2::engine::tests::social_leave_cleanup_via_engine | P5-T04
- [x] F6.18 好友/师徒 | tests: m2::social::tests::friends_and_blacklist, m2::social::tests::friend_limit, m2::social::tests::mentor_lifecycle | P5-T04
- [x] F6.19 摆摊/个人商店 | tests: m2::social::tests::stall_trade_flow, m2::social::tests::stall_invalid_entries, m2::social::tests::personal_shop_flow | P5-T04
- [x] F6.20 行会（创建/成员/仓库/公告，GuildBase） | tests: m2::guild::tests::create_and_member_management, m2::guild::tests::transfer_leave_disband, m2::guild::tests::warehouse_flow, m2::guild::tests::notice_flow, m2::guild::tests::persistence_semantics | P5-T05
- [x] F6.21 沙巴克城堡战（申请/攻城/税收/占领） | tests: m2::castle::tests::apply_charges_fee_and_schedules, m2::castle::tests::war_lifecycle_and_capture, m2::castle::tests::tax_discount_and_daily_income_cap, bot::castle_drill::tests::siege_success_drill, bot::castle_drill::tests::siege_timeout_drill | P6-T01
- [x] F6.22 跨服 SpanRegion（:7777 协议） | tests: m2::span::tests::whitelist_and_register, m2::span::tests::xfer_roundtrip_and_rename_chain, m2::span::tests::capacity_limits, m2::span::tests::relogin_and_origin_guard | P6-T02
- [x] F6.23 英雄系统（召唤/跟随/合击） | tests: m2::hero::tests::create_unique_and_slots, m2::hero::tests::call_dismiss_and_disable_map, m2::hero::tests::follow_and_leash, m2::hero::tests::combo_conditions_and_cooldown, m2::hero::tests::save_load_roundtrip | P6-T03
- [x] F6.24 元宝/充值接口（SendSMS 语义，支付网关可插拔） | tests: m2::gold::tests::recharge_idempotent_and_limit, m2::gold::tests::spend_bound_first, m2::gold::tests::transfer_tax_and_bound_reject, m2::gold::tests::gateway_reject_and_sms_placeholder, m2::gold::tests::reconcile_random_ops | P6-T04
- [x] F6.25 离线挂机（AutoLoadOffline 语义：时长折算/封顶/防重复计费/时钟回拨安全） | tests: m2::offline::tests（3 项） | P3-T03
- [x] F6.26 排行榜（等级/经验双维度 Top-N，TTL 缓存，确定性 tie-break） | tests: m2::rank::tests（3 项）+ db::character::rank_top_order_and_deleted_excluded | P3-T03
- [x] F6.27 定时器轮（刷新/存盘/城堡战时间轮） | tests: script::timer::tests::periodic_timer_fires_and_reschedules, script::timer::tests::missed_periods_do_not_storm, script::timer::tests::zero_interval_clamped_to_one, m2::engine::tests::tick_counts | P2-T04
- [x] F6.28 IP 库（QQWry 地域显示） | tests: tools::ipdb::tests::parse_and_lookup_all_modes, tools::ipdb::tests::ip_from_str_boundaries | P6-T06
- [x] F6.29 地图分片 actor 优化（基准不劣化；ADR-0004 已接受：单 actor 372k msg/s 足够，分片暂缓含重启条件） | tests: m2::engine::tests::bench_single_actor_100_entities + docs/adr/0004-map-sharding-deferred.md | P6-T10
- [x] F6.30 UI 引擎监控页（在线/地图/消息速率/存盘队列；脚本错误面板 P4-T10） | tests: ui::engine_monitor::tests（2 项）+ headless engine.png/engine_tree.json | P3-T06, P4-T10
- [x] F6.31 bot v2 100 并发 30min 无崩溃（实测 1800.03s 绿：事件守恒/每轮存盘落库一致；修复 open_memory 单连接池 sqlx max_lifetime 30min 回收导致空库问题） | tests: bot::world::tests::soak_100_bots_30min（--ignored 长测，OPENM2_SOAK_SECS 可覆盖）, bot::world::tests::hundred_world_bots_full_flow, bot::world::tests::sustained_loop_no_crash | P2-T09
- [x] F6.32 端到端（登录→选角→进图→移动→聊天→退出存盘；自动化 e2e：真实 TCP 注册/登录 + gate/login/db/m2 同库全链路，事件守恒 + 落库一致；实机录像 deferred 待用户窗口） | tests: bot::e2e::e2e_p2_demo_login_to_save, bot::e2e::e2e_wrong_password_no_side_effects | P2-T12

## F7 角色数据库（DBServer → openm2-db）

- [x] F7.1 account 表 + SQLite（WAL）+ 迁移可重放 | tests: db::account::tests::create_get_verify_delete, db::account::tests::migration_replayable_on_file_db, db::account::tests::duplicate_name_rejected | P1-T04
- [x] F7.2 argon2 密码哈希 | tests: db::password::tests::hash_verify_roundtrip, db::password::tests::salts_differ_per_hash, db::password::tests::bad_phc_is_error | P1-T04
- [x] F7.3 character 表骨架与填充 | tests: db::character::tests::create_list_select_flow, db::character::tests::name_conflict_and_limit, db::character::tests::save_progress_roundtrip | P1-T04, P2-T05
- [x] F7.4 SQLite 单后端固化（WAL + 内嵌迁移可重放；移除 MySQL 后端/方言迁移） | tests: db::account::tests::migration_replayable_on_file_db, db::convert::tests::tools_convert_db_checksum | P3-T01
- [x] F7.5 M2 :6000 / LoginSrv :16300 双链路服务 | tests: db::service::tests::login_link_account_flow_and_isolation, db::service::tests::m2_link_char_flow, db::service::tests::dual_link_tcp_shared_pool, db::service::tests::bad_line_keeps_conn_and_flood_cut, db::service::tests::replay_db_login_register, db::service::tests::replay_db_m2_char（replay/db/0001+0002；净室 JSON-lines，db.md；serve CLI 兼容 center 位置端口，--login-port 0 多区共享账号链路） | P1-T04
- [x] F7.6 存盘队列（批量写合并，周期落库可配） | tests: m2::save::tests::coalesce_and_flush, m2::save::tests::periodic_flush_and_shutdown_flush | P2-T08
- [x] F7.7 关键事件即时写（交易/元宝/删角） | tests: m2::save::tests::critical_event_immediate_write | P2-T08
- [x] F7.8 崩溃恢复（数据一致，最后 flush 后不丢） | tests: m2::save::tests::crash_recovery_last_flush_consistent | P2-T08
- [x] F7.9 名字过滤（filter_names + FilterNewHumanNameString 配置组） | tests: db::moderation::tests::name_filter_two_groups_case_insensitive, m2::sel::tests::name_filter_and_deny_chr_name | P3-T02
- [x] F7.10 禁言/封禁体系配置组全映射 | tests: db::moderation::tests::switches_gate_each_list_independently, db::character::tests::mute_set_expire_and_deleted_rejected, m2::engine::tests::mute_blocks_chat_until_expiry_and_leave_clears, login::service::tests::deny_lists_block_login_per_switch | P3-T02
- [x] F7.11 静态定义表（std_items/std_monsters/std_magic/std_maps） | tests: db::std_tables::tests::db_std_tables_tests, db::std_tables::tests::std_tables_reject_invalid, db::std_tables::tests::std_tables_share_account_pool（迁移 0004 双方言；upsert 幂等/core StdItem validate 复用/共池；db 27 测试全绿） | P2-T05
- [x] F7.12 item_instance 表（极品 JSON/绑定/强化） | tests: db::item_instance::tests::db_item_instance_tests, db::item_instance::tests::item_instance_reject_invalid, db::item_instance::tests::item_instance_shared_pool（迁移 0005 双方言；(char_id,slot) 唯一/extra 必须 JSON object/耐久数量不变量/共池真实角色链路；db 30 测试全绿） | P5-T03
- [x] F7.13 guild/castle/friend/master_apprentice 表 | tests: db::social::tests::db_social_tables_tests, db::social::tests::social_tables_reject_invalid, db::social::tests::social_tables_shared_pool（迁移 0006 双方言六表；一人一会/一徒一师/仓库聚合非负/金库透支拒绝/城堡 upsert/好友黑名单分类/中文名兼容；db 33 测试全绿） | P5-T04, P5-T05
- [x] F7.14 Dbsrc.ini/!ServerInfo.txt/!AddrTable.txt 多区地址表导入 | tests: tools::import_ini::tests::db_mapping, tools::import_ini::tests::import_bytes_gbk_end_to_end | P1-T10

## F8 日志服务（LogDataServer → openm2-log）

- [x] F8.1 :10000 接收（原生 JSON-lines TCP 链路；`.nlf` 落盘二进制解析/编码/流式解码/入库已实现；原版在线 UDP `:10000` tab 分隔 GBK 报文解析与接收兼容由 `lfm2_udp` 实现，未做实机 M2 发包联调，log.md §1.2/§1.3） | tests: replay/log/0001_ingest.jsonl（实机回放 ok=true+查库 3 条）, log::receiver::tests, log::nlf::tests, log::lfm2_udp::tests | P3-T04
- [x] F8.2 日志分类存储（登录/交易/聊天/物品流转/元宝） | tests: log::store::tests（insert_roundtrip/file_db_migration_replayable） | P3-T04
- [x] F8.3 多条件查询 API + 契约测试 | tests: log::store::tests::query_contract_multi_condition_and_time_range, limit_default_and_cap | P3-T04
- [x] F8.4 ServerList.txt 远程查询兼容（listsrv :1923 等价服务；原工具实连延后） | tests: listsrv::tests::tcp_serve_roundtrip, listsrv::tests::parse_entries_and_group_header, listsrv::tests::listdir_hot_reload | P3-T04
- [x] F8.5 日志导出 | tests: log::store::tests::export_jsonl_reimportable | P3-T04
- [x] F8.6 UI 日志查询页（检索条件/结果/导出位；真实数据经 /api/logs） | tests: ui::log_query::tests（3 项）+ headless logs.png/logs_tree.json | P3-T06
- [x] F8.7 tracing 结构化字段与级别约定（conn_id/account/char/map） | tests: log::record::tests（full_fields_and_tracing_convention 等 3 项） | P3-T04

## F9 NPC 脚本引擎（M2 内嵌 + 远程Npc脚本服务器 → openm2-script）

- [x] F9.1 命令清单矩阵全量录入（docs/script/commands.md） | tests: xtask_script_matrix_check | P4-T01
- [x] F9.2 DSL lexer/parser（[@标签]/#IF/#ACT/#ELSEACT/#ELSESAY） | tests: script_parser_tests, script_proptest | P4-T02
- [x] F9.3 变量系统（<$USERNAME>、P/D/M/N/S/A/G 系列） | tests: script_vars_tests | P4-T02
- [x] F9.4 字节码 VM + 命令注册表 | tests: script_vm_tests | P4-T03
- [x] F9.5 首批 100 高频命令（CHECKLEVEL/CHECKITEM/GIVE/TAKE/MAPMOVE…） | tests: script_cmd_batch1_tests | P4-T03
- [x] F9.6 命令长尾补齐覆盖率 ≥95%（CI 报告） | tests: xtask_script_coverage_95 | P4-T06
- [x] F9.7 定时器与机器人脚本 | tests: script_timer_robot_tests | P4-T03
- [x] F9.8 等价脚本集：魔王岭场景 | tests: scripts_mowangling_tests | P4-T05
- [x] F9.9 等价脚本集：酒馆场景 | tests: scripts_tavern_tests | P4-T05
- [x] F9.10 等价脚本集：个人商店场景 | tests: scripts_personal_shop_tests | P4-T05
- [x] F9.11 等价脚本集：英雄服务场景 | tests: script::scenarios::tests::hero_create_gate, script::scenarios::tests::hero_create_recall_train_flow, script::scenarios::tests::hero_loyal_betray_and_recover, script::scenarios::tests::hero_delete_and_recreate | P6-T03
- [x] F9.12 Rhai 宿主 + API 白名单注入 | tests: script_rhai_host_tests | P4-T07
- [x] F9.13 Rhai 资源限额（指令数/内存/超时，死循环被杀） | tests: script_rhai_quota_tests | P4-T07
- [x] F9.14 WASM 插件 ABI（openm2-plugin C ABI + WIT） | tests: plugin_abi_tests | P4-T08
- [x] F9.15 插件 SDK + 示例插件（等价 API插件 Demo） | tests: plugin_demo_equiv_tests | P4-T08
- [x] F9.16 插件事件订阅（登录/升级/击杀/交易） | tests: plugin_event_tests | P4-T08
- [x] F9.17 远程脚本服务协议规格 + 实现 | tests: script::remote::tests::fetch_and_list_roundtrip, script::remote::tests::password_auth_required, script::remote::tests::path_traversal_rejected, script::remote::tests::ip_allowlist_filters, script::remote::tests::safe_join_rules | P4-T09
- [x] F9.18 系统插件.ini 远程脚本开关接入 | tests: script::remote::tests::switch_ini_parsing, script::remote::tests::disabled_switch_does_not_start | P4-T09
- [x] F9.19 UI 脚本错误面板 | tests: ui::script_errors::tests::empty_state_shows_all_green, ui::script_errors::tests::errors_scene_lists_all_sources | P4-T10
- [x] F9.20 脚本生态验收（任务/商店/活动；按规划 P4-T11 口径以 14 场景测试 + bot 自动化替代，实机录像待用户窗口） | tests: script::scenarios::quest_accept_and_spawn_flow, script::scenarios::quest_finish_reward_and_gate, script::scenarios::shop_buy_and_accounting, script::scenarios::mowangling_wave_timer_and_reward, script::scenarios::tavern_buy_success_and_fail, bot::e2e::e2e_p2_demo_login_to_save | P4-T11

## F10 登录器生成（MakeGameLogin → openm2-launchgen）

- [x] F10.1 三步配置向导（服务器/线路/更新参数） | tests: launchgen::tests::step_validation | P5-T08
- [x] F10.2 Config.txt 生成（格式对齐现有登录器） | tests: launchgen::tests::render_lf_and_no_secrets, launchgen::tests::generate_cross_loadable | P5-T08
- [x] F10.3 Config.ini 生成（RunGatePassword/更新密码字段，不内置出厂值） | tests: launchgen::tests::render_lf_and_no_secrets | P5-T08
- [x] F10.4 列表格式.txt 对齐 | tests: listsrv::tests::parse_entries_and_group_header, launchgen::tests::generate_cross_loadable | P5-T08
- [x] F10.5 NewopUI.Pak(V8M2) 界面配置引用（不捆绑版权素材） | tests: launchgen::tests::ui_ref_renders_sample_sections, ui_ref_empty_means_no_gui_config, ui_ref_generate_gbk_roundtrip（GUI_Config.ini [NewUIN_PAK] 节 + Config.ini 补丁文件键；Password 留空不内置 V8M2；launchgen.md §2.5） | P5-T08
- [ ] F10.6 生成配置被现有 GameLogin.exe 加载（实机；规划 P5-T08/T11 deferred：以交叉加载验证 + GBK 回读测试替代，GameLogin.exe 实机加载待用户窗口，Config.txt 键名待复核） | tests: launchgen::tests::generate_cross_loadable, launchgen::tests::ui_ref_generate_gbk_roundtrip | P5-T08, P5-T11
- [x] F10.7 UI 登录器生成向导页（预览/导出） | tests: ui::launchgen_wizard::tests::steps_and_actions_exist, ui::launchgen_wizard::tests::generated_scene_lists_outputs, ui::launchgen_wizard::tests::invalid_scene_blocks_generate + headless wizard.png/wizard_tree.json | P5-T09

## F11 微端更新（MirUpdateGate + UpdateServer → openm2-update）

- [x] F11.1 update-gate :7008 接入（bin 实机验收延后） | tests: update::tests::parse_lines, update::tests::hd_window_then_region, update::tests::sticky_and_reassign | P5-T06
- [x] F11.2 update-srv :7009 资源服务（bin 实机验收延后） | tests: update::tests::cache_modes, update::tests::path_guard, update::lfm2::tests::file_request_requires_login_and_streams_chunks, update::lfm2::tests::login_handshake_and_check_code_flow | P5-T06
- [x] F11.3 线路智能分配（电信/联通/默认） | tests: update::tests::parse_lines, update::tests::hd_window_then_region | P5-T06
- [x] F11.4 掉线重分配 | tests: update::tests::sticky_and_reassign | P5-T06
- [x] F11.5 缓存/无缓存双模式 | tests: update::tests::cache_modes | P5-T06
- [x] F11.6 微端 Config.ini/!serverinfo.txt 导入映射 | tests: tools::import_ini::tests::updategate_mapping, tools::import_ini::tests::serverinfo_import_sample_and_groups, tools::import_ini::tests::serverinfo_import_bad_and_empty（+真实样本 CLI 冒烟） | P1-T10, P5-T06
- [ ] F11.7 客户端实机资源更新成功（规划 P5-T06/T11 deferred：以线路分配/粘性重分配/缓存双模式回环测试替代，真实客户端更新待用户窗口） | tests: update::tests::parse_lines, update::tests::hd_window_then_region, update::tests::sticky_and_reassign, update::tests::cache_modes | P5-T06, P5-T11
- [x] F11.8 UI 微端管理页（线路/缓存/更新进度） | tests: ui::micro_admin::tests::resources_lines_actions_exist, ui::micro_admin::tests::summary_and_crc_bad_flag, ui::micro_admin::tests::direct_and_repaired_scenes + headless micro.png/micro_tree.json | P5-T09

## F12 列表/运维工具（TCP列表服务器 + 各工具 → openm2-listsrv + openm2-tools）

- [x] F12.1 listsrv :1923 协议兼容 | tests: listsrv::tests::tcp_serve_roundtrip | P5-T07
- [x] F12.2 原列表格式.txt 可加载 | tests: listsrv::tests::parse_entries_and_group_header, listsrv::tests::gbk_roundtrip_and_small_file, listsrv::tests::listdir_hot_reload | P5-T07
- [x] F12.3 listsrv setup.ini 导入映射 | tests: listsrv::tests::setup_parse | P1-T10, P5-T07
- [x] F12.4 tools import-ini：Config.ini（三网关 [Switch] 组） | tests: tools::import_ini::tests::gate_mapping_and_types, tools::import_ini::tests::gbk_decode_chinese, tools::import_ini::tests::parse_sections_comments | P1-T10
- [x] F12.5 tools import-ini：Logsrv.ini（40+ 开关） | tests: tools::import_ini::tests::logsrv_40plus_switches_imported, tools::import_ini::tests::login_mapping_drops_control_password + 真实样本 CLI 冒烟（64 键导入/2 敏感键剔除） | P1-T10
- [x] F12.6 tools import-ini：!Setup.txt（M2 端口差异自检） | tests: tools::import_ini::tests::m2_setup_mapping, tools::import_ini::tests::m2_selfcheck_sample_green, tools::import_ini::tests::m2_selfcheck_violations + 真实样本 CLI 冒烟（3962 键/10 项自检 HEALTHY） | P1-T10
- [x] F12.7 tools convert-dbc（DBC2000→SQLite：StdItems/StdMonsters/Magic） | tests: tools::convert_dbc::tests::roundtrip_block_boundary_and_extremes, tools::convert_dbc::tests::sql_generation_and_escaping, tools::convert_dbc::tests::decode_int_boundaries, tools::convert_dbc::tests::errors_explicit | P6-T06
- [x] F12.8 tools convert-db（SQLite 库间复制，校验和一致） | tests: tools_convert_db_checksum | P3-T07
- [x] F12.9 tools merge-zone（合区：名字冲突加后缀/行会合并规则可配） | tests: tools::merge_zone::tests::rename_cascade_and_suffix, tools::merge_zone::tests::suffix_collision_sequence, tools::merge_zone::tests::guild_merge_policy_conserves, tools::merge_zone::tests::reject_policy_zero_side_effect | P6-T05
- [x] F12.10 tools merge-zone 批量 + 两区合区零丢失演练 | tests: tools::merge_zone::tests::zero_loss_drill_random_pairs, tools::merge_zone::tests::batch_four_zones, tools::merge_zone::tests::text_roundtrip | P6-T05
- [x] F12.11 tools idx-sort（Idx 排序） | tests: tools::convert_dbc::tests::idx_sort_stable_and_noop_without_idx | P6-T06
- [x] F12.12 tools need-level（NeedLevel 计算） | tests: tools::convert_dbc::tests::need_level_derivation | P6-T06
- [x] F12.13 tools weapon-sound（武器声效） | tests: tools::weapon_sound::tests::binary_roundtrip, tools::weapon_sound::tests::split_merge_roundtrip, tools::weapon_sound::tests::merge_dedup_and_conflict, tools::weapon_sound::tests::errors_explicit | P6-T06
- [x] F12.14 tools ipdb-upgrade（IP 库升级） | tests: tools::ipdb::tests::upgrade_decision_rules, tools::ipdb::tests::version_date_parsing, tools::ipdb::tests::errors_explicit | P6-T06
- [x] F12.15 tools wzl-view/convert（净室格式，自产样本往返一致；C-T04 实现迁 assets 共用） | tests: assets::container::tests::roundtrip_multi_image, assets::container::tests::roundtrip_large_image_multi_deflate_blocks, assets::container::tests::png_structure_and_checksums, assets::container::tests::validation_errors_explicit | P6-T07
- [x] F12.16 tools pak-convert/optimize（净室格式；C-T04 实现迁 assets 共用） | tests: assets::container::tests::pak_roundtrip_multi_file, assets::container::tests::pak_dedup_and_optimize_idempotent, assets::container::tests::pak_errors_explicit + CLI 冒烟（pak-convert/pak-info/pak-optimize 幂等） | P6-T07
- [x] F12.17 tools filter-edit（名字/聊天过滤词编辑） | tests: tools::filter_edit::tests::list_dedup_and_comments_ignored, tools::filter_edit::tests::add_idempotent_and_appends, tools::filter_edit::tests::remove_case_insensitive_keeps_comments, tools::filter_edit::tests::add_remove_roundtrip + CLI 冒烟 | P6-T08
- [x] F12.18 tools doctor（端口/配置/数据完整性一键体检） | tests: tools::doctor::tests::port_conflicts_and_zero, tools::doctor::tests::config_parse_and_required_keys, tools::doctor::tests::wordlist_duplicates_detected, tools::doctor::tests::all_green_summary + CLI 双场景冒烟（健康 exit 0/冲突 exit 1） | P7-T06
- [x] F12.19 UI 工具面板（合区/转换/过滤编辑） | tests: ui::tool_panel::tests::sections_and_actions_exist, ui::tool_panel::tests::merged_scene_updates_audit, ui::tool_panel::tests::filtered_scene_adds_word | P6-T08
- [x] F12.20 远程日志查询工具等价能力（经 F8 API） | tests: admin-api::lib::tests::logs_query_contract, ui::log_query::tests::query_form_and_results_rendered | P3-T04

## F13 跨平台游戏客户端（新增，C 轨 → openm2-client）

- [x] F13.1 Rune 窗口骨架 + 三 OS 构建绿（CI 三 OS 矩阵 ubuntu/macos/windows 全流程 success，run 51966939015） | tests: client::tests::client_targets_three_desktop_platforms + CI 三 OS cargo build/test 绿 | C-T01
- [x] F13.2 Open 握手 + 登录（文本级） | tests: client::session::tests::session_register_and_login, client::session::tests::wrong_password_fails_with_503 | C-T01
- [x] F13.3 选角/建角界面（文本级） | tests: client::ui::tests::char_select_screen_and_state_machine, client::ui::tests::login_screen_elements_and_press | C-T01
- [x] F13.4 headless 登录流程断言进三 OS CI（ci.yml 已接 client 冒烟+集成测试；实跑待远程） | tests: headless_login::headless_login_flow_to_char_select, headless_login::headless_login_failure_stays_on_login | C-T02
- [x] F13.5 素材策略 ADR + 开源示例素材包 v0（法务清单自动校验；发布前人工法务复核另列风险登记册） | tests: assets::tests::sample_v0_embedded_loads, assets::tests::sample_v0_dir_load_matches_embedded, assets::tests::rejects_non_cc0_license | C-T03
- [x] F13.6 WZL 净室加载器（自产样本往返一致；与 F12 工具共用 openm2-assets） | tests: assets::container::tests::roundtrip_multi_image, assets::container::tests::validation_errors_explicit | C-T04
- [x] F13.7 PAK 净室加载器 + 用户自备包导入（不入库不分发，ADR 0005 D2） | tests: assets::container::tests::pak_roundtrip_multi_file, assets::tests::user_pak_import_roundtrip, assets::tests::resolve_user_overrides_sample | C-T04
- [x] F13.8 地图渲染 + AOI 视野（tile 网格+实体着色；AOI 与 m2::Aoi 逐实体对拍一致） | tests: client::world::tests::aoi_matches_server_semantics, client::world::tests::tile_colors_from_sample_pack, client::world::tests::bounds_and_actor_lookup | C-T05
- [x] F13.9 角色精灵/行走动画（2 帧交替，sample-v0 素材色；与 bot 行走语义一致） | tests: client::world::tests::walk_frame_alternates_with_time | C-T05
- [x] F13.10 输入/键位/相机（方向键/WASD 双套+边界钳制+聊天输入流；headless world 冒烟绿；三平台实机冒烟待远程 CI） | tests: client::input::tests::keymap_arrows_and_wasd, client::input::tests::walk_moves_hero_and_clamps_at_bounds, client::input::tests::chat_open_type_send_and_cancel, client::input::tests::clamp_bounds | C-T06
- [x] F13.11 示例素材包 v1 可玩验收（C1 DoD：11 张自制 CC0 素材，登录→世界→走动→聊天全链路；生成脚本可复现） | tests: assets::tests::sample_v1_embedded_playable_complete, assets::tests::sample_v1_dir_load_matches_embedded, client::world::tests::e2e_opensource_play_with_sample_v1 | C-T07
- [x] F13.12 战斗/技能特效（攻击 2 帧动画/伤害-miss-技能飘字 TTL/HP-MP 条；显示数值与服务端 CombatResolver 裁决对拍一致；旧客户端实机 diff 待素材授权） | tests: client::combat_fx::tests::attack_anim_alternates_and_expires, client::combat_fx::tests::floating_text_lifecycle, client::combat_fx::tests::display_matches_server_resolver, client::combat_fx::tests::bar_ratios_clamped, client::input::tests::attack_and_item_panel_keys | C-T08
- [x] F13.13 物品/装备 UI（13 槽位面板/背包耐久-损坏标记/穿卸意图；预检与服务端 EquipSet 逐条对拍一致；I 键开关/Esc 关闭） | tests: client::item_ui::tests::equip_precheck_rejects_bad_requests, client::item_ui::tests::precheck_matches_server_equip_set, client::item_ui::tests::panel_lines_show_slots_and_bag | C-T08
- [x] F13.14 NPC 对话/商店/任务 UI（SAY 逐字上屏/@label 选项提取/数字键选择/Esc 关闭；tavern/personal_shop/quest 三净室脚本等价场景对拍全过） | tests: client::npc_ui::tests::say_lines_and_option_extraction, client::npc_ui::tests::tavern_scenario_display_matches_script, client::npc_ui::tests::personal_shop_scenario_display_matches_script, client::npc_ui::tests::quest_scenario_display_matches_script, client::input::tests::npc_dialog_keys | C-T09
- [x] F13.15 聊天频道 + 过滤行为一致（频道标签/循环与 m2 对拍；服务端过滤文本逐字上屏等长不跳变；日志环形缓冲；Tab 切频道） | tests: client::chat::channel_tags_and_cycle_match_server, client::chat::filtered_text_display_matches_server_filter, client::input::chat_channel_tab_cycle | C-T10
- [x] F13.16 音效（ADR 0006：rodio/可插拔后端；事件映射/静音/音量/NullBackend headless 测试绿，CI 三 OS 测试全绿，run 51966939015） | tests: client::audio::cue_mapping_deterministic, client::audio::null_backend_records_and_mute_works | C-T10
- [x] F13.17 渲染性能基线（ADR 0007：1080p≥60fps 目标；headless 100 实体 0.047ms 远低于预算，扩展性正常；D-CLIENT 评估未触发，实机 GPU 帧率待远程 CI 三平台冒烟） | tests: client::render_perf::render_perf_baseline_1080p_60fps_budget, client::render_perf::render_perf_scales_with_visible_actors | C-T11
- [x] F13.18 行会/交易/摆摊/社交 UI（G 键面板/数字键 1-5 切页/Esc 关闭；行会/组队/好友/黑名单/摆摊/个人商店视图与 m2 GuildWorld/SocialWorld 对拍一致，含 FORBIDDEN 标记与小写 key 口径；交易=stall_buy/shop_buy） | tests: client::social_ui::tests::guild_view_matches_server, client::social_ui::tests::group_friends_blacklist_match_server, client::social_ui::tests::stall_shop_views_match_server, client::social_ui::tests::tab_digits_and_empty_placeholders, client::input::tests::social_panel_keys | C-T12
- [x] F13.19 设置/键位/DPI/多分辨率（JSON 持久化 client-settings.json：键位重映射/方向键恒有效/DPI 0.5-4.0 钳制/5 档分辨率预设/音量/暗色；损坏回落默认；5 预设×4 DPI headless 渲染全过；F13 剩余项为实机/远程 CI 口径：F13.1/16/20） | tests: client::settings::tests::keymap_rebind_and_arrows_always_work, client::settings::tests::sanitize_clamps_dpi_volume_resolution, client::settings::tests::json_roundtrip_and_file_persistence, client::settings::tests::multi_resolution_and_dpi_headless_render, client::input::tests::rebind_settings_drive_handle_key | C-T13
- [x] F13.20 三平台 rune bundle 打包 + 冒烟（xtask bundle：Win/Linux 平铺 + macOS .app/Info.plist + 确定性 manifest；CI 三 OS release bundle + 产物 headless world 冒烟全绿，run 51966939015） | tests: xtask::bundle::tests::package_flat_layout_windows_linux, xtask::bundle::tests::package_macos_app_layout, xtask::bundle::tests::package_errors + CI Client bundle + world smoke (C-T14) | C-T14
