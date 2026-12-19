//! Ghostty-style configuration: a plain `key = value` file in the platform's config folder
//! (`$XDG_CONFIG_HOME/nex/config`, falling back to `~/.config/nex/config`, on Linux and
//! macOS), or the file given with `--config`.
//!
//! Unknown keys are reported on stderr and ignored, so a typo never prevents startup.
//! The file is reloaded when it changes, or on Ctrl+Shift+, (see `app/reload.rs`).

use egui::Color32;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::SystemTime;

/// The smallest and largest font size, in points: for the config, zooming a pane and a
/// saved session alike.
pub const FONT_MIN: f32 = 6.0;
pub const FONT_MAX: f32 = 72.0;

/// A config value that is one of a few words.
trait ConfigEnum: Sized {
    /// The words it takes, each variant's main one, in order (aliases such as `true` aren't listed).
    const VALUES: &'static [&'static str];
    fn from_word(word: &str) -> Option<Self>;
}

/// Implements [`ConfigEnum`] for an enum: each arm is the words (the first is the main one, listed
/// in errors) and the variant they mean.
macro_rules! config_enum {
    ($ty:ident { $($first:literal $(| $alias:literal)* => $variant:ident),+ $(,)? }) => {
        impl ConfigEnum for $ty {
            const VALUES: &'static [&'static str] = &[$($first),+];

            fn from_word(word: &str) -> Option<Self> {
                match word {
                    $($first $(| $alias)* => Some(Self::$variant),)+
                    _ => None,
                }
            }
        }
    };
}

/// `value` as `T`, or an error naming `key` and the words it takes:
/// "invalid ssh-mic `loud` (off, manual or auto)".
fn word<T: ConfigEnum>(key: &str, value: &str) -> Result<T, String> {
    T::from_word(value).ok_or_else(|| {
        let list = match T::VALUES {
            [rest @ .., last] if !rest.is_empty() => format!("{} or {last}", rest.join(", ")),
            values => values.concat(),
        };
        format!("invalid {key} `{value}` ({list})")
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CursorStyle {
    Block,
    Bar,
    Underline,
}

config_enum!(CursorStyle { "block" => Block, "bar" => Bar, "underline" => Underline });

/// What is behind nex's panes (`background-style`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BackgroundStyle {
    /// The OS wallpaper, through a see-through window the OS blurs where it can; panes are
    /// frosted glass over it, `background-opacity` their tint's strength.
    #[default]
    Wallpaper,
    /// An opaque window in the `background` color, `background-opacity` as its alpha.
    Solid,
}

config_enum!(BackgroundStyle { "wallpaper" => Wallpaper, "solid" => Solid });

/// Where the tabs are (`tab-bar`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabBar {
    /// In the title bar across the top.
    Top,
    /// A left sidebar of large icon tiles, with touch-sized pane-header buttons and dialogs:
    /// for phone-sized touch screens.
    Sidebar,
}

config_enum!(TabBar { "top" => Top, "sidebar" => Sidebar });

/// How the file explorer lists a folder (`explorer-view`): rows, or a grid of tiles.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum View {
    #[default]
    List,
    Grid,
}

config_enum!(View { "list" => List, "grid" => Grid });

/// How the Agents tab at the start of the tab strip looks (`agents-tab`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgentsTab {
    /// The dog, "Agents" and a summary under it ("1 needs you").
    Full,
    /// Just the dog, with a bubble counting the agents that need you or are done: for narrow
    /// screens. The default on Android.
    Icon,
}

config_enum!(AgentsTab { "full" => Full, "icon" => Icon });

/// How switching tabs animates (`tab-animation`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabAnimation {
    /// The new tab soaks through the old one from a drop under its tab.
    Ink,
    /// The old tab glides out the way the tab pill is moving as the new one glides in behind it.
    Glide,
    /// Switch instantly.
    None,
}

config_enum!(TabAnimation { "ink" => Ink, "glide" => Glide, "none" => None });

/// When a pane's ssh host gets this machine's microphone (`ssh-mic`, see `remote::mic`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SshMic {
    /// Never: the "Share microphone" button and shortcut are hidden.
    Off,
    /// When asked, with the pane header's mic button or the shortcut.
    Manual,
    /// As soon as a pane is ssh'd into a host nex can log in to without a password.
    Auto,
}

config_enum!(SshMic { "off" | "false" => Off, "manual" | "true" => Manual, "auto" => Auto });

/// Whether nex puts `nex-host`'s shim on ssh hosts (`ssh-agent-shim`), so `claude` and
/// `codex` typed in its ssh panes keep running after the pane closes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgentShim {
    /// Never.
    Off,
    /// Offer it once per host (an alert); Not Now isn't asked again.
    Ask,
    /// On every host, without asking.
    On,
}

