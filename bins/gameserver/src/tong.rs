//! Guild (bang hội) core logic matching `KPlayerTong` in `jx_linux_y` (SHXT scope).
//!
//! Reference addresses (`re/dump/core_functions.txt`):
//! - `KPlayerTong::CheckCreateCondition` (`0x080e7e50`)
//! - `KPlayerTong::CheckAddCondition` (`0x080e7db0`)
//! - `KPlayerTong::CheckLeavePower` (`0x080e7f70`)
//! - `KPlayerTong::CheckInstatePower` (`0x080e8d30`)
//! - `KPlayerTong::CheckChangeMasterPower` (`0x080e6f60`)
//! - `KPlayerTong::Create` (`0x080e9060`)
//! - `KPlayerTong::GetTongNameID` (`0x080e6bb0`)
//!
//! Client wire contract (`bins/client/src/tong_ui.rs`):
//! `tong_state <name> <master> <camp> <money> <0|1>`, zero or more
//! `tong_member <rank> <name>` / `tong_applicant <name>`, then `tong_end`.
//! `tong_none` clears membership; `tong_create_open` opens the creation prompt.
//!
//! Out of scope: tác phường, công thành, nhiệm vụ tuần, bang chiến (`KTongWar`), liên minh bang.
#![allow(dead_code)]

use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

use jx_data::{DataRoot, IniFile};
use jx_role::{GoddessClient, TongData, TongFigure, TongMember, SCHEMA_VERSION};

use crate::listen::{Account, Role};

/// Camp values matching `NPCCAMP` in `GameDataDef.h`.
pub const CAMP_JUSTICE: i32 = 1; // Chính
pub const CAMP_EVIL: i32 = 2; // Tà
pub const CAMP_BALANCE: i32 = 3; // Trung lập
pub const CAMP_FREE: i32 = 4; // Tự do / xuất sư

/// Maximum guild name length in characters (matches `tong_ui.rs`).
pub const MAX_TONG_NAME_CHARS: usize = 16;

/// Default thresholds from `\settings\tong\tongset.ini`.
pub const DEFAULT_MIN_CREATE_LEVEL: i32 = 50;
pub const DEFAULT_MIN_CREATE_LEAD_LEVEL: i32 = 20;

/// Task ID checked in `KPlayerTong::CheckCreateCondition` (`0x63` = 99).
pub const TASK_TONG_CREATE_GUARD: i32 = 99;

/// Error codes returned by `KPlayerTong::CheckCreateCondition` (`0x080e7e50`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TongError {
    pub code: i32,
    pub message: String,
}

impl TongError {
    pub fn new(code: i32, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

impl std::fmt::Display for TongError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

/// Guild creation thresholds loaded from `\settings\tong\tongset.ini`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TongConfig {
    pub min_level: i32,
    pub min_lead_level: i32,
}

impl Default for TongConfig {
    fn default() -> Self {
        Self {
            min_level: DEFAULT_MIN_CREATE_LEVEL,
            min_lead_level: DEFAULT_MIN_CREATE_LEAD_LEVEL,
        }
    }
}

impl TongConfig {
    pub fn load(root: &DataRoot) -> Self {
        let text = root
            .read_text(r"\settings\tong\tongset.ini")
            .or_else(|_| root.read_text(r"\settings\tong\TongSet.ini"))
            .unwrap_or_default();
        Self::parse(&text)
    }

