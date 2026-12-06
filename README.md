<div align="center">

<img src="docs/hero.svg" alt="Menyoo DX12" width="100%"/>

[![Rust 2024](https://img.shields.io/badge/Rust-2024-f74c00?style=flat-square&logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![DirectX 12](https://img.shields.io/badge/DirectX_12-Universal_Proxy-00d4ff?style=flat-square&logo=windows&logoColor=white)](docs/INSTALL.md)
[![Schema v32](https://img.shields.io/badge/Schema-v32_(997_Active_RVAs)-ff2e9f?style=flat-square)](config/rvas.example.json)
[![Plugin SDK v2](https://img.shields.io/badge/Plugin_SDK-v2_(Rust_%2F_C--ABI)-10b981?style=flat-square)](crates/menyoo-plugin-sdk/src/lib.rs)
[![Discord](https://img.shields.io/badge/Discord-Join-5865F2?style=flat-square&logo=discord&logoColor=white)](https://discord.gg/P5yrCNCDFT)
[![MIT](https://img.shields.io/badge/License-MIT-7c4dff?style=flat-square)](LICENSE)

[Gallery](#gallery) · [Install](#install) · [Plugins, Scripts & Languages](#native-rust-plugin-sdk-v2-scripts--language-packs) · [Controls](#controls) · [Changelog](CHANGELOG.md) · [Known Issues](docs/KNOWN_ISSUES.md) · [Discord](https://discord.gg/P5yrCNCDFT)

</div>

---

Universal DirectX 12 mod menu overlay & trainer framework in pure Rust. Drop-in **`dxgi.dll`** works across DX12 games, multi-fork runners, and **DLSS-FG / FSR 3 Frame-Gen / Multi-Frame-Gen / Streamline / Fullscreen / ReShade / OptiScaler / Ultrawide** proxy layers (`dxgi_chain.dll` / `dxgi.dll.bak` self-forwarder-safe chaining, direct swapchain `WM_KEYDOWN` `F7` trigger, CWD-independent asset resolution, SDR, HDR10, scRGB FP16) with true `0.00 ms` closed-menu GPU passthrough, a **4-slot ring-buffered partial `D3D12_BOX` renderer** (`0.518 ms` warm Modern UI / `0.041 ms` HUD, `-88.4%` to `-99.4%` upload bandwidth), **Hardened Controller & Keyboard Isolation** *(exact SDL3 gamepad event constants, `SDL_GetJoystickHat` / `SDL_EVENT_JOYSTICK_HAT_MOTION` D-Pad phone-bleed blocking, DualSense Bluetooth padded `0x01` disambiguation, WinMM `JOYCAPS_HASPOV` guard, multi-gamepad OR-merge, menu-open edge-sync anti-phantom-scroll latch, and `Alt+Tab` focus-loss `DOWN`/`UP` pairing)*, **Motorbike Seatbelt & Windscreen Immunity (`Seatbelt & Motorbike Grip (No Fall-Off)`)**, **Unclamped Cash & Bank Editor + Money Remover** *(Set Exact, Remove `$1K/$10K/$100K/Custom`, Zero Out across `Pocket Cash` / `Wallet Cash` / `Bank / Family Savings`)*, **1-Click `Become Nearest NPC (Swap Model)`**, **Data-Driven `VIP Nightlife & Party Hub`**, **Real Engine Vehicle Classes (`23` Live `eVehicleClass` Buckets) & Weapon Categories (`6` Live `CWeaponInfoData` Buckets)**, **Reorganized `Menyoo Customs` with 160 Named Classic Paints, Curated `210`-Category Auto-Scanned Body/LSC Mods (`0` Raw Hex Slots) & Named Performance Upgrades**, **Master 1-Click `Reset Everything to Default (Vanilla)`** *(plus separate `Reset Menu Config`)*, **`Block ALL Game Input While Menu Open`** *(optional full keyboard/mouse/stick/trigger lock across Win32, RawInput, XInput, Sony HID & SDL3)*, **Bodyguards Automatically Ride in Cars With You**, **Clean Normal Animal Melee Punches**, **Live Criminal Profiles (Both Protagonists)**, **`Disable Cinematic Slow-Mo Cams`**, **Massive Stutter & Frame-Time Overhaul** *(2-tier `REGION_MRU` + 1,024-entry 64 KiB page validity cache + rolling budgeted pool scans + micro-capped loops: `243×` faster Rainbomizer at `0.006 ms` avg, `905×` faster menu-open idle telemetry, `6,592×` faster world-NPC strip, `2.89 s` physics stall eliminated, `zombie_mode` `1,834 ms -> 0.29 ms avg`, `0.00 ms` closed-menu overhead + `MENYOO_LOOP_PROFILE=1` microsecond profiler)*, **Direct In-VM Story Mission Replay Launcher** *(`144 / 145` replayable Story Missions with clean in-memory unlock & sandbox exit)*, **True World-Flooding Sea Level** *(reversible `5×5` tile-window ocean flood & byte-identical restore)*, **Live Front & Rear Vehicle License Plate Editor**, **Global Menu Search (`Ctrl + F`)**, **Full 95-Char `ToUnicodeEx` Symbol Typing & `Ctrl + V` Clipboard Paste**, **1-Click Exact NPC Outfit Swap & Clothing Part Saver**, **Natural Gym Body Proportions**, **No Hit Reactions (Unflinchable)**, **Tap R3 Random Voice**, **28 Verified Combat Stances (`141` Animations)**, **Persistent Startup Preset & Config Auto-Restore**, **Wear Any Character Appearance (Keep Protagonist Rig, Moves, Melee, Shops & Cutscenes)**, **100% Named NPC Catalog (`2,714 / 2,714` Peds, `0` False `"Player"` Labels, `148` Searchable Law/SWAT/Tactical NPCs incl. `50` Female)**, **Animal Jumping (`Spacebar / A / Cross` + `Jump Now`)**, **5-Layer Owned & Locked Vehicle Entry Unlock with Instant Spawned Car & Motorcycle Start**, **FreeCam Mouse-Look (`0.2x–3.0x` Sensitivity, `0.00 ms` Idle)**, **Pause-Map `ADD MARKER (X)` Custom Pin & `SET DESTINATION (A)` Waypoint Teleport (`0.00 m` XY error)**, **True 6-Star Max Wanted Escalation**, **TRUE Rainbomizer v2**, **`[EXPERIMENTAL]` IPv4 LAN / IPv6 P2P Free-Roam Co-Op Alpha** *(honest `CONNECTING...` + live RTT ping, 1-click Nearby LAN Host discovery, 1-click Copy Address, opt-in UDP `7788/27016` Windows Firewall helper, `0.00 ms` solo & throttled nametag rendering)*, **Native Plugin SDK v2 (`API_VERSION = 2`) & Zero-Compile `.ms` Script Runner**, **Community Language Packs (`pt-BR`, `fr-FR`, `es-ES`, `577` strings each, `0.00 ms` atomic English bypass)**, **Object Spooner 6-DOF Attachments & Stunt Maps (`menyooStuff/Maps/*.json`)**, **Live Pause Menu Map Fog of War Unlock**, **Visible Dual-Layer 3D Backpack & Duffel Carry Bags**, **Real `LocoController` Movement Style Engine (`64` Live Styles)**, **22 Fun Gun Mods + Sync 3D WorldProbe Raycast + Engine Rapid Fire + One-Hit Kill**, **Custom Teleport Bookmarks & 152-Location World Atlas**, **True `SET_TIME_SCALE` (`0.10x–2.00x`) + Cinema FreeCam Roll + Keyframe Dolly Cam + Wave Survival Arena**, **322 Native Hair Colors**, **241-Item Inventory & Consumables Spawner**, **Gender & Grooming-Filtered Wardrobe (`9,987` items / `353` outfits) with Stack Mode**, **Modern Revamp Rounded Glass UI** *(23 cleanroom SDF vector icons & 16 themes)*, Schema **v32** (`997` active external RVAs) & Schema **v6** `names.json` (`15,901` entries), **27-Slider Body Sculptor & 1,458-Item Tattoo Studio**, **Play As Animals (`261` Wildlife)**, and **Zombie Apocalypse Mode**.

## Gallery

<img src="docs/screenshots/ui_01_overview.png" width="100%"/>

<table>
  <tr>
    <td><img src="docs/screenshots/ui_02_customs_neon.png" width="100%"/></td>
    <td><img src="docs/screenshots/ui_03_armory_squad.png" width="100%"/></td>
  </tr>
</table>

<img src="docs/screenshots/ui_04_world_themes.png" width="100%"/>

## Install (3 Steps — All-In-One, No Rust Needed)

1. Download **`Menyoo-DX12-v3.1.3-Windows-x64.zip`** from **[Releases](https://github.com/joeplenty/menyoo-dx12/releases)** and unzip it.
2. Double-click **`Install-Menyoo.cmd`** and press **`1`** *(auto-detects your DirectX 12 `.exe` and `\bin\` folders in `~1 s`, clears Windows Mark-of-the-Web automatically, handles `[brackets]`/spaces safely, detects conflicting `ultrawide\dxgi.dll` files with 1-key `dxgi_chain.dll` chaining, offers an optional Co-Op UDP `7788/27016` Windows Firewall rule `[4]`, and upgrades `rvas.json` Schema v32 automatically!)*.
3. Pick the folder containing your Windows DirectX 12 **engine / game `.exe`** *(if you use a desktop GUI launcher that unpacks or runs the engine `.exe` in another folder, `Install-Menyoo.cmd` automatically detects the real DirectX 12 engine folder and offers to redirect there!)*, then launch normally and press **`F7`** (or **`RB + D-Pad Left`** on Xbox / **`R1 + D-Pad Left`** on PS5 DualSense & PS4 DualShock).

- **Everything is included** in the Release zip (`dxgi.dll`, `menyooStuff\rvas.json`, `menyooStuff\names.json`, `menyooConfig.ini`, starter language packs `menyooStuff\languages\`, demo script `menyooStuff\scripts\demo_stunt_boost.ms`, `menyooStuff\Maps\`, 32 studio preview cards, `Install-Menyoo.cmd`, and root **`Uninstall-Menyoo.cmd`**). You can also **drag-and-drop** `dxgi.dll` + `menyooStuff\` straight into your runner/game `.exe` folder manually.
- **ReShade / OptiScaler / Special K:** Any existing `dxgi.dll` backed up as `dxgi.dll.bak` (or named `dxgi_chain.dll`) is automatically chain-loaded!
- **Uninstall:** Double-click **`Uninstall-Menyoo.cmd`** right inside the unzipped Release folder (or inside your game folder) — it auto-detects installed engine folders and cleanly removes `dxgi.dll`, `menyooStuff`, and `Uninstall-Menyoo.cmd` without touching your game files or saves!
- **Desktop preview (no game):** Run `Install-Menyoo.cmd` and pick **`2`**.
- **Building from source:** Install [Rust](https://rustup.rs/) and run `Install-Menyoo.cmd`.

See **[docs/INSTALL.md](docs/INSTALL.md)** for CLI flags / Rust crate embedding and **[docs/KNOWN_ISSUES.md](docs/KNOWN_ISSUES.md)** for fixes.

## Native Rust Plugin SDK v2, Scripts & Language Packs

Extend and customize Menyoo DX12 without recompiling `dxgi.dll` — pick **Option A** (30 seconds, Notepad only) or **Option B** (full native Rust or C/C++ `.dll` plugin):

### Option A: Zero-Compile `.ms` Scripts (30 Seconds — Notepad Only!)
1. Create a plain-text file **`menyooStuff\scripts\my_script.ms`** in Notepad:
   ```text
   # My First Menyoo Script
   notify My Script | Engaging Golden Hour & God Mode!
   god_mode on
   never_wanted on
   set_time 18 30
   repeat 2
     set_time_scale 0.50
     wait 500
     set_time_scale 1.00
     wait 350
   end
   notify My Script | Done!
   ```
2. Press **`Ctrl + F7`** in-game to hot-reload, then run it from **`Main Menu → Scripts & Macros`** (`0.00 ms` idle; ships with **`demo_stunt_boost.ms`**; supports `notify`, `wait`, `teleport`, `spawn_vehicle`, `spawn_ped`, `give_item`, `equip_item`, `set_weather`, `set_time`, `set_time_scale`, `god_mode`, `never_wanted`, `rainbomizer_traffic`, `rainbomizer_peds`, and nested `repeat <N> ... end`).

### Option B: Native 64-Bit `.dll` Plugins (`menyooStuff/plugins/` — SDK v2)
- Drop any compiled 64-bit Windows **`*.dll`** into **`menyooStuff/plugins/`** (auto-loaded when `[plugins] enabled = true`; hot-reload/unload live from **`Main Menu → Plugins`**; diagnostics in **`menyooStuff/plugins.log`**; **`0.00 ms`** overhead when empty).
- **Rust (Recommended — Safe SDK v2):** Cleanroom **`crates/menyoo-plugin-sdk`** (`MENYOO_PLUGIN_API_VERSION = 2`, 100% v1 backwards-compatible) exposes 24 C-ABI callbacks including **nested child submenus (`register_child_submenu`)**, world/spawn/time/weather actions (`spawn_vehicle`, `spawn_ped`, `give_item`, `equip_wardrobe_item`, `set_weather`, `set_time`, `set_time_scale`), and **custom 2D HUD overlays (`draw_overlay_rect`, `draw_overlay_text`)**. Copy or edit **`examples/hello-plugin/src/lib.rs`** and run:
  ```powershell
  cargo build --release -p hello-plugin
  ```
  Then drop **`target\release\hello_plugin.dll`** into **`menyooStuff\plugins\`**!
- **C / C++ (Zero Dependencies — Direct C-ABI v2):** Export `menyoo_plugin_init(const MenyooPluginApi* api, MenyooPluginInfo* out_info)` (returning `0` on success; optional `menyoo_plugin_tick()` and `menyoo_plugin_shutdown()`), call `api->register_submenu(...)` + `api->add_action(...)` against the exact struct layout in `crates/menyoo-plugin-sdk/src/lib.rs`, compile with `cl /LD /O2 my_plugin.c` (MSVC) or `gcc -shared -O2 my_plugin.c -o my_plugin.dll` (MinGW x64), and drop the DLL into **`menyooStuff\plugins\`** (a complete copy-pasteable 25-line C template is also included in **`menyooStuff\plugins\README.txt`**!).

### Community Language Packs (`menyooStuff/languages/*.json`)
- Switch live in **`Settings → Menu Language`** (`0.00 ms` atomic English bypass; hot-reload with **`Ctrl + F7`**). Ships with cleanroom **Português (BR) `pt-BR.json`**, **Français `fr-FR.json`**, and **Español `es-ES.json`** (`577` strings each).

## Controls

| Action | Keyboard | Controller (Xbox / PlayStation) |
| :--- | :--- | :--- |
| Open / Close | `F7` *(customizable)* | `RB + D-Pad Left` / `R1 + D-Pad Left` |
| Navigate *(isolated from game)* | Arrows / Numpad `8 2 4 6` | `D-Pad` |
| Select / Back *(isolated from game)* | `Enter` / `Backspace` | `A` / `B` · `✕` / `◯` |
| Page Scroll | `PageUp` / `PageDown` | `LB` / `RB` · `L1` / `R1` |
| Search / Text Prompt | Type normally *(game keyboard locked; `Esc` closes prompt without pausing)* | — |
| Warp to Waypoint / Manager | `F6` / `Shift + F6` *(works with menu closed)* | — |
| Reload `rvas.json`, `names.json`, languages & scripts | `Ctrl + F7` | — |
| FreeCam / Photo Cam & Roll | `WASD` + `Space`/`Ctrl` · Roll `Q`/`E` · **Mouse-Look** *(rebindable in Settings → FreeCam Keybinds)* | Left Stick + Triggers · Roll `LB`/`RB` · `L1`/`R1` |
| First-Person Mode | **Player Options → First-Person & Camera** | Same |
| Fun Gun | `LMB` | `RT` / `R2` |

## Tests

The bundled portrait information pack includes 600 vehicle cards and 207 weapon
cards. Enable **Show Item Preview PNGs** to display them. See
[Information cards](docs/INFO_CARDS.md) for installation, name matching, local
overrides, cache reload and fallback behavior.
The Pulsebike uses a contributor-supplied gameplay screenshot. Incomplete online
model renders were withdrawn after visual review.

```powershell
cargo build --release
cargo test
```