config_enum!(AgentShim { "off" | "false" => Off, "ask" => Ask, "on" | "true" => On });

#[derive(Clone, Debug)]
pub struct Config {
    pub font_family: String,
    pub font_size: f32,
    /// Extra line spacing as a fraction of the font's row height (Ghostty: adjust-cell-height).
    pub cell_height_adjust: f32,

    pub background: Color32,
    pub foreground: Color32,
    pub cursor_color: Color32,
    pub selection_background: Color32,
    pub selection_foreground: Option<Color32>,
    /// The highlight color (`accent`): the Agents pane's selection glass, Viewing and Tab N,
    /// and the other accented chrome.
    pub accent: Color32,
    pub palette: [Color32; 16],
    /// The dot on a tab whose program is waiting for input; unset follows `palette` 3 (yellow).
    pub tab_attention_color: Option<Color32>,

    pub background_opacity: f32,
    /// The wallpaper behind the window, or a solid background.
    pub background_style: BackgroundStyle,
    /// Liquid Glass behind the tab pill, toasts, the keyboard button and dialogs; off draws them
    /// flat.
    pub glass: bool,
    pub unfocused_split_opacity: f32,
    pub window_padding: f32,
    pub window_decorations: bool,
    /// Show the close / minimize / maximize buttons in the title bar.
    pub window_controls: bool,
    pub pane_headers: bool,
    /// Animate pane splits / closes, focus changes and the title-bar tabs.
    pub animations: bool,
    /// How switching tabs animates (when `animations` is on).
    pub tab_animation: TabAnimation,
    /// How new file explorers lay out their folder (`explorer-view = list | grid`).
    pub explorer_view: View,
    /// Where the tabs are (`tab-bar = top | sidebar`; the old `mobile = true` means sidebar).
    pub tab_bar: TabBar,
    /// The Agents tab as the dog with a summary, or the dog alone (`agents-tab = full | icon`).
    pub agents_tab: AgentsTab,

    pub cursor_style: CursorStyle,
    pub cursor_blink: bool,
    pub copy_on_select: bool,
    /// Show a "Copied …" / "Pasted …" toast for terminal copy and paste.
    pub clipboard_toasts: bool,
    /// The glass edit menu (Copy, Paste, Select All, Open, Search) over a terminal selection
    /// when it ends, by mouse or finger (`app/input/edit_menu.rs`).
    pub selection_menu: bool,
    /// Files dropped or pasted into a pane running `ssh` are copied to the remote host,
    /// and their remote paths typed (see `remote`).
    pub ssh_upload: bool,
    /// Splitting a pane running `ssh`, or opening a tab from it, opens another session on the
    /// same host in the same remote directory (see `remote::SshTarget::session_command`).
    pub ssh_follow: bool,
    /// Agents on ssh hosts in the Agents pane: nex installs `nex-host` on hosts its panes
    /// connect to and watches the agents it keeps running there (see `remote::host`).
    pub ssh_agents: bool,
    /// `nex-host`'s shim on hosts (see [`AgentShim`]).
    pub ssh_agent_shim: AgentShim,
    /// Sharing this machine's microphone with a pane's ssh host (see `remote::mic`).
    pub ssh_mic: SshMic,
    pub scrollback_limit: usize,
    /// Command to run instead of the user's login shell.
    pub command: Option<String>,
    /// Bring back the last session's tabs, splits and folders at launch (`restore-session`).
    pub restore_session: bool,
    /// Send a system notification when an agent starts needing you or a pipeline run finishes
    /// (`system-notifications`, off by default; see `agents::notify` and `platform::notify`).
    pub system_notifications: bool,
    /// How long the key nex puts on a host it connects to itself (the Android app, `--remote`)
    /// lasts before the password is asked for again (see `remote/ssh/device.rs`).
    pub device_key_days: u32,
    /// What [`Config::load`] couldn't read in the config file, one line each (`path:line:
    /// message`). The window shows them in a toast at launch and on each reload.
    pub warnings: Vec<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            // Empty = auto: an installed "… Nerd Font Mono", else the built-in JetBrains Mono NF.
            font_family: String::new(),
            font_size: 14.0,
            cell_height_adjust: 0.12,