    pub fn parse(ini_text: &str) -> Self {
        let ini = IniFile::parse(ini_text);
        let min_level = ini
            .get_int("TongCreate", "Level", DEFAULT_MIN_CREATE_LEVEL)
            .max(1);
        // Original `tongset.ini` spells the key `LeadLeval`.
        let lead_raw = if ini.get("TongCreate", "LeadLeval").is_some() {
            ini.get_int("TongCreate", "LeadLeval", DEFAULT_MIN_CREATE_LEAD_LEVEL)
        } else {
            ini.get_int("TongCreate", "LeadLevel", DEFAULT_MIN_CREATE_LEAD_LEVEL)
        };
        Self {
            min_level,
            min_lead_level: lead_raw.max(1),
        }
    }
}

/// Runtime guild manager stored on `World`.
#[derive(Default, Debug)]
pub struct TongManager {
    pub config: TongConfig,
    /// Active guilds keyed by guild name.
    pub tongs: HashMap<String, TongData>,
    /// Pending join applications: `tong_name -> ordered list of applicant role names`.
    pub applicants: HashMap<String, Vec<String>>,
}

pub fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Deterministic guild name hash matching `GetTongNameID` (`0x080e6bb0`) style.
pub fn tong_name_id(name: &str) -> u32 {
    if name.is_empty() {
        return 0;
    }
    crate::team::fnv1a(name)
}

/// Encode a guild or character name for line-based wire protocol (spaces -> `_`).
pub fn wire_name(name: &str) -> String {
    name.trim().replace(' ', "_")
}

/// Decode a guild or character name from wire protocol (`_` -> spaces).
pub fn decode_wire_name(token: &str) -> String {
    token.trim().replace('_', " ")
}

/// Validate a guild name (non-empty, length <= 16 chars, no control chars or underscores).
pub fn is_valid_tong_name(name: &str) -> bool {
    let trimmed = name.trim();
    !trimmed.is_empty()
        && trimmed.chars().count() <= MAX_TONG_NAME_CHARS
        && !trimmed
            .chars()
            .any(|c| c.is_control() || c == '_' || (c.is_whitespace() && c != ' '))
}

/// Return `true` when `camp` is a valid guild camp (`1..=3`: Chính/Tà/Trung lập).
pub fn is_valid_tong_camp(camp: i32) -> bool {
    matches!(camp, CAMP_JUSTICE | CAMP_EVIL | CAMP_BALANCE)
}

/// Check `KPlayerTong::CheckCreateCondition` (`0x080e7e50`) + `tongset.ini` thresholds.
pub fn check_create_condition(
    cfg: &TongConfig,
    role: &Role,
    camp: i32,
    name: &str,
    trading: bool,
) -> Result<(), TongError> {
    if role.is_simbot {
        return Err(TongError::new(1, "Bot không được tự lập bang hội!"));
    }
    if trading {
        return Err(TongError::new(2, "Không thể lập bang khi đang giao dịch!"));
    }
    if !is_valid_tong_name(name) {
        return Err(TongError::new(3, "Tên bang hội không hợp lệ!"));
    }
    if !is_valid_tong_camp(camp) {
        return Err(TongError::new(4, "Phe bang hội không hợp lệ (chỉ Chính/Tà/Trung lập)!"));
    }
    if !role.stats.tong_name.is_empty() {
        return Err(TongError::new(5, "Bạn đã ở trong một bang hội khác!"));
    }
    if role.stats.camp != CAMP_FREE || role.stats.cur_camp != CAMP_FREE {
        return Err(TongError::new(
            6,
            "Chỉ người chơi phe tự do (đã xuất sư) mới có thể lập bang!",
        ));
    }
    if role.team_id != 0 {
        return Err(TongError::new(9, "Không thể lập bang khi đang ở trong tổ đội!"));
    }
    if role.stats.level < cfg.min_level {
        return Err(TongError::new(
            10,
            format!("Cần đạt cấp {} trở lên mới có thể lập bang!", cfg.min_level),
        ));
    }
    if role.stats.lead_level < cfg.min_lead_level {
        return Err(TongError::new(
            11,
            format!(
                "Cần cấp thống lĩnh {} trở lên mới có thể lập bang!",
                cfg.min_lead_level
            ),
        ));
    }
    // Task 99 (0x63) guard in `jx_linux_y`: reject only if explicitly set negative/blocking.
    if role.stats.tasks.get(&TASK_TONG_CREATE_GUARD).copied().unwrap_or(0) < 0 {
        return Err(TongError::new(15, "Hiện tại bạn chưa đủ điều kiện lập bang!"));
    }
    Ok(())
}

/// Check `KPlayerTong::CheckAddCondition` (`0x080e7db0`).
pub fn check_add_condition(
    tong: &TongData,
    inviter_world: Option<i32>,
    target: &Role,
    target_trading: bool,
) -> Result<(), TongError> {
    if target.stats.is_dead() {
        return Err(TongError::new(1, "Đối phương đang trọng thương, không thể gia nhập bang!"));
    }
    if !tong.recruiting {
        return Err(TongError::new(2, "Bang hội hiện đang đóng chiêu mộ!"));
    }
    if let Some(w) = inviter_world {
        if w != target.world {
            return Err(TongError::new(3, "Hai người phải ở cùng bản đồ!"));
        }
    }
    if !target.stats.tong_name.is_empty() {
        return Err(TongError::new(5, "Đối phương đã ở trong một bang hội khác!"));
    }
    if target.stats.camp != CAMP_FREE || target.stats.cur_camp != CAMP_FREE {
        return Err(TongError::new(
            6,
            "Chỉ người chơi phe tự do (đã xuất sư) mới có thể gia nhập bang!",
        ));
    }
    if target_trading {
        return Err(TongError::new(2, "Không thể gia nhập bang khi đang giao dịch!"));
    }
    if target.team_id != 0 {
        return Err(TongError::new(9, "Không thể gia nhập bang khi đang ở trong tổ đội!"));
    }
    Ok(())
}

/// Check `KPlayerTong::CheckLeavePower` (`0x080e7f70`).
pub fn check_leave_power(role: &Role) -> Result<(), TongError> {
    if role.stats.tong_name.is_empty() {
        return Err(TongError::new(1, "Bạn chưa gia nhập bang hội nào!"));
    }
    if role.stats.tong_figure == Some(TongFigure::Master) {
        return Err(TongError::new(
            2,
            "Bang chủ không thể rời bang, hãy truyền vị trước!",
        ));
    }
    Ok(())
}

/// Check `KPlayerTong::CheckInstatePower` (`0x080e8d30`).
///
/// Verified against `jx_linux_y` (`0x080e8d89`, `0x080e8dad`):
/// - Actor must be Master (`m_nFigure == 0` in C++) or Director (`m_nFigure == 1` in C++).
/// - `new_figure` must differ from `target_figure`.
/// - Cannot instate to/from `Master` (use `transfer_master`).
/// - A `Director` can only promote/demote ranks strictly below `Director` (`Manager` <-> `Member`).
pub fn check_instate_power(
    actor_figure: TongFigure,
    target_figure: TongFigure,
    new_figure: TongFigure,
) -> Result<(), TongError> {
    if target_figure == TongFigure::Master {
        return Err(TongError::new(2, "Không thể đổi chức vụ của Bang chủ bằng lệnh này!"));
    }
    if new_figure == TongFigure::Master {
        return Err(TongError::new(3, "Hãy dùng chức năng truyền vị để chuyển Bang chủ!"));
    }
    if new_figure == target_figure {
        return Err(TongError::new(4, "Thành viên này đã giữ chức vụ này rồi!"));
    }
    match actor_figure {
        TongFigure::Master => Ok(()),
        TongFigure::Director
            if target_figure < TongFigure::Director && new_figure < TongFigure::Director =>
        {
            Ok(())
        }
        TongFigure::Director => Err(TongError::new(
            1,
            "Trưởng lão chỉ có thể bổ nhiệm/giáng chức Đội trưởng và Bang chúng!",
        )),
        _ => Err(TongError::new(
            1,
            "Chỉ Bang chủ hoặc Trưởng lão mới có quyền phong chức!",
        )),
    }
}

/// Check `KPlayerTong::CheckChangeMasterPower` (`0x080e6f60`).
pub fn check_change_master_power(
    actor_name: &str,
    actor_figure: TongFigure,
    target_name: &str,
) -> Result<(), TongError> {
    if actor_figure != TongFigure::Master {
        return Err(TongError::new(1, "Chỉ Bang chủ mới có quyền truyền vị!"));
    }
    if actor_name == target_name {
        return Err(TongError::new(2, "Không thể truyền vị cho chính mình!"));
    }
    Ok(())
}

/// Check permission to kick a member from the guild.
pub fn check_kick_power(
    actor_name: &str,
    actor_figure: TongFigure,
    target_name: &str,
    target_figure: TongFigure,
) -> Result<(), TongError> {
    if actor_name == target_name {
        return Err(TongError::new(1, "Không thể tự đuổi chính mình, hãy dùng rời bang!"));
    }
    if target_figure == TongFigure::Master {
        return Err(TongError::new(2, "Không thể đuổi Bang chủ!"));
    }
    match actor_figure {
        TongFigure::Master => Ok(()),
        TongFigure::Director if target_figure < TongFigure::Director => Ok(()),
        _ => Err(TongError::new(3, "Bạn không có quyền đuổi thành viên này!")),
    }
}

/// Whether `figure` may approve/reject join applications.
pub fn can_manage_applications(figure: TongFigure) -> bool {
    matches!(
        figure,
        TongFigure::Master | TongFigure::Director | TongFigure::Manager
    )
}

/// Whether `figure` may toggle guild recruiting state.
pub fn can_toggle_recruiting(figure: TongFigure) -> bool {
    matches!(figure, TongFigure::Master | TongFigure::Director)
}

/// Apply guild membership & camp onto a live `Role`.
pub fn apply_membership_to_role(role: &mut Role, tong: &TongData, figure: TongFigure, joined_at: u64) {
    role.stats.tong_name = tong.name.clone();
    role.stats.tong_figure = Some(figure);
    role.stats.tong_joined_at_unix = joined_at;
    role.stats.camp = tong.camp;
    role.stats.cur_camp = tong.camp;
    role.stat_dirty = true;
}

/// Clear guild membership on a live `Role` and restore free camp (`CAMP_FREE = 4`).
pub fn clear_membership_from_role(role: &mut Role) {
    role.stats.tong_name.clear();
    role.stats.tong_figure = None;
    role.stats.tong_joined_at_unix = 0;
    role.stats.camp = CAMP_FREE;
    role.stats.cur_camp = CAMP_FREE;
    role.stat_dirty = true;
}

/// Find online account key by role name.
pub fn find_online_acct_by_name(accounts: &HashMap<String, Account>, role_name: &str) -> Option<String> {
    accounts
        .iter()
        .find(|(_, acc)| acc.role.as_ref().is_some_and(|r| r.name == role_name))
        .map(|(k, _)| k.clone())
}

/// Synchronize a role's camp and figure against `TongManager` (e.g. on login or simbot spawn).
pub fn sync_role_with_manager(mgr: &TongManager, role: &mut Role) {
    if role.stats.tong_name.is_empty() {
        if role.is_simbot {
            if let Some((tong, member)) = mgr.tongs.values().find_map(|t| {
                t.members
                    .iter()
                    .find(|m| m.is_bot && m.name == role.name)
                    .map(|m| (t, m))
            }) {
                apply_membership_to_role(role, tong, member.figure, member.joined_at_unix);
            }
        }
        return;
    }
    let Some(tong) = mgr.tongs.get(&role.stats.tong_name) else {
        // Guild was disbanded while offline.
        clear_membership_from_role(role);
        return;
    };
    let Some(member) = tong.members.iter().find(|m| m.name == role.name) else {
        // Member was kicked while offline.
        clear_membership_from_role(role);
        return;
    };
    role.stats.tong_figure = Some(member.figure);
    role.stats.tong_joined_at_unix = member.joined_at_unix;
    role.stats.camp = tong.camp;
    if role.team_id == 0 {
        role.stats.cur_camp = tong.camp;
    }
}

impl TongManager {
    pub fn with_config(config: TongConfig) -> Self {
        Self {
            config,
            tongs: HashMap::new(),
            applicants: HashMap::new(),
        }
    }

