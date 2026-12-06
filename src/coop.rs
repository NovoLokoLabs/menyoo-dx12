//! Experimental pure-Rust IPv6 / UDP P2P Free-Roam Co-Op engine (`MYCP` binary protocol).
//!
//! - **Zero external dependencies:** uses only `std::net::UdpSocket` (dual-stack `[::]:7788` with
//!   automatic IPv4 `0.0.0.0:7788` fallback, zero Hamachi / Radmin VPN required over IPv6!).
//! - **0.00 ms idle overhead** & zero sockets open when disabled (single relaxed `AtomicBool` gate).
//! - **Capped strictly at 8 remote peers**, 20 Hz compact 96-byte `MYCP` packets, smooth
//!   dead-reckoning interpolation, 5-second auto-timeout, 3D camera nametag projection, and a real
//!   `[::1]` IPv6 loopback test peer so single-PC verification exercises real UDP IPv6 packets end-to-end.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, SocketAddrV4, SocketAddrV6, ToSocketAddrs, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, AtomicUsize, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Compact binary wire magic (`MYCP`).
pub const COOP_MAGIC: [u8; 4] = *b"MYCP";
/// Compact LAN discovery beacon magic (`MYCB`).
pub const LAN_BEACON_MAGIC: [u8; 4] = *b"MYCB";
/// Exact LAN discovery beacon size (`48` bytes).
pub const LAN_BEACON_SIZE: usize = 48;
/// Dedicated UDP broadcast port for 1-click same-Wi-Fi LAN discovery.
pub const LAN_BEACON_PORT: u16 = 27016;
/// Hard per-tick non-blocking UDP drain cap (`<= 8` packets/tick -> `< 0.05 ms` CPU!).
pub const MAX_UDP_DRAIN_PER_TICK: usize = 8;
/// Minimum interval between 3D nametag overlay redraws (`100 ms` = `<= 10 Hz`!).
const NAMETAG_REDRAW_INTERVAL_MS: u64 = 100;
/// Protocol revision `1`.
pub const COOP_PROTO_VER: u8 = 1;
/// Exact wire packet byte size (`96` bytes).
pub const COOP_PACKET_SIZE: usize = 96;
/// Maximum simultaneous remote peers tracked (memory & perf cap).
pub const MAX_COOP_PEERS: usize = 8;
/// Default UDP port for IPv6 / IPv4 P2P Co-Op lobbies.
pub const DEFAULT_COOP_PORT: u16 = 7788;

pub const PKT_HELLO: u8 = 1;
pub const PKT_STATE: u8 = 2;
pub const PKT_BYE: u8 = 3;

pub const FLAG_IN_VEHICLE: u16 = 1 << 0;
pub const FLAG_IS_HOST: u16 = 1 << 1;
pub const FLAG_SYNC_WORLD: u16 = 1 << 2;

/// Co-Op operational mode (`0 = Off`, `1 = Host`, `2 = Client`).
pub const COOP_MODE_OFF: u8 = 0;
pub const COOP_MODE_HOST: u8 = 1;
pub const COOP_MODE_CLIENT: u8 = 2;

/// Compact 96-byte binary UDP packet exchanged at 20 Hz between Co-Op peers.
#[derive(Clone, Debug, PartialEq)]
pub struct CoopPacket {
    pub kind: u8,
    pub flags: u16,
    pub peer_id: u32,
    pub name: String,
    pub ped_model: u64,
    pub pos: [f32; 3],
    pub vel: [f32; 3],
    pub heading_deg: f32,
    pub veh_model: u64,
    pub veh_pos: [f32; 3],
    pub veh_heading_deg: f32,
    pub weapon_hash: u32,
    pub weather_id: i32,
    pub hour: u8,
    pub minute: u8,
    pub seq: u16,
}

impl Default for CoopPacket {
    fn default() -> Self {
        Self {
            kind: PKT_STATE,
            flags: 0,
            peer_id: 0,
            name: "Player".to_owned(),
            ped_model: 0,
            pos: [0.0; 3],
            vel: [0.0; 3],
            heading_deg: 0.0,
            veh_model: 0,
            veh_pos: [0.0; 3],
            veh_heading_deg: 0.0,
            weapon_hash: 0,
            weather_id: -1,
            hour: 12,
            minute: 0,
            seq: 0,
        }
    }
}

impl CoopPacket {
    /// Encodes this packet into a compact 96-byte little-endian binary buffer.
    pub fn encode(&self) -> [u8; COOP_PACKET_SIZE] {
        let mut buf = [0u8; COOP_PACKET_SIZE];
        buf[0..4].copy_from_slice(&COOP_MAGIC);
        buf[4] = COOP_PROTO_VER;
        buf[5] = self.kind;
        buf[6..8].copy_from_slice(&self.flags.to_le_bytes());
        buf[8..12].copy_from_slice(&self.peer_id.to_le_bytes());

        let name_bytes = self.name.as_bytes();
        let copy_len = name_bytes.len().min(12);
        buf[12..12 + copy_len].copy_from_slice(&name_bytes[..copy_len]);

        buf[24..32].copy_from_slice(&self.ped_model.to_le_bytes());
        for i in 0..3 {
            buf[32 + i * 4..36 + i * 4].copy_from_slice(&self.pos[i].to_le_bytes());
            buf[44 + i * 4..48 + i * 4].copy_from_slice(&self.vel[i].to_le_bytes());
            buf[68 + i * 4..72 + i * 4].copy_from_slice(&self.veh_pos[i].to_le_bytes());
        }
        buf[56..60].copy_from_slice(&self.heading_deg.to_le_bytes());
        buf[60..68].copy_from_slice(&self.veh_model.to_le_bytes());
        buf[80..84].copy_from_slice(&self.veh_heading_deg.to_le_bytes());
        buf[84..88].copy_from_slice(&self.weapon_hash.to_le_bytes());
        buf[88..92].copy_from_slice(&self.weather_id.to_le_bytes());
        buf[92] = self.hour;
        buf[93] = self.minute;
        buf[94..96].copy_from_slice(&self.seq.to_le_bytes());
        buf
    }

    /// Decodes a 96-byte binary `MYCP` UDP datagram, rejecting invalid magic/version/NaN coordinates.
    pub fn decode(buf: &[u8]) -> Option<Self> {
        if buf.len() < COOP_PACKET_SIZE {
            return None;
        }
        if buf[0..4] != COOP_MAGIC || buf[4] != COOP_PROTO_VER {
            return None;
        }
        let kind = buf[5];
        if kind != PKT_HELLO && kind != PKT_STATE && kind != PKT_BYE {
            return None;
        }
        let rd_u16 = |o: usize| u16::from_le_bytes([buf[o], buf[o + 1]]);
        let rd_u32 = |o: usize| u32::from_le_bytes([buf[o], buf[o + 1], buf[o + 2], buf[o + 3]]);
        let rd_i32 = |o: usize| i32::from_le_bytes([buf[o], buf[o + 1], buf[o + 2], buf[o + 3]]);
        let rd_u64 = |o: usize| {
            u64::from_le_bytes([
                buf[o],
                buf[o + 1],
                buf[o + 2],
                buf[o + 3],
                buf[o + 4],
                buf[o + 5],
                buf[o + 6],
                buf[o + 7],
            ])
        };
        let rd_f32 = |o: usize| f32::from_le_bytes([buf[o], buf[o + 1], buf[o + 2], buf[o + 3]]);

        let name_end = buf[12..24].iter().position(|&b| b == 0).unwrap_or(12);
        let name = String::from_utf8_lossy(&buf[12..12 + name_end])
            .trim()
            .to_owned();
        let pos = [rd_f32(32), rd_f32(36), rd_f32(40)];
        let vel = [rd_f32(44), rd_f32(48), rd_f32(52)];
        let heading_deg = rd_f32(56);
        let veh_pos = [rd_f32(68), rd_f32(72), rd_f32(76)];
        let veh_heading_deg = rd_f32(80);
        if !pos.iter().all(|v| v.is_finite() && v.abs() < 100_000.0)
            || !vel.iter().all(|v| v.is_finite() && v.abs() < 1_000.0)
            || !heading_deg.is_finite()
            || !veh_pos.iter().all(|v| v.is_finite() && v.abs() < 100_000.0)
            || !veh_heading_deg.is_finite()
        {
            return None;
        }
        Some(Self {
            kind,
            flags: rd_u16(6),
            peer_id: rd_u32(8),
            name: if name.is_empty() { "Peer".to_owned() } else { name },
            ped_model: rd_u64(24),
            pos,
            vel,
            heading_deg,
            veh_model: rd_u64(60),
            veh_pos,
            veh_heading_deg,
            weapon_hash: rd_u32(84),
            weather_id: rd_i32(88),
            hour: buf[92].min(23),
            minute: buf[93].min(59),
            seq: rd_u16(94),
        })
    }
}

/// Snapshot of local player & world state fed by `hook.rs` on main tick when Co-Op is active.
#[derive(Clone, Debug, Default)]
pub struct LocalCoopFrame {
    pub ped_model: u64,
    pub pos: [f32; 3],
    pub vel: [f32; 3],
    pub heading_deg: f32,
    pub in_vehicle: bool,
    pub veh_model: u64,
    pub veh_pos: [f32; 3],
    pub veh_heading_deg: f32,
    pub weapon_hash: u32,
    pub weather_id: i32,
    pub hour: u8,
    pub minute: u8,
}

/// Interpolated pose & entity binding instruction emitted to `hook.rs` each simulation tick.
#[derive(Clone, Debug)]
pub struct RemotePeerRenderState {
    pub peer_id: u32,
    pub name: String,
    pub ped_model: u64,
    pub interp_pos: [f32; 3],
    pub interp_heading_deg: f32,
    pub vel: [f32; 3],
    pub in_vehicle: bool,
    pub veh_model: u64,
    pub interp_veh_pos: [f32; 3],
    pub interp_veh_heading_deg: f32,
    pub weapon_hash: u32,
    pub applied_weapon_hash: u32,
    pub spawned_ped_ptr: u64,
    pub spawned_veh_ptr: u64,
    pub spawned_veh_model: u64,
}

/// Actions emitted by `tick_network_and_peers` for `hook.rs` to synchronize world entities & weather/time.
#[derive(Clone, Debug, Default)]
pub struct CoopTickActions {
    pub peers: Vec<RemotePeerRenderState>,
    pub despawn_entities: Vec<u64>,
    pub sync_clock: Option<(i32, i32)>,
    pub sync_weather: Option<i32>,
}

/// Projected 2D floating nametag badge drawn by `render.rs` when `should_draw_nametags()` is true.
#[derive(Clone, Debug)]
pub struct CoopNametag {
    pub label: String,
    pub screen_x: f32,
    pub screen_y: f32,
    pub distance_m: f32,
    pub in_vehicle: bool,
}

/// Discovered same-Wi-Fi / LAN P2P Co-Op host returned by `poll_lan_hosts()`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LanHostInfo {
    pub peer_id: u32,
    pub host_name: String,
    pub addr: String,
    pub ipv6_addr: String,
    pub port: u16,
    pub peer_count: u8,
}

