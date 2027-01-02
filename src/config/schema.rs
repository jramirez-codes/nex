//! What the config holds and its defaults: the [`Config`] struct and the enums for the keys
//! that take one of a few words.

use egui::Color32;

use super::load::hex;

/// A config value that is one of a few words.
pub(super) trait ConfigEnum: Sized {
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

/// Whether nex puts `nex-host`'s shim on ssh hosts (`ssh-agent-shim`), so the agent
/// CLIs typed in its ssh panes (`claude`, `codex`, `pi`, `opencode`) keep running after the pane
/// closes.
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

/// The key that, held while clicking in the Agents pane, opens what is clicked in the tab on
/// screen rather than one of its own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SameTabKey {
    #[default]
    Shift,
    /// Ctrl, or Cmd on macOS, as for a link.
    Ctrl,
    Alt,
    /// No key does.
    None,
}

config_enum!(SameTabKey { "shift" => Shift, "ctrl" => Ctrl, "alt" => Alt, "none" => None });

impl SameTabKey {
    /// Whether the key is down, going by `modifiers`.
    pub fn held(self, modifiers: egui::Modifiers) -> bool {
        match self {
            Self::Shift => modifiers.shift,
            Self::Ctrl => modifiers.ctrl || modifiers.command,
            Self::Alt => modifiers.alt,
            Self::None => false,
        }
    }
}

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
    /// Held while clicking in the Agents pane, opens the agent or note in the tab on screen
    /// (`agents-same-tab-key = shift | ctrl | alt | none`).
    pub agents_same_tab_key: SameTabKey,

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
            agents_same_tab_key: SameTabKey::Shift,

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

impl Config {
    /// Tabs in the left sidebar (`tab-bar = sidebar`), with touch-sized controls.
    pub fn sidebar(&self) -> bool {
        self.tab_bar == TabBar::Sidebar
    }

    /// The tab attention dot's color (`tab-attention-color`, else palette 3).
    pub fn attention_color(&self) -> Color32 {
        self.tab_attention_color.unwrap_or(self.palette[3])
    }
}