    /// Hydrate in-memory guilds from `goddess` on server startup.
    pub fn load_from_goddess(&mut self, goddess: &GoddessClient) -> Result<usize, String> {
        let summaries = goddess.list_tongs().map_err(|e| e.to_string())?;
        let mut loaded = 0;
        for summary in summaries {
            match goddess.get_tong(&summary.name) {
                Ok(tong) => {
                    self.tongs.insert(tong.name.clone(), tong);
                    loaded += 1;
                }
                Err(err) => eprintln!("tong load '{}': {err}", summary.name),
            }
        }
        Ok(loaded)
    }

    pub fn get(&self, name: &str) -> Option<&TongData> {
        self.tongs.get(name)
    }

    pub fn get_member(&self, tong_name: &str, member_name: &str) -> Option<&TongMember> {
        self.tongs
            .get(tong_name)?
            .members
            .iter()
            .find(|m| m.name == member_name)
    }

    /// Format guild snapshot lines matching `bins/client/src/tong_ui.rs`.
    pub fn format_state_lines(&self, tong_name: &str) -> Vec<String> {
        let Some(tong) = self.tongs.get(tong_name) else {
            return vec!["tong_none".to_string()];
        };
        let mut lines = Vec::with_capacity(tong.members.len() + 2);
        lines.push(format!(
            "tong_state {} {} {} {} {}",
            wire_name(&tong.name),
            wire_name(&tong.master),
            tong.camp,
            tong.money,
            if tong.recruiting { 1 } else { 0 }
        ));
        for m in &tong.members {
            lines.push(format!("tong_member {} {}", m.figure.as_u8(), wire_name(&m.name)));
        }
        if let Some(apps) = self.applicants.get(tong_name) {
            for a in apps {
                lines.push(format!("tong_applicant {}", wire_name(a)));
            }
        }
        lines.push("tong_end".to_string());
        lines
    }

    /// Create a new guild (`KPlayerTong::Create` `0x080e9060`).
    pub fn create_tong(
        &mut self,
        goddess: Option<&GoddessClient>,
        creator: &mut Role,
        camp: i32,
        name: &str,
        trading: bool,
    ) -> Result<TongData, TongError> {
        let clean_name = name.trim();
        check_create_condition(&self.config, creator, camp, clean_name, trading)?;
        if self.tongs.contains_key(clean_name) {
            return Err(TongError::new(5, "Tên bang hội đã tồn tại!"));
        }
        let now = now_unix();
        let tong = if let Some(g) = goddess {
            g.create_tong(clean_name, &creator.name, camp)
                .map_err(|e| TongError::new(5, format!("Không thể tạo bang: {e}")))?
        } else {
            TongData {
                version: SCHEMA_VERSION,
                name: clean_name.to_string(),
                master: creator.name.clone(),
                camp,
                money: 0,
                recruiting: true,
                members: vec![TongMember {
                    name: creator.name.clone(),
                    figure: TongFigure::Master,
                    title: String::new(),
                    joined_at_unix: now,
                    is_bot: creator.is_simbot,
                }],
                created_at_unix: now,
                saved_at_unix: now,
            }
        };
        let joined = tong
            .members
            .iter()
            .find(|m| m.name == creator.name)
            .map(|m| m.joined_at_unix)
            .unwrap_or(now);
        self.remove_applicant_everywhere(&creator.name);
        apply_membership_to_role(creator, &tong, TongFigure::Master, joined);
        self.tongs.insert(tong.name.clone(), tong.clone());
        Ok(tong)
    }

    /// Submit a join application to a recruiting guild.
    pub fn apply_join(
        &mut self,
        tong_name: &str,
        applicant: &Role,
        applicant_trading: bool,
    ) -> Result<(), TongError> {
        let Some(tong) = self.tongs.get(tong_name) else {
            return Err(TongError::new(1, "Không tìm thấy bang hội này!"));
        };
        check_add_condition(tong, None, applicant, applicant_trading)?;
        let list = self.applicants.entry(tong.name.clone()).or_default();
        if list.iter().any(|n| n == &applicant.name) {
            return Err(TongError::new(4, "Bạn đã gửi đơn xin vào bang này rồi!"));
        }
        list.push(applicant.name.clone());
        Ok(())
    }