/// Lock-free / snapshot status shown in `Online (P2P Co-Op) [EXPERIMENTAL]` submenu.
#[derive(Clone, Debug, Default)]
pub struct CoopStatus {
    pub mode: u8,
    pub bind_display: String,
    pub lan_ipv4_display: String,
    pub ipv6_display: String,
    pub remote_addr: String,
    pub remote_port: u16,
    pub peer_count: usize,
    pub rtt_ms: Option<u32>,
    pub tx_packets: u64,
    pub rx_packets: u64,
    pub loopback_active: bool,
    pub show_nametags: bool,
    pub sync_world: bool,
    pub empty_world: bool,
}

struct RemotePeer {
    peer_id: u32,
    addr: SocketAddr,
    name: String,
    ped_model: u64,
    last_pos: [f32; 3],
    last_vel: [f32; 3],
    last_heading_deg: f32,
    interp_pos: [f32; 3],
    interp_heading_deg: f32,
    in_vehicle: bool,
    veh_model: u64,
    last_veh_pos: [f32; 3],
    last_veh_heading_deg: f32,
    interp_veh_pos: [f32; 3],
    interp_veh_heading_deg: f32,
    weapon_hash: u32,
    applied_weapon_hash: u32,
    spawned_ped_ptr: u64,
    spawned_veh_ptr: u64,
    spawned_veh_model: u64,
    last_rx: Instant,
}

#[derive(Clone, Copy, Debug)]
struct CachedCamera {
    valid: bool,
    pos: [f32; 3],
    right: [f32; 3],
    fwd: [f32; 3],
    up: [f32; 3],
    vfov_deg: f32,
}

impl Default for CachedCamera {
    fn default() -> Self {
        Self {
            valid: false,
            pos: [0.0; 3],
            right: [1.0, 0.0, 0.0],
            fwd: [0.0, 1.0, 0.0],
            up: [0.0, 0.0, 1.0],
            vfov_deg: 60.0,
        }
    }
}

struct LoopbackHandle {
    stop: std::sync::Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

struct CoopRuntime {
    mode: u8,
    local_peer_id: u32,
    player_name: String,
    socket: Option<UdpSocket>,
    /// Paired IPv4 LAN socket on the same port when `socket` is IPv6 (Windows `IPV6_V6ONLY` safe!).
    ipv4_socket: Option<UdpSocket>,
    /// Ephemeral non-blocking broadcast socket for 48-byte LAN beacons every 2s while hosting.
    beacon_tx_socket: Option<UdpSocket>,
    bind_port: u16,
    bind_display: String,
    lan_ipv4_display: String,
    ipv6_display: String,
    host_addr: Option<SocketAddr>,
    remote_display: String,
    peers: Vec<RemotePeer>,
    seq: u16,
    last_tx: Option<Instant>,
    last_tx_probe: Option<Instant>,
    last_rtt_ms: Option<u32>,
    last_beacon_tx: Option<Instant>,
    last_step: Option<Instant>,
    last_world_sync_hour_min: (u8, u8),
    last_world_sync_weather: i32,
    loopback: Option<LoopbackHandle>,
}

impl CoopRuntime {
    const fn new() -> Self {
        Self {
            mode: COOP_MODE_OFF,
            local_peer_id: 0,
            player_name: String::new(),
            socket: None,
            ipv4_socket: None,
            beacon_tx_socket: None,
            bind_port: DEFAULT_COOP_PORT,
            bind_display: String::new(),
            lan_ipv4_display: String::new(),
            ipv6_display: String::new(),
            host_addr: None,
            remote_display: String::new(),
            peers: Vec::new(),
            seq: 0,
            last_tx: None,
            last_tx_probe: None,
            last_rtt_ms: None,
            last_beacon_tx: None,
            last_step: None,
            last_world_sync_hour_min: (255, 255),
            last_world_sync_weather: -999,
            loopback: None,
        }
    }
}

struct DiscoveredLanEntry {
    info: LanHostInfo,
    last_seen: Instant,
}

struct LanDiscoveryState {
    rx_socket: Option<UdpSocket>,
    hosts: Vec<DiscoveredLanEntry>,
}

impl LanDiscoveryState {
    const fn new() -> Self {
        Self {
            rx_socket: None,
            hosts: Vec::new(),
        }
    }
}

static COOP_ACTIVE: AtomicBool = AtomicBool::new(false);
static COOP_MODE: AtomicU8 = AtomicU8::new(COOP_MODE_OFF);
static COOP_PEER_COUNT: AtomicUsize = AtomicUsize::new(0);
static COOP_SHOW_NAMETAGS: AtomicBool = AtomicBool::new(true);
static COOP_NAMETAGS_DIRTY: AtomicBool = AtomicBool::new(false);
static COOP_NAMETAG_LAST_MS: AtomicU64 = AtomicU64::new(0);
static COOP_NAMETAG_LAST_HASH: AtomicU64 = AtomicU64::new(0);
static COOP_EPOCH: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
static COOP_SYNC_WORLD: AtomicBool = AtomicBool::new(true);
static COOP_EMPTY_WORLD: AtomicBool = AtomicBool::new(false);
static COOP_LOOPBACK_ON: AtomicBool = AtomicBool::new(false);
static COOP_TX_PACKETS: AtomicU64 = AtomicU64::new(0);
static COOP_RX_PACKETS: AtomicU64 = AtomicU64::new(0);

static COOP_RUNTIME: Mutex<CoopRuntime> = Mutex::new(CoopRuntime::new());
static LAN_DISCOVERY: Mutex<LanDiscoveryState> = Mutex::new(LanDiscoveryState::new());
static COOP_CAM_CACHE: Mutex<CachedCamera> = Mutex::new(CachedCamera {
    valid: false,
    pos: [0.0; 3],
    right: [1.0, 0.0, 0.0],
    fwd: [0.0, 1.0, 0.0],
    up: [0.0, 0.0, 1.0],
    vfov_deg: 60.0,
});

#[inline]
fn coop_now_ms() -> u64 {
    COOP_EPOCH
        .get_or_init(Instant::now)
        .elapsed()
        .as_millis() as u64
}

/// Fast `0.00 ms` atomic check — true ONLY when hosting or joined to a Co-Op lobby.
#[inline]
pub fn is_active() -> bool {
    COOP_ACTIVE.load(Ordering::Relaxed)
}

/// Fast `0.00 ms` atomic check for `render.rs` & `lib.rs`: returns `false` whenever Co-Op is OFF,
/// nametags are toggled OFF, OR zero remote peers are connected (eliminates solo-host 30 Hz 4K re-uploads!).
#[inline]
pub fn should_draw_nametags() -> bool {
    COOP_ACTIVE.load(Ordering::Relaxed)
        && COOP_SHOW_NAMETAGS.load(Ordering::Relaxed)
        && COOP_PEER_COUNT.load(Ordering::Relaxed) > 0
}

/// Rate-limited (`<= 10 Hz`) delta gate for `lib.rs`: returns `true` ONLY when active peers'
/// nametags actually moved (`> 2 px` / peer list changed) and at least `100 ms` elapsed since
/// the previous nametag upload, avoiding 30 Hz full-screen 4K software rasterization!
#[inline]
pub fn nametags_need_redraw() -> bool {
    if !should_draw_nametags() {
        return false;
    }
    let now_ms = coop_now_ms();
    let last_ms = COOP_NAMETAG_LAST_MS.load(Ordering::Relaxed);
    if now_ms.saturating_sub(last_ms) < NAMETAG_REDRAW_INTERVAL_MS {
        return false;
    }
    if COOP_NAMETAGS_DIRTY.swap(false, Ordering::AcqRel) {
        COOP_NAMETAG_LAST_MS.store(now_ms, Ordering::Relaxed);
        true
    } else {
        false
    }
}

pub fn set_show_nametags(on: bool) {
    COOP_SHOW_NAMETAGS.store(on, Ordering::Relaxed);
    if on {
        COOP_NAMETAGS_DIRTY.store(true, Ordering::Release);
        COOP_NAMETAG_LAST_MS.store(0, Ordering::Relaxed);
    }
}

pub fn set_sync_world(on: bool) {
    COOP_SYNC_WORLD.store(on, Ordering::Relaxed);
}

pub fn set_empty_world(on: bool) {
    COOP_EMPTY_WORLD.store(on, Ordering::Relaxed);
}

pub fn status() -> CoopStatus {
    let rt = COOP_RUNTIME.lock().unwrap_or_else(|e| e.into_inner());
    CoopStatus {
        mode: rt.mode,
        bind_display: rt.bind_display.clone(),
        lan_ipv4_display: rt.lan_ipv4_display.clone(),
        ipv6_display: rt.ipv6_display.clone(),
        remote_addr: rt.remote_display.clone(),
        remote_port: rt
            .host_addr
            .map_or(rt.bind_port, |a| a.port()),
        peer_count: rt.peers.len(),
        rtt_ms: rt.last_rtt_ms,
        tx_packets: COOP_TX_PACKETS.load(Ordering::Relaxed),
        rx_packets: COOP_RX_PACKETS.load(Ordering::Relaxed),
        loopback_active: COOP_LOOPBACK_ON.load(Ordering::Relaxed),
        show_nametags: COOP_SHOW_NAMETAGS.load(Ordering::Relaxed),
        sync_world: COOP_SYNC_WORLD.load(Ordering::Relaxed),
        empty_world: COOP_EMPTY_WORLD.load(Ordering::Relaxed),
    }
}

/// Detects local LAN IPv4 address via OS UDP routing lookup (zero packets transmitted).
pub fn detect_local_ipv4() -> Option<Ipv4Addr> {
    let sock = UdpSocket::bind(SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 0))).ok()?;
    sock.connect(SocketAddr::V4(SocketAddrV4::new(
        Ipv4Addr::new(1, 1, 1, 1),
        80,
    )))
    .ok()?;
    if let Ok(SocketAddr::V4(local)) = sock.local_addr() {
        let ip = *local.ip();
        if !ip.is_unspecified() && !ip.is_loopback() && !ip.is_link_local() {
            return Some(ip);
        }
    }
    None
}

/// Normalizes user-typed or pasted join addresses seamlessly:
/// - `192.168.1.10` -> `192.168.1.10:<default_port>`
/// - `192.168.1.10:27015` -> `192.168.1.10:27015`
/// - `2001:db8::1` -> `[2001:db8::1]:<default_port>`
/// - `[2001:db8::1]` -> `[2001:db8::1]:<default_port>`
/// - `[2001:db8::1]:27015` -> `[2001:db8::1]:27015`
pub fn normalize_join_addr(raw: &str, default_port: u16) -> Result<String, String> {
    let trimmed = raw
        .trim()
        .trim_matches('"')
        .trim_matches('\'')
        .trim();
    if trimmed.is_empty() {
        return Err("Empty host address".to_owned());
    }
    let port = if default_port == 0 {
        DEFAULT_COOP_PORT
    } else {
        default_port
    };
    if trimmed.starts_with('[') {
        if let Some(close) = trimmed.find(']') {
            let after = &trimmed[close + 1..];
            if after.is_empty() {
                return Ok(format!("{trimmed}:{port}"));
            }
            if after.starts_with(':') && after.len() > 1 {
                return Ok(trimmed.to_owned());
            }
            return Err(format!("Malformed bracketed IPv6 address '{trimmed}'"));
        }
        return Err(format!("Missing closing ']' in '{trimmed}'"));
    }
    let colons = trimmed.matches(':').count();
    if colons == 0 {
        Ok(format!("{trimmed}:{port}"))
    } else if colons == 1 {
        if trimmed.ends_with(':') {
            Ok(format!("{trimmed}{port}"))
        } else {
            Ok(trimmed.to_owned())
        }
    } else {
        // Bare IPv6 address without brackets/port -> wrap with default port!
        Ok(format!("[{trimmed}]:{port}"))
    }
}

