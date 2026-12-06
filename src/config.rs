//! Menyoo PC themes, typography presets, RGBA colors, and `menyooStuff/menyooConfig.ini`
//! persistence (matching MAFINS's original MenyooSP `Settings.cpp` & `MenuConfig.cpp`).
//!
//! Includes all 12 official MAFINS themes plus 4 GTA / DirectX 12 revamp themes.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

/// Lock-free atomic flag read by `lib.rs` / `proxy/src/lib.rs` input hooks to block ALL game
/// keyboard, mouse & controller input while Menyoo is open (`default = false`, persisted in `menyooConfig.ini`).
pub static BLOCK_ALL_GAME_INPUT_WHILE_OPEN: AtomicBool = AtomicBool::new(true);

#[inline]
pub fn block_all_game_input_while_open() -> bool {
    BLOCK_ALL_GAME_INPUT_WHILE_OPEN.load(Ordering::Relaxed)
}

#[inline]
pub fn set_block_all_game_input_while_open(on: bool) {
    BLOCK_ALL_GAME_INPUT_WHILE_OPEN.store(on, Ordering::Relaxed);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Rgba {
    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }
}

/// GTA V / Menyoo font identifiers (`GTAfont` in `MenyooSP/Scripting/enums.h`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum MenuFont {
    /// GTA Font 0 (`ChaletLondon` / "Normalish")
    Arial = 0,
    /// GTA Font 1 (`HouseScript` / "Italic")
    Italic = 1,
    /// GTA Font 2 (`Monospace` / "Caps")
    Caps = 2,
    /// GTA Font 4 (`ChaletComprimeCologne` / "Impactish")
    Impact = 4,
    /// GTA Font 7 (`Pricedown` — classic GTA heavy display font)
    Pricedown = 7,
}