    /// Invite a simbot directly into the guild as a `Member` with `is_bot = true`.
    /// Bots never create guilds on their own and keep their appointed figure across restarts.
    pub fn invite_bot_to_tong(
        &mut self,
        goddess: Option<&GoddessClient>,
        actor_name: &str,
        tong_name: &str,
        bot_role: &mut Role,
    ) -> Result<TongData, TongError> {
        let actor_fig = self
            .get_member(tong_name, actor_name)
            .map(|m| m.figure)
            .ok_or_else(|| TongError::new(1, "Bạn không thuộc bang hội này!"))?;
        if !can_manage_applications(actor_fig) {
            return Err(TongError::new(2, "Bạn không có quyền mời bot vào bang!"));
        }
        if !bot_role.is_simbot {
            return Err(TongError::new(3, "Nhân vật này không phải bot!"));
        }
        let tong = self
            .tongs
            .get(tong_name)
            .cloned()
            .ok_or_else(|| TongError::new(1, "Không tìm thấy bang hội!"))?;
        if !tong.recruiting {
            return Err(TongError::new(4, "Bang hội hiện đang đóng chiêu mộ!"));
        }
        if !bot_role.stats.tong_name.is_empty()
            || self
                .tongs
                .values()
                .any(|t| t.members.iter().any(|m| m.name == bot_role.name))
        {
            return Err(TongError::new(5, "Bot này đã ở trong một bang hội khác!"));
        }
        let member = TongMember {
            name: bot_role.name.clone(),
            figure: TongFigure::Member,
            title: String::new(),
            joined_at_unix: now_unix(),
            is_bot: true,
        };
        let updated = if let Some(g) = goddess {
            g.add_tong_member(tong_name, member.clone())
                .map_err(|e| TongError::new(5, format!("Lỗi thêm bot vào bang: {e}")))?
        } else {
            let mut t = tong;
            t.members.push(member.clone());
            t.saved_at_unix = now_unix();
            t
        };
        apply_membership_to_role(bot_role, &updated, TongFigure::Member, member.joined_at_unix);
        self.tongs.insert(updated.name.clone(), updated.clone());
        Ok(updated)
    }

    /// Approve a pending application. Caller must hold `accounts` (never hold across external I/O if avoidable).
    pub fn approve_apply(
        &mut self,
        goddess: Option<&GoddessClient>,
        actor_name: &str,
        tong_name: &str,
        applicant_name: &str,
        applicant_role: &mut Role,
        applicant_trading: bool,
        actor_world: i32,
    ) -> Result<TongData, TongError> {
        let actor_fig = self
            .get_member(tong_name, actor_name)
            .map(|m| m.figure)
            .ok_or_else(|| TongError::new(1, "Bạn không thuộc bang hội này!"))?;
        if !can_manage_applications(actor_fig) {
            return Err(TongError::new(2, "Bạn không có quyền duyệt đơn gia nhập!"));
        }
        let has_app = self
            .applicants
            .get(tong_name)
            .is_some_and(|list| list.iter().any(|n| n == applicant_name));
        if !has_app {
            return Err(TongError::new(3, "Không tìm thấy đơn xin gia nhập của người chơi này!"));
        }
        let tong = self
            .tongs
            .get(tong_name)
            .cloned()
            .ok_or_else(|| TongError::new(1, "Không tìm thấy bang hội!"))?;
        check_add_condition(&tong, Some(actor_world), applicant_role, applicant_trading)?;

        let member = TongMember {
            name: applicant_role.name.clone(),
            figure: TongFigure::Member,
            title: String::new(),
            joined_at_unix: now_unix(),
            is_bot: applicant_role.is_simbot,
        };
        let updated = if let Some(g) = goddess {
            g.add_tong_member(tong_name, member.clone())
                .map_err(|e| TongError::new(5, format!("Lỗi lưu thành viên: {e}")))?
        } else {
            let mut t = tong;
            t.members.push(member.clone());
            t.saved_at_unix = now_unix();
            t
        };
        self.remove_applicant_everywhere(applicant_name);
        apply_membership_to_role(applicant_role, &updated, TongFigure::Member, member.joined_at_unix);
        self.tongs.insert(updated.name.clone(), updated.clone());
        Ok(updated)
    }

    /// Reject a pending join application.
    pub fn reject_apply(
        &mut self,
        actor_name: &str,
        tong_name: &str,
        applicant_name: &str,
    ) -> Result<(), TongError> {
        let actor_fig = self
            .get_member(tong_name, actor_name)
            .map(|m| m.figure)
            .ok_or_else(|| TongError::new(1, "Bạn không thuộc bang hội này!"))?;
        if !can_manage_applications(actor_fig) {
            return Err(TongError::new(2, "Bạn không có quyền từ chối đơn gia nhập!"));
        }
        if !self.remove_applicant(tong_name, applicant_name) {
            return Err(TongError::new(3, "Không tìm thấy đơn xin gia nhập!"));
        }
        Ok(())
    }

    fn remove_applicant(&mut self, tong_name: &str, applicant_name: &str) -> bool {
        let Some(list) = self.applicants.get_mut(tong_name) else {
            return false;
        };
        let before = list.len();
        list.retain(|n| n != applicant_name);
        let removed = list.len() != before;
        if list.is_empty() {
            self.applicants.remove(tong_name);
        }
        removed
    }

    fn remove_applicant_everywhere(&mut self, applicant_name: &str) {
        self.applicants.retain(|_, list| {
            list.retain(|n| n != applicant_name);
            !list.is_empty()
        });
    }

    /// Leave guild voluntarily (`KPlayerTong::CheckLeavePower` `0x080e7f70`).
    pub fn leave_tong(
        &mut self,
        goddess: Option<&GoddessClient>,
        role: &mut Role,
    ) -> Result<TongData, TongError> {
        check_leave_power(role)?;
        let tong_name = role.stats.tong_name.clone();
        let updated = if let Some(g) = goddess {
            g.remove_tong_member(&tong_name, &role.name)
                .map_err(|e| TongError::new(5, format!("Lỗi rời bang: {e}")))?
        } else {
            let mut t = self
                .tongs
                .get(&tong_name)
                .cloned()
                .ok_or_else(|| TongError::new(1, "Không tìm thấy bang hội!"))?;
            t.members.retain(|m| m.name != role.name);
            t.saved_at_unix = now_unix();
            t
        };
        clear_membership_from_role(role);
        self.tongs.insert(updated.name.clone(), updated.clone());
        Ok(updated)
    }