            background: hex("1f1b1e"),
            foreground: hex("d9d4dd"),
            cursor_color: hex("e8e3ec"),
            selection_background: hex("4a4048"),
            selection_foreground: None,
            accent: crate::ui::theme::ACCENT,
            tab_attention_color: None,
            palette: [
                hex("2b2830"), // black
                hex("f2777a"), // red
                hex("3fbf62"), // green
                hex("e8b65a"), // yellow
                hex("6cb6ff"), // blue
                hex("c792ea"), // magenta
                hex("4fc4c9"), // cyan
                hex("c8c2cc"), // white
                hex("6a6574"), // bright black
                hex("ff8f94"), // bright red
                hex("6fdc8a"), // bright green
                hex("ffd27a"), // bright yellow
                hex("94ccff"), // bright blue
                hex("ddb3ff"), // bright magenta
                hex("80e3e7"), // bright cyan
                hex("f5f1f7"), // bright white
            ],

            background_opacity: 0.90,
            background_style: BackgroundStyle::Wallpaper,
            glass: true,
            unfocused_split_opacity: 0.90,
            window_padding: 10.0,
            window_decorations: crate::platform::WINDOW.decorations,
            window_controls: crate::platform::WINDOW.controls,
            pane_headers: true,
            animations: true,
            tab_animation: TabAnimation::Glide,
            explorer_view: View::List,
            tab_bar: TabBar::Top,
            agents_tab: if crate::platform::SMALL_SCREEN { AgentsTab::Icon } else { AgentsTab::Full },

            cursor_style: CursorStyle::Block,
            cursor_blink: true,
            copy_on_select: false,
            clipboard_toasts: true,
            selection_menu: true,
            ssh_upload: true,
            ssh_follow: true,
            ssh_agents: true,
            ssh_agent_shim: AgentShim::Ask,
            ssh_mic: SshMic::Manual,
            scrollback_limit: 10_000,
            command: None,
            restore_session: true,
            system_notifications: false,
            device_key_days: 30,
            warnings: Vec::new(),
        }
    }
}

/// A config file given with `--config`, used instead of the default location.
static PATH_OVERRIDE: OnceLock<PathBuf> = OnceLock::new();

/// Read the config from `path` from now on (for `--config`). Call before the first `load`.
pub fn set_path(path: PathBuf) {
    let _ = PATH_OVERRIDE.set(path);
}

pub fn config_path() -> PathBuf {
    if let Some(p) = PATH_OVERRIDE.get() {
        return p.clone();
    }
    crate::platform::config_dir().unwrap_or_else(|| PathBuf::from(".")).join("config")
}

/// When the config file was last changed (`None` if it doesn't exist).
pub fn modified() -> Option<SystemTime> {
    std::fs::metadata(config_path()).and_then(|m| m.modified()).ok()
}

impl Config {
    /// Tabs in the left sidebar (`tab-bar = sidebar`), with touch-sized controls.
    pub fn sidebar(&self) -> bool {
        self.tab_bar == TabBar::Sidebar
    }

    /// The tab attention dot's color (`tab-attention-color`, else palette 3).
    pub fn attention_color(&self) -> Color32 {
        self.tab_attention_color.unwrap_or(self.palette[3])
    }

    /// The config file read over the defaults. Lines it can't read are skipped, printed, and
    /// kept in [`Config::warnings`].
    pub fn load() -> Self {
        let path = config_path();
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        let cfg = Self::parse(&text, &path.display().to_string());
        for w in &cfg.warnings {
            eprintln!("nex: {w}");
        }
        cfg
    }

