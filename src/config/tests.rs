use egui::Color32;

use super::load::strip_comment;
use super::*;

#[test]
fn inline_comments_are_stripped_but_colors_kept() {
    assert_eq!(strip_comment(" block        # block | bar").trim(), "block");
    assert_eq!(strip_comment(" #1f1b1e").trim(), "#1f1b1e");
    assert_eq!(strip_comment(" 4=#6cb6ff  # blue").trim(), "4=#6cb6ff");
}

#[test]
fn tab_attention_color_defaults_to_yellow() {
    let mut cfg = Config::default();
    assert_eq!(cfg.attention_color(), cfg.palette[3]);
    cfg.apply("tab-attention-color", "#ff3b30").unwrap();
    assert_eq!(cfg.attention_color(), Color32::from_rgb(0xff, 0x3b, 0x30));
    assert!(cfg.apply("tab-attention-color", "red-ish").is_err());
}

#[test]
fn tab_bar_is_top_or_sidebar() {
    let mut cfg = Config::default();
    assert_eq!(cfg.tab_bar, TabBar::Top);
    assert!(!cfg.sidebar());
    cfg.apply("tab-bar", "sidebar").unwrap();
    assert!(cfg.sidebar());
    cfg.apply("tab-bar", "top").unwrap();
    assert_eq!(cfg.tab_bar, TabBar::Top);
    assert!(cfg.apply("tab-bar", "left").is_err());
}

#[test]
fn agents_tab_is_full_or_icon() {
    let mut cfg = Config::default();
    assert_eq!(cfg.agents_tab, AgentsTab::Full);
    cfg.apply("agents-tab", "icon").unwrap();
    assert_eq!(cfg.agents_tab, AgentsTab::Icon);
    cfg.apply("agents-tab", "full").unwrap();
    assert_eq!(cfg.agents_tab, AgentsTab::Full);
    assert!(cfg.apply("agents-tab", "small").is_err());
}

#[test]
fn mobile_still_picks_the_tab_bar() {
    let mut cfg = Config::default();
    cfg.apply("mobile", "true").unwrap();
    assert_eq!(cfg.tab_bar, TabBar::Sidebar);
    cfg.apply("mobile", "false").unwrap();
    assert_eq!(cfg.tab_bar, TabBar::Top);
    assert!(cfg.apply("mobile", "yes").is_err());
}

#[test]
fn explorer_view_picks_a_layout() {
    let mut cfg = Config::default();
    assert_eq!(cfg.explorer_view, View::List);
    cfg.apply("explorer-view", "grid").unwrap();
    assert_eq!(cfg.explorer_view, View::Grid);
    cfg.apply("explorer-view", "list").unwrap();
    assert_eq!(cfg.explorer_view, View::List);
    assert!(cfg.apply("explorer-view", "icons").is_err());
}

#[test]
fn background_style_defaults_to_the_wallpaper() {
    let mut cfg = Config::default();
    assert_eq!(cfg.background_style, BackgroundStyle::Wallpaper);
    cfg.apply("background-style", "solid").unwrap();
    assert_eq!(cfg.background_style, BackgroundStyle::Solid);
    cfg.apply("background-style", "wallpaper").unwrap();
    assert_eq!(cfg.background_style, BackgroundStyle::Wallpaper);
    assert!(cfg.apply("background-style", "#000000").is_err());
    // The color stays its own key.
    cfg.apply("background", "#102030").unwrap();
    assert_eq!(cfg.background_style, BackgroundStyle::Wallpaper);
}

#[test]
fn glass_is_on_unless_turned_off() {
    let mut cfg = Config::default();
    assert!(cfg.glass);
    cfg.apply("glass", "false").unwrap();
    assert!(!cfg.glass);
    assert!(cfg.apply("glass", "maybe").is_err());
}

#[test]
fn tab_animation_picks_a_style() {
    let mut cfg = Config::default();
    assert_eq!(cfg.tab_animation, TabAnimation::Glide);
    for (v, want) in [("ink", TabAnimation::Ink), ("none", TabAnimation::None), ("glide", TabAnimation::Glide)] {
        cfg.apply("tab-animation", v).unwrap();
        assert_eq!(cfg.tab_animation, want);
    }
    assert!(cfg.apply("tab-animation", "fade").is_err());
}

#[test]
fn restore_session_defaults_on() {
    let mut cfg = Config::default();
    assert!(cfg.restore_session);
    cfg.apply("restore-session", "false").unwrap();
    assert!(!cfg.restore_session);
    assert!(cfg.apply("restore-session", "no").is_err());
}