impl MenuFont {
    pub const ALL: [MenuFont; 5] = [
        MenuFont::Arial,
        MenuFont::Impact,
        MenuFont::Italic,
        MenuFont::Pricedown,
        MenuFont::Caps,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Arial => "Normalish (Chalet)",
            Self::Impact => "Impactish (Comprime)",
            Self::Italic => "Italic (HouseScript)",
            Self::Pricedown => "Pricedown (GTA)",
            Self::Caps => "Caps (Display)",
        }
    }

    pub fn from_id(id: u8) -> Self {
        match id {
            0 => Self::Arial,
            1 => Self::Italic,
            2 => Self::Caps,
            7 => Self::Pricedown,
            _ => Self::Impact,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct MenyooTheme {
    pub name: &'static str,
    pub gradients: bool,
    pub rainbow: bool,
    pub thin_line_over_footer: bool,
    pub titlebox: Rgba,
    pub bg: Rgba,
    pub titletext: Rgba,
    pub optiontext: Rgba,
    pub selectedtext: Rgba,
    pub optionbreaks: Rgba,
    pub optioncount: Rgba,
    pub selectionhi: Rgba,
    pub accent: Rgba,
    pub font_title: MenuFont,
    pub font_options: MenuFont,
    pub font_selection: MenuFont,
    pub font_breaks: MenuFont,
}

/// Full catalog: 1:1 Classic Menyoo Cyan default + GTA Neon themes + all 12 exact `Settings.cpp` MAFINS themes!
pub const THEMES: &[MenyooTheme] = &[
    // 0: Exact MAFINS Menu.cpp lines 150-158 1:1 original Menyoo PC default!
    MenyooTheme {
        name: "Menyoo Classic Cyan",
        gradients: true,
        rainbow: false,
        thin_line_over_footer: true,
        titlebox: Rgba::new(0, 255, 255, 247),
        bg: Rgba::new(10, 10, 10, 200),
        titletext: Rgba::new(255, 255, 255, 255),
        optiontext: Rgba::new(255, 255, 255, 255),
        selectedtext: Rgba::new(0, 0, 0, 255),
        optionbreaks: Rgba::new(255, 255, 255, 240),
        optioncount: Rgba::new(255, 255, 255, 255),
        selectionhi: Rgba::new(255, 255, 255, 211),
        accent: Rgba::new(93, 182, 229, 255),
        font_title: MenuFont::Pricedown,
        font_options: MenuFont::Impact,
        font_selection: MenuFont::Impact,
        font_breaks: MenuFont::Italic,
    },
    // 1: GTA Neon Revamp (Cyan + Neon magenta accent)
    MenyooTheme {
        name: "GTA Neon Revamp",
        gradients: true,
        rainbow: false,
        thin_line_over_footer: true,
        titlebox: Rgba::new(0, 224, 245, 245),
        bg: Rgba::new(10, 10, 14, 212),
        titletext: Rgba::new(255, 255, 255, 255),
        optiontext: Rgba::new(255, 255, 255, 255),
        selectedtext: Rgba::new(0, 0, 0, 255),
        optionbreaks: Rgba::new(255, 130, 210, 245),
        optioncount: Rgba::new(255, 255, 255, 255),
        selectionhi: Rgba::new(255, 255, 255, 222),
        accent: Rgba::new(255, 68, 168, 255),
        font_title: MenuFont::Pricedown,
        font_options: MenuFont::Impact,
        font_selection: MenuFont::Impact,
        font_breaks: MenuFont::Italic,
    },
    // 2: Coastal City Sunset
    MenyooTheme {
        name: "Coastal City Sunset",
        gradients: true,
        rainbow: false,
        thin_line_over_footer: true,
        titlebox: Rgba::new(235, 48, 140, 245),
        bg: Rgba::new(14, 8, 20, 212),
        titletext: Rgba::new(255, 255, 255, 255),
        optiontext: Rgba::new(255, 245, 252, 255),
        selectedtext: Rgba::new(12, 6, 18, 255),
        optionbreaks: Rgba::new(255, 198, 92, 245),
        optioncount: Rgba::new(255, 255, 255, 255),
        selectionhi: Rgba::new(255, 232, 244, 224),
        accent: Rgba::new(255, 178, 72, 255),
        font_title: MenuFont::Pricedown,
        font_options: MenuFont::Impact,
        font_selection: MenuFont::Impact,
        font_breaks: MenuFont::Italic,
    },
    // 3: Midnight Neon
    MenyooTheme {
        name: "Midnight Neon",
        gradients: true,
        rainbow: false,
        thin_line_over_footer: true,
        titlebox: Rgba::new(42, 18, 96, 250),
        bg: Rgba::new(8, 10, 18, 218),
        titletext: Rgba::new(92, 242, 255, 255),
        optiontext: Rgba::new(238, 246, 255, 255),
        selectedtext: Rgba::new(10, 12, 22, 255),
        optionbreaks: Rgba::new(255, 96, 188, 245),
        optioncount: Rgba::new(92, 242, 255, 255),
        selectionhi: Rgba::new(88, 236, 255, 220),
        accent: Rgba::new(255, 86, 180, 255),
        font_title: MenuFont::Pricedown,
        font_options: MenuFont::Impact,
        font_selection: MenuFont::Impact,
        font_breaks: MenuFont::Italic,
    },
    // --- Official MAFINS MenyooSP Settings.cpp lines 442-455 themes ---
    MenyooTheme {
        name: "Black & Green",
        gradients: true,
        rainbow: false,
        thin_line_over_footer: false,
        titlebox: Rgba::new(0, 0, 0, 255),
        bg: Rgba::new(0, 0, 0, 130),
        titletext: Rgba::new(0, 255, 100, 255),
        optiontext: Rgba::new(0, 255, 100, 255),
        selectedtext: Rgba::new(0, 0, 0, 255),
        optionbreaks: Rgba::new(0, 255, 100, 255),
        optioncount: Rgba::new(0, 255, 100, 255),
        selectionhi: Rgba::new(0, 255, 100, 210),
        accent: Rgba::new(0, 255, 100, 255),
        font_title: MenuFont::Italic,
        font_options: MenuFont::Impact,
        font_selection: MenuFont::Impact,
        font_breaks: MenuFont::Italic,
    },
    MenyooTheme {
        name: "Black & Teal",
        gradients: true,
        rainbow: false,
        thin_line_over_footer: false,
        titlebox: Rgba::new(0, 0, 0, 255),
        bg: Rgba::new(0, 0, 0, 165),
        titletext: Rgba::new(0, 255, 255, 255),
        optiontext: Rgba::new(0, 255, 255, 255),
        selectedtext: Rgba::new(0, 0, 0, 255),
        optionbreaks: Rgba::new(0, 255, 255, 255),
        optioncount: Rgba::new(0, 255, 255, 255),
        selectionhi: Rgba::new(0, 255, 255, 185),
        accent: Rgba::new(0, 255, 255, 255),
        font_title: MenuFont::Italic,
        font_options: MenuFont::Impact,
        font_selection: MenuFont::Impact,
        font_breaks: MenuFont::Italic,
    },
    MenyooTheme {
        name: "Black & Red",
        gradients: true,
        rainbow: false,
        thin_line_over_footer: false,
        titlebox: Rgba::new(0, 0, 0, 255),
        bg: Rgba::new(0, 0, 0, 180),
        titletext: Rgba::new(255, 32, 32, 255),
        optiontext: Rgba::new(255, 64, 64, 255),
        selectedtext: Rgba::new(255, 255, 255, 255),
        optionbreaks: Rgba::new(255, 48, 48, 255),
        optioncount: Rgba::new(255, 48, 48, 255),
        selectionhi: Rgba::new(220, 20, 20, 165),
        accent: Rgba::new(255, 50, 50, 255),
        font_title: MenuFont::Italic,
        font_options: MenuFont::Impact,
        font_selection: MenuFont::Impact,
        font_breaks: MenuFont::Italic,
    },
    MenyooTheme {
        name: "Black & White",
        gradients: true,
        rainbow: false,
        thin_line_over_footer: false,
        titlebox: Rgba::new(0, 0, 0, 255),
        bg: Rgba::new(0, 0, 0, 140),
        titletext: Rgba::new(255, 255, 255, 255),
        optiontext: Rgba::new(255, 255, 255, 255),
        selectedtext: Rgba::new(0, 0, 0, 255),
        optionbreaks: Rgba::new(255, 255, 255, 255),
        optioncount: Rgba::new(255, 255, 255, 255),
        selectionhi: Rgba::new(255, 255, 255, 190),
        accent: Rgba::new(220, 220, 220, 255),
        font_title: MenuFont::Italic,
        font_options: MenuFont::Impact,
        font_selection: MenuFont::Impact,
        font_breaks: MenuFont::Italic,
    },
    MenyooTheme {
        name: "Black & Yellow",
        gradients: true,
        rainbow: false,
        thin_line_over_footer: false,
        titlebox: Rgba::new(0, 0, 0, 255),
        bg: Rgba::new(0, 0, 0, 140),
        titletext: Rgba::new(255, 255, 100, 255),
        optiontext: Rgba::new(255, 255, 100, 255),
        selectedtext: Rgba::new(0, 0, 0, 255),
        optionbreaks: Rgba::new(255, 255, 100, 255),
        optioncount: Rgba::new(255, 255, 100, 255),
        selectionhi: Rgba::new(255, 255, 100, 190),
        accent: Rgba::new(255, 240, 80, 255),
        font_title: MenuFont::Italic,
        font_options: MenuFont::Impact,
        font_selection: MenuFont::Impact,
        font_breaks: MenuFont::Italic,
    },
    MenyooTheme {
        name: "White & Green",
        gradients: true,
        rainbow: false,
        thin_line_over_footer: false,
        titlebox: Rgba::new(255, 255, 255, 255),
        bg: Rgba::new(0, 0, 0, 145),
        titletext: Rgba::new(0, 210, 85, 255),
        optiontext: Rgba::new(0, 255, 100, 255),
        selectedtext: Rgba::new(0, 0, 0, 255),
        optionbreaks: Rgba::new(0, 255, 100, 255),
        optioncount: Rgba::new(0, 180, 75, 255),
        selectionhi: Rgba::new(0, 255, 125, 185),
        accent: Rgba::new(0, 255, 100, 255),
        font_title: MenuFont::Italic,
        font_options: MenuFont::Impact,
        font_selection: MenuFont::Impact,
        font_breaks: MenuFont::Italic,
    },
    MenyooTheme {
        name: "White & Teal",
        gradients: true,
        rainbow: false,
        thin_line_over_footer: false,
        titlebox: Rgba::new(255, 255, 255, 255),
        bg: Rgba::new(0, 0, 0, 145),
        titletext: Rgba::new(0, 195, 215, 255),
        optiontext: Rgba::new(0, 255, 255, 255),
        selectedtext: Rgba::new(0, 0, 0, 255),
        optionbreaks: Rgba::new(0, 255, 255, 255),
        optioncount: Rgba::new(0, 185, 200, 255),
        selectionhi: Rgba::new(0, 255, 255, 185),
        accent: Rgba::new(0, 235, 255, 255),
        font_title: MenuFont::Italic,
        font_options: MenuFont::Impact,
        font_selection: MenuFont::Impact,
        font_breaks: MenuFont::Italic,
    },
    MenyooTheme {
        name: "White & Red",
        gradients: true,
        rainbow: false,
        thin_line_over_footer: false,
        titlebox: Rgba::new(255, 255, 255, 255),
        bg: Rgba::new(0, 0, 0, 180),
        titletext: Rgba::new(225, 16, 16, 255),
        optiontext: Rgba::new(255, 255, 255, 255),
        selectedtext: Rgba::new(255, 255, 255, 255),
        optionbreaks: Rgba::new(255, 48, 48, 255),
        optioncount: Rgba::new(210, 16, 16, 255),
        selectionhi: Rgba::new(225, 20, 20, 185),
        accent: Rgba::new(255, 40, 40, 255),
        font_title: MenuFont::Italic,
        font_options: MenuFont::Impact,
        font_selection: MenuFont::Impact,
        font_breaks: MenuFont::Italic,
    },
    MenyooTheme {
        name: "White & Black",
        gradients: true,
        rainbow: false,
        thin_line_over_footer: false,
        titlebox: Rgba::new(255, 255, 255, 255),
        bg: Rgba::new(0, 0, 0, 165),
        titletext: Rgba::new(0, 0, 0, 255),
        optiontext: Rgba::new(255, 255, 255, 255),
        selectedtext: Rgba::new(0, 0, 0, 255),
        optionbreaks: Rgba::new(225, 225, 225, 255),
        optioncount: Rgba::new(0, 0, 0, 255),
        selectionhi: Rgba::new(255, 255, 255, 200),
        accent: Rgba::new(160, 160, 160, 255),
        font_title: MenuFont::Italic,
        font_options: MenuFont::Impact,
        font_selection: MenuFont::Impact,
        font_breaks: MenuFont::Italic,
    },
    MenyooTheme {
        name: "White & Yellow",
        gradients: true,
        rainbow: false,
        thin_line_over_footer: false,
        titlebox: Rgba::new(255, 255, 255, 255),
        bg: Rgba::new(0, 0, 0, 145),
        titletext: Rgba::new(210, 175, 0, 255),
        optiontext: Rgba::new(255, 255, 100, 255),
        selectedtext: Rgba::new(0, 0, 0, 255),
        optionbreaks: Rgba::new(255, 255, 100, 255),
        optioncount: Rgba::new(180, 150, 0, 255),
        selectionhi: Rgba::new(255, 255, 100, 185),
        accent: Rgba::new(255, 235, 80, 255),
        font_title: MenuFont::Italic,
        font_options: MenuFont::Impact,
        font_selection: MenuFont::Impact,
        font_breaks: MenuFont::Italic,
    },
    MenyooTheme {
        name: "Halloween",
        gradients: true,
        rainbow: false,
        thin_line_over_footer: false,
        titlebox: Rgba::new(22, 161, 18, 255),
        bg: Rgba::new(96, 62, 148, 185),
        titletext: Rgba::new(255, 51, 0, 255),
        optiontext: Rgba::new(255, 255, 255, 255),
        selectedtext: Rgba::new(0, 0, 0, 255),
        optionbreaks: Rgba::new(255, 255, 255, 255),
        optioncount: Rgba::new(255, 51, 0, 255),
        selectionhi: Rgba::new(255, 92, 24, 195),
        accent: Rgba::new(255, 90, 0, 255),
        font_title: MenuFont::Pricedown,
        font_options: MenuFont::Impact,
        font_selection: MenuFont::Impact,
        font_breaks: MenuFont::Italic,
    },
    MenyooTheme {
        name: "Elegant Purple",
        gradients: true,
        rainbow: false,
        thin_line_over_footer: true,
        titlebox: Rgba::new(102, 0, 204, 255),
        bg: Rgba::new(10, 10, 10, 235),
        titletext: Rgba::new(255, 255, 255, 255),
        optiontext: Rgba::new(255, 255, 255, 255),
        selectedtext: Rgba::new(0, 0, 0, 255),
        optionbreaks: Rgba::new(255, 255, 255, 240),
        optioncount: Rgba::new(255, 255, 255, 255),
        selectionhi: Rgba::new(255, 255, 255, 211),
        accent: Rgba::new(178, 92, 255, 255),
        font_title: MenuFont::Pricedown,
        font_options: MenuFont::Impact,
        font_selection: MenuFont::Impact,
        font_breaks: MenuFont::Italic,
    },
];

/// Classic Menyoo neon/color presets (`_vNeonColours` in `ModelNames.h`).
pub const PRESET_COLOURS: &[(&str, [u8; 3])] = &[
    ("Electric Cyan", [0, 255, 255]),
    ("Vice Hot Pink", [255, 42, 148]),
    ("Sunset Neon", [255, 138, 66]),
    ("Engine Blue", [62, 148, 255]),
    ("Mint Green", [0, 255, 128]),
    ("Neon Lime", [150, 255, 0]),
    ("Golden Yellow", [255, 220, 32]),
    ("Crimson Red", [235, 28, 36]),
    ("Royal Purple", [128, 32, 235]),
    ("Pure White", [255, 255, 255]),
    ("Obsidian Black", [12, 12, 16]),
    ("Cool Sky", [214, 230, 255]),
    ("Warm Daylight", [255, 248, 235]),
];

/// Available open/close hotkeys (default: F7 = 0x76, keeping F8 free for Host shader capture).
pub const OPEN_KEYS: &[(&str, u8)] = &[
    ("F7 (Default)", 0x76),
    ("F8 (Classic Menyoo)", 0x77),
    ("F4", 0x73),
    ("F5", 0x74),
    ("F6", 0x75),
    ("F9", 0x78),
    ("F10", 0x79),
    ("F11", 0x7A),
    ("F12", 0x7B),
    ("Insert", 0x2D),
    ("Numpad *", 0x6A),
];

/// Persistent Menyoo configuration saved to `menyooStuff/menyooConfig.ini`.
#[derive(Clone, Debug)]
pub struct MenyooConfig {
    pub sync_with_config: bool,
    pub open_key_vk: u8,
    pub menu_pos_x: f32,
    pub menu_pos_y: f32,
    pub titlebox_globe: bool,
    pub centre_title: bool,
    pub centre_options: bool,
    pub centre_breaks: bool,
    pub gradients: bool,
    pub rainbow_mode: bool,
    pub thin_line_over_footer: bool,

    pub titlebox: Rgba,
    pub bg: Rgba,
    pub titletext: Rgba,
    pub optiontext: Rgba,
    pub selectedtext: Rgba,
    pub optionbreaks: Rgba,
    pub optioncount: Rgba,
    pub selectionhi: Rgba,
    pub accent: Rgba,

    pub font_title: MenuFont,
    pub font_options: MenuFont,
    pub font_selection: MenuFont,
    pub font_breaks: MenuFont,

    pub sound_enabled: bool,
    pub sound_volume: u32,

    pub display_fps: bool,
    pub display_telemetry: bool,
    pub display_clock: bool,
    pub display_analogue_clock: bool,
    pub display_speedo: bool,
    pub speedo_kph: bool,
    pub display_compass: bool,
    pub display_xyzh: bool,
    pub keep_spawned_vehicles: bool,
    pub spawn_inside_vehicle: bool,
    pub clock_24h: bool,
    pub cinematic_bars: bool,
    pub crosshair_style: usize,
    pub show_notifications: bool,
    pub startup_toast: bool,
    pub show_instructional: bool,
    pub show_description_bar: bool,
    pub uptime_badge: bool,
    pub quick_hotkeys: bool,

    pub vision_preset: usize,
    pub vision_strength: f32,
    pub vision_exposure: f32,
    pub vision_contrast: f32,
    pub vision_saturation: f32,
    pub mouse_support: bool,
    pub category_banners: bool,
    pub show_previews: bool,
    pub fps_cap_idx: usize,

    // Customizable FreeCam / No-Clip keybinds (Win32 VK codes; 0 = unbound).
    pub freecam_fwd_vk: u8,
    pub freecam_back_vk: u8,
    pub freecam_left_vk: u8,
    pub freecam_right_vk: u8,
    pub freecam_up_vk: u8,
    pub freecam_down_vk: u8,
    pub freecam_turbo_vk: u8,
    pub freecam_toggle_vk: u8,

    // Persisted world population & proxy diagnostic settings.
    pub disable_all_npcs: bool,
    pub disable_all_traffic: bool,
    pub ped_density: f32,
    pub veh_density: f32,
    pub proxy_log_enabled: bool,
    /// Modern rounded-glass Revamp UI (true, default) vs Classic sharp-rect MenyooSP UI (false).
    pub modern_ui: bool,

    // Persisted Gravity Gun & Vehicle Launch Gun tuning (clamped on load/save).
    pub gravity_gun_dist: f32,
    pub gravity_gun_force: f32,
    pub gravity_gun_include_props: bool,
    pub car_launch_speed: f32,
    pub car_launch_random: bool,

    // Persisted Permanent Protagonist Skin Override (Gameplay & Cutscenes).
    pub permanent_skin_enabled: bool,
    pub permanent_skin_hash64: u64,

    // Persisted Vehicle Clone Key / Immobilizer bypass (Wave 6).
    pub disable_clone_key: bool,

    // Persisted Native Rust Plugin Loader toggle (`[plugins] enabled`, Wave 7).
    pub plugins_enabled: bool,

    /// Controller prompt glyph style (`0` = Auto, `1` = Xbox, `2` = PlayStation PS5).
    pub controller_glyphs: u8,

    /// Auto-apply `menyooStuff/startup_preset.ini` once live player ped loads on boot.
    pub startup_preset_auto_apply: bool,

    /// Active menu language code (`[ui] language = en`, Wave 10C external JSON language packs).
    pub language: String,

    /// Snapshot and restore held weapons & ammo automatically across player model swaps (`[gameplay]`).
    pub keep_weapons_on_model_change: bool,

    /// Persists full-map reveal (`set_minimap_fow_enabled(0, 0)`), NPC/Animal attack hotkey,
    /// animal jump & Tap R3 for Random Voice (NPC/Animal).
    pub reveal_full_map: bool,
    pub npc_animal_attack_hotkey: bool,
    pub animal_jump: bool,
    pub r3_random_voice: bool,
    /// Unflinchable / No Hit Reactions toggle under `[gameplay]`.
    pub no_hit_reactions: bool,
    /// Block ALL game keyboard, mouse & controller input while Menyoo is open (`[settings]`, default `false`).
    pub block_all_game_input_while_open: bool,
    /// Keep world time scale at `1.0x` during unwanted death/arrest/crash/killcam slow-motion (`[gameplay]`).
    pub disable_cinematic_slowmo: bool,
    /// FreeCam Mouse-Look toggle & sensitivity (`0.2..=3.0`, default `1.0`) under `[camera]`.
    pub freecam_mouse_look: bool,
    pub freecam_mouse_sens: f32,
    /// Native Disable Vehicle Camera Auto-Center toggle under `[camera]` (default `false`).
    pub disable_veh_cam_autocenter: bool,
    /// Experimental IPv6/UDP P2P Co-Op display name, last joined `[IPv6]:port` peer & host port.
    pub coop_player_name: String,
    pub coop_last_peer: String,
    pub coop_port: u16,
}

/// Ordered list of common Win32 VK codes for Left/Right cycling FreeCam keybinds.
pub const FREECAM_CYCLE_KEYS: &[u8] = &[
    0x57, // W
    0x53, // S
    0x41, // A
    0x44, // D
    0x5A, // Z (AZERTY)
    0x51, // Q (AZERTY / Descend)
    0x45, // E (Ascend)
    0x43, // C (Descend)
    0x52, // R
    0x46, // F
    0x49, // I
    0x4B, // K
    0x4A, // J
    0x4C, // L
    0x55, // U
    0x4F, // O
    0x4E, // N
    0x50, // P
    0x56, // V
    0x20, // Space
    0x11, // Ctrl
    0x10, // Shift
    0x12, // Alt
    0x09, // Tab
    0x26, // Up
    0x28, // Down
    0x25, // Left
    0x27, // Right
    0x21, // PgUp
    0x22, // PgDn
    0x24, // Home
    0x23, // End
    0x2D, // Insert
    0x68, // Num8
    0x62, // Num2
    0x64, // Num4
    0x66, // Num6
    0x69, // Num9
    0x63, // Num3
    0x6B, // Num+
    0x6D, // Num-
    0x6A, // Num*
    0x72, // F3
    0x73, // F4
    0x74, // F5
    0x75, // F6
    0x77, // F8
    0x78, // F9
    0x79, // F10
    0x7A, // F11
    0x7B, // F12
    0x00, // None (unbound)
];

/// Human-readable label for any Win32 virtual-key code (used in FreeCam UI & INI).
pub fn vk_name(vk: u8) -> String {
    match vk {
        0 => "None".into(),
        0x41..=0x5A => (vk as char).to_string(),
        0x30..=0x39 => (vk as char).to_string(),
        0x60..=0x69 => format!("Num{}", vk - 0x60),
        0x6A => "Num*".into(),
        0x6B => "Num+".into(),
        0x6D => "Num-".into(),
        0x6F => "Num/".into(),
        0x70..=0x7B => format!("F{}", vk - 0x6F),
        0x20 => "Space".into(),
        0x11 | 0xA2 | 0xA3 => "Ctrl".into(),
        0x10 | 0xA0 | 0xA1 => "Shift".into(),
        0x12 | 0xA4 | 0xA5 => "Alt".into(),
        0x09 => "Tab".into(),
        0x14 => "CapsLock".into(),
        0x26 => "Up".into(),
        0x28 => "Down".into(),
        0x25 => "Left".into(),
        0x27 => "Right".into(),
        0x21 => "PgUp".into(),
        0x22 => "PgDn".into(),
        0x24 => "Home".into(),
        0x23 => "End".into(),
        0x2D => "Insert".into(),
        0x2E => "Delete".into(),
        other => format!("0x{other:02X}"),
    }
}

/// Parses a key name (`W`, `Z`, `SPACE`, `CTRL`, `PGUP`, `F9`, `NONE`), hex (`0x57`), or decimal VK.
pub fn parse_vk_any(v: &str) -> Option<u8> {
    let s = v.trim();
    if s.is_empty() {
        return None;
    }
    if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        return u8::from_str_radix(hex, 16).ok();
    }
    if let Ok(n) = s.parse::<u8>() {
        return Some(n);
    }
    let up = s.to_ascii_uppercase();
    if up.len() == 1 {
        let b = up.as_bytes()[0];
        if b.is_ascii_uppercase() || b.is_ascii_digit() {
            return Some(b);
        }
    }
    match up.as_str() {
        "NONE" | "UNBOUND" | "OFF" => Some(0),
        "SPACE" | "SPACEBAR" => Some(0x20),
        "CTRL" | "CONTROL" | "LCTRL" | "RCTRL" => Some(0x11),
        "SHIFT" | "LSHIFT" | "RSHIFT" => Some(0x10),
        "ALT" | "MENU" | "LALT" | "RALT" => Some(0x12),
        "TAB" => Some(0x09),
        "CAPSLOCK" | "CAPS" => Some(0x14),
        "UP" | "UPARROW" => Some(0x26),
        "DOWN" | "DOWNARROW" => Some(0x28),
        "LEFT" | "LEFTARROW" => Some(0x25),
        "RIGHT" | "RIGHTARROW" => Some(0x27),
        "PGUP" | "PAGEUP" => Some(0x21),
        "PGDN" | "PAGEDOWN" => Some(0x22),
        "HOME" => Some(0x24),
        "END" => Some(0x23),
        "INS" | "INSERT" => Some(0x2D),
        "DEL" | "DELETE" => Some(0x2E),
        "NUM0" | "NUMPAD0" => Some(0x60),
        "NUM1" | "NUMPAD1" => Some(0x61),
        "NUM2" | "NUMPAD2" => Some(0x62),
        "NUM3" | "NUMPAD3" => Some(0x63),
        "NUM4" | "NUMPAD4" => Some(0x64),
        "NUM5" | "NUMPAD5" => Some(0x65),
        "NUM6" | "NUMPAD6" => Some(0x66),
        "NUM7" | "NUMPAD7" => Some(0x67),
        "NUM8" | "NUMPAD8" => Some(0x68),
        "NUM9" | "NUMPAD9" => Some(0x69),
        "NUM*" | "NUMPAD*" | "MULTIPLY" => Some(0x6A),
        "NUM+" | "NUMPAD+" | "ADD" => Some(0x6B),
        "NUM-" | "NUMPAD-" | "SUB" | "SUBTRACT" => Some(0x6D),
        "NUM/" | "NUMPAD/" | "DIV" | "DIVIDE" => Some(0x6F),
        "F1" => Some(0x70),
        "F2" => Some(0x71),
        "F3" => Some(0x72),
        "F4" => Some(0x73),
        "F5" => Some(0x74),
        "F6" => Some(0x75),
        "F7" => Some(0x76),
        "F8" => Some(0x77),
        "F9" => Some(0x78),
        "F10" => Some(0x79),
        "F11" => Some(0x7A),
        "F12" => Some(0x7B),
        _ => None,
    }
}

impl Default for MenyooConfig {
    fn default() -> Self {
        let t = &THEMES[0];
        Self {
            sync_with_config: true,
            open_key_vk: 0x76, // VK_F7
            menu_pos_x: 0.0,
            menu_pos_y: 0.0,
            titlebox_globe: true,
            centre_title: true,
            centre_options: false,
            centre_breaks: true,
            gradients: t.gradients,
            rainbow_mode: t.rainbow,
            thin_line_over_footer: t.thin_line_over_footer,
            titlebox: t.titlebox,
            bg: t.bg,
            titletext: t.titletext,
            optiontext: t.optiontext,
            selectedtext: t.selectedtext,
            optionbreaks: t.optionbreaks,
            optioncount: t.optioncount,
            selectionhi: t.selectionhi,
            accent: t.accent,
            font_title: t.font_title,
            font_options: t.font_options,
            font_selection: t.font_selection,
            font_breaks: t.font_breaks,
            sound_enabled: true,
            sound_volume: 75,
            display_fps: false,
            display_telemetry: false,
            display_clock: false,
            display_analogue_clock: false,
            display_speedo: false,
            speedo_kph: false,
            display_compass: false,
            display_xyzh: false,
            keep_spawned_vehicles: true,
            spawn_inside_vehicle: false,
            clock_24h: true,
            cinematic_bars: false,
            crosshair_style: 0,
            show_notifications: true,
            startup_toast: true,
            show_instructional: true,
            show_description_bar: false,
            uptime_badge: false,
            quick_hotkeys: true,
            vision_preset: 0,
            vision_strength: 0.75,
            vision_exposure: 0.0,
            vision_contrast: 1.0,
            vision_saturation: 1.0,
            mouse_support: true,
            category_banners: true,
            show_previews: false,
            fps_cap_idx: 0,
            freecam_fwd_vk: 0x57,    // W
            freecam_back_vk: 0x53,   // S
            freecam_left_vk: 0x41,   // A
            freecam_right_vk: 0x44,  // D
            freecam_up_vk: 0x20,     // Space
            freecam_down_vk: 0x11,   // Ctrl
            freecam_turbo_vk: 0x10,  // Shift
            freecam_toggle_vk: 0x00, // None
            disable_all_npcs: false,
            disable_all_traffic: false,
            ped_density: 1.0,
            veh_density: 1.0,
            proxy_log_enabled: true,
            modern_ui: true,
            gravity_gun_dist: 8.5,
            gravity_gun_force: 65.0,
            gravity_gun_include_props: true,
            car_launch_speed: 85.0,
            car_launch_random: true,
            permanent_skin_enabled: false,
            permanent_skin_hash64: 0,
            disable_clone_key: false,
            plugins_enabled: true,
            controller_glyphs: 0,
            startup_preset_auto_apply: true,
            language: "en".to_owned(),
            keep_weapons_on_model_change: true,
            reveal_full_map: false,
            npc_animal_attack_hotkey: true,
            animal_jump: true,
            r3_random_voice: true,
            no_hit_reactions: false,
            block_all_game_input_while_open: true,
            disable_cinematic_slowmo: false,
            freecam_mouse_look: true,
            freecam_mouse_sens: 1.0,
            disable_veh_cam_autocenter: false,
            coop_player_name: "Player".to_owned(),
            coop_last_peer: "[::1]:7788".to_owned(),
            coop_port: 7788,
        }
    }
}

impl MenyooConfig {
    pub fn apply_theme(&mut self, theme: &MenyooTheme) {
        self.gradients = theme.gradients;
        self.rainbow_mode = theme.rainbow;
        self.thin_line_over_footer = theme.thin_line_over_footer;
        self.titlebox = theme.titlebox;
        self.bg = theme.bg;
        self.titletext = theme.titletext;
        self.optiontext = theme.optiontext;
        self.selectedtext = theme.selectedtext;
        self.optionbreaks = theme.optionbreaks;
        self.optioncount = theme.optioncount;
        self.selectionhi = theme.selectionhi;
        self.accent = theme.accent;
        self.font_title = theme.font_title;
        self.font_options = theme.font_options;
        self.font_selection = theme.font_selection;
        self.font_breaks = theme.font_breaks;
    }

    pub fn matches_theme(&self, theme: &MenyooTheme) -> bool {
        self.gradients == theme.gradients
            && self.rainbow_mode == theme.rainbow
            && self.thin_line_over_footer == theme.thin_line_over_footer
            && self.titlebox == theme.titlebox
            && self.bg == theme.bg
            && self.titletext == theme.titletext
            && self.optiontext == theme.optiontext
            && self.selectedtext == theme.selectedtext
            && self.optionbreaks == theme.optionbreaks
            && self.optioncount == theme.optioncount
            && self.selectionhi == theme.selectionhi
            && self.font_title == theme.font_title
            && self.font_options == theme.font_options
    }

    pub fn open_key_label(&self) -> &'static str {
        OPEN_KEYS
            .iter()
            .find(|&&(_, vk)| vk == self.open_key_vk)
            .map_or("F7", |&(label, _)| label)
    }

    pub fn open_key_short(&self) -> &'static str {
        match self.open_key_vk {
            0x70 => "F1",
            0x71 => "F2",
            0x72 => "F3",
            0x73 => "F4",
            0x74 => "F5",
            0x75 => "F6",
            0x76 => "F7",
            0x77 => "F8",
            0x78 => "F9",
            0x79 => "F10",
            0x7A => "F11",
            0x7B => "F12",
            0x2D => "INS",
            0x24 => "HOME",
            0x23 => "END",
            0x6A => "NUM*",
            _ => "KEY",
        }
    }

    pub fn controller_glyphs_label(&self) -> &'static str {
        match self.controller_glyphs {
            1 => "Xbox",
            2 => "PlayStation (PS5)",
            _ => "Auto",
        }
    }

    pub fn controller_glyphs_ini(&self) -> &'static str {
        match self.controller_glyphs {
            1 => "xbox",
            2 => "playstation",
            _ => "auto",
        }
    }

    fn parse_vk(v: &str) -> Option<u8> {
        let s = v.trim();
        if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
            return u8::from_str_radix(hex, 16).ok().filter(|&k| k != 0);
        }
        if let Ok(n) = s.parse::<u8>() {
            return (n != 0).then_some(n);
        }
        match s.to_ascii_uppercase().as_str() {
            "F1" => Some(0x70),
            "F2" => Some(0x71),
            "F3" => Some(0x72),
            "F4" => Some(0x73),
            "F5" => Some(0x74),
            "F6" => Some(0x75),
            "F7" => Some(0x76),
            "F8" => Some(0x77),
            "F9" => Some(0x78),
            "F10" => Some(0x79),
            "F11" => Some(0x7A),
            "F12" => Some(0x7B),
            "INS" | "INSERT" => Some(0x2D),
            "HOME" => Some(0x24),
            "END" => Some(0x23),
            "NUM*" | "MULTIPLY" | "NUMPAD*" => Some(0x6A),
            _ => None,
        }
    }

    pub fn load(dir: &Path) -> Self {
        let path = dir.join("menyooConfig.ini");
        let Ok(text) = std::fs::read_to_string(&path) else {
            return Self::default();
        };
        Self::parse_ini(&text)
    }

    pub fn parse_ini(text: &str) -> Self {
        let mut cfg = Self::default();
        let mut section = String::new();
        for raw in text.lines() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
                continue;
            }
            if let Some(s) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
                section = s.trim().to_ascii_lowercase();
                continue;
            }
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let k = k.trim();
            let v = v.trim();
            let b = || matches!(v, "1" | "true" | "True" | "TRUE");
            match (section.as_str(), k) {
                ("settings", "sync_with_config_at_intervals") => cfg.sync_with_config = b(),
                ("settings", "open_key") | ("settings", "startup_key") | ("", "open_key") | ("", "startup_key") => {
                    if let Some(vk) = Self::parse_vk(v) {
                        cfg.open_key_vk = vk;
                    }
                }
                ("settings", "menuPosX") => {
                    if let Ok(x) = v.parse::<f32>() {
                        cfg.menu_pos_x = x.clamp(-0.055, 0.72);
                    }
                }
                ("settings", "menuPosY") => {
                    if let Ok(y) = v.parse::<f32>() {
                        cfg.menu_pos_y = y.clamp(-0.065, 0.55);
                    }
                }
                ("settings", "Titlebox_Globe") => cfg.titlebox_globe = b(),
                ("settings", "centre_title") | ("settings", "center_title") => cfg.centre_title = b(),
                ("settings", "centre_options") | ("settings", "center_options") => cfg.centre_options = b(),
                ("settings", "centre_breaks") | ("settings", "center_breaks") => cfg.centre_breaks = b(),
                ("settings", "sounds") => cfg.sound_enabled = b(),
                ("settings", "button_instructions") => cfg.show_instructional = b(),
                ("settings", "rainbow_theme") => cfg.rainbow_mode = b(),
                ("settings", "display_fps") => cfg.display_fps = b(),
                ("settings", "display_telemetry") => cfg.display_telemetry = b(),
                ("settings", "display_clock") => cfg.display_clock = b(),
                ("settings", "display_xyzh") => cfg.display_xyzh = b(),
                // Never restore `cinematic_bars = true` across restarts so users never get stuck with black bars.
                ("settings", "cinematic_bars") => cfg.cinematic_bars = false,
                ("settings", "mouse_support") => cfg.mouse_support = b(),
                ("settings", "category_banners") => cfg.category_banners = b(),
                ("settings", "show_previews") => cfg.show_previews = b(),
                ("colours", "gradients") => cfg.gradients = b(),
                ("colours", "rainbow_mode") => cfg.rainbow_mode = b(),
                ("colours", "thin_line_over_footer") => cfg.thin_line_over_footer = b(),
                ("colours", "titlebox_R") => parse_u8(v, &mut cfg.titlebox.r),
                ("colours", "titlebox_G") => parse_u8(v, &mut cfg.titlebox.g),
                ("colours", "titlebox_B") => parse_u8(v, &mut cfg.titlebox.b),
                ("colours", "titlebox_A") => parse_u8(v, &mut cfg.titlebox.a),
                ("colours", "BG_R") => parse_u8(v, &mut cfg.bg.r),
                ("colours", "BG_G") => parse_u8(v, &mut cfg.bg.g),
                ("colours", "BG_B") => parse_u8(v, &mut cfg.bg.b),
                ("colours", "BG_A") => parse_u8(v, &mut cfg.bg.a),
                ("colours", "titletext_R") => parse_u8(v, &mut cfg.titletext.r),
                ("colours", "titletext_G") => parse_u8(v, &mut cfg.titletext.g),
                ("colours", "titletext_B") => parse_u8(v, &mut cfg.titletext.b),
                ("colours", "titletext_A") => parse_u8(v, &mut cfg.titletext.a),
                ("colours", "optiontext_R") => parse_u8(v, &mut cfg.optiontext.r),
                ("colours", "optiontext_G") => parse_u8(v, &mut cfg.optiontext.g),
                ("colours", "optiontext_B") => parse_u8(v, &mut cfg.optiontext.b),
                ("colours", "optiontext_A") => parse_u8(v, &mut cfg.optiontext.a),
                ("colours", "selectedtext_R") => parse_u8(v, &mut cfg.selectedtext.r),
                ("colours", "selectedtext_G") => parse_u8(v, &mut cfg.selectedtext.g),
                ("colours", "selectedtext_B") => parse_u8(v, &mut cfg.selectedtext.b),
                ("colours", "selectedtext_A") => parse_u8(v, &mut cfg.selectedtext.a),
                ("colours", "optionbreaks_R") => parse_u8(v, &mut cfg.optionbreaks.r),
                ("colours", "optionbreaks_G") => parse_u8(v, &mut cfg.optionbreaks.g),
                ("colours", "optionbreaks_B") => parse_u8(v, &mut cfg.optionbreaks.b),
                ("colours", "optionbreaks_A") => parse_u8(v, &mut cfg.optionbreaks.a),
                ("colours", "optioncount_R") => parse_u8(v, &mut cfg.optioncount.r),
                ("colours", "optioncount_G") => parse_u8(v, &mut cfg.optioncount.g),
                ("colours", "optioncount_B") => parse_u8(v, &mut cfg.optioncount.b),
                ("colours", "optioncount_A") => parse_u8(v, &mut cfg.optioncount.a),
                ("colours", "selectionhi_R") => parse_u8(v, &mut cfg.selectionhi.r),
                ("colours", "selectionhi_G") => parse_u8(v, &mut cfg.selectionhi.g),
                ("colours", "selectionhi_B") => parse_u8(v, &mut cfg.selectionhi.b),
                ("colours", "selectionhi_A") => parse_u8(v, &mut cfg.selectionhi.a),
                ("colours", "accent_R") => parse_u8(v, &mut cfg.accent.r),
                ("colours", "accent_G") => parse_u8(v, &mut cfg.accent.g),
                ("colours", "accent_B") => parse_u8(v, &mut cfg.accent.b),
                ("fonts", "title") => {
                    if let Ok(id) = v.parse::<u8>() {
                        cfg.font_title = MenuFont::from_id(id);
                    }
                }
                ("fonts", "options") => {
                    if let Ok(id) = v.parse::<u8>() {
                        cfg.font_options = MenuFont::from_id(id);
                    }
                }
                ("fonts", "selection") => {
                    if let Ok(id) = v.parse::<u8>() {
                        cfg.font_selection = MenuFont::from_id(id);
                    }
                }
                ("fonts", "breaks") => {
                    if let Ok(id) = v.parse::<u8>() {
                        cfg.font_breaks = MenuFont::from_id(id);
                    }
                }
                ("audio", "enabled") => cfg.sound_enabled = b(),
                ("audio", "volume") => {
                    if let Ok(vol) = v.parse::<u32>() {
                        cfg.sound_volume = vol.min(100);
                    }
                }
                ("hud", "display_fps") => cfg.display_fps = b(),
                ("hud", "display_telemetry") => cfg.display_telemetry = b(),
                ("hud", "display_clock") => cfg.display_clock = b(),
                ("hud", "display_analogue_clock") => cfg.display_analogue_clock = b(),
                ("hud", "display_speedo") => cfg.display_speedo = b(),
                ("hud", "speedo_kph") => cfg.speedo_kph = b(),
                ("hud", "display_compass") => cfg.display_compass = b(),
                ("hud", "display_xyzh") => cfg.display_xyzh = b(),
                ("settings", "keep_spawned_vehicles") => cfg.keep_spawned_vehicles = b(),
                ("settings", "spawn_inside_vehicle") => cfg.spawn_inside_vehicle = b(),
                ("hud", "clock_24h") => cfg.clock_24h = b(),
                // Never restore `cinematic_bars = true` across restarts so users never get stuck with black bars.
                ("hud", "cinematic_bars") => cfg.cinematic_bars = false,
                ("hud", "crosshair_style") => {
                    if let Ok(idx) = v.parse::<usize>() {
                        cfg.crosshair_style = idx.min(3);
                    }
                }
                ("hud", "show_notifications") => cfg.show_notifications = b(),
                ("hud", "startup_toast")
                | ("settings", "startup_toast")
                | ("", "startup_toast") => cfg.startup_toast = b(),
                ("hud", "show_instructional") => cfg.show_instructional = b(),
                ("hud", "show_description_bar") => cfg.show_description_bar = b(),
                ("hud", "uptime_badge") => cfg.uptime_badge = b(),
                ("settings", "quick_hotkeys") => cfg.quick_hotkeys = b(),
                ("freecam", "forward") => if let Some(vk) = parse_vk_any(v) { cfg.freecam_fwd_vk = vk; },
                ("freecam", "backward") => if let Some(vk) = parse_vk_any(v) { cfg.freecam_back_vk = vk; },
                ("freecam", "left") => if let Some(vk) = parse_vk_any(v) { cfg.freecam_left_vk = vk; },
                ("freecam", "right") => if let Some(vk) = parse_vk_any(v) { cfg.freecam_right_vk = vk; },
                ("freecam", "up") => if let Some(vk) = parse_vk_any(v) { cfg.freecam_up_vk = vk; },
                ("freecam", "down") => if let Some(vk) = parse_vk_any(v) { cfg.freecam_down_vk = vk; },
                ("freecam", "turbo") => if let Some(vk) = parse_vk_any(v) { cfg.freecam_turbo_vk = vk; },
                ("freecam", "toggle") => if let Some(vk) = parse_vk_any(v) { cfg.freecam_toggle_vk = vk; },
                ("settings", "proxy_log_enabled")
                | ("settings", "proxy_log")
                | ("debug", "proxy_log_enabled")
                | ("", "proxy_log_enabled") => cfg.proxy_log_enabled = b(),
                ("settings", "modern_ui")
                | ("colours", "modern_ui")
                | ("", "modern_ui") => cfg.modern_ui = b(),
                ("world", "disable_all_npcs")
                | ("population", "disable_all_npcs")
                | ("settings", "disable_all_npcs")
                | ("", "disable_all_npcs") => cfg.disable_all_npcs = b(),
                ("world", "disable_all_traffic")
                | ("population", "disable_all_traffic")
                | ("settings", "disable_all_traffic")
                | ("", "disable_all_traffic") => cfg.disable_all_traffic = b(),
                ("world", "ped_density")
                | ("population", "ped_density")
                | ("settings", "ped_density")
                | ("", "ped_density") => {
                    if let Ok(val) = v.parse::<f32>()
                        && val.is_finite()
                    {
                        cfg.ped_density = val.clamp(0.0, 3.0);
                    }
                }
                ("world", "veh_density")
                | ("population", "veh_density")
                | ("settings", "veh_density")
                | ("", "veh_density") => {
                    if let Ok(val) = v.parse::<f32>()
                        && val.is_finite()
                    {
                        cfg.veh_density = val.clamp(0.0, 3.0);
                    }
                }
                ("weapons", "gravity_gun_dist") | ("settings", "gravity_gun_dist") => {
                    if let Ok(val) = v.parse::<f32>()
                        && val.is_finite()
                    {
                        cfg.gravity_gun_dist = val.clamp(4.0, 25.0);
                    }
                }
                ("weapons", "gravity_gun_force") | ("settings", "gravity_gun_force") => {
                    if let Ok(val) = v.parse::<f32>()
                        && val.is_finite()
                    {
                        cfg.gravity_gun_force = val.clamp(25.0, 150.0);
                    }
                }
                ("weapons", "gravity_gun_include_props")
                | ("settings", "gravity_gun_include_props") => {
                    cfg.gravity_gun_include_props = b();
                }
                ("weapons", "car_launch_speed") | ("settings", "car_launch_speed") => {
                    if let Ok(val) = v.parse::<f32>()
                        && val.is_finite()
                    {
                        cfg.car_launch_speed = val.clamp(40.0, 150.0);
                    }
                }
                ("weapons", "car_launch_random") | ("settings", "car_launch_random") => {
                    cfg.car_launch_random = b();
                }
                ("player", "permanent_skin_enabled")
                | ("settings", "permanent_skin_enabled") => {
                    cfg.permanent_skin_enabled = b();
                }
                ("player", "permanent_skin_hash64") | ("settings", "permanent_skin_hash64") => {
                    let s = v.trim();
                    let parsed = if let Some(hex) =
                        s.strip_prefix("0x").or_else(|| s.strip_prefix("0X"))
                    {
                        u64::from_str_radix(hex, 16).ok()
                    } else {
                        s.parse::<u64>().ok()
                    };
                    if let Some(h) = parsed {
                        cfg.permanent_skin_hash64 = h;
                    }
                }
                ("vehicle", "disable_clone_key") | ("settings", "disable_clone_key") => {
                    cfg.disable_clone_key = b();
                }
                ("plugins", "enabled")
                | ("plugins", "plugins_enabled")
                | ("settings", "plugins_enabled")
                | ("", "plugins_enabled") => {
                    cfg.plugins_enabled = b();
                }
                ("controls", "controller_glyphs")
                | ("settings", "controller_glyphs")
                | ("", "controller_glyphs") => {
                    cfg.controller_glyphs = match v.trim().to_ascii_lowercase().as_str() {
                        "1" | "xbox" | "xinput" => 1,
                        "2" | "playstation" | "ps" | "ps4" | "ps5" | "dualsense" => 2,
                        _ => 0,
                    };
                }
                ("startup_preset", "auto_apply")
                | ("settings", "startup_preset_auto_apply")
                | ("", "startup_preset_auto_apply") => {
                    cfg.startup_preset_auto_apply = b();
                }
                ("ui", "language") | ("settings", "language") | ("", "language") => {
                    let lang = v.trim();
                    if !lang.is_empty() && lang.len() <= 24 {
                        cfg.language = lang.to_owned();
                    }
                }
                ("gameplay", "keep_weapons_on_model_change")
                | ("settings", "keep_weapons_on_model_change")
                | ("", "keep_weapons_on_model_change") => {
                    cfg.keep_weapons_on_model_change = b();
                }
                ("world", "reveal_full_map")
                | ("settings", "reveal_full_map")
                | ("", "reveal_full_map") => {
                    cfg.reveal_full_map = b();
                }
                ("gameplay", "npc_animal_attack_hotkey")
                | ("settings", "npc_animal_attack_hotkey") => {
                    cfg.npc_animal_attack_hotkey = b();
                }
                ("gameplay", "animal_jump") | ("settings", "animal_jump") => {
                    cfg.animal_jump = b();
                }
                ("gameplay", "r3_random_voice") | ("settings", "r3_random_voice") => {
                    cfg.r3_random_voice = b();
                }
                ("gameplay", "no_hit_reactions")
                | ("player", "no_hit_reactions")
                | ("settings", "no_hit_reactions") => {
                    cfg.no_hit_reactions = b();
                }
                ("settings", "block_all_game_input_while_open")
                | ("gameplay", "block_all_game_input_while_open")
                | ("controls", "block_all_game_input_while_open")
                | ("", "block_all_game_input_while_open") => {
                    cfg.block_all_game_input_while_open = b();
                }
                ("gameplay", "disable_cinematic_slowmo")
                | ("settings", "disable_cinematic_slowmo")
                | ("", "disable_cinematic_slowmo") => {
                    cfg.disable_cinematic_slowmo = b();
                }
                ("camera", "freecam_mouse_look")
                | ("freecam", "mouse_look")
                | ("settings", "freecam_mouse_look") => {
                    cfg.freecam_mouse_look = b();
                }
                ("camera", "freecam_mouse_sens")
                | ("freecam", "mouse_sens")
                | ("settings", "freecam_mouse_sens") => {
                    if let Ok(val) = v.parse::<f32>()
                        && val.is_finite()
                    {
                        cfg.freecam_mouse_sens = val.clamp(0.2, 3.0);
                    }
                }
                ("camera", "disable_veh_cam_autocenter")
                | ("vehicle", "disable_veh_cam_autocenter")
                | ("settings", "disable_veh_cam_autocenter")
                | ("", "disable_veh_cam_autocenter") => {
                    cfg.disable_veh_cam_autocenter = b();
                }
                ("coop", "player_name") => {
                    let n = v.trim();
                    if !n.is_empty() && n.len() <= 24 {
                        cfg.coop_player_name = n.to_owned();
                    }
                }
                ("coop", "last_peer") => {
                    let p = v.trim();
                    if !p.is_empty() && p.len() <= 96 {
                        cfg.coop_last_peer = p.to_owned();
                    }
                }
                ("coop", "port") => {
                    if let Ok(port) = v.trim().parse::<u16>()
                        && port >= 1024
                    {
                        cfg.coop_port = port;
                    }
                }
                _ => {}
            }
        }
        cfg
    }

    pub fn format_ini(&self) -> String {
        let b = |v: bool| if v { "true" } else { "false" };
        format!(
            "; Menyoo DX12 — Native DirectX 12 Overlay Configuration\n\
             [settings]\n\
             sync_with_config_at_intervals = {}\n\
             open_key = {}\n\
             menuPosX = {:.4}\n\
             menuPosY = {:.4}\n\
             Titlebox_Globe = {}\n\
             centre_title = {}\n\
             centre_options = {}\n\
             centre_breaks = {}\n\
             mouse_support = {}\n\
             category_banners = {}\n\
             show_previews = {}\n\
             quick_hotkeys = {}\n\
             keep_spawned_vehicles = {}\n\
             spawn_inside_vehicle = {}\n\
             proxy_log_enabled = {}\n\
             modern_ui = {}\n\n\
             [colours]\n\
             gradients = {}\n\
             rainbow_mode = {}\n\
             thin_line_over_footer = {}\n\
             titlebox_R = {}\n\
             titlebox_G = {}\n\
             titlebox_B = {}\n\
             titlebox_A = {}\n\
             BG_R = {}\n\
             BG_G = {}\n\
             BG_B = {}\n\
             BG_A = {}\n\
             titletext_R = {}\n\
             titletext_G = {}\n\
             titletext_B = {}\n\
             titletext_A = {}\n\
             optiontext_R = {}\n\
             optiontext_G = {}\n\
             optiontext_B = {}\n\
             optiontext_A = {}\n\
             selectedtext_R = {}\n\
             selectedtext_G = {}\n\
             selectedtext_B = {}\n\
             selectedtext_A = {}\n\
             optionbreaks_R = {}\n\
             optionbreaks_G = {}\n\
             optionbreaks_B = {}\n\
             optionbreaks_A = {}\n\
             optioncount_R = {}\n\
             optioncount_G = {}\n\
             optioncount_B = {}\n\
             optioncount_A = {}\n\
             selectionhi_R = {}\n\
             selectionhi_G = {}\n\
             selectionhi_B = {}\n\
             selectionhi_A = {}\n\
             accent_R = {}\n\
             accent_G = {}\n\
             accent_B = {}\n\n\
             [fonts]\n\
             title = {}\n\
             options = {}\n\
             selection = {}\n\
             breaks = {}\n\n\
             [audio]\n\
             enabled = {}\n\
             volume = {}\n\n\
             [hud]\n\
             display_fps = {}\n\
             display_telemetry = {}\n\
             display_clock = {}\n\
             display_analogue_clock = {}\n\
             display_speedo = {}\n\
             speedo_kph = {}\n\
             display_compass = {}\n\
             display_xyzh = {}\n\
             clock_24h = {}\n\
             cinematic_bars = {}\n\
             crosshair_style = {}\n\
             show_notifications = {}\n\
             startup_toast = {}\n\
             show_instructional = {}\n\
             show_description_bar = {}\n\
             uptime_badge = {}\n\n\
             [freecam]\n\
             forward = {}\n\
             backward = {}\n\
             left = {}\n\
             right = {}\n\
             up = {}\n\
             down = {}\n\
             turbo = {}\n\
             toggle = {}\n\n\
             [world]\n\
             disable_all_npcs = {}\n\
             disable_all_traffic = {}\n\
             ped_density = {:.2}\n\
             veh_density = {:.2}\n\
             reveal_full_map = {}\n\n\
             [weapons]\n\
             gravity_gun_dist = {:.1}\n\
             gravity_gun_force = {:.1}\n\
             gravity_gun_include_props = {}\n\
             car_launch_speed = {:.1}\n\
             car_launch_random = {}\n\n\
             [player]\n\
             permanent_skin_enabled = {}\n\
             permanent_skin_hash64 = 0x{:016X}\n\n\
             [vehicle]\n\
             disable_clone_key = {}\n\n\
             [plugins]\n\
             enabled = {}\n\n\
             [controls]\n\
             controller_glyphs = {}\n\n\
             [startup_preset]\n\
             auto_apply = {}\n\n\
             [ui]\n\
             language = {}\n\n\
             [gameplay]\n\
             keep_weapons_on_model_change = {}\n\
             npc_animal_attack_hotkey = {}\n\
             animal_jump = {}\n\
             r3_random_voice = {}\n\
             no_hit_reactions = {}\n\
             disable_cinematic_slowmo = {}\n\
             block_all_game_input_while_open = {}\n\n\
             [camera]\n\
             freecam_mouse_look = {}\n\
             freecam_mouse_sens = {:.1}\n\
             disable_veh_cam_autocenter = {}\n\n\
             [coop]\n\
             player_name = {}\n\
             last_peer = {}\n\
             port = {}\n",
            b(self.sync_with_config),
            self.open_key_vk,
            self.menu_pos_x,
            self.menu_pos_y,
            b(self.titlebox_globe),
            b(self.centre_title),
            b(self.centre_options),
            b(self.centre_breaks),
            b(self.mouse_support),
            b(self.category_banners),
            b(self.show_previews),
            b(self.quick_hotkeys),
            b(self.keep_spawned_vehicles),
            b(self.spawn_inside_vehicle),
            b(self.proxy_log_enabled),
            b(self.modern_ui),
            b(self.gradients),
            b(self.rainbow_mode),
            b(self.thin_line_over_footer),
            self.titlebox.r,
            self.titlebox.g,
            self.titlebox.b,
            self.titlebox.a,
            self.bg.r,
            self.bg.g,
            self.bg.b,
            self.bg.a,
            self.titletext.r,
            self.titletext.g,
            self.titletext.b,
            self.titletext.a,
            self.optiontext.r,
            self.optiontext.g,
            self.optiontext.b,
            self.optiontext.a,
            self.selectedtext.r,
            self.selectedtext.g,
            self.selectedtext.b,
            self.selectedtext.a,
            self.optionbreaks.r,
            self.optionbreaks.g,
            self.optionbreaks.b,
            self.optionbreaks.a,
            self.optioncount.r,
            self.optioncount.g,
            self.optioncount.b,
            self.optioncount.a,
            self.selectionhi.r,
            self.selectionhi.g,
            self.selectionhi.b,
            self.selectionhi.a,
            self.accent.r,
            self.accent.g,
            self.accent.b,
            self.font_title as u8,
            self.font_options as u8,
            self.font_selection as u8,
            self.font_breaks as u8,
            b(self.sound_enabled),
            self.sound_volume,
            b(self.display_fps),
            b(self.display_telemetry),
            b(self.display_clock),
            b(self.display_analogue_clock),
            b(self.display_speedo),
            b(self.speedo_kph),
            b(self.display_compass),
            b(self.display_xyzh),
            b(self.clock_24h),
            b(false), // Never persist cinematic letterbox bars across restarts!
            self.crosshair_style,
            b(self.show_notifications),
            b(self.startup_toast),
            b(self.show_instructional),
            b(self.show_description_bar),
            b(self.uptime_badge),
            vk_name(self.freecam_fwd_vk),
            vk_name(self.freecam_back_vk),
            vk_name(self.freecam_left_vk),
            vk_name(self.freecam_right_vk),
            vk_name(self.freecam_up_vk),
            vk_name(self.freecam_down_vk),
            vk_name(self.freecam_turbo_vk),
            vk_name(self.freecam_toggle_vk),
            b(self.disable_all_npcs),
            b(self.disable_all_traffic),
            self.ped_density.clamp(0.0, 3.0),
            self.veh_density.clamp(0.0, 3.0),
            b(self.reveal_full_map),
            self.gravity_gun_dist.clamp(4.0, 25.0),
            self.gravity_gun_force.clamp(25.0, 150.0),
            b(self.gravity_gun_include_props),
            self.car_launch_speed.clamp(40.0, 150.0),
            b(self.car_launch_random),
            b(self.permanent_skin_enabled),
            self.permanent_skin_hash64,
            b(self.disable_clone_key),
            b(self.plugins_enabled),
            self.controller_glyphs_ini(),
            b(self.startup_preset_auto_apply),
            if self.language.trim().is_empty() { "en" } else { self.language.trim() },
            b(self.keep_weapons_on_model_change),
            b(self.npc_animal_attack_hotkey),
            b(self.animal_jump),
            b(self.r3_random_voice),
            b(self.no_hit_reactions),
            b(self.disable_cinematic_slowmo),
            b(self.block_all_game_input_while_open),
            b(self.freecam_mouse_look),
            self.freecam_mouse_sens.clamp(0.2, 3.0),
            b(self.disable_veh_cam_autocenter),
            if self.coop_player_name.trim().is_empty() { "Player" } else { self.coop_player_name.trim() },
            if self.coop_last_peer.trim().is_empty() { "[::1]:7788" } else { self.coop_last_peer.trim() },
            if self.coop_port < 1024 { 7788 } else { self.coop_port },
        )
    }

    pub fn save(&self, dir: &Path) -> std::io::Result<PathBuf> {
        std::fs::create_dir_all(dir)?;
        let _ = std::fs::create_dir_all(dir.join("Sounds"));
        let path = dir.join("menyooConfig.ini");
        std::fs::write(&path, self.format_ini())?;
        Ok(path)
    }
}