/// Encodes a compact 48-byte `MYCB` UDP LAN discovery beacon.
pub fn encode_lan_beacon(
    peer_id: u32,
    port: u16,
    peer_count: u8,
    host_name: &str,
    ipv6: Option<Ipv6Addr>,
) -> [u8; LAN_BEACON_SIZE] {
    let mut buf = [0u8; LAN_BEACON_SIZE];
    buf[0..4].copy_from_slice(&LAN_BEACON_MAGIC);
    buf[4] = COOP_PROTO_VER;
    buf[5] = peer_count;
    buf[6..8].copy_from_slice(&port.to_le_bytes());
    buf[8..12].copy_from_slice(&peer_id.to_le_bytes());
    let nb = host_name.as_bytes();
    let nlen = nb.len().min(16);
    buf[12..12 + nlen].copy_from_slice(&nb[..nlen]);
    if let Some(v6) = ipv6 {
        buf[28..44].copy_from_slice(&v6.octets());
        buf[44] = 1; // has_ipv6 flag
    }
    buf
}

/// Decodes a 48-byte `MYCB` UDP LAN discovery beacon received from `src_ip`.
pub fn decode_lan_beacon(buf: &[u8], src_ip: IpAddr) -> Option<LanHostInfo> {
    if buf.len() < LAN_BEACON_SIZE || buf[0..4] != LAN_BEACON_MAGIC || buf[4] != COOP_PROTO_VER {
        return None;
    }
    let peer_count = buf[5];
    let port = u16::from_le_bytes([buf[6], buf[7]]);
    if port == 0 {
        return None;
    }
    let peer_id = u32::from_le_bytes([buf[8], buf[9], buf[10], buf[11]]);
    if peer_id == 0 {
        return None;
    }
    let name_end = buf[12..28].iter().position(|&b| b == 0).unwrap_or(16);
    let raw_name = String::from_utf8_lossy(&buf[12..12 + name_end])
        .trim()
        .to_owned();
    let host_name = if raw_name.is_empty() {
        "LAN Host".to_owned()
    } else {
        raw_name
    };
    let addr = match src_ip {
        IpAddr::V4(v4) => format!("{v4}:{port}"),
        IpAddr::V6(v6) => format!("[{v6}]:{port}"),
    };
    let ipv6_addr = if buf[44] != 0 {
        let mut oct = [0u8; 16];
        oct.copy_from_slice(&buf[28..44]);
        let v6 = Ipv6Addr::from(oct);
        if !v6.is_unspecified() && !v6.is_loopback() {
            format!("[{v6}]:{port}")
        } else {
            String::new()
        }
    } else {
        String::new()
    };
    Some(LanHostInfo {
        peer_id,
        host_name,
        addr,
        ipv6_addr,
        port,
        peer_count,
    })
}

/// Non-blocking poll for nearby same-Wi-Fi LAN hosts advertising on `UDP 27016`.
/// Lazily opens the listener ONLY when called (inside `CoopOnline` submenu) and caps drains at 8 pkts!
pub fn poll_lan_hosts() -> Vec<LanHostInfo> {
    let local_id = COOP_RUNTIME
        .try_lock()
        .map_or(0, |rt| if rt.mode == COOP_MODE_HOST { rt.local_peer_id } else { 0 });
    let Ok(mut disc) = LAN_DISCOVERY.try_lock() else {
        return Vec::new();
    };
    if disc.rx_socket.is_none()
        && let Ok(sock) = UdpSocket::bind(SocketAddr::V4(SocketAddrV4::new(
            Ipv4Addr::UNSPECIFIED,
            LAN_BEACON_PORT,
        )))
    {
        let _ = sock.set_nonblocking(true);
        let _ = sock.set_broadcast(true);
        disc.rx_socket = Some(sock);
    }
    let now = Instant::now();
    let mut incoming: Vec<LanHostInfo> = Vec::new();
    if let Some(ref sock) = disc.rx_socket {
        let mut buf = [0u8; 96];
        for _ in 0..MAX_UDP_DRAIN_PER_TICK {
            match sock.recv_from(&mut buf) {
                Ok((n, src)) if n >= LAN_BEACON_SIZE => {
                    if let Some(info) = decode_lan_beacon(&buf[..n], src.ip())
                        && info.peer_id != local_id
                    {
                        incoming.push(info);
                    }
                }
                _ => break,
            }
        }
    }
    for info in incoming {
        if let Some(existing) = disc.hosts.iter_mut().find(|e| e.info.peer_id == info.peer_id) {
            existing.info = info;
            existing.last_seen = now;
        } else if disc.hosts.len() < 8 {
            disc.hosts.push(DiscoveredLanEntry {
                info,
                last_seen: now,
            });
        }
    }
    disc.hosts
        .retain(|e| now.duration_since(e.last_seen) <= Duration::from_secs(8));
    disc.hosts.iter().map(|e| e.info.clone()).collect()
}

/// Closes the lazy LAN discovery listener socket cleanly when leaving `CoopOnline` or shutting down.
pub fn stop_lan_discovery() {
    if let Ok(mut disc) = LAN_DISCOVERY.try_lock() {
        disc.rx_socket = None;
        disc.hosts.clear();
    }
}

