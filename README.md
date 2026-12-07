<div align="center">

<img src="docs/hero.svg" alt="Menyoo DX12" width="100%"/>

[![Rust 2024](https://img.shields.io/badge/Rust-2024-f74c00?style=flat-square&logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![DirectX 12](https://img.shields.io/badge/DirectX_12-Universal_Proxy-00d4ff?style=flat-square&logo=windows&logoColor=white)](docs/INSTALL.md)
[![Schema v37](https://img.shields.io/badge/Schema-v37_(1,041_Active_RVAs)-ff2e9f?style=flat-square)](config/rvas.example.json)
[![Plugin SDK v2](https://img.shields.io/badge/Plugin_SDK-v2_(Rust_%2F_C--ABI)-10b981?style=flat-square)](crates/menyoo-plugin-sdk/src/lib.rs)
[![Discord](https://img.shields.io/badge/Discord-Join-5865F2?style=flat-square&logo=discord&logoColor=white)](https://discord.gg/P5yrCNCDFT)
[![MIT](https://img.shields.io/badge/License-MIT-7c4dff?style=flat-square)](LICENSE)

[Gallery](#gallery) · [Install](#install-3-steps--all-in-one-no-rust-needed) · [Co-Op Guide](#how-to-test--play-online-p2p-co-op-experimental) · [Plugins, Scripts & Languages](#native-rust-plugin-sdk-v2-scripts--language-packs) · [Controls](#controls) · [Changelog](CHANGELOG.md) · [Known Issues](docs/KNOWN_ISSUES.md) · [Discord](https://discord.gg/P5yrCNCDFT)

</div>

---

Universal DirectX 12 mod menu overlay & trainer framework in pure Rust. Drop-in **`dxgi.dll`** works across DX12 games, multi-fork runners, and **DLSS-FG / FSR 3 Frame-Gen / Multi-Frame-Gen / Streamline / Fullscreen / ReShade / OptiScaler / Ultrawide** proxy layers (`dxgi_chain.dll` / `dxgi.dll.bak` self-forwarder-safe chaining, direct swapchain `WM_KEYDOWN` `F7` trigger, CWD-independent asset resolution, SDR, HDR10, scRGB FP16) with true `0.00 ms` closed-menu GPU passthrough & **non-blocking Idle `GpuSurface` Reclamation (`0.0 MB` VRAM ~10s after closing — even with Post-FX/Telemetry ON — instant `0 ms` reopen)** + **lazy `waveOutOpen` / 20s idle `waveOutClose` click-free audio**, a **2-slot ring-buffered partial `D3D12_BOX` renderer** (`-16.6 MB` upload VRAM, `0.518 ms` warm Modern UI / `0.041 ms` HUD, `-88.4%` to `-99.4%` upload bandwidth, `0` idle Modern UI glare redraws, balanced long-title layout & 2-line ellipsis footer across all 4 languages), **Live Reversible Sky & Atmosphere Color (`RGB`) + Wind Speed (`0–40 m/s`) & Wind Direction (`0–345°`)** *(physically-based `CTimeCycle` 8-channel day/night tint with 9 presets, custom R/G/B sliders & bit-exact vanilla restore)*, **3 New Superpowers** *(**Super Punch** non-explosive `42 m/s` ragdoll/vehicle launch, **Control-Style Telekinesis** with `RMB`/`LT` levitation, mouse-wheel / `LB`-`RB` `4–28 m` distance control & `65 m/s` `LMB`/`RT` throw, plus **Spawn Random Small Prop Above Crosshair**)*, **Animated Clickable Header Magnifying Glass Search Button** *(frosted circular SDF glass button in every submenu header with welcome shimmer, hover zoom/tilt + sliding `Ctrl+F` pill, spring click bounce & expanding ripple halo)*, **Direct-HID DualSense & DualShock 4 Phone-Bleed Isolation + `Block ALL Game Input While Menu Open` Default ON** *(Win32 `CreateFileW`/`HidD_GetAttributes`/`ReadFile`/`GetOverlappedResult` + BT IEEE CRC-32 recomputation + exact SDL3 gamepad/hat hooks + `>= 0.50` stick-drift arbitration deadzones + `1000 ms` SDL hot-plug slot recycling + multi-monitor high-DPI mouse clamping; toggle `Block ALL` OFF anytime in Settings to drive while browsing)*, **Native `No Vehicle Camera Auto-Center`** *(zero hooks, 100% vehicle-only & reversible)*, **Real Native Gym `Muscle Definition (Abs/Flex)` (`0.00–1.50`)** *(sculpts abs, back, pecs, delts & flexing biceps without inflating skeleton bones or belly fat)*, **True Center-Locked No-Clip Flight** *(360° camera orbit behind character + smooth flight-heading alignment)*, **100% Native Spendable Cash & Reversible `$2B` Cap Unlock + Money Remover** *(unlocks all 3 engine cash-cap layers reversibly to `$2B` + runs 100% native engine ADD/REMOVE transactions across `Pocket Cash`, `Wallet / ATM Account`, and `Safe / Stash Bag` so HUD, Phone Banking, and shop spending work cleanly even in Chapter 1, with automatic over-cap save unbrick & exact vanilla restore)*, **Native Seamless Player Height / Scale (`0.35x–3.00x` / `120–240 cm`)** *(native `Mat34V` entity-matrix scaling keeps body, hair/beard, clothing, weapons, shadows & vehicle seating 100% seamless with `0.000 ms` skin-hook overhead, zero movement freeze, and full preservation across teleports & No-Clip)*, **Motorbike Seatbelt & Windscreen Immunity (`Seatbelt & Motorbike Grip (No Fall-Off)`)**, **1-Click `Become Nearest NPC (Swap Model)`**, **Data-Driven `VIP Nightlife & Party Hub`**, **Real Engine Vehicle Classes (`23` Live `eVehicleClass` Buckets) & Weapon Categories (`6` Live `CWeaponInfoData` Buckets)**, **Reorganized `Menyoo Customs` with 160 Named Classic Paints, Curated `211`-Category Auto-Scanned Body/LSC Mods (incl. Slot #1 Named `Preset Composites` & `0` Raw Hex Slots) & Named Performance Upgrades**, **Master 1-Click `Reset Everything to Default (Vanilla)`** *(plus separate `Reset Menu Config`)*, **Bodyguards Automatically Ride in Cars With You**, **Clean Normal Animal Melee Punches**, **Live Criminal Profiles (Both Protagonists)**, **`Disable Cinematic Slow-Mo Cams`**, **Massive Stutter & Frame-Time Overhaul** *(2-tier `REGION_MRU` + 1,024-entry 64 KiB page validity cache + rolling budgeted pool scans + micro-capped loops: `auto_tp_wp` `44×` faster at `0.181 ms` avg, `243×` faster Rainbomizer at `0.006 ms` avg, `905×` faster menu-open idle telemetry, `6,592×` faster world-NPC strip, `0.00 ms` closed-menu overhead + `MENYOO_LOOP_PROFILE=1` microsecond profiler)*, **Direct In-VM Story Mission Replay Launcher** *(`144 / 145` replayable Story Missions with `[Free-Roam]` / `[Story Only]` badges & clean sandbox exit)*, **True World-Flooding Sea Level** *(reversible `5×5` tile-window ocean flood & byte-identical restore)*, **Live Front & Rear Vehicle License Plate Editor**, **Global Menu Search (`Ctrl + F`)**, **Full 95-Char `ToUnicodeEx` Symbol Typing & `Ctrl + V` Clipboard Paste**, **1-Click Exact NPC Outfit Swap & Clothing Part Saver**, **Natural Gym Body Proportions**, **No Hit Reactions (Unflinchable)**, **Tap R3 Random Voice**, **28 Verified Combat Stances (`141` Animations)**, **Persistent Startup Preset & Config Auto-Restore** *(delayed boot settle + save-load/ped-swap re-apply + automatic vehicle-boarding preset apply)*, **Wear Any Character Appearance (Keep Protagonist Rig, Moves, Melee, Shops & Cutscenes)**, **100% Named NPC Catalog (`2,714 / 2,714` Peds, `0` False `"Player"` Labels, `148` Searchable Law/SWAT/Tactical NPCs incl. `50` Female)**, **Animal Jumping (`Spacebar / A / Cross` + `Jump Now`)**, **5-Layer Owned & Locked Vehicle Entry Unlock with Instant Spawned Car & Motorcycle Start**, **FreeCam Mouse-Look (`0.2x–3.0x` Sensitivity, `0.00 ms` Idle)**, **Pause-Map `ADD MARKER (X)` Custom Pin & `SET DESTINATION (A)` Waypoint Teleport (`0.00 m` XY error)**, **True 6-Star Max Wanted Escalation**, **TRUE Rainbomizer v3 (`7/7` Spawn-Time Ambient Ped Detours, Instant `< 0.05 ms` Tick-0 Pool Pre-Seed, Never Kick Drivers Out of Cars, Random Sky Color, Full Random Weather & Wind, Guaranteed 1-Click Randomize Player & Outfit + Street NPC Outfits)**, **`[EXPERIMENTAL]` IPv4 LAN / IPv6 P2P Free-Roam Co-Op v2 Alpha** *(standalone remote vehicle driving + seating + weapon sync + zero-leak pool teardown + honest `CONNECTING...` + live RTT ping + 1-click Nearby LAN Host discovery + opt-in UDP `7788/27016` Windows Firewall helper)*, **Native Plugin SDK v2 (`API_VERSION = 2`) & Zero-Compile `.ms` Script Runner**, **Community Language Packs (`pt-BR`, `fr-FR`, `es-ES`, `632` strings each, `0.00 ms` atomic English bypass)**, **Object Spooner 6-DOF Attachments & Stunt Maps (`menyooStuff/Maps/*.json`)**, **Live Pause Menu Map Fog of War Unlock**, **Visible Dual-Layer 3D Backpack & Duffel Carry Bags**, **Real `LocoController` Movement Style Engine (`64` Live Styles)**, **22 Fun Gun Mods + Sync 3D WorldProbe Raycast + Engine Rapid Fire + One-Hit Kill**, **Custom Teleport Bookmarks & 152-Location World Atlas**, **True `SET_TIME_SCALE` (`0.10x–2.00x`) + Cinema FreeCam Roll + Keyframe Dolly Cam + Wave Survival Arena**, **322 Native Hair Colors**, **241-Item Inventory & Consumables Spawner**, **Gender & Grooming-Filtered Wardrobe (`9,987` items / `353` outfits) with Stack Mode**, **Modern Revamp Rounded Glass UI** *(23 cleanroom SDF vector icons & 16 themes)*, Schema **v37** (`1,041` active external RVAs, `211` curated vehicle mod categories) & Schema **v6** `names.json` (`15,969` entries, incl. `68` named vehicle mod/composite items), **27-Slider Body Sculptor & 1,458-Item Tattoo Studio**, **Play As Animals (`261` Wildlife)**, and **Zombie Apocalypse Mode**.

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

> [!IMPORTANT]
> **Where `dxgi.dll` MUST go:** Drop **`dxgi.dll`** + **`menyooStuff\`** directly next to your DirectX 12 **engine `.exe`**! If your setup has a **`\bin\`** subfolder containing the DX12 `.exe`, install into **`\bin\`** — **NOT** the outer game-data folder. Or simply double-click **`Install-Menyoo.cmd`** and press **`1`** to auto-detect **`\bin\`** and chain any existing third-party `dxgi.dll` (camera / ultrawide / ReShade / OptiScaler) safely as **`dxgi_chain.dll`** automatically!

1. Download **`Menyoo-DX12-v3.1.7-Windows-x64.zip`** from **[Releases](https://github.com/joeplenty/menyoo-dx12/releases)** and unzip it.
2. Double-click **`Install-Menyoo.cmd`** and press **`1`** *(auto-detects your DirectX 12 `.exe` and `\bin\` folders in `~1 s`, clears Windows Mark-of-the-Web automatically, handles `[brackets]`/spaces safely, preserves any existing third-party `dxgi.dll` as `dxgi_chain.dll` for auto-chaining, detects conflicting `ultrawide\dxgi.dll` files with 1-key chaining, offers an optional Co-Op UDP `7788/27016` Windows Firewall rule `[4]`, and upgrades `rvas.json` automatically!)*.
3. Pick the folder containing your Windows DirectX 12 **engine / game `.exe`** *(if you use a desktop GUI launcher that unpacks or runs the engine `.exe` in another folder, `Install-Menyoo.cmd` automatically detects the real DirectX 12 engine folder and offers to redirect there!)*, then launch normally and press **`F7`** (or **`RB + D-Pad Left`** on Xbox / **`R1 + D-Pad Left`** on PS5 DualSense & PS4 DualShock).

- **Everything is included** in the Release zip (`dxgi.dll`, `menyooStuff\rvas.json`, `menyooStuff\names.json`, `menyooConfig.ini`, starter language packs `menyooStuff\languages\`, demo script `menyooStuff\scripts\demo_stunt_boost.ms`, `menyooStuff\Maps\`, 32 studio preview cards, `Install-Menyoo.cmd`, and root **`Uninstall-Menyoo.cmd`**). You can also **drag-and-drop** `dxgi.dll` + `menyooStuff\` straight into your runner/game `.exe` folder manually.
- **Third-Party `dxgi.dll` Mods (Camera / Ultrawide / ReShade / OptiScaler / Special K):** Any existing non-Menyoo `dxgi.dll` is automatically preserved as **`dxgi_chain.dll`** (or `dxgi.dll.bak`) and chain-loaded on startup so both mods work together, then cleanly restored if you uninstall!
- **Uninstall:** Double-click **`Uninstall-Menyoo.cmd`** right inside the unzipped Release folder (or inside your game folder) — it auto-detects installed engine folders and cleanly removes `dxgi.dll`, `menyooStuff`, and `Uninstall-Menyoo.cmd` without touching your game files or saves!
- **Desktop preview (no game):** Run `Install-Menyoo.cmd` and pick **`2`**.
- **Building from source:** Install [Rust](https://rustup.rs/) and run `Install-Menyoo.cmd`.

See **[docs/INSTALL.md](docs/INSTALL.md)** for CLI flags / Rust crate embedding and **[docs/KNOWN_ISSUES.md](docs/KNOWN_ISSUES.md)** for fixes.

## How to Test & Play Online (P2P Co-Op) `[EXPERIMENTAL]`

Open **`Main Menu → Online (P2P Co-Op)`** (`0.00 ms` solo / idle overhead; supports remote peer character, vehicle & weapon sync + floating 3D nametags):

1. **Solo 1-PC Test (Instant Local Verification):**
   - Select **`Loopback Test Peer ([::1] IPv6)`** to verify live remote peer spawning, movement interpolation, and 3D nametags locally on one machine.
2. **Same-Wi-Fi / LAN Test (2 PCs on the Same Network):**
   - **Host:** Select **`Host Lobby (UDP :7788)`** *(if Windows Firewall blocks incoming UDP, run **`Install-Menyoo.cmd`** and pick **`[4]`** to allow UDP `7788 & 27016` cleanly)*.
   - **Client:** Wait ~2 seconds for the LAN beacon and click the auto-discovered **`Nearby LAN Host`** row — 1 click to connect!
3. **Online With Friends (Cross-ISP / Any GPU Vendor):**
   - **Host:** Select **`Host Lobby (UDP :7788)`** then **`Copy My Address`** (copies your address to clipboard & `menyooStuff\coop_invite.txt`).
   - **Direct IPv6:** Works straight out of the box when both ISPs support IPv6 and UDP `:7788` is allowed.
   - **IPv4 / Behind NAT / Router Blocking UDP:** Connect both PCs on a free virtual LAN mesh such as **Tailscale**, **ZeroTier**, or **Radmin VPN**, then have the client select **`Remote Host` → `Ctrl + V`** to paste the host's virtual IPv4 address (e.g. `100.x.y.z:7788`) and click **`Join Lobby`**!
   - *(Client status shows **`CONNECTING...`** until the host replies over UDP, then switches to **`CONNECTED | 1 PEER (X ms)`** with live ping.)*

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
- Switch live in **`Settings → Menu Language`** (`0.00 ms` atomic English bypass; hot-reload with **`Ctrl + F7`**). Ships with cleanroom **Português (BR) `pt-BR.json`**, **Français `fr-FR.json`**, and **Español `es-ES.json`** (`632` strings each).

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