/// Persisted startup preset (`menyooStuff/startup_preset.ini`) for one-click & automatic boot
/// restoration of RAM/performance settings (LOD scale, population densities, weather/time locks,
/// FOV/vision) and safe trainer cheats. Strictly excludes Chaos Randomizer, Zombie Mode, and FreeCam.
#[derive(Clone, Debug, PartialEq)]
pub struct StartupPreset {
    // RAM / Performance / World
    pub lod_scale: f32,
    pub ped_density: f32,
    pub veh_density: f32,
    pub disable_all_traffic: bool,
    pub disable_all_npcs: bool,
    pub weather_locked: bool,
    pub weather_id: i32,
    pub time_paused: bool,
    pub time_sync_system: bool,
    pub time_hour: i32,
    pub time_minute: i32,
    pub cam_fov_deg: f32,
    pub vision_preset: usize,
    pub ssao_strength: f32,
    // Safe Cheats — Player
    pub player_invincible: bool,
    pub player_never_wanted: bool,
    pub player_inf_stamina: bool,
    pub player_inf_cores_special: bool,
    pub player_no_ragdoll: bool,
    pub player_no_hit_reactions: bool,
    pub player_super_run: bool,
    pub player_super_jump: bool,
    pub player_super_swim: bool,
    pub player_seatbelt: bool,
    pub player_never_drown: bool,
    pub player_auto_clean: bool,
    pub player_ignored: bool,
    pub player_no_witnesses: bool,
    pub player_bulletproof_in_veh: bool,
    pub player_cctv_stealth: bool,
    pub player_leave_engine_on: bool,
    pub player_no_auto_holster: bool,
    pub player_no_melee_ko: bool,
    pub player_keep_props: bool,
    pub player_stealth_stance: bool,
    pub player_zero_g_ragdoll: bool,
    pub player_no_open_carry_panic: bool,
    pub player_one_shot_npcs: bool,
    pub player_parachute_glide: bool,
    pub player_scuba_dive: bool,
    pub player_eagle_eye: bool,
    pub player_scale: f32,
    pub body_height_cm: u32,
    pub body_fat: f32,
    pub body_muscle: f32,
    pub body_muscle_def: f32,
    pub body_physique_scale: f32,
    pub lock_body_physique: bool,
    // Safe Cheats — Vehicle
    pub disable_clone_key: bool,
    pub disable_veh_tracker: bool,
    pub veh_invincible: bool,
    pub veh_auto_repair: bool,
    pub veh_inf_fuel: bool,
    pub veh_auto_flip: bool,
    pub veh_bulletproof_tires: bool,
    pub veh_drift_mode: bool,
    pub veh_rainbow: bool,
    pub veh_neon_enabled: bool,
    pub veh_rainbow_neon: bool,
    pub veh_horn_boost: bool,
    pub veh_car_jump: bool,
    pub veh_super_brake: bool,
    pub veh_sticky_tires: bool,
    pub veh_drive_on_water: bool,
    pub veh_super_downforce: bool,
    pub veh_ramp_plow: bool,
    pub veh_slipstream: bool,
    pub veh_radio_muted: bool,
    pub veh_weapons: bool,
    pub veh_fly: bool,
    pub veh_power_mult: f32,
    pub veh_grip_mult: f32,
    pub veh_fuel_rate: f32,
    pub veh_max_speed: f32,
    pub veh_slam_z: f32,
    // Safe Cheats — Weapons
    pub wep_inf_ammo: bool,
    pub wep_no_reload: bool,
    pub wep_one_hit: bool,
    pub wep_damage_mult: f32,
    pub wep_explosive: bool,
    pub wep_fire: bool,
    pub wep_explosive_melee: bool,
    pub wep_no_degradation: bool,
    pub wep_fast_reload: bool,
    pub wep_aimbot: bool,
    pub wep_triggerbot: bool,
    pub wep_tranq_rounds: bool,
    pub wep_flashlight: bool,
    pub wep_engine_rapid_fire: bool,
    pub wep_engine_rapid_fire_mult: f32,
    // Safe Cheats — World / Story
    pub rel_locked: bool,
    pub temp_locked: bool,
    pub temp_target_idx: u8,
    pub temp_raw_score: f32,
    pub reveal_full_map: bool,
    pub disable_cinematic_slowmo: bool,
    pub disable_veh_cam_autocenter: bool,
    pub unlock_cash_caps: bool,
    pub auto_tp_waypoint: bool,
    pub world_gravity: f32,
    pub moon_gravity: bool,
    pub world_time_scale: f32,
    pub sea_level_offset: f32,
}