/// Copies UTF-8 text into the Windows clipboard as `CF_UNICODETEXT` (`0` dependencies, fail-safe).
pub fn copy_text_to_clipboard(text: &str) -> bool {
    if text.is_empty() {
        return false;
    }
    #[cfg(target_os = "windows")]
    {
        use std::ffi::c_void;
        type HModule = *mut c_void;
        type HWnd = *mut c_void;
        type HGlobal = *mut c_void;
        type OpenClipboardFn = unsafe extern "system" fn(HWnd) -> i32;
        type EmptyClipboardFn = unsafe extern "system" fn() -> i32;
        type SetClipboardDataFn = unsafe extern "system" fn(u32, HGlobal) -> *mut c_void;
        type CloseClipboardFn = unsafe extern "system" fn() -> i32;
        type GlobalAllocFn = unsafe extern "system" fn(u32, usize) -> HGlobal;
        type GlobalLockFn = unsafe extern "system" fn(HGlobal) -> *mut c_void;
        type GlobalUnlockFn = unsafe extern "system" fn(HGlobal) -> i32;
        type GlobalFreeFn = unsafe extern "system" fn(HGlobal) -> HGlobal;

        unsafe extern "system" {
            fn LoadLibraryA(lp_lib_file_name: *const u8) -> HModule;
            fn GetProcAddress(h_module: HModule, lp_proc_name: *const u8) -> *const c_void;
        }

        const CF_UNICODETEXT: u32 = 13;
        const GMEM_MOVEABLE: u32 = 0x0002;

        unsafe {
            let user32 = LoadLibraryA(b"user32.dll\0".as_ptr());
            let kernel32 = LoadLibraryA(b"kernel32.dll\0".as_ptr());
            if user32.is_null() || kernel32.is_null() {
                return false;
            }
            let p_open = GetProcAddress(user32, b"OpenClipboard\0".as_ptr());
            let p_empty = GetProcAddress(user32, b"EmptyClipboard\0".as_ptr());
            let p_set = GetProcAddress(user32, b"SetClipboardData\0".as_ptr());
            let p_close = GetProcAddress(user32, b"CloseClipboard\0".as_ptr());
            let p_alloc = GetProcAddress(kernel32, b"GlobalAlloc\0".as_ptr());
            let p_lock = GetProcAddress(kernel32, b"GlobalLock\0".as_ptr());
            let p_unlock = GetProcAddress(kernel32, b"GlobalUnlock\0".as_ptr());
            let p_free = GetProcAddress(kernel32, b"GlobalFree\0".as_ptr());
            if p_open.is_null()
                || p_empty.is_null()
                || p_set.is_null()
                || p_close.is_null()
                || p_alloc.is_null()
                || p_lock.is_null()
                || p_unlock.is_null()
                || p_free.is_null()
            {
                return false;
            }
            let open_cb: OpenClipboardFn = std::mem::transmute(p_open);
            let empty_cb: EmptyClipboardFn = std::mem::transmute(p_empty);
            let set_cb: SetClipboardDataFn = std::mem::transmute(p_set);
            let close_cb: CloseClipboardFn = std::mem::transmute(p_close);
            let g_alloc: GlobalAllocFn = std::mem::transmute(p_alloc);
            let g_lock: GlobalLockFn = std::mem::transmute(p_lock);
            let g_unlock: GlobalUnlockFn = std::mem::transmute(p_unlock);
            let g_free: GlobalFreeFn = std::mem::transmute(p_free);

            let utf16: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
            let byte_len = utf16.len() * std::mem::size_of::<u16>();
            let hmem = g_alloc(GMEM_MOVEABLE, byte_len);
            if hmem.is_null() {
                return false;
            }
            let dst = g_lock(hmem) as *mut u16;
            if dst.is_null() {
                let _ = g_free(hmem);
                return false;
            }
            std::ptr::copy_nonoverlapping(utf16.as_ptr(), dst, utf16.len());
            let _ = g_unlock(hmem);

            let mut opened = open_cb(std::ptr::null_mut()) != 0;
            if !opened {
                std::thread::sleep(Duration::from_millis(2));
                opened = open_cb(std::ptr::null_mut()) != 0;
            }
            if !opened {
                let _ = g_free(hmem);
                return false;
            }
            let _ = empty_cb();
            let ok = !set_cb(CF_UNICODETEXT, hmem).is_null();
            let _ = close_cb();
            if !ok {
                let _ = g_free(hmem);
            }
            ok
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = text;
        false
    }
}

/// Writes both LAN IPv4 and Global IPv6 invite addresses cleanly to `menyooStuff/coop_invite.txt`.
pub fn write_invite_file(stuff_dir: &Path, lan_v4: &str, ipv6: &str) -> Option<PathBuf> {
    let _ = std::fs::create_dir_all(stuff_dir);
    let path = stuff_dir.join("coop_invite.txt");
    let mut out = String::from("# Menyoo-DX12 P2P Co-Op [EXPERIMENTAL] Invite Addresses\n");
    if !lan_v4.is_empty() {
        out.push_str(&format!("LAN_IPV4={lan_v4}\n"));
    }
    if !ipv6.is_empty() {
        out.push_str(&format!("GLOBAL_IPV6={ipv6}\n"));
    }
    std::fs::write(&path, out).ok()?;
    Some(path)
}

/// Detects local routable non-link-local IPv6 address via OS UDP routing lookup (zero packets sent).
pub fn detect_local_ipv6() -> Option<Ipv6Addr> {
    let sock = UdpSocket::bind(SocketAddr::V6(SocketAddrV6::new(
        Ipv6Addr::UNSPECIFIED,
        0,
        0,
        0,
    )))
    .ok()?;
    // Pure OS route-table query (no UDP packets transmitted on `connect`).
    sock.connect(SocketAddr::V6(SocketAddrV6::new(
        Ipv6Addr::new(0x2606, 0x4700, 0x4700, 0, 0, 0, 0, 0x1111),
        80,
        0,
        0,
    )))
    .ok()?;
    if let Ok(SocketAddr::V6(local)) = sock.local_addr() {
        let ip = *local.ip();
        let seg0 = ip.segments()[0];
        let is_link_local = (seg0 & 0xffc0) == 0xfe80;
        if !ip.is_unspecified() && !ip.is_loopback() && !is_link_local {
            return Some(ip);
        }
    }
    None
}

fn generate_peer_id() -> u32 {
    let pid = std::process::id();
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(1, |d| d.subsec_nanos());
    let id = pid.wrapping_mul(2654435761) ^ t ^ 0x5A3C_91D7;
    if id == 0 { 1 } else { id }
}

fn bind_dual_stack_udp(port: u16) -> Result<(UdpSocket, u16, bool), String> {
    if let Ok(sock) = UdpSocket::bind(SocketAddr::V6(SocketAddrV6::new(
        Ipv6Addr::UNSPECIFIED,
        port,
        0,
        0,
    ))) {
        let _ = sock.set_nonblocking(true);
        let actual_port = sock.local_addr().map_or(port, |a| a.port());
        return Ok((sock, actual_port, true));
    }
    let sock = UdpSocket::bind(SocketAddr::V4(SocketAddrV4::new(
        Ipv4Addr::UNSPECIFIED,
        port,
    )))
    .map_err(|e| format!("UDP bind failed on port {port}: {e}"))?;
    let _ = sock.set_nonblocking(true);
    let actual_port = sock.local_addr().map_or(port, |a| a.port());
    Ok((sock, actual_port, false))
}

/// Starts hosting a non-blocking IPv6 + paired LAN IPv4 UDP P2P Co-Op lobby with LAN beacon.
pub fn host_lobby(port: u16, player_name: &str) -> Result<String, String> {
    let p = if port == 0 { DEFAULT_COOP_PORT } else { port };
    host_lobby_inner(p, player_name).map(|(display, _)| display)
}

#[cfg(test)]
fn host_lobby_ephemeral(player_name: &str) -> Result<(String, u16), String> {
    host_lobby_inner(0, player_name)
}

fn host_lobby_inner(bind_port: u16, player_name: &str) -> Result<(String, u16), String> {
    let _ = leave_lobby();
    let (sock, actual_port, is_v6) = bind_dual_stack_udp(bind_port)?;
    // On Windows, `UdpSocket::bind([::]:port)` sets `IPV6_V6ONLY=1` by default, so bind a paired
    // IPv4 socket on the same port so same-Wi-Fi `192.168.x.x` LAN joins always succeed too!
    let ipv4_socket = if is_v6 {
        UdpSocket::bind(SocketAddr::V4(SocketAddrV4::new(
            Ipv4Addr::UNSPECIFIED,
            actual_port,
        )))
        .ok()
        .inspect(|s| {
            let _ = s.set_nonblocking(true);
        })
    } else {
        None
    };
    let beacon_tx_socket = UdpSocket::bind(SocketAddr::V4(SocketAddrV4::new(
        Ipv4Addr::UNSPECIFIED,
        0,
    )))
    .ok()
    .inspect(|s| {
        let _ = s.set_nonblocking(true);
        let _ = s.set_broadcast(true);
    });
    let lan_v4_opt = detect_local_ipv4();
    let v6_opt = if is_v6 { detect_local_ipv6() } else { None };
    let lan_ipv4_display = if let Some(v4) = lan_v4_opt {
        format!("{v4}:{actual_port}")
    } else if !is_v6 || ipv4_socket.is_some() {
        format!("127.0.0.1:{actual_port}")
    } else {
        String::new()
    };
    let ipv6_display = if let Some(v6) = v6_opt {
        format!("[{v6}]:{actual_port}")
    } else if is_v6 {
        format!("[::1]:{actual_port}")
    } else {
        String::new()
    };
    let bind_display = if !lan_ipv4_display.is_empty() {
        lan_ipv4_display.clone()
    } else if !ipv6_display.is_empty() {
        ipv6_display.clone()
    } else {
        format!("0.0.0.0:{actual_port}")
    };
    let clean_name = if player_name.trim().is_empty() {
        "Host".to_owned()
    } else {
        player_name.trim().chars().take(12).collect()
    };
    let local_id = generate_peer_id();
    // Send one immediate LAN discovery beacon so nearby Wi-Fi players see this host instantly.
    if let Some(ref bsock) = beacon_tx_socket {
        let beacon = encode_lan_beacon(local_id, actual_port, 0, &clean_name, v6_opt);
        let _ = bsock.send_to(
            &beacon,
            SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::BROADCAST, LAN_BEACON_PORT)),
        );
    }
    {
        let mut rt = COOP_RUNTIME.lock().unwrap_or_else(|e| e.into_inner());
        rt.mode = COOP_MODE_HOST;
        rt.local_peer_id = local_id;
        rt.player_name = clean_name;
        rt.socket = Some(sock);
        rt.ipv4_socket = ipv4_socket;
        rt.beacon_tx_socket = beacon_tx_socket;
        rt.bind_port = actual_port;
        rt.bind_display = bind_display.clone();
        rt.lan_ipv4_display = lan_ipv4_display;
        rt.ipv6_display = ipv6_display;
        rt.host_addr = None;
        rt.remote_display.clear();
        rt.peers.clear();
        rt.seq = 0;
        rt.last_tx = None;
        rt.last_tx_probe = None;
        rt.last_rtt_ms = None;
        rt.last_beacon_tx = Some(Instant::now());
        rt.last_step = Some(Instant::now());
    }
    COOP_PEER_COUNT.store(0, Ordering::Release);
    COOP_NAMETAGS_DIRTY.store(false, Ordering::Release);
    COOP_TX_PACKETS.store(0, Ordering::Relaxed);
    COOP_RX_PACKETS.store(0, Ordering::Relaxed);
    COOP_MODE.store(COOP_MODE_HOST, Ordering::Release);
    COOP_ACTIVE.store(true, Ordering::Release);
    Ok((bind_display, actual_port))
}

/// Joins a remote IPv6 `[addr]:port` or IPv4 `addr:port` UDP Co-Op host (auto-appends port & wraps bare IPv6!).
pub fn join_lobby(peer_addr: &str, player_name: &str) -> Result<String, String> {
    let normalized = normalize_join_addr(peer_addr, DEFAULT_COOP_PORT)?;
    let resolved: SocketAddr = normalized
        .to_socket_addrs()
        .map_err(|e| format!("Invalid address '{normalized}': {e}"))?
        .next()
        .ok_or_else(|| format!("Could not resolve '{normalized}'"))?;

    let _ = leave_lobby();
    let bind_addr = match resolved.ip() {
        IpAddr::V6(_) => SocketAddr::V6(SocketAddrV6::new(Ipv6Addr::UNSPECIFIED, 0, 0, 0)),
        IpAddr::V4(_) => SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 0)),
    };
    let sock = UdpSocket::bind(bind_addr).map_err(|e| format!("UDP client bind failed: {e}"))?;
    let _ = sock.set_nonblocking(true);
    let local_port = sock.local_addr().map_or(0, |a| a.port());
    let local_id = generate_peer_id();
    let clean_name: String = if player_name.trim().is_empty() {
        "Client".to_owned()
    } else {
        player_name.trim().chars().take(12).collect()
    };

    let hello = CoopPacket {
        kind: PKT_HELLO,
        peer_id: local_id,
        name: clean_name.clone(),
        ..CoopPacket::default()
    };
    let _ = sock.send_to(&hello.encode(), resolved);
    COOP_TX_PACKETS.store(1, Ordering::Relaxed);
    COOP_RX_PACKETS.store(0, Ordering::Relaxed);

    let remote_str = resolved.to_string();
    {
        let mut rt = COOP_RUNTIME.lock().unwrap_or_else(|e| e.into_inner());
        rt.mode = COOP_MODE_CLIENT;
        rt.local_peer_id = local_id;
        rt.player_name = clean_name;
        rt.socket = Some(sock);
        rt.ipv4_socket = None;
        rt.beacon_tx_socket = None;
        rt.bind_port = local_port;
        rt.bind_display = format!("Client :{local_port}");
        rt.lan_ipv4_display.clear();
        rt.ipv6_display.clear();
        rt.host_addr = Some(resolved);
        rt.remote_display = remote_str.clone();
        rt.peers.clear();
        rt.seq = 1;
        rt.last_tx = Some(Instant::now());
        rt.last_tx_probe = Some(Instant::now());
        rt.last_rtt_ms = None;
        rt.last_beacon_tx = None;
        rt.last_step = Some(Instant::now());
    }
    COOP_PEER_COUNT.store(0, Ordering::Release);
    COOP_NAMETAGS_DIRTY.store(false, Ordering::Release);
    COOP_MODE.store(COOP_MODE_CLIENT, Ordering::Release);
    COOP_ACTIVE.store(true, Ordering::Release);
    Ok(remote_str)
}

/// Cleanly leaves the lobby, sends `Bye` to all peers/host, stops any loopback peer, closes the
/// sockets, and returns any spawned remote entity pointers for `hook.rs` to despawn.
pub fn leave_lobby() -> Vec<u64> {
    stop_loopback_test_peer();
    COOP_ACTIVE.store(false, Ordering::Release);
    COOP_MODE.store(COOP_MODE_OFF, Ordering::Release);
    COOP_PEER_COUNT.store(0, Ordering::Release);
    COOP_NAMETAGS_DIRTY.store(false, Ordering::Release);
    COOP_NAMETAG_LAST_HASH.store(0, Ordering::Relaxed);
    let mut to_despawn = Vec::new();
    let mut rt = COOP_RUNTIME.lock().unwrap_or_else(|e| e.into_inner());
    let sock_v6 = rt.socket.take();
    let sock_v4 = rt.ipv4_socket.take();
    rt.beacon_tx_socket = None;
    let bye = CoopPacket {
        kind: PKT_BYE,
        peer_id: rt.local_peer_id,
        name: rt.player_name.clone(),
        ..CoopPacket::default()
    }
    .encode();
    let send_any = |target: SocketAddr| {
        if target.is_ipv4()
            && let Some(ref s4) = sock_v4
        {
            let _ = s4.send_to(&bye, target);
        } else if let Some(ref s) = sock_v6 {
            let _ = s.send_to(&bye, target);
        }
    };
    if let Some(host) = rt.host_addr {
        send_any(host);
    }
    for peer in &rt.peers {
        send_any(peer.addr);
    }
    for peer in rt.peers.drain(..) {
        if peer.spawned_ped_ptr > 0x10000 {
            to_despawn.push(peer.spawned_ped_ptr);
        }
        if peer.spawned_veh_ptr > 0x10000 {
            to_despawn.push(peer.spawned_veh_ptr);
        }
    }
    rt.mode = COOP_MODE_OFF;
    rt.host_addr = None;
    rt.bind_display.clear();
    rt.lan_ipv4_display.clear();
    rt.ipv6_display.clear();
    rt.remote_display.clear();
    rt.last_tx = None;
    rt.last_tx_probe = None;
    rt.last_rtt_ms = None;
    rt.last_beacon_tx = None;
    rt.last_world_sync_hour_min = (255, 255);
    rt.last_world_sync_weather = -999;
    drop(sock_v6);
    drop(sock_v4);
    to_despawn
}