#[test]
fn system_notifications_default_off() {
    let mut cfg = Config::default();
    assert!(!cfg.system_notifications);
    cfg.apply("system-notifications", "true").unwrap();
    assert!(cfg.system_notifications);
    assert!(cfg.apply("system-notifications", "loud").is_err());
}

#[test]
fn enum_errors_list_the_words() {
    let mut cfg = Config::default();
    assert_eq!(cfg.apply("ssh-mic", "loud"), Err("invalid ssh-mic `loud` (off, manual or auto)".into()));
    assert_eq!(cfg.apply("tab-bar", "left"), Err("invalid tab-bar `left` (top or sidebar)".into()));
    assert!(cfg.apply("cursor-style", "x").unwrap_err().contains("block, bar or underline"));
}

#[test]
fn enum_aliases_still_read() {
    let mut cfg = Config::default();
    cfg.apply("ssh-agent-shim", "true").unwrap();
    assert_eq!(cfg.ssh_agent_shim, AgentShim::On);
    cfg.apply("ssh-agent-shim", "false").unwrap();
    assert_eq!(cfg.ssh_agent_shim, AgentShim::Off);
    cfg.apply("ssh-mic", "true").unwrap();
    assert_eq!(cfg.ssh_mic, SshMic::Manual);
}

#[test]
fn selection_menu_is_on_by_default_and_a_boolean() {
    let mut cfg = Config::default();
    assert!(cfg.selection_menu);
    cfg.apply("selection-menu", "false").unwrap();
    assert!(!cfg.selection_menu);
    assert!(cfg.apply("selection-menu", "maybe").is_err());
    assert!(Config::parse("selection-menu = false\n", "config").warnings.is_empty());
}

#[test]
fn copy_on_select_is_a_boolean() {
    let mut cfg = Config::default();
    cfg.apply("copy-on-select", "false").unwrap();
    assert!(!cfg.copy_on_select);
    cfg.apply("copy-on-select", "true").unwrap();
    assert!(cfg.copy_on_select);
    assert_eq!(cfg.apply("copy-on-select", "flase").unwrap_err(), "invalid copy-on-select `flase` (true, false or clipboard)");
    assert!(cfg.copy_on_select);
    cfg.apply("copy-on-select", "false").unwrap();
    // Ghostty's `clipboard` turns it on.
    cfg.apply("copy-on-select", "clipboard").unwrap();
    assert!(cfg.copy_on_select);
    assert!(Config::parse("copy-on-select = clipboard\n", "config").warnings.is_empty());
}

#[test]
fn accent_is_a_color_and_a_bad_one_warns_and_keeps_the_default() {
    assert_eq!(Config::default().accent, crate::ui::theme::ACCENT);
    let cfg = Config::parse("accent = #ff8800\n", "config");
    assert!(cfg.warnings.is_empty(), "{:?}", cfg.warnings);
    assert_eq!(cfg.accent, Color32::from_rgb(0xff, 0x88, 0x00));
    assert_eq!(crate::ui::theme::Theme::from_config(&cfg).accent, cfg.accent);
    for bad in ["orange-ish", "#12345", ""] {
        let cfg = Config::parse(&format!("accent = {bad}\n"), "config");
        assert_eq!(cfg.warnings.len(), 1, "{bad:?}: {:?}", cfg.warnings);
        assert!(cfg.warnings[0].starts_with("config:1:"), "{:?}", cfg.warnings);
        assert_eq!(cfg.accent, crate::ui::theme::ACCENT, "{bad:?}: the default");
    }
}

#[test]
fn parse_collects_warnings_with_line_numbers() {
    let cfg = Config::parse("font-size = 14\nnonsense\ncopy-on-select = flase\nglass = false\n", "nex.conf");
    assert_eq!(cfg.warnings, ["nex.conf:2: expected `key = value`", "nex.conf:3: invalid copy-on-select `flase` (true, false or clipboard)"]);
    assert!(!cfg.glass);
}

#[test]
fn agents_same_tab_key_is_a_key_or_none() {
    let mut cfg = Config::default();
    assert_eq!(cfg.agents_same_tab_key, SameTabKey::Shift);
    for (word, key) in [("ctrl", SameTabKey::Ctrl), ("alt", SameTabKey::Alt), ("none", SameTabKey::None), ("shift", SameTabKey::Shift)] {
        cfg.apply("agents-same-tab-key", word).unwrap();
        assert_eq!(cfg.agents_same_tab_key, key);
    }
    assert!(cfg.apply("agents-same-tab-key", "super").is_err());
    assert_eq!(cfg.agents_same_tab_key, SameTabKey::Shift, "a bad word changes nothing");
}