impl Default for StartupPreset {
    fn default() -> Self {
        Self {
            lod_scale: 1.0,
            ped_density: 1.0,
            veh_density: 1.0,
            disable_all_traffic: false,
            disable_all_npcs: false,
            weather_locked: false,
            weather_id: -1,
            time_paused: false,
            time_sync_system: false,
            time_hour: -1,
            time_minute: 0,
            cam_fov_deg: 0.0,
            vision_preset: 0,
            ssao_strength: 1.10,
            player_invincible: false,
            player_never_wanted: false,
            player_inf_stamina: false,
            player_inf_cores_special: false,
            player_no_ragdoll: false,
            player_no_hit_reactions: false,
            player_super_run: false,
            player_super_jump: false,
            player_super_swim: false,
            player_seatbelt: false,
            player_never_drown: false,
            player_auto_clean: false,
            player_ignored: false,
            player_no_witnesses: false,
            player_bulletproof_in_veh: false,
            player_cctv_stealth: false,
            player_leave_engine_on: false,
            player_no_auto_holster: false,
            player_no_melee_ko: false,
            player_keep_props: false,
            player_stealth_stance: false,
            player_zero_g_ragdoll: false,
            player_no_open_carry_panic: false,
            player_one_shot_npcs: false,
            player_parachute_glide: false,
            player_scuba_dive: false,
            player_eagle_eye: false,
            player_scale: 1.0,
            body_height_cm: 180,
            body_fat: 0.0,
            body_muscle: 0.0,
            body_muscle_def: 0.0,
            body_physique_scale: 1.0,
            lock_body_physique: false,
            disable_clone_key: false,
            disable_veh_tracker: false,
            veh_invincible: false,
            veh_auto_repair: false,
            veh_inf_fuel: false,
            veh_auto_flip: false,
            veh_bulletproof_tires: false,
            veh_drift_mode: false,
            veh_rainbow: false,
            veh_neon_enabled: false,
            veh_rainbow_neon: false,
            veh_horn_boost: false,
            veh_car_jump: false,
            veh_super_brake: false,
            veh_sticky_tires: false,
            veh_drive_on_water: false,
            veh_super_downforce: false,
            veh_ramp_plow: false,
            veh_slipstream: false,
            veh_radio_muted: false,
            veh_weapons: false,
            veh_fly: false,
            veh_power_mult: 1.0,
            veh_grip_mult: 1.0,
            veh_fuel_rate: 1.0,
            veh_max_speed: 0.0,
            veh_slam_z: 0.0,
            wep_inf_ammo: false,
            wep_no_reload: false,
            wep_one_hit: false,
            wep_damage_mult: 1.0,
            wep_explosive: false,
            wep_fire: false,
            wep_explosive_melee: false,
            wep_no_degradation: false,
            wep_fast_reload: false,
            wep_aimbot: false,
            wep_triggerbot: false,
            wep_tranq_rounds: false,
            wep_flashlight: false,
            wep_engine_rapid_fire: false,
            wep_engine_rapid_fire_mult: 4.0,
            rel_locked: false,
            temp_locked: false,
            temp_target_idx: 0,
            temp_raw_score: 0.0,
            reveal_full_map: false,
            disable_cinematic_slowmo: false,
            disable_veh_cam_autocenter: false,
            unlock_cash_caps: false,
            auto_tp_waypoint: false,
            world_gravity: 1.0,
            moon_gravity: false,
            world_time_scale: 1.0,
            sea_level_offset: 0.0,
        }
    }
}