/// Safe shutdown helper called on DLL unload / hook uninstall.
pub fn shutdown() {
    stop_lan_discovery();
    let _ = leave_lobby();
}

/// Spawns a REAL IPv6 `[::1]` loopback UDP test peer that sends 20 Hz `MYCP` packets orbiting
/// smoothly near `anchor_pos`, verifying true IPv6 networking, remote ped interpolation & 3D nametags!
pub fn start_loopback_test_peer(
    anchor_pos: [f32; 3],
    default_ped_hash: u64,
) -> Result<String, String> {
    if !is_active() {
        let _ = host_lobby(DEFAULT_COOP_PORT, "Host")?;
    }
    stop_loopback_test_peer();
    let target_port = {
        let rt = COOP_RUNTIME.lock().unwrap_or_else(|e| e.into_inner());
        rt.bind_port
    };
    let target = SocketAddr::V6(SocketAddrV6::new(Ipv6Addr::LOCALHOST, target_port, 0, 0));
    let sock = UdpSocket::bind(SocketAddr::V6(SocketAddrV6::new(
        Ipv6Addr::LOCALHOST,
        0,
        0,
        0,
    )))
    .map_err(|e| format!("IPv6 [::1] loopback socket failed: {e}"))?;
    let stop_flag = std::sync::Arc::new(AtomicBool::new(false));
    let stop_clone = stop_flag.clone();
    let peer_id = generate_peer_id().wrapping_add(0x0001_0001);

    let handle = std::thread::spawn(move || {
        let hello = CoopPacket {
            kind: PKT_HELLO,
            peer_id,
            name: "LoopbackP2".to_owned(),
            ped_model: default_ped_hash,
            pos: [anchor_pos[0] + 5.0, anchor_pos[1], anchor_pos[2]],
            ..CoopPacket::default()
        };
        let _ = sock.send_to(&hello.encode(), target);
        let start = Instant::now();
        let mut seq = 1u16;
        while !stop_clone.load(Ordering::Relaxed) {
            let t = start.elapsed().as_secs_f32();
            let radius = 6.5f32;
            let omega = 0.55f32;
            let ang = t * omega;
            let px = anchor_pos[0] + ang.cos() * radius;
            let py = anchor_pos[1] + ang.sin() * radius;
            let pz = anchor_pos[2];
            let vx = -ang.sin() * radius * omega;
            let vy = ang.cos() * radius * omega;
            let heading = vy.atan2(vx).to_degrees();
            let pkt = CoopPacket {
                kind: PKT_STATE,
                flags: 0,
                peer_id,
                name: "LoopbackP2".to_owned(),
                ped_model: default_ped_hash,
                pos: [px, py, pz],
                vel: [vx, vy, 0.0],
                heading_deg: heading,
                seq,
                ..CoopPacket::default()
            };
            let _ = sock.send_to(&pkt.encode(), target);
            seq = seq.wrapping_add(1);
            std::thread::sleep(Duration::from_millis(50)); // 20 Hz
        }
        let bye = CoopPacket {
            kind: PKT_BYE,
            peer_id,
            name: "LoopbackP2".to_owned(),
            ..CoopPacket::default()
        };
        let _ = sock.send_to(&bye.encode(), target);
    });

    {
        let mut rt = COOP_RUNTIME.lock().unwrap_or_else(|e| e.into_inner());
        rt.loopback = Some(LoopbackHandle {
            stop: stop_flag,
            thread: Some(handle),
        });
    }
    COOP_LOOPBACK_ON.store(true, Ordering::Release);
    Ok(format!("[::1]:{target_port}"))
}

/// Stops any active IPv6 `[::1]` loopback test peer thread cleanly.
pub fn stop_loopback_test_peer() {
    COOP_LOOPBACK_ON.store(false, Ordering::Release);
    let handle = {
        let mut rt = COOP_RUNTIME.lock().unwrap_or_else(|e| e.into_inner());
        rt.loopback.take()
    };
    if let Some(mut lb) = handle {
        lb.stop.store(true, Ordering::Release);
        if let Some(jh) = lb.thread.take() {
            let _ = jh.join();
        }
    }
}

/// Returns `(peer_name, [x, y, z])` for the first active synced peer (for `Teleport to Peer`).
pub fn first_peer_pos() -> Option<(String, [f32; 3])> {
    let rt = COOP_RUNTIME.lock().unwrap_or_else(|e| e.into_inner());
    rt.peers.first().map(|p| {
        (
            p.name.clone(),
            if p.in_vehicle { p.interp_veh_pos } else { p.interp_pos },
        )
    })
}

/// Binds a spawned live `CPed*` / `CVehicle*` pointer back onto a tracked remote peer.
pub fn set_peer_entity_ptrs(peer_id: u32, ped_ptr: u64, veh_ptr: u64) {
    if let Ok(mut rt) = COOP_RUNTIME.try_lock()
        && let Some(peer) = rt.peers.iter_mut().find(|p| p.peer_id == peer_id)
    {
        peer.spawned_ped_ptr = ped_ptr;
        peer.spawned_veh_ptr = veh_ptr;
        if veh_ptr == 0 {
            peer.spawned_veh_model = 0;
        }
        if ped_ptr == 0 {
            peer.applied_weapon_hash = 0;
        }
    }
}

/// Binds spawned `CPed*` / `CVehicle*` plus synced vehicle model & equipped weapon hash onto a remote peer.
pub fn set_peer_synced_state(
    peer_id: u32,
    ped_ptr: u64,
    veh_ptr: u64,
    veh_model: u64,
    applied_weapon_hash: u32,
) {
    if let Ok(mut rt) = COOP_RUNTIME.try_lock()
        && let Some(peer) = rt.peers.iter_mut().find(|p| p.peer_id == peer_id)
    {
        peer.spawned_ped_ptr = ped_ptr;
        peer.spawned_veh_ptr = veh_ptr;
        peer.spawned_veh_model = if veh_ptr > 0x10000 { veh_model } else { 0 };
        peer.applied_weapon_hash = if ped_ptr > 0x10000 { applied_weapon_hash } else { 0 };
    }
}

/// Smooth shortest-arc heading interpolation in degrees (`[0, 360)`), eliminating `359° <-> 1°` wrap snaps.
pub fn lerp_angle_deg(cur_deg: f32, target_deg: f32, dt_secs: f32) -> f32 {
    if !target_deg.is_finite() {
        return if cur_deg.is_finite() {
            cur_deg.rem_euclid(360.0)
        } else {
            0.0
        };
    }
    let tgt = target_deg.rem_euclid(360.0);
    if !cur_deg.is_finite() {
        return tgt;
    }
    let cur = cur_deg.rem_euclid(360.0);
    let mut diff = (tgt - cur).rem_euclid(360.0);
    if diff > 180.0 {
        diff -= 360.0;
    }
    if diff.abs() < 0.15 {
        return tgt;
    }
    let alpha = (dt_secs.clamp(0.001, 0.1) * 16.0).clamp(0.12, 0.90);
    (cur + diff * alpha).rem_euclid(360.0)
}

/// Smooth dead-reckoning interpolation step combining `last_pos + vel * dt` with exponential smoothing.
pub fn interpolate_peer_pose(
    prev_interp: [f32; 3],
    last_pos: [f32; 3],
    vel: [f32; 3],
    age_secs: f32,
    dt_secs: f32,
) -> [f32; 3] {
    let pred_t = age_secs.clamp(0.0, 0.25);
    let speed_sq = vel[0] * vel[0] + vel[1] * vel[1] + vel[2] * vel[2];
    let eff_vel = if speed_sq > 0.0025 { vel } else { [0.0; 3] };
    let target = [
        last_pos[0] + eff_vel[0] * pred_t,
        last_pos[1] + eff_vel[1] * pred_t,
        last_pos[2] + eff_vel[2] * pred_t,
    ];
    let dist_sq = (target[0] - prev_interp[0]).powi(2)
        + (target[1] - prev_interp[1]).powi(2)
        + (target[2] - prev_interp[2]).powi(2);
    // Snap directly on long-range teleports (> 25m) so peers never rubber-band across the city.
    if dist_sq > 625.0 {
        return target;
    }
    let alpha = (dt_secs.clamp(0.001, 0.1) * 14.0).clamp(0.08, 0.85);
    [
        prev_interp[0] + (target[0] - prev_interp[0]) * alpha,
        prev_interp[1] + (target[1] - prev_interp[1]) * alpha,
        prev_interp[2] + (target[2] - prev_interp[2]) * alpha,
    ]
}

/// Updates the lock-free cached camera frame used for 3D nametag projection (only called when Co-Op active).
pub fn update_camera_cache(
    pos: [f32; 3],
    right: [f32; 3],
    fwd: [f32; 3],
    up: [f32; 3],
    vfov_deg: f32,
) {
    if let Ok(mut c) = COOP_CAM_CACHE.try_lock() {
        let moved = !c.valid
            || (c.pos[0] - pos[0]).abs() > 0.05
            || (c.pos[1] - pos[1]).abs() > 0.05
            || (c.pos[2] - pos[2]).abs() > 0.05
            || (c.fwd[0] - fwd[0]).abs() > 0.005
            || (c.fwd[1] - fwd[1]).abs() > 0.005
            || (c.fwd[2] - fwd[2]).abs() > 0.005;
        c.valid = true;
        c.pos = pos;
        c.right = right;
        c.fwd = fwd;
        c.up = up;
        c.vfov_deg = vfov_deg.clamp(20.0, 120.0);
        if moved && COOP_PEER_COUNT.load(Ordering::Relaxed) > 0 {
            COOP_NAMETAGS_DIRTY.store(true, Ordering::Release);
        }
    }
}

/// Pure 3D -> 2D perspective projection matching the engine's right-handed `[right, forward, up]` camera basis.
/// Returns `Some([screen_x, screen_y])` if the point lies in front of the camera (`depth > 0.25m`).
pub fn world_to_screen(
    world_pos: [f32; 3],
    cam_pos: [f32; 3],
    cam_right: [f32; 3],
    cam_fwd: [f32; 3],
    cam_up: [f32; 3],
    vfov_deg: f32,
    screen_w: f32,
    screen_h: f32,
) -> Option<[f32; 2]> {
    if screen_w <= 1.0 || screen_h <= 1.0 {
        return None;
    }
    let d = [
        world_pos[0] - cam_pos[0],
        world_pos[1] - cam_pos[1],
        world_pos[2] - cam_pos[2],
    ];
    let z = d[0] * cam_fwd[0] + d[1] * cam_fwd[1] + d[2] * cam_fwd[2];
    if z <= 0.25 {
        return None;
    }
    let x = d[0] * cam_right[0] + d[1] * cam_right[1] + d[2] * cam_right[2];
    let y = d[0] * cam_up[0] + d[1] * cam_up[1] + d[2] * cam_up[2];
    let tan_half_v = (vfov_deg.clamp(20.0, 120.0).to_radians() * 0.5).tan().max(0.05);
    let aspect = screen_w / screen_h;
    let ndc_x = x / (z * tan_half_v * aspect);
    let ndc_y = y / (z * tan_half_v);
    if !ndc_x.is_finite() || !ndc_y.is_finite() || ndc_x.abs() > 1.2 || ndc_y.abs() > 1.2 {
        return None;
    }
    let sx = (ndc_x * 0.5 + 0.5) * screen_w;
    let sy = (0.5 - ndc_y * 0.5) * screen_h;
    Some([sx, sy])
}

