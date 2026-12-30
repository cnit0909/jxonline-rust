//! Player menu state (`KPlayerMenuState`, `re/dump/jx_linux_y`):
//! - `KPlayer::TradeApplyOpen` (`0x080c2950`)
//! - `KPlayer::TradeApplyClose` (`0x080c26e0`)
//! - `KPlayerMenuState::SetState` (`0x080d9d60`)
//!
//! States:
//! - `0`: Normal
//! - `1`: Team open (recruiting)
//! - `2`: Trade open (with optional banner <= 255 bytes)
//! - `3`: Actively trading

pub const MENU_STATE_NORMAL: u8 = 0;
pub const MENU_STATE_TEAM_OPEN: u8 = 1;
pub const MENU_STATE_TRADE_OPEN: u8 = 2;
pub const MENU_STATE_TRADING: u8 = 3;

/// Maximum trade banner length (`0xff` = 255 bytes in `TradeApplyOpen`).
pub const MAX_TRADE_BANNER_BYTES: usize = 255;

/// Truncate a trade banner cleanly on a UTF-8 character boundary to at most `255` bytes.
pub fn truncate_trade_banner(input: &str) -> String {
    let cleaned = input.replace(['\r', '\n'], " ");
    let trimmed = cleaned.trim();
    if trimmed.len() <= MAX_TRADE_BANNER_BYTES {
        return trimmed.to_string();
    }
    let mut end = MAX_TRADE_BANNER_BYTES;
    while end > 0 && !trimmed.is_char_boundary(end) {
        end -= 1;
    }
    trimmed[..end].to_string()
}

/// Apply `KPlayer::TradeApplyOpen` (`0x080c2950`).
/// Returns `Ok(close_team_open)` where `true` means caller must close team recruitment first.
pub fn apply_trade_open(
    current_state: &mut u8,
    banner: &mut String,
    raw_banner: &str,
    is_trading: bool,
    is_stalling: bool,
) -> Result<bool, &'static str> {
    if is_trading {
        return Err("Đang trong phiên giao dịch, không thể mở trạng thái giao dịch!");
    }
    if is_stalling {
        return Err("Đang bày bán, không thể mở trạng thái giao dịch!");
    }
    if !matches!(
        *current_state,
        MENU_STATE_NORMAL | MENU_STATE_TEAM_OPEN | MENU_STATE_TRADE_OPEN
    ) {
        return Err("Trạng thái hiện tại không cho phép mở giao dịch!");
    }
    let close_team = *current_state == MENU_STATE_TEAM_OPEN;
    *current_state = MENU_STATE_TRADE_OPEN;
    *banner = truncate_trade_banner(raw_banner);
    Ok(close_team)
}

/// Apply `KPlayer::TradeApplyClose` (`0x080c26e0`).
pub fn apply_trade_close(
    current_state: &mut u8,
    banner: &mut String,
    is_trading: bool,
) -> Result<(), &'static str> {
    if is_trading || *current_state == MENU_STATE_TRADING {
        return Err("Đang trong phiên giao dịch, không thể tắt trạng thái giao dịch!");
    }
    *current_state = MENU_STATE_NORMAL;
    banner.clear();
    Ok(())
}

/// Format broadcast line sent to self and nearby players (`opcode 0x76` equivalent).
pub fn format_menu_state_line(player_id: u32, state: u8, banner: &str) -> String {
    if state == MENU_STATE_TRADE_OPEN && !banner.is_empty() {
        format!("menu_state {player_id} {state} {banner}")
    } else {
        format!("menu_state {player_id} {state}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_state_transitions_and_guards_621() {
        let mut state = MENU_STATE_NORMAL;
        let mut banner = String::new();

        // 0 -> 2 with banner
        let closed_team = apply_trade_open(&mut state, &mut banner, "Ban kiem vang", false, false).unwrap();
        assert!(!closed_team);
        assert_eq!(state, MENU_STATE_TRADE_OPEN);
        assert_eq!(banner, "Ban kiem vang");
        assert_eq!(format_menu_state_line(7, state, &banner), "menu_state 7 2 Ban kiem vang");

        // 2 -> 2 updates banner
        apply_trade_open(&mut state, &mut banner, "Mua thuoc", false, false).unwrap();
        assert_eq!(banner, "Mua thuoc");

        // 1 (team open) -> 2 signals team close
        state = MENU_STATE_TEAM_OPEN;
        let closed_team = apply_trade_open(&mut state, &mut banner, "Doi do", false, false).unwrap();
        assert!(closed_team);
        assert_eq!(state, MENU_STATE_TRADE_OPEN);

        // Reject when trading or stalling
        assert!(apply_trade_open(&mut state, &mut banner, "x", true, false).is_err());
        assert!(apply_trade_open(&mut state, &mut banner, "x", false, true).is_err());

        // 3 (trading) rejects both open and close
        state = MENU_STATE_TRADING;
        assert!(apply_trade_open(&mut state, &mut banner, "x", false, false).is_err());
        assert!(apply_trade_close(&mut state, &mut banner, false).is_err());

        // 2 -> 0 clears banner
        state = MENU_STATE_TRADE_OPEN;
        assert!(apply_trade_close(&mut state, &mut banner, true).is_err());
        apply_trade_close(&mut state, &mut banner, false).unwrap();
        assert_eq!(state, MENU_STATE_NORMAL);
        assert!(banner.is_empty());
        assert_eq!(format_menu_state_line(7, state, &banner), "menu_state 7 0");
    }

    #[test]
    fn trade_banner_truncates_utf8_at_255_bytes() {
        let long_ascii = "a".repeat(300);
        assert_eq!(truncate_trade_banner(&long_ascii).len(), MAX_TRADE_BANNER_BYTES);

        // 2-byte UTF-8 char 'đ' repeated 200 times (400 bytes) must stay valid UTF-8 <= 255 bytes
        let long_vi = "đ".repeat(200);
        let cut = truncate_trade_banner(&long_vi);
        assert!(cut.len() <= MAX_TRADE_BANNER_BYTES);
        assert_eq!(cut.len() % 2, 0);
        assert!(std::str::from_utf8(cut.as_bytes()).is_ok());
    }
}