impl StartupPreset {
    pub fn path(dir: &Path) -> PathBuf {
        dir.join("startup_preset.ini")
    }

    pub fn exists(dir: &Path) -> bool {
        Self::path(dir).is_file()
    }

    pub fn load(dir: &Path) -> Option<Self> {
        let text = std::fs::read_to_string(Self::path(dir)).ok()?;
        Some(Self::parse_ini(&text))
    }

    pub fn save(&self, dir: &Path) -> std::io::Result<PathBuf> {
        let _ = std::fs::create_dir_all(dir);
        let path = Self::path(dir);
        std::fs::write(&path, self.format_ini())?;
        Ok(path)
    }

    pub fn clear(dir: &Path) -> bool {
        let p = Self::path(dir);
        if p.is_file() {
            std::fs::remove_file(p).is_ok()
        } else {
            false
        }
    }

    pub fn parse_ini(text: &str) -> Self {
        let mut p = Self::default();
        let mut section = String::new();
        for raw in text.lines() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
                continue;
            }
            if let Some(s) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
                section = s.trim().to_ascii_lowercase();
                continue;
            }
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let k = k.trim().to_ascii_lowercase();
            let v = v.trim();
            let b = || matches!(v.to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on");
            let f = |lo: f32, hi: f32| {
                v.parse::<f32>()
                    .ok()
                    .filter(|val| val.is_finite())
                    .map(|val| val.clamp(lo, hi))
            };
            match (section.as_str(), k.as_str()) {
                ("performance", "lod_scale") | ("", "lod_scale") => {
                    if let Some(val) = f(0.10, 3.00) {
                        p.lod_scale = val;
                    }
                }
                ("performance", "ped_density") | ("", "ped_density") => {
                    if let Some(val) = f(0.0, 3.0) {
                        p.ped_density = val;
                    }
                }
                ("performance", "veh_density") | ("", "veh_density") => {
                    if let Some(val) = f(0.0, 3.0) {
                        p.veh_density = val;
                    }
                }
                ("performance", "disable_all_traffic") => p.disable_all_traffic = b(),
                ("performance", "disable_all_npcs") => p.disable_all_npcs = b(),
                ("performance", "weather_locked") => p.weather_locked = b(),
                ("performance", "weather_id") => {
                    if let Ok(val) = v.parse::<i32>() {
                        p.weather_id = val.clamp(-1, 95);
                    }
                }
                ("performance", "time_paused") => p.time_paused = b(),
                ("performance", "time_sync_system") => p.time_sync_system = b(),
                ("performance", "time_hour") => {
                    if let Ok(val) = v.parse::<i32>() {
                        p.time_hour = val.clamp(-1, 23);
                    }
                }
                ("performance", "time_minute") => {
                    if let Ok(val) = v.parse::<i32>() {
                        p.time_minute = val.clamp(0, 59);
                    }
                }
                ("performance", "cam_fov_deg") => {
                    if let Some(val) = f(0.0, 115.0) {
                        p.cam_fov_deg = if val < 10.0 { 0.0 } else { val.clamp(20.0, 115.0) };
                    }
                }
                ("performance", "vision_preset") => {
                    if let Ok(val) = v.parse::<usize>() {
                        p.vision_preset = val.min(15);
                    }
                }
                ("performance", "ssao_strength") => {
                    if let Some(val) = f(0.0, 2.5) {
                        p.ssao_strength = val;
                    }
                }
                ("cheats", "player_invincible") => p.player_invincible = b(),
                ("cheats", "player_never_wanted") => p.player_never_wanted = b(),
                ("cheats", "player_inf_stamina") => p.player_inf_stamina = b(),
                ("cheats", "player_inf_cores_special") => p.player_inf_cores_special = b(),
                ("cheats", "player_no_ragdoll") => p.player_no_ragdoll = b(),
                ("cheats", "player_no_hit_reactions") => p.player_no_hit_reactions = b(),
                ("cheats", "player_super_swim") => p.player_super_swim = b(),
                ("cheats", "player_seatbelt") => p.player_seatbelt = b(),
                ("cheats", "player_never_drown") => p.player_never_drown = b(),
                ("cheats", "player_auto_clean") => p.player_auto_clean = b(),
                ("cheats", "player_ignored") => p.player_ignored = b(),
                ("cheats", "player_no_witnesses") => p.player_no_witnesses = b(),
                ("cheats", "player_bulletproof_in_veh") => p.player_bulletproof_in_veh = b(),
                ("cheats", "player_cctv_stealth") => p.player_cctv_stealth = b(),
                ("cheats", "disable_clone_key") => p.disable_clone_key = b(),
                ("cheats", "disable_veh_tracker") => p.disable_veh_tracker = b(),
                ("cheats", "wep_inf_ammo") => p.wep_inf_ammo = b(),
                ("cheats", "wep_no_reload") => p.wep_no_reload = b(),
                ("cheats", "wep_one_hit") => p.wep_one_hit = b(),
                ("cheats", "wep_explosive") => p.wep_explosive = b(),
                ("cheats", "wep_fire") => p.wep_fire = b(),
                ("cheats", "wep_no_degradation") => p.wep_no_degradation = b(),
                ("cheats", "wep_engine_rapid_fire") => p.wep_engine_rapid_fire = b(),
                ("cheats", "wep_engine_rapid_fire_mult") => {
                    if let Some(val) = f(1.0, 10.0) {
                        p.wep_engine_rapid_fire_mult = val;
                    }
                }
                ("cheats", "veh_invincible") => p.veh_invincible = b(),
                ("cheats", "veh_auto_repair") => p.veh_auto_repair = b(),
                ("cheats", "veh_inf_fuel") => p.veh_inf_fuel = b(),
                ("cheats", "veh_auto_flip") => p.veh_auto_flip = b(),
                ("cheats", "veh_bulletproof_tires") => p.veh_bulletproof_tires = b(),
                ("cheats", "veh_drift_mode") => p.veh_drift_mode = b(),
                ("cheats", "veh_rainbow") => p.veh_rainbow = b(),
                ("cheats", "veh_neon_enabled") => p.veh_neon_enabled = b(),
                ("cheats", "veh_rainbow_neon") => p.veh_rainbow_neon = b(),
                ("cheats", "veh_power_mult") => {
                    if let Some(val) = f(0.5, 10.0) {
                        p.veh_power_mult = val;
                    }
                }
                ("cheats", "veh_grip_mult") => {
                    if let Some(val) = f(0.25, 2.50) {
                        p.veh_grip_mult = val;
                    }
                }
                ("cheats", "veh_fuel_rate") => {
                    if let Some(val) = f(0.0, 5.0) {
                        p.veh_fuel_rate = val;
                    }
                }
                ("cheats", "player_super_run") => p.player_super_run = b(),
                ("cheats", "player_super_jump") => p.player_super_jump = b(),
                ("cheats", "player_scale") => {
                    if let Some(val) = f(0.45, 2.00) {
                        p.player_scale = val;
                    }
                }
                ("cheats", "body_height_cm") => {
                    if let Ok(val) = v.parse::<u32>() {
                        p.body_height_cm = val.clamp(120, 240);
                    }
                }
                ("cheats", "rel_locked") => p.rel_locked = b(),
                ("cheats", "temp_locked") => p.temp_locked = b(),
                ("cheats", "temp_target_idx") => {
                    if let Ok(val) = v.parse::<u8>() {
                        p.temp_target_idx = val.min(2);
                    }
                }
                ("cheats", "temp_raw_score") => {
                    if let Some(val) = f(-1000.0, 1000.0) {
                        p.temp_raw_score = val;
                    }
                }
                ("performance", "reveal_full_map") | ("cheats", "reveal_full_map") => {
                    p.reveal_full_map = b();
                }
                ("performance", "disable_cinematic_slowmo")
                | ("cheats", "disable_cinematic_slowmo") => {
                    p.disable_cinematic_slowmo = b();
                }
                ("performance", "disable_veh_cam_autocenter")
                | ("cheats", "disable_veh_cam_autocenter")
                | ("camera", "disable_veh_cam_autocenter") => {
                    p.disable_veh_cam_autocenter = b();
                }
                ("cheats", "player_leave_engine_on") => p.player_leave_engine_on = b(),
                ("cheats", "player_no_auto_holster") => p.player_no_auto_holster = b(),
                ("cheats", "player_no_melee_ko") => p.player_no_melee_ko = b(),
                ("cheats", "player_keep_props") => p.player_keep_props = b(),
                ("cheats", "player_stealth_stance") => p.player_stealth_stance = b(),
                ("cheats", "player_zero_g_ragdoll") => p.player_zero_g_ragdoll = b(),
                ("cheats", "player_no_open_carry_panic") => p.player_no_open_carry_panic = b(),
                ("cheats", "player_one_shot_npcs") => p.player_one_shot_npcs = b(),
                ("cheats", "player_parachute_glide") => p.player_parachute_glide = b(),
                ("cheats", "player_scuba_dive") => p.player_scuba_dive = b(),
                ("cheats", "player_eagle_eye") => p.player_eagle_eye = b(),
                ("cheats", "body_fat") => {
                    if let Some(val) = f(-1.0, 1.0) {
                        p.body_fat = val;
                    }
                }
                ("cheats", "body_muscle") => {
                    if let Some(val) = f(-0.5, 1.0) {
                        p.body_muscle = val;
                    }
                }
                ("cheats", "body_muscle_def") => {
                    if let Some(val) = f(0.0, 1.5) {
                        p.body_muscle_def = val;
                    }
                }
                ("cheats", "body_physique_scale") => {
                    if let Some(val) = f(0.75, 1.35) {
                        p.body_physique_scale = val;
                    }
                }
                ("cheats", "lock_body_physique") => p.lock_body_physique = b(),
                ("cheats", "veh_horn_boost") => p.veh_horn_boost = b(),
                ("cheats", "veh_car_jump") => p.veh_car_jump = b(),
                ("cheats", "veh_super_brake") => p.veh_super_brake = b(),
                ("cheats", "veh_sticky_tires") => p.veh_sticky_tires = b(),
                ("cheats", "veh_drive_on_water") => p.veh_drive_on_water = b(),
                ("cheats", "veh_super_downforce") => p.veh_super_downforce = b(),
                ("cheats", "veh_ramp_plow") => p.veh_ramp_plow = b(),
                ("cheats", "veh_slipstream") => p.veh_slipstream = b(),
                ("cheats", "veh_radio_muted") => p.veh_radio_muted = b(),
                ("cheats", "veh_weapons") => p.veh_weapons = b(),
                ("cheats", "veh_fly") => p.veh_fly = b(),
                ("cheats", "veh_max_speed") => {
                    if let Some(val) = f(0.0, 220.0) {
                        p.veh_max_speed = val;
                    }
                }
                ("cheats", "veh_slam_z") => {
                    if let Some(val) = f(-0.35, 0.35) {
                        p.veh_slam_z = val;
                    }
                }
                ("cheats", "wep_damage_mult") => {
                    if let Some(val) = f(0.25, 1000.0) {
                        p.wep_damage_mult = val;
                    }
                }
                ("cheats", "wep_explosive_melee") => p.wep_explosive_melee = b(),
                ("cheats", "wep_fast_reload") => p.wep_fast_reload = b(),
                ("cheats", "wep_aimbot") => p.wep_aimbot = b(),
                ("cheats", "wep_triggerbot") => p.wep_triggerbot = b(),
                ("cheats", "wep_tranq_rounds") => p.wep_tranq_rounds = b(),
                ("cheats", "wep_flashlight") => p.wep_flashlight = b(),
                ("cheats", "auto_tp_waypoint") | ("performance", "auto_tp_waypoint") => {
                    p.auto_tp_waypoint = b();
                }
                ("cheats", "world_gravity") | ("performance", "world_gravity") => {
                    if let Some(val) = f(0.05, 2.50) {
                        p.world_gravity = val;
                    }
                }
                ("cheats", "moon_gravity") | ("performance", "moon_gravity") => {
                    p.moon_gravity = b();
                }
                ("cheats", "world_time_scale") | ("performance", "world_time_scale") => {
                    if let Some(val) = f(0.10, 2.00) {
                        p.world_time_scale = val;
                    }
                }
                ("cheats", "sea_level_offset") | ("performance", "sea_level_offset") => {
                    if let Some(val) = f(-50.0, 120.0) {
                        p.sea_level_offset = val;
                    }
                }
                ("cheats", "unlock_cash_caps") => p.unlock_cash_caps = b(),
                _ => {}
            }
        }
        p
    }

    pub fn format_ini(&self) -> String {
        let b = |v: bool| if v { "true" } else { "false" };
        format!(
            "# Menyoo DX12 Startup Preset (auto-applied on boot when [startup_preset] auto_apply = true)\n\
             # Chaos Randomizer, Zombie Mode, and FreeCam are intentionally excluded for boot safety.\n\n\
             [performance]\n\
             lod_scale = {:.2}\n\
             ped_density = {:.2}\n\
             veh_density = {:.2}\n\
             disable_all_traffic = {}\n\
             disable_all_npcs = {}\n\
             weather_locked = {}\n\
             weather_id = {}\n\
             time_paused = {}\n\
             time_sync_system = {}\n\
             time_hour = {}\n\
             time_minute = {}\n\
             cam_fov_deg = {:.1}\n\
             vision_preset = {}\n\
             ssao_strength = {:.2}\n\n\
             [cheats]\n\
             player_invincible = {}\n\
             player_never_wanted = {}\n\
             player_inf_stamina = {}\n\
             player_inf_cores_special = {}\n\
             player_no_ragdoll = {}\n\
             player_no_hit_reactions = {}\n\
             player_super_swim = {}\n\
             player_seatbelt = {}\n\
             player_never_drown = {}\n\
             player_auto_clean = {}\n\
             player_ignored = {}\n\
             player_no_witnesses = {}\n\
             player_bulletproof_in_veh = {}\n\
             player_cctv_stealth = {}\n\
             disable_clone_key = {}\n\
             disable_veh_tracker = {}\n\
             wep_inf_ammo = {}\n\
             wep_no_reload = {}\n\
             wep_one_hit = {}\n\
             wep_explosive = {}\n\
             wep_fire = {}\n\
             wep_no_degradation = {}\n\
             wep_engine_rapid_fire = {}\n\
             wep_engine_rapid_fire_mult = {:.2}\n\
             veh_invincible = {}\n\
             veh_auto_repair = {}\n\
             veh_inf_fuel = {}\n\
             veh_auto_flip = {}\n\
             veh_bulletproof_tires = {}\n\
             veh_drift_mode = {}\n\
             veh_rainbow = {}\n\
             veh_neon_enabled = {}\n\
             veh_rainbow_neon = {}\n\
             veh_power_mult = {:.2}\n\
             veh_grip_mult = {:.2}\n\
             veh_fuel_rate = {:.2}\n\
             player_super_run = {}\n\
             player_super_jump = {}\n\
             player_scale = {:.2}\n\
             body_height_cm = {}\n\
             rel_locked = {}\n\
             temp_locked = {}\n\
             temp_target_idx = {}\n\
             temp_raw_score = {:.2}\n\
             reveal_full_map = {}\n\
             disable_cinematic_slowmo = {}\n\
             disable_veh_cam_autocenter = {}\n\
             player_leave_engine_on = {}\n\
             player_no_auto_holster = {}\n\
             player_no_melee_ko = {}\n\
             player_keep_props = {}\n\
             player_stealth_stance = {}\n\
             player_zero_g_ragdoll = {}\n\
             player_no_open_carry_panic = {}\n\
             player_one_shot_npcs = {}\n\
             player_parachute_glide = {}\n\
             player_scuba_dive = {}\n\
             player_eagle_eye = {}\n\
             body_fat = {:.2}\n\
             body_muscle = {:.2}\n\
             body_muscle_def = {:.2}\n\
             body_physique_scale = {:.2}\n\
             lock_body_physique = {}\n\
             veh_horn_boost = {}\n\
             veh_car_jump = {}\n\
             veh_super_brake = {}\n\
             veh_sticky_tires = {}\n\
             veh_drive_on_water = {}\n\
             veh_super_downforce = {}\n\
             veh_ramp_plow = {}\n\
             veh_slipstream = {}\n\
             veh_radio_muted = {}\n\
             veh_weapons = {}\n\
             veh_fly = {}\n\
             veh_max_speed = {:.1}\n\
             veh_slam_z = {:.2}\n\
             wep_damage_mult = {:.2}\n\
             wep_explosive_melee = {}\n\
             wep_fast_reload = {}\n\
             wep_aimbot = {}\n\
             wep_triggerbot = {}\n\
             wep_tranq_rounds = {}\n\
             wep_flashlight = {}\n\
             auto_tp_waypoint = {}\n\
             world_gravity = {:.2}\n\
             moon_gravity = {}\n\
             world_time_scale = {:.2}\n\
             sea_level_offset = {:.2}\n\
             unlock_cash_caps = {}\n",
            self.lod_scale.clamp(0.10, 3.00),
            self.ped_density.clamp(0.0, 3.0),
            self.veh_density.clamp(0.0, 3.0),
            b(self.disable_all_traffic),
            b(self.disable_all_npcs),
            b(self.weather_locked),
            self.weather_id.clamp(-1, 95),
            b(self.time_paused),
            b(self.time_sync_system),
            self.time_hour.clamp(-1, 23),
            self.time_minute.clamp(0, 59),
            self.cam_fov_deg.clamp(0.0, 115.0),
            self.vision_preset.min(15),
            self.ssao_strength.clamp(0.0, 2.5),
            b(self.player_invincible),
            b(self.player_never_wanted),
            b(self.player_inf_stamina),
            b(self.player_inf_cores_special),
            b(self.player_no_ragdoll),
            b(self.player_no_hit_reactions),
            b(self.player_super_swim),
            b(self.player_seatbelt),
            b(self.player_never_drown),
            b(self.player_auto_clean),
            b(self.player_ignored),
            b(self.player_no_witnesses),
            b(self.player_bulletproof_in_veh),
            b(self.player_cctv_stealth),
            b(self.disable_clone_key),
            b(self.disable_veh_tracker),
            b(self.wep_inf_ammo),
            b(self.wep_no_reload),
            b(self.wep_one_hit),
            b(self.wep_explosive),
            b(self.wep_fire),
            b(self.wep_no_degradation),
            b(self.wep_engine_rapid_fire),
            self.wep_engine_rapid_fire_mult.clamp(1.0, 10.0),
            b(self.veh_invincible),
            b(self.veh_auto_repair),
            b(self.veh_inf_fuel),
            b(self.veh_auto_flip),
            b(self.veh_bulletproof_tires),
            b(self.veh_drift_mode),
            b(self.veh_rainbow),
            b(self.veh_neon_enabled),
            b(self.veh_rainbow_neon),
            self.veh_power_mult.clamp(0.5, 10.0),
            self.veh_grip_mult.clamp(0.25, 2.50),
            self.veh_fuel_rate.clamp(0.0, 5.0),
            b(self.player_super_run),
            b(self.player_super_jump),
            self.player_scale.clamp(0.45, 2.00),
            self.body_height_cm.clamp(120, 240),
            b(self.rel_locked),
            b(self.temp_locked),
            self.temp_target_idx.min(2),
            self.temp_raw_score.clamp(-1000.0, 1000.0),
            b(self.reveal_full_map),
            b(self.disable_cinematic_slowmo),
            b(self.disable_veh_cam_autocenter),
            b(self.player_leave_engine_on),
            b(self.player_no_auto_holster),
            b(self.player_no_melee_ko),
            b(self.player_keep_props),
            b(self.player_stealth_stance),
            b(self.player_zero_g_ragdoll),
            b(self.player_no_open_carry_panic),
            b(self.player_one_shot_npcs),
            b(self.player_parachute_glide),
            b(self.player_scuba_dive),
            b(self.player_eagle_eye),
            self.body_fat.clamp(-1.0, 1.0),
            self.body_muscle.clamp(-0.5, 1.0),
            self.body_muscle_def.clamp(0.0, 1.5),
            self.body_physique_scale.clamp(0.75, 1.35),
            b(self.lock_body_physique),
            b(self.veh_horn_boost),
            b(self.veh_car_jump),
            b(self.veh_super_brake),
            b(self.veh_sticky_tires),
            b(self.veh_drive_on_water),
            b(self.veh_super_downforce),
            b(self.veh_ramp_plow),
            b(self.veh_slipstream),
            b(self.veh_radio_muted),
            b(self.veh_weapons),
            b(self.veh_fly),
            self.veh_max_speed.clamp(0.0, 220.0),
            self.veh_slam_z.clamp(-0.35, 0.35),
            self.wep_damage_mult.clamp(0.25, 1000.0),
            b(self.wep_explosive_melee),
            b(self.wep_fast_reload),
            b(self.wep_aimbot),
            b(self.wep_triggerbot),
            b(self.wep_tranq_rounds),
            b(self.wep_flashlight),
            b(self.auto_tp_waypoint),
            self.world_gravity.clamp(0.05, 2.50),
            b(self.moon_gravity),
            self.world_time_scale.clamp(0.10, 2.00),
            self.sea_level_offset.clamp(-50.0, 120.0),
            b(self.unlock_cash_caps),
        )
    }
}