    /// Config `text` over the defaults; `path` names the file in [`Config::warnings`].
    pub fn parse(text: &str, path: &str) -> Self {
        let mut cfg = Config::default();
        for (n, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                cfg.warnings.push(format!("{path}:{}: expected `key = value`", n + 1));
                continue;
            };
            if let Err(e) = cfg.apply(key.trim(), unquote(strip_comment(value).trim())) {
                cfg.warnings.push(format!("{path}:{}: {e}", n + 1));
            }
        }
        cfg
    }

    fn apply(&mut self, key: &str, value: &str) -> Result<(), String> {
        let color = |v: &str| parse_color(v).ok_or_else(|| format!("invalid color `{v}`"));
        let float = |v: &str| v.parse::<f32>().map_err(|_| format!("invalid number `{v}`"));
        let boolean = |v: &str| match v {
            "true" => Ok(true),
            "false" => Ok(false),
            _ => Err(format!("invalid boolean `{v}`")),
        };
        match key {
            "font-family" => self.font_family = value.to_string(),
            "font-size" => self.font_size = float(value)?.clamp(FONT_MIN, FONT_MAX),
            "adjust-cell-height" => {
                // Accept "10%" or a fraction like "0.1".
                let v = value.trim_end_matches('%');
                let f = float(v)?;
                self.cell_height_adjust = if value.ends_with('%') { f / 100.0 } else { f };
            }
            "background" => self.background = color(value)?,
            "foreground" => self.foreground = color(value)?,
            "cursor-color" => self.cursor_color = color(value)?,
            "selection-background" => self.selection_background = color(value)?,
            "selection-foreground" => self.selection_foreground = Some(color(value)?),
            "accent" => self.accent = color(value)?,
            "tab-attention-color" => self.tab_attention_color = Some(color(value)?),
            "palette" => {
                // Ghostty syntax: `palette = 4=#6cb6ff`
                let (idx, col) = value.split_once('=').ok_or("expected `palette = N=#rrggbb`")?;
                let idx: usize = idx.trim().parse().map_err(|_| "invalid palette index")?;
                if idx >= 16 {
                    return Err("only palette entries 0-15 are configurable".into());
                }
                self.palette[idx] = color(col.trim())?;
            }
            "background-opacity" => self.background_opacity = float(value)?.clamp(0.0, 1.0),
            "background-style" => self.background_style = word(key, value)?,
            "glass" => self.glass = boolean(value)?,
            "unfocused-split-opacity" => self.unfocused_split_opacity = float(value)?.clamp(0.15, 1.0),
            "window-padding" | "window-padding-x" => self.window_padding = float(value)?.max(0.0),
            "window-decorations" => self.window_decorations = boolean(value)?,
            "window-controls" => self.window_controls = boolean(value)?,
            "pane-headers" => self.pane_headers = boolean(value)?,
            "animations" => self.animations = boolean(value)?,
            "tab-animation" => self.tab_animation = word(key, value)?,
            "explorer-view" => self.explorer_view = word(key, value)?,
            "tab-bar" => self.tab_bar = word(key, value)?,
            "agents-tab" => self.agents_tab = word(key, value)?,
            // The old name of `tab-bar`, still read so existing configs keep working.
            "mobile" => self.tab_bar = if boolean(value)? { TabBar::Sidebar } else { TabBar::Top },
            "cursor-style" => self.cursor_style = word(key, value)?,
            "cursor-style-blink" => self.cursor_blink = boolean(value)?,
            // Ghostty's `clipboard` (copy to the clipboard too) is what nex's copy-on-select does.
            "copy-on-select" => {
                self.copy_on_select = match value {
                    "clipboard" => true,
                    _ => boolean(value).map_err(|_| format!("invalid copy-on-select `{value}` (true, false or clipboard)"))?,
                }
            }
            "clipboard-toasts" => self.clipboard_toasts = boolean(value)?,
            "selection-menu" => self.selection_menu = boolean(value)?,
            "ssh-upload" => self.ssh_upload = boolean(value)?,
            "ssh-follow" => self.ssh_follow = boolean(value)?,
            "ssh-agents" => self.ssh_agents = boolean(value)?,
            "ssh-agent-shim" => self.ssh_agent_shim = word(key, value)?,
            "ssh-mic" => self.ssh_mic = word(key, value)?,
            "scrollback-limit" => self.scrollback_limit = value.parse().map_err(|_| "invalid scrollback-limit")?,
            "restore-session" => self.restore_session = boolean(value)?,
            "system-notifications" => self.system_notifications = boolean(value)?,
            "device-key-days" => {
                self.device_key_days =
                    value.parse().ok().filter(|&d| (1..=3650).contains(&d)).ok_or_else(|| format!("invalid device-key-days `{value}` (1 to 3650)"))?
            }
            "command" => self.command = Some(value.to_string()).filter(|s| !s.is_empty()),
            _ => return Err(format!("unknown key `{key}`")),
        }
        Ok(())
    }
}

/// Remove a trailing `# comment`. A `#` only starts a comment after whitespace, so color
/// values like `#1f1b1e` are kept.
fn strip_comment(value: &str) -> &str {
    let v = value.trim_start();
    let bytes = v.as_bytes();
    for i in 1..bytes.len() {
        if bytes[i] == b'#' && bytes[i - 1].is_ascii_whitespace() {
            return &v[..i];
        }
    }
    v
}

fn unquote(s: &str) -> &str {
    s.strip_prefix('"').and_then(|s| s.strip_suffix('"')).unwrap_or(s)
}

pub fn parse_color(s: &str) -> Option<Color32> {
    let s = s.trim().trim_start_matches('#');
    if s.len() != 6 || !s.is_ascii() {
        return None;
    }
    let p = |i: usize| u8::from_str_radix(&s[i..i + 2], 16).ok();
    Some(Color32::from_rgb(p(0)?, p(2)?, p(4)?))
}

fn hex(s: &str) -> Color32 {
    parse_color(s).expect("valid builtin color")
}

#[cfg(test)]
mod tests {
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
}