    /// Force-remove a member (`LuaForceLaveTong` `0x08122d30` -> `KPlayer::ForceLeaveTong` `0x080c1c10`).
    /// Returns the updated guild snapshot (or `None` if the guild no longer exists / became empty).
    pub fn force_remove_member(
        &mut self,
        goddess: Option<&GoddessClient>,
        tong_name: &str,
        member_name: &str,
    ) -> Option<TongData> {
        if !self.tongs.contains_key(tong_name) {
            return None;
        }
        let updated = if let Some(g) = goddess {
            match g.remove_tong_member(tong_name, member_name) {
                Ok(t) => t,
                Err(_) => {
                    let mut t = self.tongs.get(tong_name)?.clone();
                    t.members.retain(|m| m.name != member_name);
                    t.saved_at_unix = now_unix();
                    t
                }
            }
        } else {
            let mut t = self.tongs.get(tong_name)?.clone();
            t.members.retain(|m| m.name != member_name);
            t.saved_at_unix = now_unix();
            t
        };
        if updated.members.is_empty() {
            self.tongs.remove(tong_name);
            self.applicants.remove(tong_name);
            None
        } else {
            self.tongs.insert(updated.name.clone(), updated.clone());
            Some(updated)
        }
    }

    /// Kick a member from the guild.
    pub fn kick_member(
        &mut self,
        goddess: Option<&GoddessClient>,
        actor_name: &str,
        tong_name: &str,
        target_name: &str,
        online_target: Option<&mut Role>,
    ) -> Result<TongData, TongError> {
        let actor_fig = self
            .get_member(tong_name, actor_name)
            .map(|m| m.figure)
            .ok_or_else(|| TongError::new(1, "Bạn không thuộc bang hội này!"))?;
        let target_fig = self
            .get_member(tong_name, target_name)
            .map(|m| m.figure)
            .ok_or_else(|| TongError::new(2, "Không tìm thấy thành viên trong bang!"))?;
        check_kick_power(actor_name, actor_fig, target_name, target_fig)?;

        let updated = if let Some(g) = goddess {
            g.remove_tong_member(tong_name, target_name)
                .map_err(|e| TongError::new(5, format!("Lỗi đuổi thành viên: {e}")))?
        } else {
            let mut t = self
                .tongs
                .get(tong_name)
                .cloned()
                .ok_or_else(|| TongError::new(1, "Không tìm thấy bang hội!"))?;
            t.members.retain(|m| m.name != target_name);
            t.saved_at_unix = now_unix();
            t
        };
        if let Some(target_role) = online_target {
            clear_membership_from_role(target_role);
        }
        self.tongs.insert(updated.name.clone(), updated.clone());
        Ok(updated)
    }

    /// Appoint/demote a guild member (`KPlayerTong::CheckInstatePower` `0x080e8d30`).
    pub fn appoint_member(
        &mut self,
        goddess: Option<&GoddessClient>,
        actor_name: &str,
        tong_name: &str,
        target_name: &str,
        new_figure: TongFigure,
        title: Option<String>,
        online_target: Option<&mut Role>,
    ) -> Result<TongData, TongError> {
        let actor_fig = self
            .get_member(tong_name, actor_name)
            .map(|m| m.figure)
            .ok_or_else(|| TongError::new(1, "Bạn không thuộc bang hội này!"))?;
        let target_fig = self
            .get_member(tong_name, target_name)
            .map(|m| m.figure)
            .ok_or_else(|| TongError::new(2, "Không tìm thấy thành viên trong bang!"))?;
        check_instate_power(actor_fig, target_fig, new_figure)?;

        let updated = if let Some(g) = goddess {
            g.set_tong_member_figure(tong_name, target_name, new_figure, title)
                .map_err(|e| TongError::new(5, format!("Lỗi phong chức: {e}")))?
        } else {
            let mut t = self
                .tongs
                .get(tong_name)
                .cloned()
                .ok_or_else(|| TongError::new(1, "Không tìm thấy bang hội!"))?;
            if let Some(m) = t.members.iter_mut().find(|m| m.name == target_name) {
                m.figure = new_figure;
                if let Some(tl) = title {
                    m.title = tl;
                }
            }
            t.saved_at_unix = now_unix();
            t
        };
        if let Some(target_role) = online_target {
            target_role.stats.tong_figure = Some(new_figure);
            target_role.stat_dirty = true;
        }
        self.tongs.insert(updated.name.clone(), updated.clone());
        Ok(updated)
    }

    /// Transfer guild leadership (`KPlayerTong::CheckChangeMasterPower` `0x080e6f60`).
    pub fn transfer_master(
        &mut self,
        goddess: Option<&GoddessClient>,
        actor_role: &mut Role,
        tong_name: &str,
        new_master_name: &str,
        online_new_master: Option<&mut Role>,
    ) -> Result<TongData, TongError> {
        let actor_fig = self
            .get_member(tong_name, &actor_role.name)
            .map(|m| m.figure)
            .ok_or_else(|| TongError::new(1, "Bạn không thuộc bang hội này!"))?;
        check_change_master_power(&actor_role.name, actor_fig, new_master_name)?;
        if self.get_member(tong_name, new_master_name).is_none() {
            return Err(TongError::new(3, "Người nhận chức không ở trong bang hội!"));
        }

        let updated = if let Some(g) = goddess {
            g.change_tong_master(tong_name, new_master_name)
                .map_err(|e| TongError::new(5, format!("Lỗi truyền vị: {e}")))?
        } else {
            let mut t = self
                .tongs
                .get(tong_name)
                .cloned()
                .ok_or_else(|| TongError::new(1, "Không tìm thấy bang hội!"))?;
            let old_master = t.master.clone();
            for m in &mut t.members {
                if m.name == old_master {
                    m.figure = TongFigure::Member;
                } else if m.name == new_master_name {
                    m.figure = TongFigure::Master;
                }
            }
            t.master = new_master_name.to_string();
            t.saved_at_unix = now_unix();
            t
        };
        actor_role.stats.tong_figure = Some(TongFigure::Member);
        actor_role.stat_dirty = true;
        if let Some(nm) = online_new_master {
            nm.stats.tong_figure = Some(TongFigure::Master);
            nm.stat_dirty = true;
        }
        self.tongs.insert(updated.name.clone(), updated.clone());
        Ok(updated)
    }