fn parse_u8(v: &str, out: &mut u8) {
    if let Ok(n) = v.parse::<u8>() {
        *out = n;
    }
}

use std::sync::OnceLock;

static DEFAULT_STUFF_DIR: OnceLock<PathBuf> = OnceLock::new();

/// Sets a fallback `menyooStuff` directory (e.g. beside a loaded proxy DLL) used when
/// `MENYOO_DX12_DIR` / `MENYOO_DX12_DATA_DIR` are unset.
pub fn set_default_stuff_dir(dir: PathBuf) {
    let _ = DEFAULT_STUFF_DIR.set(dir);
}

/// Resolves the `menyooStuff` directory beside the configured data dir, proxy DLL, or exe.
pub fn resolve_stuff_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("MENYOO_DX12_DIR").filter(|v| !v.is_empty()) {
        return PathBuf::from(dir);
    }
    if let Some(data) = std::env::var_os("MENYOO_DX12_DATA_DIR").filter(|v| !v.is_empty()) {
        return PathBuf::from(data).join("menyooStuff");
    }
    if let Some(dir) = DEFAULT_STUFF_DIR.get() {
        return dir.clone();
    }
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("menyooStuff")))
        .unwrap_or_else(|| PathBuf::from("menyooStuff"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn population_and_proxy_log_round_trip() {
        let mut cfg = MenyooConfig::default();
        assert!(!cfg.disable_all_npcs);
        assert!(!cfg.disable_all_traffic);
        assert!((cfg.ped_density - 1.0).abs() < 1e-6);
        assert!((cfg.veh_density - 1.0).abs() < 1e-6);
        assert!(cfg.proxy_log_enabled);

        cfg.disable_all_npcs = true;
        cfg.disable_all_traffic = true;
        cfg.ped_density = 2.75;
        cfg.veh_density = 0.25;
        cfg.proxy_log_enabled = false;

        let ini = cfg.format_ini();
        let parsed = MenyooConfig::parse_ini(&ini);
        assert!(parsed.disable_all_npcs);
        assert!(parsed.disable_all_traffic);
        assert!((parsed.ped_density - 2.75).abs() < 1e-3);
        assert!((parsed.veh_density - 0.25).abs() < 1e-3);
        assert!(!parsed.proxy_log_enabled);
    }

    #[test]
    fn population_density_clamps_safely() {
        let ini = "[world]\nped_density = 99.5\nveh_density = -4.2\n";
        let parsed = MenyooConfig::parse_ini(ini);
        assert!((parsed.ped_density - 3.0).abs() < 1e-6);
        assert!((parsed.veh_density - 0.0).abs() < 1e-6);
    }

    #[test]
    fn wave2_weapon_settings_round_trip_and_clamp() {
        let mut cfg = MenyooConfig::default();
        assert!(cfg.modern_ui);
        cfg.modern_ui = false;
        cfg.gravity_gun_dist = 14.0;
        cfg.gravity_gun_force = 110.0;
        cfg.gravity_gun_include_props = false;
        cfg.car_launch_speed = 125.0;
        cfg.car_launch_random = false;

        let parsed = MenyooConfig::parse_ini(&cfg.format_ini());
        assert!(!parsed.modern_ui);
        assert!((parsed.gravity_gun_dist - 14.0).abs() < 1e-3);
        assert!((parsed.gravity_gun_force - 110.0).abs() < 1e-3);
        assert!(!parsed.gravity_gun_include_props);
        assert!((parsed.car_launch_speed - 125.0).abs() < 1e-3);
        assert!(!parsed.car_launch_random);

        let clamped = MenyooConfig::parse_ini(
            "[weapons]\ngravity_gun_dist = 999.0\ngravity_gun_force = 1.0\ncar_launch_speed = -50.0\n",
        );
        assert!((clamped.gravity_gun_dist - 25.0).abs() < 1e-6);
        assert!((clamped.gravity_gun_force - 25.0).abs() < 1e-6);
        assert!((clamped.car_launch_speed - 40.0).abs() < 1e-6);
    }

    #[test]
    fn permanent_skin_round_trip() {
        let mut cfg = MenyooConfig::default();
        assert!(!cfg.permanent_skin_enabled);
        assert_eq!(cfg.permanent_skin_hash64, 0);

        cfg.permanent_skin_enabled = true;
        cfg.permanent_skin_hash64 = 0x1234_5678_9ABC_DEF0;
        cfg.disable_clone_key = true;
        assert!(cfg.startup_toast);
        assert!(cfg.plugins_enabled);
        cfg.startup_toast = false;
        cfg.plugins_enabled = false;
        let parsed = MenyooConfig::parse_ini(&cfg.format_ini());
        assert!(parsed.permanent_skin_enabled);
        assert_eq!(parsed.permanent_skin_hash64, 0x1234_5678_9ABC_DEF0);
        assert!(parsed.disable_clone_key);
        assert!(!parsed.startup_toast);
        assert!(!parsed.plugins_enabled);
    }

    #[test]
    fn startup_preset_and_controller_glyphs_round_trip() {
        let mut cfg = MenyooConfig::default();
        assert_eq!(cfg.controller_glyphs, 0);
        assert!(cfg.startup_preset_auto_apply);
        assert_eq!(cfg.language, "en");
        assert!(cfg.keep_weapons_on_model_change);
        assert_eq!(cfg.coop_port, 7788);
        cfg.controller_glyphs = 2;
        cfg.startup_preset_auto_apply = false;
        cfg.language = "pt-BR".to_owned();
        cfg.keep_weapons_on_model_change = false;
        cfg.coop_player_name = "Buddy".to_owned();
        cfg.coop_last_peer = "[2001:db8::1]:7788".to_owned();
        cfg.coop_port = 8899;
        let parsed = MenyooConfig::parse_ini(&cfg.format_ini());
        assert_eq!(parsed.controller_glyphs, 2);
        assert!(!parsed.startup_preset_auto_apply);
        assert_eq!(parsed.language, "pt-BR");
        assert!(!parsed.keep_weapons_on_model_change);
        assert_eq!(parsed.coop_player_name, "Buddy");
        assert_eq!(parsed.coop_last_peer, "[2001:db8::1]:7788");
        assert_eq!(parsed.coop_port, 8899);

        let dir = std::env::temp_dir().join(format!(
            "menyoo_startup_preset_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let preset = StartupPreset {
            lod_scale: 0.50,
            ped_density: 0.25,
            veh_density: 0.30,
            disable_all_traffic: true,
            disable_all_npcs: false,
            weather_locked: true,
            weather_id: 3,
            time_paused: true,
            time_hour: 18,
            time_minute: 45,
            cam_fov_deg: 85.0,
            vision_preset: 4,
            ssao_strength: 0.85,
            player_invincible: true,
            player_never_wanted: true,
            player_inf_stamina: true,
            player_inf_cores_special: true,
            player_no_ragdoll: true,
            disable_clone_key: true,
            disable_veh_tracker: true,
            wep_inf_ammo: true,
            wep_no_reload: true,
            veh_invincible: true,
            player_super_run: true,
            player_super_jump: false,
            player_scale: 1.15,
            body_height_cm: 195,
            rel_locked: true,
            temp_locked: true,
            temp_target_idx: 1,
            temp_raw_score: 42.5,
            reveal_full_map: true,
            player_no_hit_reactions: true,
            player_super_swim: true,
            player_seatbelt: true,
            body_muscle_def: 1.0,
            unlock_cash_caps: true,
            veh_auto_repair: true,
            veh_rainbow: true,
            wep_one_hit: true,
            wep_no_degradation: true,
            wep_engine_rapid_fire: true,
            wep_engine_rapid_fire_mult: 6.0,
            ..StartupPreset::default()
        };
        assert!(!StartupPreset::exists(&dir));
        preset.save(&dir).expect("save preset");
        assert!(StartupPreset::exists(&dir));
        let loaded = StartupPreset::load(&dir).expect("load preset");
        assert_eq!(loaded, preset);
        assert!(StartupPreset::clear(&dir));
        assert!(!StartupPreset::exists(&dir));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn cinematic_bars_never_persists_across_restarts() {
        let dir = std::env::temp_dir().join(format!(
            "menyoo_cfg_bars_{}",
            std::process::id()
        ));
        let _ = std::fs::create_dir_all(&dir);
        // Even if a user saved or manually wrote `cinematic_bars = true`, restart always starts clean!
        let mut cfg = MenyooConfig::default();
        cfg.cinematic_bars = true;
        cfg.save(&dir).expect("save config");
        let loaded_saved = MenyooConfig::load(&dir);
        assert!(!loaded_saved.cinematic_bars);

        std::fs::write(
            dir.join("menyooConfig.ini"),
            "[settings]\ncinematic_bars = true\n[hud]\ncinematic_bars = true\n",
        )
        .expect("write legacy ini");
        let loaded_legacy = MenyooConfig::load(&dir);
        assert!(!loaded_legacy.cinematic_bars);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn v310_animal_jump_and_freecam_mouse_look_round_trip_and_clamp() {
        let mut cfg = MenyooConfig::default();
        assert!(cfg.animal_jump);
        assert!(cfg.r3_random_voice);
        assert!(!cfg.no_hit_reactions);
        assert!(cfg.freecam_mouse_look);
        assert!((cfg.freecam_mouse_sens - 1.0).abs() < 1e-6);

        cfg.animal_jump = false;
        cfg.r3_random_voice = false;
        cfg.no_hit_reactions = true;
        cfg.freecam_mouse_look = false;
        cfg.freecam_mouse_sens = 2.3;
        let ini = cfg.format_ini();
        assert!(ini.contains("[gameplay]"));
        assert!(ini.contains("animal_jump = false"));
        assert!(ini.contains("r3_random_voice = false"));
        assert!(ini.contains("no_hit_reactions = true"));
        assert!(ini.contains("[camera]"));
        assert!(ini.contains("freecam_mouse_look = false"));
        assert!(ini.contains("freecam_mouse_sens = 2.3"));
        let parsed = MenyooConfig::parse_ini(&ini);
        assert!(!parsed.animal_jump);
        assert!(!parsed.r3_random_voice);
        assert!(parsed.no_hit_reactions);
        assert!(!parsed.freecam_mouse_look);
        assert!((parsed.freecam_mouse_sens - 2.3).abs() < 1e-5);

        let hi = MenyooConfig::parse_ini("[camera]\nfreecam_mouse_sens = 99.0\n");
        assert!((hi.freecam_mouse_sens - 3.0).abs() < 1e-6);
        let lo = MenyooConfig::parse_ini("[camera]\nfreecam_mouse_sens = 0.01\n");
        assert!((lo.freecam_mouse_sens - 0.2).abs() < 1e-6);
        let nan = MenyooConfig::parse_ini("[camera]\nfreecam_mouse_sens = NaN\n");
        assert!((nan.freecam_mouse_sens - 1.0).abs() < 1e-6);
    }

    #[test]
    fn v312_block_all_input_and_disable_cinematic_slowmo_round_trip() {
        let _guard = crate::TEST_INPUT_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut cfg = MenyooConfig::default();
        assert!(cfg.block_all_game_input_while_open);
        assert!(!cfg.disable_cinematic_slowmo);

        cfg.block_all_game_input_while_open = false;
        cfg.disable_cinematic_slowmo = true;
        let ini = cfg.format_ini();
        assert!(ini.contains("block_all_game_input_while_open = false"));
        assert!(ini.contains("disable_cinematic_slowmo = true"));
        let parsed = MenyooConfig::parse_ini(&ini);
        assert!(!parsed.block_all_game_input_while_open);
        assert!(parsed.disable_cinematic_slowmo);

        set_block_all_game_input_while_open(false);
        assert!(!block_all_game_input_while_open());
        set_block_all_game_input_while_open(true);
        assert!(block_all_game_input_while_open());

        let mut p = StartupPreset::default();
        assert!(!p.disable_cinematic_slowmo);
        p.disable_cinematic_slowmo = true;
        let p_ini = p.format_ini();
        assert!(p_ini.contains("disable_cinematic_slowmo = true"));
        let p_parsed = StartupPreset::parse_ini(&p_ini);
        assert!(p_parsed.disable_cinematic_slowmo);
    }

    #[test]
    fn v314_disable_veh_cam_autocenter_round_trip() {
        let mut cfg = MenyooConfig::default();
        assert!(!cfg.disable_veh_cam_autocenter);
        cfg.disable_veh_cam_autocenter = true;
        let ini = cfg.format_ini();
        assert!(ini.contains("[camera]"));
        assert!(ini.contains("disable_veh_cam_autocenter = true"));
        let parsed = MenyooConfig::parse_ini(&ini);
        assert!(parsed.disable_veh_cam_autocenter);

        let mut p = StartupPreset::default();
        assert!(!p.disable_veh_cam_autocenter);
        p.disable_veh_cam_autocenter = true;
        let p_ini = p.format_ini();
        assert!(p_ini.contains("disable_veh_cam_autocenter = true"));
        let p_parsed = StartupPreset::parse_ini(&p_ini);
        assert!(p_parsed.disable_veh_cam_autocenter);
    }
}