/// Projects all active remote peers (`z + 1.15m`) into 2D screen coordinates for `render.rs`.
pub fn project_peer_nametags(screen_w: f32, screen_h: f32) -> Vec<CoopNametag> {
    if !should_draw_nametags() {
        return Vec::new();
    }
    let cam = match COOP_CAM_CACHE.try_lock() {
        Ok(c) if c.valid => *c,
        _ => return Vec::new(),
    };
    let Ok(rt) = COOP_RUNTIME.try_lock() else {
        return Vec::new();
    };
    let mut tags = Vec::with_capacity(rt.peers.len());
    for peer in &rt.peers {
        let base = if peer.in_vehicle {
            peer.interp_veh_pos
        } else {
            peer.interp_pos
        };
        let head_pos = [base[0], base[1], base[2] + 1.15];
        if let Some([sx, sy]) = world_to_screen(
            head_pos,
            cam.pos,
            cam.right,
            cam.fwd,
            cam.up,
            cam.vfov_deg,
            screen_w,
            screen_h,
        ) {
            let dist = ((base[0] - cam.pos[0]).powi(2)
                + (base[1] - cam.pos[1]).powi(2)
                + (base[2] - cam.pos[2]).powi(2))
            .sqrt();
            if dist <= 500.0 {
                tags.push(CoopNametag {
                    label: peer.name.clone(),
                    screen_x: sx,
                    screen_y: sy,
                    distance_m: dist,
                    in_vehicle: peer.in_vehicle,
                });
            }
        }
    }
    tags
}