    /// Toggle whether the guild accepts new join applications.
    pub fn set_recruiting(
        &mut self,
        goddess: Option<&GoddessClient>,
        actor_name: &str,
        tong_name: &str,
        recruiting: bool,
    ) -> Result<TongData, TongError> {
        let actor_fig = self
            .get_member(tong_name, actor_name)
            .map(|m| m.figure)
            .ok_or_else(|| TongError::new(1, "Bạn không thuộc bang hội này!"))?;
        if !can_toggle_recruiting(actor_fig) {
            return Err(TongError::new(2, "Chỉ Bang chủ hoặc Trưởng lão mới có quyền đổi chiêu mộ!"));
        }
        let updated = if let Some(g) = goddess {
            g.set_tong_recruiting(tong_name, recruiting)
                .map_err(|e| TongError::new(5, format!("Lỗi cập nhật chiêu mộ: {e}")))?
        } else {
            let mut t = self
                .tongs
                .get(tong_name)
                .cloned()
                .ok_or_else(|| TongError::new(1, "Không tìm thấy bang hội!"))?;
            t.recruiting = recruiting;
            t.saved_at_unix = now_unix();
            t
        };
        self.tongs.insert(updated.name.clone(), updated.clone());
        Ok(updated)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pk;
    use jx_role::{Request, Response};
    use std::path::Path;
    use std::sync::{Arc, Mutex};

    fn test_tables() -> crate::player::PlayerTables {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/server");
        if path.is_dir() {
            jx_legacy_loader::load_player_tables(&DataRoot::open(path).expect("server data"))
        } else {
            let empty = std::env::temp_dir().join("jx-tong-test-empty");
            let _ = std::fs::create_dir_all(&empty);
            jx_legacy_loader::load_player_tables(&DataRoot::open(&empty).expect("empty root"))
        }
    }

    fn test_role(name: &str, level: i32, lead_level: i32, camp: i32) -> Role {
        let tables = test_tables();
        let mut r = pk::tests::person(&tables, name, camp, 1);
        r.world = 53;
        r.stats.level = level;
        r.stats.lead_level = lead_level;
        r.stats.camp = camp;
        r.stats.cur_camp = camp;
        r
    }

    #[test]
    fn tongset_config_parses_lead_leval_typo_and_defaults() {
        let cfg = TongConfig::parse("[TongCreate]\nLevel=50\nLeadLeval=20\n");
        assert_eq!(cfg.min_level, 50);
        assert_eq!(cfg.min_lead_level, 20);

        let fallback = TongConfig::parse("");
        assert_eq!(fallback, TongConfig::default());
    }

    #[cfg_attr(no_server_data, ignore = "cần data/server")]
    #[test]
    fn tongset_config_loads_from_server_data() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/server");
        let root = DataRoot::open(path).expect("server data");
        let cfg = TongConfig::load(&root);
        assert_eq!(cfg.min_level, 50);
        assert_eq!(cfg.min_lead_level, 20);
    }

    #[test]
    fn create_condition_checks_all_rules() {
        let cfg = TongConfig::default();
        let ok = test_role("BangChu", 50, 20, CAMP_FREE);
        assert!(check_create_condition(&cfg, &ok, CAMP_JUSTICE, "Thiên Hạ", false).is_ok());

        // Trading (code 2)
        assert_eq!(
            check_create_condition(&cfg, &ok, CAMP_JUSTICE, "Thiên Hạ", true)
                .unwrap_err()
                .code,
            2
        );
        // Invalid name (code 3)
        assert_eq!(
            check_create_condition(&cfg, &ok, CAMP_JUSTICE, "  ", false)
                .unwrap_err()
                .code,
            3
        );
        // Invalid camp (code 4)
        assert_eq!(
            check_create_condition(&cfg, &ok, CAMP_FREE, "Thiên Hạ", false)
                .unwrap_err()
                .code,
            4
        );
        // Already in tong (code 5)
        let mut in_tong = test_role("BangChu", 50, 20, CAMP_FREE);
        in_tong.stats.tong_name = "Old".into();
        assert_eq!(
            check_create_condition(&cfg, &in_tong, CAMP_JUSTICE, "New", false)
                .unwrap_err()
                .code,
            5
        );
        // Not free camp (code 6)
        let not_free = test_role("Sect", 60, 25, CAMP_JUSTICE);
        assert_eq!(
            check_create_condition(&cfg, &not_free, CAMP_JUSTICE, "Thiên Hạ", false)
                .unwrap_err()
                .code,
            6
        );
        // In team (code 9)
        let mut in_team = test_role("BangChu", 50, 20, CAMP_FREE);
        in_team.team_id = 42;
        assert_eq!(
            check_create_condition(&cfg, &in_team, CAMP_JUSTICE, "Thiên Hạ", false)
                .unwrap_err()
                .code,
            9
        );
        // Level < 50
        let low_lv = test_role("LowLv", 49, 20, CAMP_FREE);
        assert!(check_create_condition(&cfg, &low_lv, CAMP_JUSTICE, "Thiên Hạ", false).is_err());
        // Lead level < 20
        let low_lead = test_role("LowLead", 50, 19, CAMP_FREE);
        assert!(check_create_condition(&cfg, &low_lead, CAMP_JUSTICE, "Thiên Hạ", false).is_err());
    }

    #[test]
    fn full_guild_lifecycle_and_permissions() {
        let mut mgr = TongManager::default();
        let mut master = test_role("A", 60, 25, CAMP_FREE);
        let mut m1 = test_role("B", 50, 5, CAMP_FREE);
        let mut m2 = test_role("C", 50, 5, CAMP_FREE);

        let t = mgr
            .create_tong(None, &mut master, CAMP_JUSTICE, "Hắc Hổ", false)
            .unwrap();
        assert_eq!(t.camp, CAMP_JUSTICE);
        assert_eq!(master.stats.tong_name, "Hắc Hổ");
        assert_eq!(master.stats.tong_figure, Some(TongFigure::Master));
        assert_eq!(master.stats.camp, CAMP_JUSTICE);
        assert_eq!(master.stats.cur_camp, CAMP_JUSTICE);

        // Duplicate name rejected
        let mut other = test_role("D", 60, 25, CAMP_FREE);
        assert!(mgr.create_tong(None, &mut other, CAMP_EVIL, "Hắc Hổ", false).is_err());

        // Apply & approve
        mgr.apply_join("Hắc Hổ", &m1, false).unwrap();
        mgr.apply_join("Hắc Hổ", &m2, false).unwrap();
        mgr.approve_apply(None, "A", "Hắc Hổ", "B", &mut m1, false, 53)
            .unwrap();
        assert_eq!(m1.stats.tong_name, "Hắc Hổ");
        assert_eq!(m1.stats.camp, CAMP_JUSTICE);

        // Reject application
        mgr.reject_apply("A", "Hắc Hổ", "C").unwrap();
        assert!(mgr.applicants.is_empty());

        // Toggle recruiting
        mgr.set_recruiting(None, "A", "Hắc Hổ", false).unwrap();
        assert!(mgr.apply_join("Hắc Hổ", &m2, false).is_err());
        mgr.set_recruiting(None, "A", "Hắc Hổ", true).unwrap();
        mgr.apply_join("Hắc Hổ", &m2, false).unwrap();
        mgr.approve_apply(None, "A", "Hắc Hổ", "C", &mut m2, false, 53)
            .unwrap();

        // Appoint B as Director (Master only; Member B cannot appoint anyone yet)
        assert!(mgr
            .appoint_member(None, "B", "Hắc Hổ", "C", TongFigure::Manager, None, Some(&mut m2))
            .is_err());
        mgr.appoint_member(
            None,
            "A",
            "Hắc Hổ",
            "B",
            TongFigure::Director,
            Some("Trưởng lão".into()),
            Some(&mut m1),
        )
        .unwrap();
        assert_eq!(m1.stats.tong_figure, Some(TongFigure::Director));

        // Same-rank appointment rejected (`0x080e8dad`)
        assert_eq!(
            mgr.appoint_member(None, "A", "Hắc Hổ", "B", TongFigure::Director, None, Some(&mut m1))
                .unwrap_err()
                .code,
            4
        );

        // Director B (`0x080e8d89`) can appoint Member C -> Manager, but CANNOT promote C -> Director
        assert!(mgr
            .appoint_member(None, "B", "Hắc Hổ", "C", TongFigure::Director, None, Some(&mut m2))
            .is_err());
        mgr.appoint_member(None, "B", "Hắc Hổ", "C", TongFigure::Manager, None, Some(&mut m2))
            .unwrap();
        assert_eq!(m2.stats.tong_figure, Some(TongFigure::Manager));

        // Master cannot leave before transferring
        assert!(mgr.leave_tong(None, &mut master).is_err());

        // Director B can kick Manager C, but not Master A
        assert!(mgr.kick_member(None, "B", "Hắc Hổ", "A", Some(&mut master)).is_err());
        mgr.kick_member(None, "B", "Hắc Hổ", "C", Some(&mut m2))
            .unwrap();
        assert!(m2.stats.tong_name.is_empty());
        assert_eq!(m2.stats.camp, CAMP_FREE);

        // Transfer master A -> B
        mgr.transfer_master(None, &mut master, "Hắc Hổ", "B", Some(&mut m1))
            .unwrap();
        assert_eq!(master.stats.tong_figure, Some(TongFigure::Member));
        assert_eq!(m1.stats.tong_figure, Some(TongFigure::Master));

        // Sync role on login reconciles offline promotion/kick/disband
        let mut offline_member = test_role("OfflineKicked", 50, 5, CAMP_JUSTICE);
        offline_member.stats.tong_name = "Hắc Hổ".into();
        offline_member.stats.tong_figure = Some(TongFigure::Member);
        sync_role_with_manager(&mgr, &mut offline_member);
        assert!(offline_member.stats.tong_name.is_empty());
        assert_eq!(offline_member.stats.camp, CAMP_FREE);

        // Former master A can now leave
        mgr.leave_tong(None, &mut master).unwrap();
        assert!(master.stats.tong_name.is_empty());
        assert_eq!(master.stats.camp, CAMP_FREE);

        // Snapshot formatting matches client tong_ui contract
        let lines = mgr.format_state_lines("Hắc Hổ");
        assert_eq!(lines[0], "tong_state Hắc_Hổ B 1 0 1");
        assert_eq!(lines.last().unwrap(), "tong_end");
    }

    #[test]
    fn pk_blocks_same_tong_except_revenge_or_free_camp() {
        let mut a = test_role("A", 60, 20, CAMP_JUSTICE);
        let mut b = test_role("B", 60, 20, CAMP_JUSTICE);
        a.stats.tong_name = "Hắc Hổ".into();
        b.stats.tong_name = "Hắc Hổ".into();
        a.stats.fight_state = 1;
        b.stats.fight_state = 1;
        a.stats.pk_mode = 2; // Đồ sát
        b.stats.pk_mode = 1;

        assert_eq!(pk::relation(&a, &b, "acct_b"), pk::Relation::Ally);
        assert_eq!(
            pk::can_attack(&a, &b, "acct_b"),
            Err("Không thể tấn công thành viên cùng bang!")
        );

        // Even when `cur_camp` temporarily differs (e.g., cross-camp party), Đồ sát still
        // respects same-tong protection (`KNpcSet::GetRelation` `0x080b6686`).
        b.stats.cur_camp = CAMP_EVIL;
        assert_eq!(pk::relation(&a, &b, "acct_b"), pk::Relation::Ally);
        assert_eq!(
            pk::can_attack(&a, &b, "acct_b"),
            Err("Không thể tấn công thành viên cùng bang!")
        );
        b.stats.cur_camp = CAMP_JUSTICE;

        // Active revenge overrides same-tong block
        a.revenge = Some(pk::Revenge {
            aim: "acct_b".into(),
            launcher: true,
            start_tick: 0,
            active: true,
        });
        assert_eq!(pk::relation(&a, &b, "acct_b"), pk::Relation::Enemy);
        a.revenge = None;

        // CAMP_FREE overrides same-tong block
        a.stats.camp = CAMP_FREE;
        a.stats.cur_camp = CAMP_FREE;
        assert_eq!(pk::relation(&a, &b, "acct_b"), pk::Relation::Enemy);
    }