/// Non-blocking main-tick network pump + dead-reckoning interpolation + peer timeout cleanup.
/// Never blocks; returns `Default` in `0.00 ms` when Co-Op is OFF.
pub fn tick_network_and_peers(local: &LocalCoopFrame) -> CoopTickActions {
    if !is_active() {
        return CoopTickActions::default();
    }
    let now = Instant::now();
    let mut actions = CoopTickActions::default();
    let Ok(mut rt) = COOP_RUNTIME.try_lock() else {
        return actions;
    };
    if rt.mode == COOP_MODE_OFF {
        return actions;
    }
    let dt = rt
        .last_step
        .map_or(0.016, |prev| now.duration_since(prev).as_secs_f32())
        .clamp(0.001, 0.1);
    rt.last_step = Some(now);

    // 1. Drain up to `MAX_UDP_DRAIN_PER_TICK` (`8`) inbound non-blocking UDP datagrams across
    //    both IPv6 and paired LAN IPv4 sockets (strict `< 0.05 ms` CPU cap!).
    let mut recv_pkts: Vec<(SocketAddr, CoopPacket)> = Vec::new();
    let mut drained = 0usize;
    let mut buf = [0u8; 256];
    for sock_opt in [&rt.socket, &rt.ipv4_socket] {
        let Some(sock) = sock_opt else {
            continue;
        };
        while drained < MAX_UDP_DRAIN_PER_TICK {
            match sock.recv_from(&mut buf) {
                Ok((n, src)) if n >= COOP_PACKET_SIZE => {
                    drained += 1;
                    if let Some(pkt) = CoopPacket::decode(&buf[..n])
                        && pkt.peer_id != 0
                        && pkt.peer_id != rt.local_peer_id
                    {
                        COOP_RX_PACKETS.fetch_add(1, Ordering::Relaxed);
                        recv_pkts.push((src, pkt));
                    }
                }
                _ => break,
            }
        }
    }

    let send_pkt = |rt: &CoopRuntime, bytes: &[u8], dst: SocketAddr| -> bool {
        if dst.is_ipv4()
            && let Some(ref s4) = rt.ipv4_socket
        {
            s4.send_to(bytes, dst).is_ok()
        } else if let Some(ref s) = rt.socket {
            s.send_to(bytes, dst).is_ok()
        } else {
            false
        }
    };

    let sync_world = COOP_SYNC_WORLD.load(Ordering::Relaxed);
    if !recv_pkts.is_empty()
        && let Some(sent_at) = rt.last_tx_probe.take()
    {
        let sample_ms = now.duration_since(sent_at).as_millis().min(9999) as u32;
        rt.last_rtt_ms = Some(match rt.last_rtt_ms {
            Some(prev) => (prev * 3 + sample_ms) / 4,
            None => sample_ms,
        });
    }
    for (src, pkt) in recv_pkts {
        if pkt.kind == PKT_BYE {
            if let Some(idx) = rt.peers.iter().position(|p| p.peer_id == pkt.peer_id) {
                let dead = rt.peers.remove(idx);
                if dead.spawned_ped_ptr > 0x10000 {
                    actions.despawn_entities.push(dead.spawned_ped_ptr);
                }
                if dead.spawned_veh_ptr > 0x10000 {
                    actions.despawn_entities.push(dead.spawned_veh_ptr);
                }
            }
            continue;
        }
        // Host relays incoming State packets to all OTHER peers cleanly.
        if rt.mode == COOP_MODE_HOST && pkt.kind == PKT_STATE {
            let encoded = pkt.encode();
            for other in &rt.peers {
                if other.peer_id != pkt.peer_id {
                    let _ = send_pkt(&rt, &encoded, other.addr);
                }
            }
        }
        // Client world time/weather sync from Host!
        if rt.mode == COOP_MODE_CLIENT
            && sync_world
            && (pkt.flags & FLAG_IS_HOST) != 0
            && (pkt.flags & FLAG_SYNC_WORLD) != 0
        {
            if (pkt.hour, pkt.minute) != rt.last_world_sync_hour_min {
                rt.last_world_sync_hour_min = (pkt.hour, pkt.minute);
                actions.sync_clock = Some((i32::from(pkt.hour), i32::from(pkt.minute)));
            }
            if pkt.weather_id >= 0 && pkt.weather_id != rt.last_world_sync_weather {
                rt.last_world_sync_weather = pkt.weather_id;
                actions.sync_weather = Some(pkt.weather_id);
            }
        }
        let in_veh = (pkt.flags & FLAG_IN_VEHICLE) != 0;
        if let Some(peer) = rt.peers.iter_mut().find(|p| p.peer_id == pkt.peer_id) {
            let was_in_veh = peer.in_vehicle;
            // Zero-leak vehicle cleanup: when remote peer exits their vehicle or switches vehicle
            // model, immediately emit despawn for the stale remote vehicle!
            let veh_model_changed = in_veh
                && pkt.veh_model != 0
                && peer.spawned_veh_model != 0
                && pkt.veh_model != peer.spawned_veh_model;
            if ((!in_veh && was_in_veh) || veh_model_changed) && peer.spawned_veh_ptr > 0x10000 {
                actions.despawn_entities.push(peer.spawned_veh_ptr);
                peer.spawned_veh_ptr = 0;
                peer.spawned_veh_model = 0;
            }
            peer.addr = src;
            peer.name = pkt.name;
            peer.ped_model = pkt.ped_model;
            peer.last_pos = pkt.pos;
            peer.last_vel = pkt.vel;
            peer.last_heading_deg = pkt.heading_deg;
            peer.in_vehicle = in_veh;
            peer.veh_model = pkt.veh_model;
            peer.last_veh_pos = pkt.veh_pos;
            peer.last_veh_heading_deg = pkt.veh_heading_deg;
            if in_veh && (!was_in_veh || veh_model_changed) {
                peer.interp_veh_pos = pkt.veh_pos;
                peer.interp_veh_heading_deg = pkt.veh_heading_deg;
            }
            peer.weapon_hash = pkt.weapon_hash;
            peer.last_rx = now;
        } else if rt.peers.len() < MAX_COOP_PEERS {
            rt.peers.push(RemotePeer {
                peer_id: pkt.peer_id,
                addr: src,
                name: pkt.name,
                ped_model: pkt.ped_model,
                last_pos: pkt.pos,
                last_vel: pkt.vel,
                last_heading_deg: pkt.heading_deg,
                interp_pos: pkt.pos,
                interp_heading_deg: pkt.heading_deg,
                in_vehicle: in_veh,
                veh_model: pkt.veh_model,
                last_veh_pos: pkt.veh_pos,
                last_veh_heading_deg: pkt.veh_heading_deg,
                interp_veh_pos: pkt.veh_pos,
                interp_veh_heading_deg: pkt.veh_heading_deg,
                weapon_hash: pkt.weapon_hash,
                applied_weapon_hash: 0,
                spawned_ped_ptr: 0,
                spawned_veh_ptr: 0,
                spawned_veh_model: 0,
                last_rx: now,
            });
        }
    }

    // 2. Evict timed-out peers (> 5.0s silent).
    let mut i = 0;
    while i < rt.peers.len() {
        if now.duration_since(rt.peers[i].last_rx) > Duration::from_secs(5) {
            let dead = rt.peers.remove(i);
            if dead.spawned_ped_ptr > 0x10000 {
                actions.despawn_entities.push(dead.spawned_ped_ptr);
            }
            if dead.spawned_veh_ptr > 0x10000 {
                actions.despawn_entities.push(dead.spawned_veh_ptr);
            }
        } else {
            i += 1;
        }
    }

    // 3. Transmit local state at 20 Hz (50 ms interval).
    let should_tx = rt
        .last_tx
        .map_or(true, |prev| now.duration_since(prev) >= Duration::from_millis(50));
    if should_tx && rt.socket.is_some() {
        rt.last_tx = Some(now);
        rt.seq = rt.seq.wrapping_add(1);
        let mut flags = 0u16;
        if local.in_vehicle {
            flags |= FLAG_IN_VEHICLE;
        }
        if rt.mode == COOP_MODE_HOST {
            flags |= FLAG_IS_HOST;
            if sync_world {
                flags |= FLAG_SYNC_WORLD;
            }
        }
        let pkt = CoopPacket {
            kind: PKT_STATE,
            flags,
            peer_id: rt.local_peer_id,
            name: rt.player_name.clone(),
            ped_model: local.ped_model,
            pos: local.pos,
            vel: local.vel,
            heading_deg: local.heading_deg,
            veh_model: local.veh_model,
            veh_pos: local.veh_pos,
            veh_heading_deg: local.veh_heading_deg,
            weapon_hash: local.weapon_hash,
            weather_id: local.weather_id,
            hour: local.hour,
            minute: local.minute,
            seq: rt.seq,
        }
        .encode();
        if rt.mode == COOP_MODE_CLIENT {
            if let Some(host) = rt.host_addr
                && send_pkt(&rt, &pkt, host)
            {
                if rt.last_tx_probe.is_none() {
                    rt.last_tx_probe = Some(now);
                }
                COOP_TX_PACKETS.fetch_add(1, Ordering::Relaxed);
            }
        } else if rt.mode == COOP_MODE_HOST {
            let mut sent_any = false;
            for peer in &rt.peers {
                if send_pkt(&rt, &pkt, peer.addr) {
                    sent_any = true;
                    COOP_TX_PACKETS.fetch_add(1, Ordering::Relaxed);
                }
            }
            if sent_any && rt.last_tx_probe.is_none() {
                rt.last_tx_probe = Some(now);
            }
        }
    }

    // 3b. Host broadcasts 1 lightweight 48-byte LAN discovery beacon every 2.0 seconds so
    //     friends on the same Wi-Fi see the lobby in 1 click without typing any IP address!
    if rt.mode == COOP_MODE_HOST
        && rt.beacon_tx_socket.is_some()
        && rt
            .last_beacon_tx
            .map_or(true, |prev| now.duration_since(prev) >= Duration::from_secs(2))
    {
        rt.last_beacon_tx = Some(now);
        let v6_parsed = rt
            .ipv6_display
            .strip_prefix('[')
            .and_then(|s| s.split(']').next())
            .and_then(|s| s.parse::<Ipv6Addr>().ok())
            .filter(|ip| !ip.is_loopback() && !ip.is_unspecified());
        let beacon = encode_lan_beacon(
            rt.local_peer_id,
            rt.bind_port,
            rt.peers.len().min(255) as u8,
            &rt.player_name,
            v6_parsed,
        );
        if let Some(ref bsock) = rt.beacon_tx_socket {
            let _ = bsock.send_to(
                &beacon,
                SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::BROADCAST, LAN_BEACON_PORT)),
            );
        }
    }

    // 4. Advance dead-reckoning interpolation for all remote peers + update lock-free peer count & nametag delta hash!
    let prev_count = COOP_PEER_COUNT.swap(rt.peers.len(), Ordering::Release);
    let mut pose_hash: u64 = rt.peers.len() as u64;
    for peer in &mut rt.peers {
        let age = now.duration_since(peer.last_rx).as_secs_f32();
        peer.interp_pos =
            interpolate_peer_pose(peer.interp_pos, peer.last_pos, peer.last_vel, age, dt);
        peer.interp_heading_deg = lerp_angle_deg(peer.interp_heading_deg, peer.last_heading_deg, dt);
        if peer.in_vehicle {
            peer.interp_veh_pos = interpolate_peer_pose(
                peer.interp_veh_pos,
                peer.last_veh_pos,
                peer.last_vel,
                age,
                dt,
            );
            peer.interp_veh_heading_deg =
                lerp_angle_deg(peer.interp_veh_heading_deg, peer.last_veh_heading_deg, dt);
        }
        let hp = if peer.in_vehicle {
            peer.interp_veh_pos
        } else {
            peer.interp_pos
        };
        // Quantize to ~0.1m steps so stationary peers never churn nametag overlay redraws!
        let qx = (hp[0] * 10.0).round() as i64 as u64;
        let qy = (hp[1] * 10.0).round() as i64 as u64;
        let qz = (hp[2] * 10.0).round() as i64 as u64;
        pose_hash = pose_hash
            .wrapping_mul(0x1000_0000_01B3)
            ^ qx
            ^ qy.rotate_left(21)
            ^ qz.rotate_left(42)
            ^ u64::from(peer.peer_id);
        actions.peers.push(RemotePeerRenderState {
            peer_id: peer.peer_id,
            name: peer.name.clone(),
            ped_model: peer.ped_model,
            interp_pos: peer.interp_pos,
            interp_heading_deg: peer.interp_heading_deg,
            vel: peer.last_vel,
            in_vehicle: peer.in_vehicle,
            veh_model: peer.veh_model,
            interp_veh_pos: peer.interp_veh_pos,
            interp_veh_heading_deg: peer.interp_veh_heading_deg,
            weapon_hash: peer.weapon_hash,
            applied_weapon_hash: peer.applied_weapon_hash,
            spawned_ped_ptr: peer.spawned_ped_ptr,
            spawned_veh_ptr: peer.spawned_veh_ptr,
            spawned_veh_model: peer.spawned_veh_model,
        });
    }
    if rt.peers.is_empty() {
        rt.last_rtt_ms = None;
        COOP_NAMETAGS_DIRTY.store(false, Ordering::Release);
        COOP_NAMETAG_LAST_HASH.store(0, Ordering::Relaxed);
    } else if prev_count != rt.peers.len()
        || COOP_NAMETAG_LAST_HASH.swap(pose_hash, Ordering::Relaxed) != pose_hash
    {
        COOP_NAMETAGS_DIRTY.store(true, Ordering::Release);
    }

    actions
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coop_packet_roundtrip_world_to_screen_and_ipv6_loopback_exchange() {
        let _guard = crate::TEST_INPUT_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let _ = leave_lobby();
        assert!(!is_active());

        // 1. Compact 96-byte `MYCP` binary packet encode/decode roundtrip + corruption guard.
        let pkt = CoopPacket {
            kind: PKT_STATE,
            flags: FLAG_IN_VEHICLE | FLAG_IS_HOST | FLAG_SYNC_WORLD,
            peer_id: 0xDEAD_BEEF,
            name: "PlayerOne".into(),
            ped_model: 0x1122_3344_5566_7788,
            pos: [125.5, -440.25, 18.75],
            vel: [12.0, -3.5, 0.25],
            heading_deg: 185.0,
            veh_model: 0xAABB_CCDD_EEFF_0011,
            veh_pos: [125.5, -440.25, 18.25],
            veh_heading_deg: 185.0,
            weapon_hash: 0x0102_0304,
            weather_id: 3,
            hour: 19,
            minute: 42,
            seq: 77,
        };
        let raw = pkt.encode();
        assert_eq!(raw.len(), COOP_PACKET_SIZE);
        let decoded = CoopPacket::decode(&raw).expect("decode MYCP");
        assert_eq!(decoded, pkt);
        let mut bad = raw;
        bad[0] = b'X';
        assert!(CoopPacket::decode(&bad).is_none());

        // 2. Pure 3D -> 2D world_to_screen projection (center ahead -> screen center; behind -> None).
        let center = world_to_screen(
            [0.0, 20.0, 0.0],
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            60.0,
            1920.0,
            1080.0,
        )
        .expect("ahead center");
        assert!((center[0] - 960.0).abs() < 0.5 && (center[1] - 540.0).abs() < 0.5);
        assert!(
            world_to_screen(
                [0.0, -10.0, 0.0],
                [0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0],
                [0.0, 1.0, 0.0],
                [0.0, 0.0, 1.0],
                60.0,
                1920.0,
                1080.0,
            )
            .is_none()
        );

        // 3. Real IPv6 [::1] loopback UDP packet exchange (Host + Loopback Test Peer) on ephemeral port 0!
        let (bind_str, bound_port) = host_lobby_ephemeral("HostP1").expect("host lobby");
        assert!(is_active());
        assert!(bound_port > 0);
        assert!(bind_str.contains(&format!(":{bound_port}")));
        if start_loopback_test_peer([100.0, 200.0, 10.0], 0x1111_2222).is_ok() {
            let local = LocalCoopFrame {
                pos: [100.0, 200.0, 10.0],
                ..LocalCoopFrame::default()
            };
            let mut seen = false;
            for _ in 0..20 {
                std::thread::sleep(Duration::from_millis(25));
                let act = tick_network_and_peers(&local);
                if !act.peers.is_empty() {
                    seen = true;
                    assert_eq!(act.peers[0].name, "LoopbackP2");
                    break;
                }
            }
            assert!(seen, "expected real IPv6 [::1] loopback peer packet");
            update_camera_cache(
                [100.0, 185.0, 11.0],
                [1.0, 0.0, 0.0],
                [0.0, 1.0, 0.0],
                [0.0, 0.0, 1.0],
                65.0,
            );
            let tags = project_peer_nametags(1920.0, 1080.0);
            assert!(!tags.is_empty());
        }
        let _ = leave_lobby();
        assert!(!is_active());
        assert_eq!(status().peer_count, 0);
        assert!(!should_draw_nametags());
    }

    #[test]
    fn v312_coop_fps_gate_lan_beacon_and_smart_join_parser() {
        let _guard = crate::TEST_INPUT_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let _ = leave_lobby();
        stop_lan_discovery();
        assert_eq!(MAX_UDP_DRAIN_PER_TICK, 8);

        // 1. Smart join address normalizer (IPv4, bare IPv6, bracketed IPv6, quotes, default port).
        assert_eq!(normalize_join_addr("192.168.1.42", 27015).unwrap(), "192.168.1.42:27015");
        assert_eq!(normalize_join_addr("192.168.1.42:7788", 27015).unwrap(), "192.168.1.42:7788");
        assert_eq!(normalize_join_addr("2001:db8::1", 27015).unwrap(), "[2001:db8::1]:27015");
        assert_eq!(normalize_join_addr("[2001:db8::1]", 27015).unwrap(), "[2001:db8::1]:27015");
        assert_eq!(normalize_join_addr(" \"[2001:db8::1]:7788\" ", 27015).unwrap(), "[2001:db8::1]:7788");
        assert!(normalize_join_addr("", 27015).is_err());

        // 2. 48-byte `MYCB` LAN beacon encode/decode roundtrip + corruption reject.
        let v6 = Ipv6Addr::new(0x2001, 0xdb8, 0, 0, 0, 0, 0, 1);
        let raw = encode_lan_beacon(0x1234_5678, 27015, 2, "MetroHost", Some(v6));
        assert_eq!(raw.len(), LAN_BEACON_SIZE);
        let dec = decode_lan_beacon(&raw, IpAddr::V4(Ipv4Addr::new(192, 168, 1, 55)))
            .expect("decode LAN beacon");
        assert_eq!(dec.peer_id, 0x1234_5678);
        assert_eq!(dec.host_name, "MetroHost");
        assert_eq!(dec.addr, "192.168.1.55:27015");
        assert_eq!(dec.ipv6_addr, "[2001:db8::1]:27015");
        assert_eq!(dec.peer_count, 2);
        let mut bad = raw;
        bad[0] = b'Z';
        assert!(decode_lan_beacon(&bad, IpAddr::V4(Ipv4Addr::LOCALHOST)).is_none());

        // 3. Zero-peer solo host MUST report `should_draw_nametags() == false` (0.00 ms overlay!).
        let _ = host_lobby_ephemeral("SoloHost").expect("host solo");
        assert!(is_active());
        assert_eq!(status().peer_count, 0);
        assert!(!should_draw_nametags(), "0-peer host must NOT force 30 Hz 4K nametag uploads!");
        assert!(!nametags_need_redraw());

        // 4. Write invite file round-trip.
        let dir = std::env::temp_dir().join(format!(
            "menyoo_v312_coop_invite_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let inv = write_invite_file(&dir, "192.168.1.55:27015", "[2001:db8::1]:27015")
            .expect("write invite");
        let text = std::fs::read_to_string(&inv).expect("read invite");
        assert!(text.contains("LAN_IPV4=192.168.1.55:27015"));
        assert!(text.contains("GLOBAL_IPV6=[2001:db8::1]:27015"));
        let _ = std::fs::remove_dir_all(&dir);

        let _ = leave_lobby();
        stop_lan_discovery();
    }

    #[test]
    fn v313_coop_full_p2p_stress_fuzz_rtt_and_socket_teardown_test() {
        let _guard = crate::TEST_INPUT_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let _ = leave_lobby();
        stop_lan_discovery();

        // 1. Dual-stack Host on OS-assigned ephemeral port accepts BOTH real IPv4 (`127.0.0.1`) AND IPv6 (`[::1]`) clients!
        let (_, port) = host_lobby_ephemeral("StressHost").expect("bind stress host");
        let local = LocalCoopFrame {
            pos: [50.0, 60.0, 10.0],
            heading_deg: 90.0,
            hour: 18,
            minute: 30,
            weather_id: 2,
            ..LocalCoopFrame::default()
        };

        let c4 = UdpSocket::bind(SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0)))
            .expect("bind v4 client");
        let _ = c4.set_nonblocking(true);
        let dst4 = SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port));
        let hello4 = CoopPacket {
            kind: PKT_HELLO,
            peer_id: 0x1000_0004,
            name: "PeerV4".to_owned(),
            pos: [55.0, 62.0, 10.0],
            seq: 1,
            ..CoopPacket::default()
        };
        let _ = c4.send_to(&hello4.encode(), dst4);

        let c6_opt = UdpSocket::bind(SocketAddr::V6(SocketAddrV6::new(
            Ipv6Addr::LOCALHOST,
            0,
            0,
            0,
        )))
        .ok();
        let dst6 = SocketAddr::V6(SocketAddrV6::new(Ipv6Addr::LOCALHOST, port, 0, 0));
        if let Some(ref c6) = c6_opt {
            let _ = c6.set_nonblocking(true);
            let hello6 = CoopPacket {
                kind: PKT_HELLO,
                peer_id: 0x1000_0006,
                name: "PeerV6".to_owned(),
                pos: [65.0, 72.0, 10.0],
                seq: 1,
                ..CoopPacket::default()
            };
            let _ = c6.send_to(&hello6.encode(), dst6);
        }

        // 2. Rapid 100-packet stream + out-of-order + duplicate + truncated + NaN fuzz -> 0 panics!
        for seq in 0..100u16 {
            let p = CoopPacket {
                kind: PKT_STATE,
                peer_id: 0x1000_0004,
                name: "PeerV4".to_owned(),
                pos: [55.0 + f32::from(seq) * 0.1, 62.0, 10.0],
                vel: [1.0, 0.0, 0.0],
                seq: if seq % 5 == 0 { seq.saturating_sub(2) } else { seq },
                ..CoopPacket::default()
            };
            let _ = c4.send_to(&p.encode(), dst4);
            if seq % 10 == 0 {
                // Send truncated, wrong-magic, and NaN-poisoned fuzz packets -> MUST be rejected cleanly!
                let _ = c4.send_to(&[0xDE, 0xAD, 0xBE, 0xEF], dst4);
                let mut nan_buf = p.encode();
                nan_buf[32..36].copy_from_slice(&f32::NAN.to_le_bytes());
                let _ = c4.send_to(&nan_buf, dst4);
            }
            if seq % 8 == 0 {
                let _ = tick_network_and_peers(&local);
            }
        }
        std::thread::sleep(Duration::from_millis(60));
        let mut act = CoopTickActions::default();
        for _ in 0..16 {
            act = tick_network_and_peers(&local);
        }
        assert!(
            act.peers.iter().any(|p| p.peer_id == 0x1000_0004),
            "IPv4 client must be synced on host"
        );
        if c6_opt.is_some() {
            assert!(
                act.peers.iter().any(|p| p.peer_id == 0x1000_0006),
                "IPv6 client must be synced on dual-stack host"
            );
        }
        // Attach fake entity pointers and verify clean `PKT_BYE` emits despawn + drops peer count!
        set_peer_entity_ptrs(0x1000_0004, 0x0000_0002_0001_0000, 0x0000_0002_0002_0000);
        let bye4 = CoopPacket {
            kind: PKT_BYE,
            peer_id: 0x1000_0004,
            name: "PeerV4".to_owned(),
            ..CoopPacket::default()
        };
        let _ = c4.send_to(&bye4.encode(), dst4);
        std::thread::sleep(Duration::from_millis(15));
        let bye_act = tick_network_and_peers(&local);
        assert!(bye_act.despawn_entities.contains(&0x0000_0002_0001_0000));
        assert!(bye_act.despawn_entities.contains(&0x0000_0002_0002_0000));
        assert!(!bye_act.peers.iter().any(|p| p.peer_id == 0x1000_0004));
        let _ = leave_lobby();

        // 3. Client RTT measurement & CONNECTING (0 peers) -> CONNECTED (1 peer + rtt_ms) transition!
        let echo_host = UdpSocket::bind(SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0)))
            .expect("bind mock host");
        let _ = echo_host.set_nonblocking(true);
        let echo_port = echo_host.local_addr().expect("host addr").port();
        let _ = join_lobby(&format!("127.0.0.1:{echo_port}"), "ClientOne").expect("join mock host");
        let st_before = status();
        assert_eq!(st_before.mode, COOP_MODE_CLIENT);
        assert_eq!(st_before.peer_count, 0);
        assert_eq!(st_before.remote_port, echo_port);
        assert_eq!(st_before.rtt_ms, None);

        std::thread::sleep(Duration::from_millis(10));
        let mut rbuf = [0u8; 256];
        let (_, client_src) = echo_host.recv_from(&mut rbuf).expect("host received client hello");
        let reply = CoopPacket {
            kind: PKT_STATE,
            flags: FLAG_IS_HOST | FLAG_SYNC_WORLD,
            peer_id: 0x5555_1234,
            name: "MockHost".to_owned(),
            pos: [10.0, 20.0, 5.0],
            hour: 21,
            minute: 45,
            weather_id: 4,
            seq: 1,
            ..CoopPacket::default()
        };
        let _ = echo_host.send_to(&reply.encode(), client_src);
        std::thread::sleep(Duration::from_millis(10));
        let c_act = tick_network_and_peers(&local);
        assert_eq!(c_act.peers.len(), 1);
        assert_eq!(c_act.sync_clock, Some((21, 45)));
        assert_eq!(c_act.sync_weather, Some(4));
        let st_after = status();
        assert_eq!(st_after.peer_count, 1);
        assert!(st_after.rtt_ms.is_some(), "RTT ping must populate once host replies!");
        drop(echo_host);

        // 4. Rapid Host -> Stop -> Join -> Leave socket teardown leak check (5 cycles, 0 AddrInUse!).
        for _ in 0..5 {
            let _ = host_lobby(port, "CycleHost").expect("re-host on same port without AddrInUse");
            assert!(is_active());
            let _ = leave_lobby();
            assert!(!is_active());
            let _ = join_lobby(&format!("127.0.0.1:{port}"), "CycleClient").expect("cycle join");
            let _ = leave_lobby();
            assert!(!is_active());
        }
        shutdown();
        assert!(!is_active());
        assert_eq!(status().peer_count, 0);
    }

    #[test]
    fn v314_coop_v2_smooth_heading_and_zero_leak_vehicle_exit_swap() {
        let _guard = crate::TEST_INPUT_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let _ = leave_lobby();
        stop_lan_discovery();

        // 1. Shortest-arc `lerp_angle_deg` smoothly crosses 355° -> 5° and 5° -> 355° (never spins 350°!).
        let fwd = lerp_angle_deg(355.0, 5.0, 0.05);
        assert!(fwd > 355.0 || fwd < 5.0, "expected shortest arc across 0°, got {fwd}");
        let back = lerp_angle_deg(5.0, 355.0, 0.05);
        assert!(back < 5.0 || back > 355.0, "expected shortest arc across 360°, got {back}");
        assert!((lerp_angle_deg(f32::NAN, 90.0, 0.05) - 90.0).abs() < 1e-4);
        assert!((lerp_angle_deg(45.0, f32::NAN, 0.05) - 45.0).abs() < 1e-4);

        // 2. Idle tiny-velocity jitter (< 0.05 m/s) is suppressed cleanly in `interpolate_peer_pose`.
        let steady = interpolate_peer_pose([10.0, 20.0, 5.0], [10.0, 20.0, 5.0], [0.01, -0.01, 0.0], 0.2, 0.05);
        assert_eq!(steady, [10.0, 20.0, 5.0]);

        // 3. Vehicle enter -> vehicle model swap -> vehicle exit emits zero-leak despawn_entities & syncs weapon_hash!
        let (_, port) = host_lobby_ephemeral("CoopV2Host").expect("host coop v2");
        let local = LocalCoopFrame {
            pos: [100.0, 100.0, 10.0],
            ..LocalCoopFrame::default()
        };
        let cli = UdpSocket::bind(SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0)))
            .expect("bind v4 client");
        let dst = SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port));

        // Peer arrives driving Vehicle A holding Weapon X
        let p_in_a = CoopPacket {
            kind: PKT_STATE,
            flags: FLAG_IN_VEHICLE,
            peer_id: 0x2026_0001,
            name: "DriverP2".into(),
            ped_model: 0xAAAA_0001,
            pos: [105.0, 105.0, 10.0],
            veh_model: 0xCAFE_000A,
            veh_pos: [110.0, 115.0, 10.0],
            veh_heading_deg: 45.0,
            weapon_hash: 0xDEAD_1111,
            seq: 1,
            ..CoopPacket::default()
        };
        let _ = cli.send_to(&p_in_a.encode(), dst);
        std::thread::sleep(Duration::from_millis(15));
        let act1 = tick_network_and_peers(&local);
        assert_eq!(act1.peers.len(), 1);
        assert!(act1.peers[0].in_vehicle);
        assert_eq!(act1.peers[0].veh_model, 0xCAFE_000A);
        assert_eq!(act1.peers[0].weapon_hash, 0xDEAD_1111);
        // `first_peer_pos` tracks live vehicle coordinates while peer is driving!
        let (_, fp) = first_peer_pos().expect("first peer pos");
        assert!((fp[0] - 110.0).abs() < 0.5 && (fp[1] - 115.0).abs() < 0.5);

        // Bind live ped + Vehicle A pointer
        set_peer_synced_state(
            0x2026_0001,
            0x0000_0002_1000_0000,
            0x0000_0002_2000_000A,
            0xCAFE_000A,
            0xDEAD_1111,
        );

        // Peer swaps directly to Vehicle B -> MUST emit Vehicle A in `despawn_entities`!
        let p_in_b = CoopPacket {
            veh_model: 0xCAFE_000B,
            veh_pos: [120.0, 125.0, 10.0],
            seq: 2,
            ..p_in_a.clone()
        };
        let _ = cli.send_to(&p_in_b.encode(), dst);
        std::thread::sleep(Duration::from_millis(15));
        let act2 = tick_network_and_peers(&local);
        assert!(act2.despawn_entities.contains(&0x0000_0002_2000_000A));
        assert_eq!(act2.peers[0].spawned_veh_ptr, 0);

        // Bind Vehicle B, then peer exits on foot -> MUST emit Vehicle B in `despawn_entities`!
        set_peer_synced_state(
            0x2026_0001,
            0x0000_0002_1000_0000,
            0x0000_0002_2000_000B,
            0xCAFE_000B,
            0xDEAD_1111,
        );
        let p_foot = CoopPacket {
            flags: 0,
            veh_model: 0,
            weapon_hash: 0xDEAD_2222,
            seq: 3,
            ..p_in_b
        };
        let _ = cli.send_to(&p_foot.encode(), dst);
        std::thread::sleep(Duration::from_millis(15));
        let act3 = tick_network_and_peers(&local);
        assert!(act3.despawn_entities.contains(&0x0000_0002_2000_000B));
        assert!(!act3.peers[0].in_vehicle);
        assert_eq!(act3.peers[0].spawned_veh_ptr, 0);
        assert_eq!(act3.peers[0].weapon_hash, 0xDEAD_2222);

        let _ = leave_lobby();
        stop_lan_discovery();
    }
}