    #[test]
    fn goddess_sync_persists_tong_mutations() {
        let store: Arc<Mutex<HashMap<String, TongData>>> = Arc::new(Mutex::new(HashMap::new()));
        let store_clone = Arc::clone(&store);
        let client = GoddessClient::local("gs-test", move |req| {
            let mut db = store_clone.lock().unwrap();
            match req {
                Request::CreateTong { name, master, camp } => {
                    if db.contains_key(&name) {
                        return Response::Error {
                            code: "exists".into(),
                            message: "duplicate".into(),
                        };
                    }
                    let t = TongData {
                        version: SCHEMA_VERSION,
                        name: name.clone(),
                        master: master.clone(),
                        camp,
                        money: 0,
                        recruiting: true,
                        members: vec![TongMember {
                            name: master,
                            figure: TongFigure::Master,
                            title: String::new(),
                            joined_at_unix: 100,
                            is_bot: false,
                        }],
                        created_at_unix: 100,
                        saved_at_unix: 100,
                    };
                    db.insert(name, t.clone());
                    Response::Tong { tong: Box::new(t) }
                }
                Request::AddTongMember { tong_name, member } => {
                    let t = db.get_mut(&tong_name).unwrap();
                    t.members.push(member);
                    Response::Tong {
                        tong: Box::new(t.clone()),
                    }
                }
                Request::ListTongs => Response::TongList {
                    tongs: db.values().map(|t| t.summary()).collect(),
                },
                Request::GetTong { name } => match db.get(&name) {
                    Some(t) => Response::Tong {
                        tong: Box::new(t.clone()),
                    },
                    None => Response::Error {
                        code: "not_found".into(),
                        message: "missing".into(),
                    },
                },
                _ => Response::Ok,
            }
        });

        let mut mgr = TongManager::default();
        let mut master = test_role("ChuBang", 60, 25, CAMP_FREE);
        let mut member = test_role("Dan", 50, 5, CAMP_FREE);
        mgr.create_tong(Some(&client), &mut master, CAMP_EVIL, "Vạn Độc", false)
            .unwrap();
        mgr.apply_join("Vạn Độc", &member, false).unwrap();
        mgr.approve_apply(
            Some(&client),
            "ChuBang",
            "Vạn Độc",
            "Dan",
            &mut member,
            false,
            53,
        )
        .unwrap();

        // Reload into a fresh manager simulating server restart.
        let mut reloaded = TongManager::default();
        assert_eq!(reloaded.load_from_goddess(&client).unwrap(), 1);
        let t = reloaded.get("Vạn Độc").unwrap();
        assert_eq!(t.members.len(), 2);
        assert_eq!(t.camp, CAMP_EVIL);
    }

    #[test]
    fn bot_joins_persists_figure_across_goddess_restart_and_gets_kicked_535() {
        let store: Arc<Mutex<HashMap<String, TongData>>> = Arc::new(Mutex::new(HashMap::new()));
        let store_clone = Arc::clone(&store);
        let client = GoddessClient::local("gs-bot-test", move |req| {
            let mut db = store_clone.lock().unwrap();
            match req {
                Request::CreateTong { name, master, camp } => {
                    let t = TongData {
                        version: SCHEMA_VERSION,
                        name: name.clone(),
                        master: master.clone(),
                        camp,
                        money: 0,
                        recruiting: true,
                        members: vec![TongMember {
                            name: master,
                            figure: TongFigure::Master,
                            title: String::new(),
                            joined_at_unix: 100,
                            is_bot: false,
                        }],
                        created_at_unix: 100,
                        saved_at_unix: 100,
                    };
                    db.insert(name, t.clone());
                    Response::Tong { tong: Box::new(t) }
                }
                Request::AddTongMember { tong_name, member } => {
                    let t = db.get_mut(&tong_name).unwrap();
                    t.members.push(member);
                    Response::Tong { tong: Box::new(t.clone()) }
                }
                Request::SetTongMemberFigure { tong_name, member_name, figure, title } => {
                    let t = db.get_mut(&tong_name).unwrap();
                    let m = t.members.iter_mut().find(|m| m.name == member_name).unwrap();
                    m.figure = figure;
                    if let Some(tl) = title {
                        m.title = tl;
                    }
                    Response::Tong { tong: Box::new(t.clone()) }
                }
                Request::RemoveTongMember { tong_name, member_name } => {
                    let t = db.get_mut(&tong_name).unwrap();
                    t.members.retain(|m| m.name != member_name);
                    Response::Tong { tong: Box::new(t.clone()) }
                }
                Request::ListTongs => Response::TongList {
                    tongs: db.values().map(|t| t.summary()).collect(),
                },
                Request::GetTong { name } => Response::Tong {
                    tong: Box::new(db.get(&name).unwrap().clone()),
                },
                _ => Response::Ok,
            }
        });

        let mut mgr = TongManager::default();
        let mut master = test_role("BangChu", 60, 25, CAMP_FREE);
        let mut bot = test_role("BotHiepKhach", 60, 25, CAMP_FREE);
        bot.is_simbot = true;

        // Bot cannot create a guild on its own.
        assert!(mgr.create_tong(Some(&client), &mut bot, CAMP_JUSTICE, "BotBang", false).is_err());

        // Player creates guild, invites bot, appoints bot as Director.
        mgr.create_tong(Some(&client), &mut master, CAMP_JUSTICE, "Minh Giáo", false).unwrap();
        mgr.invite_bot_to_tong(Some(&client), "BangChu", "Minh Giáo", &mut bot).unwrap();
        assert_eq!(bot.stats.tong_name, "Minh Giáo");
        assert_eq!(bot.stats.tong_figure, Some(TongFigure::Member));

        // Duplicate invite must be rejected.
        assert!(mgr.invite_bot_to_tong(Some(&client), "BangChu", "Minh Giáo", &mut bot).is_err());

        mgr.appoint_member(
            Some(&client),
            "BangChu",
            "Minh Giáo",
            "BotHiepKhach",
            TongFigure::Director,
            Some("Trưởng lão".into()),
            Some(&mut bot),
        )
        .unwrap();
        assert_eq!(bot.stats.tong_figure, Some(TongFigure::Director));

        // Simulate server restart: reload into fresh TongManager from goddess, and verify a
        // freshly respawned bot (empty `tong_name`) regains membership + `Director` figure.
        let mut restarted = TongManager::default();
        assert_eq!(restarted.load_from_goddess(&client).unwrap(), 1);
        let saved_bot = restarted.get_member("Minh Giáo", "BotHiepKhach").unwrap();
        assert!(saved_bot.is_bot);
        assert_eq!(saved_bot.figure, TongFigure::Director);

        let mut respawned_bot = test_role("BotHiepKhach", 60, 25, CAMP_FREE);
        respawned_bot.is_simbot = true;
        sync_role_with_manager(&restarted, &mut respawned_bot);
        assert_eq!(respawned_bot.stats.tong_name, "Minh Giáo");
        assert_eq!(respawned_bot.stats.tong_figure, Some(TongFigure::Director));

        // Kick bot and verify member count updates in goddess.
        restarted
            .kick_member(Some(&client), "BangChu", "Minh Giáo", "BotHiepKhach", Some(&mut respawned_bot))
            .unwrap();
        assert!(respawned_bot.stats.tong_name.is_empty());
        assert_eq!(restarted.get("Minh Giáo").unwrap().members.len(), 1);
        assert_eq!(client.get_tong("Minh Giáo").unwrap().members.len(), 1);
    }
}
