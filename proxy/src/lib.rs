//! Universal DirectX 12 `dxgi.dll` drop-in proxy for `menyoo-dx12`.
//!
//! Drop `dxgi.dll` + `menyooStuff/` next to any DirectX 12 Windows `.exe`:
//! - Transparently forwards all 19 `System32\dxgi.dll` exports with zero ABI loss.
//! - Intercepts DX12 swapchain creation via COM vtable hooking (`CreateSwapChain`,
//!   `CreateSwapChainForHwnd`, `CreateSwapChainForCoreWindow`, and
//!   `CreateSwapChainForComposition`) to capture the live `ID3D12CommandQueue` & `ID3D12Device`.
//! - Leaves D3D11/D3D10/non-direct callers 100% untouched.
//! - Composites Vision Hax Post-FX and the Menyoo DX12 overlay directly inside `Present` /
//!   `Present1` across SDR, sRGB, typeless, HDR10 (`R10G10B10A2`), and scRGB (`FP16`) swapchains
//!   with ~0.00 ms GPU overhead whenever the menu & HUD are hidden.
//! - Handles `ResizeBuffers` & `ResizeBuffers1`, skips `DXGI_PRESENT_TEST`, enforces the
//!   universal Frame Rate Cap, reports real VRAM/RAM telemetry, subclasses `HWND` for wheel +
//!   open-menu key blocking, and enables Live Memory Scanning + optional `rvas.json` hooks.

#![cfg(all(windows, target_arch = "x86_64"))]

use std::cell::{Cell, UnsafeCell};
use std::collections::HashMap;
use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, Once, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::HANDLE;
use windows::Win32::Graphics::Direct3D12::{
    D3D12_COMMAND_LIST_TYPE_DIRECT, D3D12_FENCE_FLAG_NONE, D3D12_RESOURCE_BARRIER,
    D3D12_RESOURCE_BARRIER_0, D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
    D3D12_RESOURCE_BARRIER_FLAG_NONE, D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
    D3D12_RESOURCE_STATE_PRESENT, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATES,
    D3D12_RESOURCE_TRANSITION_BARRIER, ID3D12CommandAllocator, ID3D12CommandList,
    ID3D12CommandQueue, ID3D12Device, ID3D12Fence, ID3D12GraphicsCommandList, ID3D12Resource,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT;
use windows::Win32::Graphics::Dxgi::{
    DXGI_MEMORY_SEGMENT_GROUP_LOCAL, DXGI_PRESENT_PARAMETERS, DXGI_QUERY_VIDEO_MEMORY_INFO,
    DXGI_SWAP_CHAIN_DESC, DXGI_SWAP_CHAIN_DESC1, IDXGIAdapter3, IDXGIFactory2, IDXGIFactory4,
    IDXGISwapChain1, IDXGISwapChain3,
};
use windows::core::{GUID, HRESULT, IUnknown, Interface};
use windows_sys::Win32::Foundation::{
    CloseHandle, FreeLibrary, GetLastError, HWND, LPARAM, LRESULT, SetLastError, WPARAM,
};
use windows_sys::Win32::System::LibraryLoader::{
    DisableThreadLibraryCalls, GetModuleFileNameW, GetModuleHandleA, GetModuleHandleW,
    GetProcAddress, LoadLibraryW,
};
use windows_sys::Win32::System::Memory::{PAGE_READWRITE, VirtualProtect};
use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;
use windows_sys::Win32::System::Threading::{
    CreateEventW, GetCurrentProcess, WaitForSingleObject,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallWindowProcW, GWLP_WNDPROC, SetWindowLongPtrW, WM_CHAR, WM_KEYDOWN, WM_KEYUP,
    WM_MOUSEWHEEL, WM_SYSCHAR, WM_SYSKEYDOWN, WM_SYSKEYUP,
};

const NUM_ALLOCS: usize = 4;

static DLL_HMODULE: AtomicUsize = AtomicUsize::new(0);
static DLL_DIR: OnceLock<PathBuf> = OnceLock::new();
static REAL_DXGI: AtomicUsize = AtomicUsize::new(0);
static INIT_EXPORTS_ONCE: Once = Once::new();
static PROXY_BOOTED: Once = Once::new();
static BASE_SCAN_STARTED: AtomicBool = AtomicBool::new(false);

// Cached real System32\dxgi.dll export addresses for our 3 hooked + 16 pass-through entry points.
static FN_CREATE_FACTORY: AtomicUsize = AtomicUsize::new(0);
static FN_CREATE_FACTORY1: AtomicUsize = AtomicUsize::new(0);
static FN_CREATE_FACTORY2: AtomicUsize = AtomicUsize::new(0);

static mut PASSTHRU_APPLY_COMPAT: usize = 0;
static mut PASSTHRU_COMPAT_STRING: usize = 0;
static mut PASSTHRU_COMPAT_VALUE: usize = 0;
static mut PASSTHRU_D3D10_CREATE_DEV: usize = 0;
static mut PASSTHRU_D3D10_CREATE_LAYERED: usize = 0;
static mut PASSTHRU_D3D10_GET_LAYERED_SZ: usize = 0;
static mut PASSTHRU_D3D10_REG_LAYERS: usize = 0;
static mut PASSTHRU_DECLARE_REMOVAL: usize = 0;
static mut PASSTHRU_DUMP_JOURNAL: usize = 0;
static mut PASSTHRU_GET_DEBUG_IF1: usize = 0;
static mut PASSTHRU_REPORT_ADAPTER: usize = 0;
static mut PASSTHRU_PIX_BEGIN: usize = 0;
static mut PASSTHRU_PIX_END: usize = 0;
static mut PASSTHRU_PIX_STATE: usize = 0;
static mut PASSTHRU_SET_APPCOMPAT: usize = 0;
static mut PASSTHRU_UPDATE_HMD: usize = 0;

static CHAINED_BACKEND: OnceLock<String> = OnceLock::new();

/// Computes `[base, base + size_of_image)` for a mapped PE module (or `0` on invalid header).
fn module_image_size(base: usize) -> usize {
    if base < 0x10000 {
        return 0;
    }
    unsafe {
        let p = base as *const u8;
        if *(p as *const u16) != 0x5A4D {
            return 0;
        }
        let e_lfanew = *(p.add(0x3C) as *const u32) as usize;
        if !(0x40..0x4000).contains(&e_lfanew) {
            return 0;
        }
        let nt = p.add(e_lfanew);
        if *(nt as *const u32) != 0x0000_4550 {
            return 0;
        }
        *(nt.add(0x50) as *const u32) as usize
    }
}

/// Selects a chained DXGI export address (`cand_addr`) while guarding against bare PE export
/// forwarders (e.g. `dxgi.CreateDXGIFactory1` inside `dxgi_chain.dll`) that Windows resolves
/// back into our own `dxgi.dll` image (`[self_base, self_base + self_size)`), which would
/// otherwise cause infinite recursion! Always falls back cleanly to `System32\dxgi.dll` (`sys_addr`).
#[inline]
fn resolve_chained_export_addr(
    cand_addr: usize,
    sys_addr: usize,
    self_base: usize,
    self_size: usize,
) -> usize {
    let points_to_self = self_base != 0
        && self_size != 0
        && cand_addr >= self_base
        && cand_addr < self_base.saturating_add(self_size);
    if cand_addr != 0 && !points_to_self {
        cand_addr
    } else {
        sys_addr
    }
}

/// Exported sentinel so newer versions never accidentally chain-load an older backup copy
/// of Menyoo's own `dxgi.dll` (`dxgi.dll.bak`).
#[unsafe(no_mangle)]
pub extern "system" fn MenyooDX12ProxyMarker() -> u32 {
    0x4D4E_5930
}

extern "system" fn init_real_dxgi_exports() {
    INIT_EXPORTS_ONCE.call_once(|| {
        // Resolve the folder containing this proxy DLL strictly from our own HMODULE
        // (100% CWD-independent even if a launcher runs `Set-Location` to a parent folder!).
        let mut hmod = DLL_HMODULE.load(Ordering::Relaxed);
        if hmod == 0 {
            // Fallback in case a pass-through export was reached before `DllMain` stored HMODULE.
            let mut mbi = windows_sys::Win32::System::Memory::MEMORY_BASIC_INFORMATION::default();
            let got = unsafe {
                windows_sys::Win32::System::Memory::VirtualQuery(
                    init_real_dxgi_exports as *const () as *const c_void,
                    &mut mbi,
                    std::mem::size_of::<windows_sys::Win32::System::Memory::MEMORY_BASIC_INFORMATION>(),
                )
            };
            if got != 0 && !mbi.AllocationBase.is_null() {
                hmod = mbi.AllocationBase as usize;
                DLL_HMODULE.store(hmod, Ordering::Relaxed);
            }
        }
        let self_size = module_image_size(hmod);
        if hmod != 0 {
            let mut buf = [0u16; 1024];
            let len = unsafe {
                GetModuleFileNameW(hmod as *mut c_void, buf.as_mut_ptr(), buf.len() as u32) as usize
            };
            if len > 0 && len < buf.len() {
                let path = PathBuf::from(String::from_utf16_lossy(&buf[..len]));
                if let Some(parent) = path.parent() {
                    let _ = DLL_DIR.set(parent.to_path_buf());
                }
            }
        }

        // Load genuine `%SystemRoot%\System32\dxgi.dll` as our guaranteed fallback for all 19 exports.
        let mut sys = [0u16; 512];
        let n = unsafe { GetSystemDirectoryW(sys.as_mut_ptr(), sys.len() as u32) as usize };
        if n == 0 || n >= sys.len() - 12 {
            return;
        }
        let mut sys_wide: Vec<u16> = sys[..n].to_vec();
        for ch in "\\dxgi.dll\0".encode_utf16() {
            sys_wide.push(ch);
        }
        let sys_h = unsafe { LoadLibraryW(sys_wide.as_ptr()) };
        if sys_h.is_null() {
            return;
        }

        // Optional ReShade / Ultrawide / OptiScaler / Special K chain-loading:
        // if `dxgi_chain.dll` or `dxgi.dll.bak` exists next to our proxy DLL, chain into it first
        // while falling back to `System32\dxgi.dll` for any unexported or self-forwarding exports!
        let mut primary_h = sys_h;
        if let Some(dir) = DLL_DIR.get() {
            for cand_name in ["dxgi_chain.dll", "dxgi.dll.bak"] {
                let cand = dir.join(cand_name);
                if cand.is_file() {
                    let wide: Vec<u16> = cand
                        .as_os_str()
                        .to_string_lossy()
                        .encode_utf16()
                        .chain(std::iter::once(0))
                        .collect();
                    let ch = unsafe { LoadLibraryW(wide.as_ptr()) };
                    if !ch.is_null() && (ch as usize) != hmod {
                        // Never chain-load another copy of Menyoo's own proxy DLL!
                        if unsafe { GetProcAddress(ch, b"MenyooDX12ProxyMarker\0".as_ptr()).is_some() } {
                            unsafe {
                                let _ = FreeLibrary(ch);
                            }
                            continue;
                        }
                        let has_factory = unsafe {
                            GetProcAddress(ch, b"CreateDXGIFactory1\0".as_ptr()).is_some()
                                || GetProcAddress(ch, b"CreateDXGIFactory2\0".as_ptr()).is_some()
                                || GetProcAddress(ch, b"CreateDXGIFactory\0".as_ptr()).is_some()
                        };
                        // Explicit `dxgi_chain.dll` stays loaded even for pure `DllMain` patchers
                        // (e.g. ultrawide hooks) whose DXGI exports forward straight to System32!
                        if has_factory || cand_name == "dxgi_chain.dll" {
                            primary_h = ch;
                            let _ = CHAINED_BACKEND.set(cand_name.to_owned());
                            break;
                        }
                        unsafe {
                            let _ = FreeLibrary(ch);
                        }
                    }
                }
            }
        }
        REAL_DXGI.store(primary_h as usize, Ordering::Release);

        let resolve = |name: &[u8]| -> usize {
            let sys_addr = unsafe { GetProcAddress(sys_h, name.as_ptr()).map_or(0, |f| f as usize) };
            let cand_addr = if primary_h == sys_h {
                0
            } else {
                unsafe { GetProcAddress(primary_h, name.as_ptr()).map_or(0, |f| f as usize) }
            };
            resolve_chained_export_addr(cand_addr, sys_addr, hmod, self_size)
        };
        FN_CREATE_FACTORY.store(resolve(b"CreateDXGIFactory\0"), Ordering::Release);
        FN_CREATE_FACTORY1.store(resolve(b"CreateDXGIFactory1\0"), Ordering::Release);
        FN_CREATE_FACTORY2.store(resolve(b"CreateDXGIFactory2\0"), Ordering::Release);

        unsafe {
            PASSTHRU_APPLY_COMPAT = resolve(b"ApplyCompatResolutionQuirking\0");
            PASSTHRU_COMPAT_STRING = resolve(b"CompatString\0");
            PASSTHRU_COMPAT_VALUE = resolve(b"CompatValue\0");
            PASSTHRU_D3D10_CREATE_DEV = resolve(b"DXGID3D10CreateDevice\0");
            PASSTHRU_D3D10_CREATE_LAYERED = resolve(b"DXGID3D10CreateLayeredDevice\0");
            PASSTHRU_D3D10_GET_LAYERED_SZ = resolve(b"DXGID3D10GetLayeredDeviceSize\0");
            PASSTHRU_D3D10_REG_LAYERS = resolve(b"DXGID3D10RegisterLayers\0");
            PASSTHRU_DECLARE_REMOVAL = resolve(b"DXGIDeclareAdapterRemovalSupport\0");
            PASSTHRU_DUMP_JOURNAL = resolve(b"DXGIDumpJournal\0");
            PASSTHRU_GET_DEBUG_IF1 = resolve(b"DXGIGetDebugInterface1\0");
            PASSTHRU_REPORT_ADAPTER = resolve(b"DXGIReportAdapterConfiguration\0");
            PASSTHRU_PIX_BEGIN = resolve(b"PIXBeginCapture\0");
            PASSTHRU_PIX_END = resolve(b"PIXEndCapture\0");
            PASSTHRU_PIX_STATE = resolve(b"PIXGetCaptureState\0");
            PASSTHRU_SET_APPCOMPAT = resolve(b"SetAppCompatStringPointer\0");
            PASSTHRU_UPDATE_HMD = resolve(b"UpdateHMDEmulationStatus\0");
        }

        // Write an early diagnostic line immediately on first DXGI call (safe outside DllMain)
        // so users can verify in 1 second whether `dxgi.dll` was loaded by the right `.exe`.
        proxy_log(&format!(
            "[Menyoo DX12] Loaded dxgi.dll proxy v{} pid={} exe={} dll_dir={} chain={}",
            env!("CARGO_PKG_VERSION"),
            std::process::id(),
            current_exe_name(),
            DLL_DIR
                .get()
                .map_or_else(|| "<unknown>".into(), |d| d.display().to_string()),
            CHAINED_BACKEND.get().map_or("System32\\dxgi.dll", String::as_str),
        ));
    });
}

/// Generates a zero-ABI-overhead x64 tail-jump trampoline for pass-through DXGI exports.
/// Preserves all integer & XMM argument registers and stack slots cleanly, even if invoked
/// before `CreateDXGIFactory*` initializes the dispatch table.
macro_rules! dxgi_passthru {
    ($export:ident, $slot:ident) => {
        #[unsafe(no_mangle)]
        #[unsafe(naked)]
        pub unsafe extern "system" fn $export() {
            core::arch::naked_asm!(
                "mov rax, qword ptr [rip + {slot}]",
                "test rax, rax",
                "jnz 2f",
                // Save Win64 volatile argument registers & 16-byte align stack for lazy init.
                "sub rsp, 0x68",
                "mov qword ptr [rsp + 0x20], rcx",
                "mov qword ptr [rsp + 0x28], rdx",
                "mov qword ptr [rsp + 0x30], r8",
                "mov qword ptr [rsp + 0x38], r9",
                "movdqu xmmword ptr [rsp + 0x40], xmm0",
                "movdqu xmmword ptr [rsp + 0x50], xmm1",
                "call {init}",
                "mov rcx, qword ptr [rsp + 0x20]",
                "mov rdx, qword ptr [rsp + 0x28]",
                "mov r8,  qword ptr [rsp + 0x30]",
                "mov r9,  qword ptr [rsp + 0x38]",
                "movdqu xmm0, xmmword ptr [rsp + 0x40]",
                "movdqu xmm1, xmmword ptr [rsp + 0x50]",
                "add rsp, 0x68",
                "mov rax, qword ptr [rip + {slot}]",
                "test rax, rax",
                "jz 3f",
                "2:",
                "jmp rax",
                "3:",
                "mov eax, 0x80004001", // E_NOTIMPL fallback
                "ret",
                slot = sym $slot,
                init = sym init_real_dxgi_exports,
            );
        }
    };
}

dxgi_passthru!(ApplyCompatResolutionQuirking, PASSTHRU_APPLY_COMPAT);
dxgi_passthru!(CompatString, PASSTHRU_COMPAT_STRING);
dxgi_passthru!(CompatValue, PASSTHRU_COMPAT_VALUE);
dxgi_passthru!(DXGID3D10CreateDevice, PASSTHRU_D3D10_CREATE_DEV);
dxgi_passthru!(DXGID3D10CreateLayeredDevice, PASSTHRU_D3D10_CREATE_LAYERED);
dxgi_passthru!(DXGID3D10GetLayeredDeviceSize, PASSTHRU_D3D10_GET_LAYERED_SZ);
dxgi_passthru!(DXGID3D10RegisterLayers, PASSTHRU_D3D10_REG_LAYERS);
dxgi_passthru!(DXGIDeclareAdapterRemovalSupport, PASSTHRU_DECLARE_REMOVAL);
dxgi_passthru!(DXGIDumpJournal, PASSTHRU_DUMP_JOURNAL);
dxgi_passthru!(DXGIGetDebugInterface1, PASSTHRU_GET_DEBUG_IF1);
dxgi_passthru!(DXGIReportAdapterConfiguration, PASSTHRU_REPORT_ADAPTER);
dxgi_passthru!(PIXBeginCapture, PASSTHRU_PIX_BEGIN);
dxgi_passthru!(PIXEndCapture, PASSTHRU_PIX_END);
dxgi_passthru!(PIXGetCaptureState, PASSTHRU_PIX_STATE);
dxgi_passthru!(SetAppCompatStringPointer, PASSTHRU_SET_APPCOMPAT);
dxgi_passthru!(UpdateHMDEmulationStatus, PASSTHRU_UPDATE_HMD);

// ---------------------------------------------------------------------------
// DllMain (strictly loader-lock safe)
// ---------------------------------------------------------------------------

#[unsafe(no_mangle)]
pub extern "system" fn DllMain(hinst: *mut c_void, reason: u32, reserved: *mut c_void) -> i32 {
    if reason == 1 {
        // DLL_PROCESS_ATTACH
        DLL_HMODULE.store(hinst as usize, Ordering::Relaxed);
        unsafe {
            let _ = DisableThreadLibraryCalls(hinst);
        }
        // Install loader-lock-safe IAT hooks immediately (ZERO file I/O, ZERO LoadLibrary,
        // ZERO mutexes) so dynamic `GetProcAddress` SDL3/SDL2/XInput/User32 lookups made during
        // host initialization are intercepted before `CreateDXGIFactory` ever fires!
        install_early_input_iat_hooks();
    } else if reason == 0 && reserved.is_null() {
        // DLL_PROCESS_DETACH via dynamic FreeLibrary (skip when process is terminating so we
        // never call FreeLibrary on plugin DLLs while the OS loader tears down the process).
        teardown_all_swapchains_on_detach();
        menyoo_dx12::shutdown();
    }
    1
}

// ---------------------------------------------------------------------------
// Hooked DXGI Factory Creators
// ---------------------------------------------------------------------------

type CreateDxgiFactoryFn = unsafe extern "system" fn(*const GUID, *mut *mut c_void) -> HRESULT;
type CreateDxgiFactory2Fn =
    unsafe extern "system" fn(u32, *const GUID, *mut *mut c_void) -> HRESULT;

#[unsafe(no_mangle)]
pub unsafe extern "system" fn CreateDXGIFactory(
    riid: *const GUID,
    pp_factory: *mut *mut c_void,
) -> HRESULT {
    init_real_dxgi_exports();
    let ptr = FN_CREATE_FACTORY.load(Ordering::Acquire);
    if ptr == 0 {
        return HRESULT(-2147467259i32); // E_FAIL
    }
    let f: CreateDxgiFactoryFn = unsafe { std::mem::transmute(ptr) };
    let hr = unsafe { f(riid, pp_factory) };
    if hr.is_ok() && !pp_factory.is_null() {
        let fac = unsafe { *pp_factory };
        if !fac.is_null() {
            hook_factory_vtable(fac);
        }
    }
    hr
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn CreateDXGIFactory1(
    riid: *const GUID,
    pp_factory: *mut *mut c_void,
) -> HRESULT {
    init_real_dxgi_exports();
    let ptr = FN_CREATE_FACTORY1.load(Ordering::Acquire);
    if ptr == 0 {
        return HRESULT(-2147467259i32);
    }
    let f: CreateDxgiFactoryFn = unsafe { std::mem::transmute(ptr) };
    let hr = unsafe { f(riid, pp_factory) };
    if hr.is_ok() && !pp_factory.is_null() {
        let fac = unsafe { *pp_factory };
        if !fac.is_null() {
            hook_factory_vtable(fac);
        }
    }
    hr
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn CreateDXGIFactory2(
    flags: u32,
    riid: *const GUID,
    pp_factory: *mut *mut c_void,
) -> HRESULT {
    init_real_dxgi_exports();
    let ptr = FN_CREATE_FACTORY2.load(Ordering::Acquire);
    if ptr == 0 {
        return HRESULT(-2147467259i32);
    }
    let f: CreateDxgiFactory2Fn = unsafe { std::mem::transmute(ptr) };
    let hr = unsafe { f(flags, riid, pp_factory) };
    if hr.is_ok() && !pp_factory.is_null() {
        let fac = unsafe { *pp_factory };
        if !fac.is_null() {
            hook_factory_vtable(fac);
        }
    }
    hr
}

// ---------------------------------------------------------------------------
// COM Vtable Hooks (Factory -> SwapChain -> Present / Present1 / ResizeBuffers / ResizeBuffers1)
// ---------------------------------------------------------------------------

type CreateSwapChainFn = unsafe extern "system" fn(
    *mut c_void,
    *mut c_void,
    *mut DXGI_SWAP_CHAIN_DESC,
    *mut *mut c_void,
) -> HRESULT;

type CreateSwapChainForHwndFn = unsafe extern "system" fn(
    *mut c_void,
    *mut c_void,
    HWND,
    *const DXGI_SWAP_CHAIN_DESC1,
    *const c_void,
    *mut c_void,
    *mut *mut c_void,
) -> HRESULT;

type CreateSwapChainForCoreWindowFn = unsafe extern "system" fn(
    *mut c_void,
    *mut c_void,
    *mut c_void,
    *const DXGI_SWAP_CHAIN_DESC1,
    *mut c_void,
    *mut *mut c_void,
) -> HRESULT;

type CreateSwapChainForCompositionFn = unsafe extern "system" fn(
    *mut c_void,
    *mut c_void,
    *const DXGI_SWAP_CHAIN_DESC1,
    *mut c_void,
    *mut *mut c_void,
) -> HRESULT;

type PresentFn = unsafe extern "system" fn(*mut c_void, u32, u32) -> HRESULT;
type Present1Fn =
    unsafe extern "system" fn(*mut c_void, u32, u32, *const DXGI_PRESENT_PARAMETERS) -> HRESULT;
type ResizeBuffersFn =
    unsafe extern "system" fn(*mut c_void, u32, u32, u32, DXGI_FORMAT, u32) -> HRESULT;
type ResizeBuffers1Fn = unsafe extern "system" fn(
    *mut c_void,
    u32,
    u32,
    u32,
    DXGI_FORMAT,
    u32,
    *const u32,
    *const *mut c_void,
) -> HRESULT;

#[derive(Default)]
struct VtableHooks {
    factory_create_sc: HashMap<usize, usize>,
    factory_create_sc_hwnd: HashMap<usize, usize>,
    factory_create_sc_core: HashMap<usize, usize>,
    factory_create_sc_comp: HashMap<usize, usize>,
    sc_present: HashMap<usize, usize>,
    sc_present1: HashMap<usize, usize>,
    sc_resize: HashMap<usize, usize>,
    sc_resize1: HashMap<usize, usize>,
}

static VTABLE_HOOKS: OnceLock<Mutex<VtableHooks>> = OnceLock::new();
/// Lock-free single-vtable fast paths for `IDXGISwapChain::Present` / `Present1`
/// so steady-state frames execute ZERO mutex locks on `Present()`.
static FAST_PRESENT_VT: AtomicUsize = AtomicUsize::new(0);
static FAST_PRESENT_FN: AtomicUsize = AtomicUsize::new(0);
static FAST_PRESENT1_VT: AtomicUsize = AtomicUsize::new(0);
static FAST_PRESENT1_FN: AtomicUsize = AtomicUsize::new(0);

fn base_scan_backoff_duration(attempts: u32) -> Duration {
    if attempts < 10 {
        Duration::from_millis(500)
    } else if attempts < 35 {
        Duration::from_secs(2)
    } else if attempts < 50 {
        Duration::from_secs(5)
    } else {
        Duration::from_secs(10)
    }
}

fn vtable_hooks() -> &'static Mutex<VtableHooks> {
    VTABLE_HOOKS.get_or_init(|| Mutex::new(VtableHooks::default()))
}

unsafe fn patch_vtable_slot(vtable: *mut usize, slot: usize, hook_fn: usize) -> Option<usize> {
    let slot_ptr = unsafe { vtable.add(slot) };
    let orig = unsafe { *slot_ptr };
    if orig == hook_fn || orig == 0 {
        return None;
    }
    let mut old_prot = 0u32;
    let ok = unsafe {
        VirtualProtect(
            slot_ptr.cast(),
            std::mem::size_of::<usize>(),
            PAGE_READWRITE,
            &mut old_prot,
        ) != 0
    };
    if !ok {
        return None;
    }
    unsafe {
        std::ptr::write_volatile(slot_ptr, hook_fn);
        let mut tmp = 0u32;
        let _ = VirtualProtect(
            slot_ptr.cast(),
            std::mem::size_of::<usize>(),
            old_prot,
            &mut tmp,
        );
    }
    Some(orig)
}

fn hook_factory_vtable(factory_raw: *mut c_void) {
    let Ok(mut hooks) = vtable_hooks().lock() else {
        return;
    };
    let vtable = unsafe { *(factory_raw as *const *mut usize) };
    if vtable.is_null() {
        return;
    }

    // Helper: patch CreateSwapChain (10) + IDXGIFactory2 slots (15, 16, 24) on any distinct vtable
    // so COM tear-offs and interposer/frame-gen wrappers (`IDXGIFactory2` / `IDXGIFactory4`) are all covered.
    let mut patch_factory_vt = |vt: *mut usize, is_fac2: bool| {
        if vt.is_null() {
            return;
        }
        let key = vt as usize;
        if !hooks.factory_create_sc.contains_key(&key) {
            if let Some(orig) =
                unsafe { patch_vtable_slot(vt, 10, hooked_create_swapchain as *const () as usize) }
            {
                hooks.factory_create_sc.insert(key, orig);
            }
        }
        if !is_fac2 {
            return;
        }
        if !hooks.factory_create_sc_hwnd.contains_key(&key) {
            if let Some(orig) = unsafe {
                patch_vtable_slot(
                    vt,
                    15,
                    hooked_create_swapchain_for_hwnd as *const () as usize,
                )
            } {
                hooks.factory_create_sc_hwnd.insert(key, orig);
            }
        }
        if !hooks.factory_create_sc_core.contains_key(&key) {
            if let Some(orig) = unsafe {
                patch_vtable_slot(
                    vt,
                    16,
                    hooked_create_swapchain_for_core_window as *const () as usize,
                )
            } {
                hooks.factory_create_sc_core.insert(key, orig);
            }
        }
        if !hooks.factory_create_sc_comp.contains_key(&key) {
            if let Some(orig) = unsafe {
                patch_vtable_slot(
                    vt,
                    24,
                    hooked_create_swapchain_for_composition as *const () as usize,
                )
            } {
                hooks.factory_create_sc_comp.insert(key, orig);
            }
        }
    };

    patch_factory_vt(vtable, false);

    // Check if the factory implements IDXGIFactory2 / IDXGIFactory4:
    // Slot 15: CreateSwapChainForHwnd
    // Slot 16: CreateSwapChainForCoreWindow (UWP / Game Pass PC)
    // Slot 24: CreateSwapChainForComposition (DirectComposition)
    let unk = unsafe { IUnknown::from_raw_borrowed(&factory_raw) };
    if let Some(unk) = unk {
        if let Ok(fac2) = unk.cast::<IDXGIFactory2>() {
            let vt2 = unsafe { *(fac2.as_raw() as *const *mut usize) };
            patch_factory_vt(vt2, true);
        }
        if let Ok(fac4) = unk.cast::<IDXGIFactory4>() {
            let vt4 = unsafe { *(fac4.as_raw() as *const *mut usize) };
            patch_factory_vt(vt4, true);
        }
    }
}

thread_local! {
    static IN_CREATE_SC: Cell<bool> = const { Cell::new(false) };
    static IN_PRESENT: Cell<bool> = const { Cell::new(false) };
    static LAST_FRAME_END: Cell<Option<Instant>> = const { Cell::new(None) };
}

unsafe extern "system" fn hooked_create_swapchain(
    this: *mut c_void,
    p_device: *mut c_void,
    p_desc: *mut DXGI_SWAP_CHAIN_DESC,
    pp_swapchain: *mut *mut c_void,
) -> HRESULT {
    let vt_key = unsafe { *(this as *const usize) };
    let orig_ptr = vtable_hooks()
        .lock()
        .ok()
        .and_then(|h| h.factory_create_sc.get(&vt_key).copied())
        .unwrap_or(0);
    if orig_ptr == 0 {
        return HRESULT(-2147467259i32);
    }
    let orig: CreateSwapChainFn = unsafe { std::mem::transmute(orig_ptr) };

    let was_in = IN_CREATE_SC.with(|c| {
        let prev = c.get();
        c.set(true);
        prev
    });
    let hr = unsafe { orig(this, p_device, p_desc, pp_swapchain) };
    IN_CREATE_SC.with(|c| c.set(was_in));

    if !was_in && hr.is_ok() && !pp_swapchain.is_null() {
        let sc = unsafe { *pp_swapchain };
        let hwnd = if !p_desc.is_null() {
            unsafe { (*p_desc).OutputWindow.0 as HWND }
        } else {
            std::ptr::null_mut()
        };
        if !sc.is_null() && !p_device.is_null() {
            try_register_dx12_swapchain(sc, p_device, hwnd);
        }
    }
    hr
}

unsafe extern "system" fn hooked_create_swapchain_for_hwnd(
    this: *mut c_void,
    p_device: *mut c_void,
    hwnd: HWND,
    p_desc: *const DXGI_SWAP_CHAIN_DESC1,
    p_fs_desc: *const c_void,
    p_restrict: *mut c_void,
    pp_swapchain: *mut *mut c_void,
) -> HRESULT {
    let vt_key = unsafe { *(this as *const usize) };
    let orig_ptr = vtable_hooks()
        .lock()
        .ok()
        .and_then(|h| h.factory_create_sc_hwnd.get(&vt_key).copied())
        .unwrap_or(0);
    if orig_ptr == 0 {
        return HRESULT(-2147467259i32);
    }
    let orig: CreateSwapChainForHwndFn = unsafe { std::mem::transmute(orig_ptr) };

    let was_in = IN_CREATE_SC.with(|c| {
        let prev = c.get();
        c.set(true);
        prev
    });
    let hr = unsafe { orig(this, p_device, hwnd, p_desc, p_fs_desc, p_restrict, pp_swapchain) };
    IN_CREATE_SC.with(|c| c.set(was_in));

    if !was_in && hr.is_ok() && !pp_swapchain.is_null() {
        let sc = unsafe { *pp_swapchain };
        if !sc.is_null() && !p_device.is_null() {
            try_register_dx12_swapchain(sc, p_device, hwnd);
        }
    }
    hr
}

unsafe extern "system" fn hooked_create_swapchain_for_core_window(
    this: *mut c_void,
    p_device: *mut c_void,
    p_window: *mut c_void,
    p_desc: *const DXGI_SWAP_CHAIN_DESC1,
    p_restrict: *mut c_void,
    pp_swapchain: *mut *mut c_void,
) -> HRESULT {
    let vt_key = unsafe { *(this as *const usize) };
    let orig_ptr = vtable_hooks()
        .lock()
        .ok()
        .and_then(|h| h.factory_create_sc_core.get(&vt_key).copied())
        .unwrap_or(0);
    if orig_ptr == 0 {
        return HRESULT(-2147467259i32);
    }
    let orig: CreateSwapChainForCoreWindowFn = unsafe { std::mem::transmute(orig_ptr) };

    let was_in = IN_CREATE_SC.with(|c| {
        let prev = c.get();
        c.set(true);
        prev
    });
    let hr = unsafe { orig(this, p_device, p_window, p_desc, p_restrict, pp_swapchain) };
    IN_CREATE_SC.with(|c| c.set(was_in));

    if !was_in && hr.is_ok() && !pp_swapchain.is_null() {
        let sc = unsafe { *pp_swapchain };
        if !sc.is_null() && !p_device.is_null() {
            try_register_dx12_swapchain(sc, p_device, std::ptr::null_mut());
        }
    }
    hr
}

unsafe extern "system" fn hooked_create_swapchain_for_composition(
    this: *mut c_void,
    p_device: *mut c_void,
    p_desc: *const DXGI_SWAP_CHAIN_DESC1,
    p_restrict: *mut c_void,
    pp_swapchain: *mut *mut c_void,
) -> HRESULT {
    let vt_key = unsafe { *(this as *const usize) };
    let orig_ptr = vtable_hooks()
        .lock()
        .ok()
        .and_then(|h| h.factory_create_sc_comp.get(&vt_key).copied())
        .unwrap_or(0);
    if orig_ptr == 0 {
        return HRESULT(-2147467259i32);
    }
    let orig: CreateSwapChainForCompositionFn = unsafe { std::mem::transmute(orig_ptr) };

    let was_in = IN_CREATE_SC.with(|c| {
        let prev = c.get();
        c.set(true);
        prev
    });
    let hr = unsafe { orig(this, p_device, p_desc, p_restrict, pp_swapchain) };
    IN_CREATE_SC.with(|c| c.set(was_in));

    if !was_in && hr.is_ok() && !pp_swapchain.is_null() {
        let sc = unsafe { *pp_swapchain };
        if !sc.is_null() && !p_device.is_null() {
            try_register_dx12_swapchain(sc, p_device, std::ptr::null_mut());
        }
    }
    hr
}

// ---------------------------------------------------------------------------
// Per-SwapChain DX12 Overlay Context
// ---------------------------------------------------------------------------

struct SwapChainOverlayCtx {
    hwnd: usize,
    device: ID3D12Device,
    queue: ID3D12CommandQueue,
    adapter3: Option<IDXGIAdapter3>,
    allocs: [ID3D12CommandAllocator; NUM_ALLOCS],
    alloc_fence: [u64; NUM_ALLOCS],
    cmd_list: ID3D12GraphicsCommandList,
    fence: ID3D12Fence,
    fence_val: u64,
    fence_event: HANDLE,
    frame_idx: usize,
    fps_last_time: Instant,
    fps_frames: u32,
    mem_last_time: Instant,
}

// SAFETY: Access is serialized through `SWAPCHAINS` mutex on the host render thread.
unsafe impl Send for SwapChainOverlayCtx {}

impl Drop for SwapChainOverlayCtx {
    fn drop(&mut self) {
        self.wait_idle();
        if !self.fence_event.0.is_null() {
            unsafe {
                let _ = CloseHandle(self.fence_event.0);
            }
        }
    }
}

const FENCE_WAIT_TIMEOUT_MS: u32 = 2000;
static DIAG_FENCE_TIMEOUT_LOGGED: AtomicBool = AtomicBool::new(false);

impl SwapChainOverlayCtx {
    fn wait_for(&self, target: u64) {
        if target == 0 {
            return;
        }
        unsafe {
            let completed = self.fence.GetCompletedValue();
            // `u64::MAX` signals `DXGI_ERROR_DEVICE_REMOVED` (TDR) — never stall waiting on a dead GPU.
            if completed == u64::MAX || completed >= target {
                return;
            }
            if self.fence.SetEventOnCompletion(target, self.fence_event).is_ok() {
                const WAIT_TIMEOUT: u32 = 0x0000_0102;
                let wr = WaitForSingleObject(self.fence_event.0, FENCE_WAIT_TIMEOUT_MS);
                if wr == WAIT_TIMEOUT && !DIAG_FENCE_TIMEOUT_LOGGED.swap(true, Ordering::Relaxed) {
                    proxy_log(&format!(
                        "[Menyoo DX12] WARNING: GPU fence wait timed out after {} ms (target={target}, completed={}).",
                        FENCE_WAIT_TIMEOUT_MS,
                        self.fence.GetCompletedValue(),
                    ));
                }
            }
        }
    }

    fn wait_idle(&self) {
        self.wait_for(self.fence_val);
    }
}

fn teardown_all_swapchains_on_detach() {
    let Some(lock) = SWAPCHAINS.get() else {
        return;
    };
    let drained: Vec<SwapChainOverlayCtx> = if let Ok(mut reg) = lock.lock() {
        reg.aliases.clear();
        reg.ctxs.drain().map(|(_, ctx)| ctx).collect()
    } else {
        return;
    };
    let mut dev_ptrs: Vec<usize> = Vec::with_capacity(drained.len());
    for ctx in drained {
        let dev_ptr = ctx.device.as_raw() as usize;
        if !dev_ptrs.contains(&dev_ptr) {
            dev_ptrs.push(dev_ptr);
        }
        drop(ctx); // Calls `wait_idle()` and closes `fence_event` HANDLE cleanly.
    }
    for dev_ptr in dev_ptrs {
        menyoo_dx12::gpu::release_device_resources(dev_ptr);
        menyoo_dx12::d3d12_quad::release_device_resources(dev_ptr);
    }
}

#[derive(Default)]
struct SwapChainRegistry {
    ctxs: HashMap<usize, SwapChainOverlayCtx>,
    /// Fast alias map from any interface pointer (`IDXGISwapChain*` / `IDXGISwapChain3*`)
    /// to its canonical COM `IUnknown` identity key in `ctxs`.
    aliases: HashMap<usize, usize>,
}

impl SwapChainRegistry {
    fn resolve_key(&mut self, sc_raw: *mut c_void) -> Option<usize> {
        let ptr = sc_raw as usize;
        if self.ctxs.contains_key(&ptr) {
            return Some(ptr);
        }
        if let Some(&canon) = self.aliases.get(&ptr) {
            if self.ctxs.contains_key(&canon) {
                return Some(canon);
            }
        }
        let unk = unsafe { IUnknown::from_raw_borrowed(&sc_raw) }?;
        let canon = unk.cast::<IUnknown>().ok()?.as_raw() as usize;
        if self.ctxs.contains_key(&canon) {
            self.aliases.insert(ptr, canon);
            return Some(canon);
        }
        // Fallback for COM interposer / frame-gen wrapped swapchains (e.g. Streamline / FSR3)
        // whose `IUnknown` identity differs from the inner swapchain: verify `GetDevice` matches
        // the single active DX12 overlay context before aliasing!
        if self.ctxs.len() == 1
            && let Ok(sc3) = unk.cast::<IDXGISwapChain3>()
            && let Ok(sc_dev) = unsafe { sc3.GetDevice::<ID3D12Device>() }
            && let Some((&sole_key, sole_ctx)) = self.ctxs.iter().next()
        {
            let sc_dev_nat = try_unwrap_streamline_iface(&sc_dev);
            let ctx_dev_nat = try_unwrap_streamline_iface(&sole_ctx.device);
            let sc_dev_id = sc_dev_nat
                .as_ref()
                .unwrap_or(&sc_dev)
                .cast::<IUnknown>()
                .ok()
                .map_or(0usize, |u| u.as_raw() as usize);
            let ctx_dev_id = ctx_dev_nat
                .as_ref()
                .unwrap_or(&sole_ctx.device)
                .cast::<IUnknown>()
                .ok()
                .map_or(0usize, |u| u.as_raw() as usize);
            if sc_dev_id != 0 && sc_dev_id == ctx_dev_id {
                self.aliases.insert(ptr, sole_key);
                if !WRAPPED_SC_LOGGED.swap(true, Ordering::Relaxed) {
                    proxy_log("[Menyoo DX12] Matched wrapped IDXGISwapChain3 via D3D12 device identity.");
                }
                return Some(sole_key);
            }
        }
        None
    }
}

static SWAPCHAINS: OnceLock<Mutex<SwapChainRegistry>> = OnceLock::new();

fn swapchains() -> &'static Mutex<SwapChainRegistry> {
    SWAPCHAINS.get_or_init(|| Mutex::new(SwapChainRegistry::default()))
}

fn query_adapter3_for_device(device: &ID3D12Device) -> Option<IDXGIAdapter3> {
    let create_fn = FN_CREATE_FACTORY1.load(Ordering::Acquire);
    if create_fn == 0 {
        return None;
    }
    let f: CreateDxgiFactoryFn = unsafe { std::mem::transmute(create_fn) };
    let mut raw: *mut c_void = std::ptr::null_mut();
    let hr = unsafe { f(&IDXGIFactory4::IID, &mut raw) };
    if hr.is_err() || raw.is_null() {
        return None;
    }
    let fac4: IDXGIFactory4 = unsafe { IDXGIFactory4::from_raw(raw) };
    let luid = unsafe { device.GetAdapterLuid() };
    unsafe { fac4.EnumAdapterByLuid::<IDXGIAdapter3>(luid).ok() }
}

fn query_process_ram_mb() -> u32 {
    let mut pmc = PROCESS_MEMORY_COUNTERS::default();
    let sz = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
    let ok = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut pmc, sz) != 0 };
    if ok {
        (pmc.WorkingSetSize / (1024 * 1024)) as u32
    } else {
        0
    }
}

static PROXY_LOG_INIT: Once = Once::new();
static FIRST_PRESENT_LOGGED: AtomicBool = AtomicBool::new(false);
static NON_DX12_LOGGED: AtomicBool = AtomicBool::new(false);
static NON_DIRECT_LOGGED: AtomicBool = AtomicBool::new(false);
static WRAPPED_SC_LOGGED: AtomicBool = AtomicBool::new(false);
static DIAG_RESOLVE_MISS_LOGGED: AtomicBool = AtomicBool::new(false);
static DIAG_GETBUF_ERR_LOGGED: AtomicBool = AtomicBool::new(false);
static DIAG_RESET_ERR_LOGGED: AtomicBool = AtomicBool::new(false);
static DIAG_CLOSE_ERR_LOGGED: AtomicBool = AtomicBool::new(false);
static DIAG_OVERLAY_FAIL_LOGGED: AtomicBool = AtomicBool::new(false);
static DIAG_FIRST_DRAW_LOGGED: AtomicBool = AtomicBool::new(false);
static DIAG_FIRST_MENU_OPEN_DRAW_LOGGED: AtomicBool = AtomicBool::new(false);
static DIAG_OPEN_KEY_SEEN_LOGGED: AtomicBool = AtomicBool::new(false);
static DIAG_SL_UNWRAP_LOGGED: AtomicBool = AtomicBool::new(false);
static DIAG_SL_BACK_UNWRAP_LOGGED: AtomicBool = AtomicBool::new(false);
/// Frame counter when the overlay first became idle (`!want_overlay`); once idle for
/// `OVERLAY_IDLE_RECLAIM_FRAMES` (~5-10s) and GPU fences have retired non-blocking, we drop
/// `GpuSurface` (~25 MB VRAM) back to `0.0 MB` while keeping compiled `d3d12_quad` PSOs warm!
static OVERLAY_IDLE_SINCE_FRAME: AtomicU64 = AtomicU64::new(0);
const OVERLAY_IDLE_RECLAIM_FRAMES: u64 = 300;

/// Official NVIDIA Streamline proxy base interface IID (`{ADEC44E2-61F0-45C3-AD9F-1B37379284FF}`).
/// Standard COM `QueryInterface` returns the underlying native interface with a proper `+1` COM
/// reference count, immediately adopted into an owned RAII `IUnknown` so `Release()` ALWAYS balances
/// cleanly on drop (zero backbuffer COM leaks across `Present` & `ResizeBuffers`!).
const IID_STREAMLINE_BASE: GUID = GUID::from_u128(0xadec44e2_61f0_45c3_ad9f_1b37379284ff);

fn try_unwrap_streamline_iface<T: Interface>(obj: &T) -> Option<T> {
    let mut native: *mut c_void = std::ptr::null_mut();
    // SAFETY: Standard COM `IUnknown::QueryInterface` for Streamline's documented proxy-base IID.
    // On `S_OK`, `native` carries an owned `+1` COM reference adopted via `IUnknown::from_raw`.
    let hr = unsafe { obj.query(&IID_STREAMLINE_BASE, &mut native) };
    if hr.is_ok() && !native.is_null() {
        let owned_unk = unsafe { IUnknown::from_raw(native) };
        if native != obj.as_raw() {
            return owned_unk.cast::<T>().ok();
        }
    }
    None
}

fn detect_loaded_graphics_layers() -> String {
    let mut found = Vec::new();
    for (dll, label) in [
        (b"sl.interposer.dll\0".as_slice(), "Streamline"),
        (b"amd_fidelityfx_framegeneration_dx12.dll\0".as_slice(), "FSR3-FG"),
        (b"D3D12Core.dll\0".as_slice(), "D3D12Agility"),
        (b"vulkan-1.dll\0".as_slice(), "Vulkan"),
    ] {
        let h = unsafe { GetModuleHandleA(dll.as_ptr()) };
        if !h.is_null() {
            found.push(label);
        }
    }
    if found.is_empty() {
        "none".to_owned()
    } else {
        found.join(",")
    }
}

fn proxy_stuff_dir() -> PathBuf {
    DLL_DIR
        .get()
        .map(|d| d.join("menyooStuff"))
        .unwrap_or_else(menyoo_dx12::config::resolve_stuff_dir)
}

fn proxy_log(line: &str) {
    if !menyoo_dx12::proxy_log_enabled() {
        return;
    }
    let stuff = proxy_stuff_dir();
    let path = stuff.join("menyoo_proxy.log");
    let _ = std::fs::create_dir_all(&stuff);
    let mut fresh = false;
    PROXY_LOG_INIT.call_once(|| {
        fresh = true;
    });
    use std::io::Write;
    let file = if fresh {
        std::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&path)
    } else {
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
    };
    if let Ok(mut f) = file {
        let _ = writeln!(f, "{line}");
    }
}

// ---------------------------------------------------------------------------
// Zero-Heap Chained `SetUnhandledExceptionFilter` Fatal-Crash Breadcrumb
// (NEVER a VEH — zero overhead, never intercepts emulator guard/page faults!)
// ---------------------------------------------------------------------------

#[repr(C)]
struct WinExceptionRecord {
    exception_code: u32,
    exception_flags: u32,
    exception_record: *const WinExceptionRecord,
    exception_address: *const c_void,
    number_parameters: u32,
    _pad: u32,
    exception_information: [usize; 15],
}

#[repr(C)]
struct WinExceptionPointers {
    exception_record: *const WinExceptionRecord,
    context_record: *const c_void,
}

type UnhandledExceptionFilterFn =
    unsafe extern "system" fn(*const WinExceptionPointers) -> i32;

const EXCEPTION_CONTINUE_SEARCH: i32 = 0;
const EXCEPTION_ACCESS_VIOLATION: u32 = 0xC000_0005;
const EXCEPTION_IN_PAGE_ERROR: u32 = 0xC000_0006;
const GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT: u32 = 0x0000_0002;
const GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS: u32 = 0x0000_0004;
const FILE_APPEND_DATA: u32 = 0x0004;
const FILE_SHARE_RW: u32 = 0x0001 | 0x0002;
const OPEN_ALWAYS: u32 = 4;
const FILE_ATTRIBUTE_NORMAL: u32 = 0x80;

#[link(name = "kernel32")]
unsafe extern "system" {
    #[link_name = "SetUnhandledExceptionFilter"]
    fn k32_set_unhandled_exception_filter(
        filter: Option<UnhandledExceptionFilterFn>,
    ) -> Option<UnhandledExceptionFilterFn>;
    #[link_name = "GetModuleHandleExW"]
    fn k32_get_module_handle_ex_w(
        dw_flags: u32,
        lp_module_name: *const u16,
        ph_module: *mut *mut c_void,
    ) -> i32;
    #[link_name = "CreateFileW"]
    fn k32_create_file_w(
        lp_file_name: *const u16,
        dw_desired_access: u32,
        dw_share_mode: u32,
        lp_security_attributes: *const c_void,
        dw_creation_disposition: u32,
        dw_flags_and_attributes: u32,
        h_template_file: *mut c_void,
    ) -> *mut c_void;
    #[link_name = "WriteFile"]
    fn k32_write_file(
        h_file: *mut c_void,
        lp_buffer: *const c_void,
        n_number_of_bytes_to_write: u32,
        lp_number_of_bytes_written: *mut u32,
        lp_overlapped: *mut c_void,
    ) -> i32;
    #[link_name = "FlushFileBuffers"]
    fn k32_flush_file_buffers(h_file: *mut c_void) -> i32;
}

static CRASH_FILTER_INSTALLED: Once = Once::new();
static CRASH_FILTER_FIRED: AtomicBool = AtomicBool::new(false);
static PREV_UNHANDLED_FILTER: AtomicUsize = AtomicUsize::new(0);
static CRASH_PROXY_BASE: AtomicUsize = AtomicUsize::new(0);
static CRASH_PROXY_SIZE: AtomicUsize = AtomicUsize::new(0);
static CRASH_TARGET_BASE: AtomicUsize = AtomicUsize::new(0);
static CRASH_TARGET_SIZE: AtomicUsize = AtomicUsize::new(0);
static CRASH_LOG_PATH_W: OnceLock<Vec<u16>> = OnceLock::new();

struct StackBufWriter<'a> {
    buf: &'a mut [u8],
    pos: usize,
}

impl std::fmt::Write for StackBufWriter<'_> {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        let rem = self.buf.len().saturating_sub(self.pos);
        let take = s.len().min(rem);
        self.buf[self.pos..self.pos + take].copy_from_slice(&s.as_bytes()[..take]);
        self.pos += take;
        Ok(())
    }
}

/// Zero-heap formatter producing ONE concise fatal-crash breadcrumb line into `buf`.
fn format_crash_breadcrumb_line(
    buf: &mut [u8],
    code: u32,
    rip: usize,
    addr: usize,
    target_base: usize,
    target_size: usize,
    proxy_base: usize,
    proxy_size: usize,
    ext_module: Option<(&str, usize)>,
) -> usize {
    use std::fmt::Write;
    let mut w = StackBufWriter { buf, pos: 0 };
    let _ = write!(w, "[Menyoo Crash] exc=0x{code:08X} rip=0x{rip:X} (");
    if target_base != 0
        && target_size != 0
        && rip >= target_base
        && rip < target_base.saturating_add(target_size)
    {
        let _ = write!(w, "target+0x{:X}", rip - target_base);
    } else if proxy_base != 0
        && proxy_size != 0
        && rip >= proxy_base
        && rip < proxy_base.saturating_add(proxy_size)
    {
        let _ = write!(w, "proxy+0x{:X}", rip - proxy_base);
    } else if let Some((name, mod_base)) = ext_module {
        if !name.is_empty() && mod_base != 0 && rip >= mod_base {
            let _ = write!(w, "ext:{name}+0x{:X}", rip - mod_base);
        } else {
            let _ = w.write_str("ext");
        }
    } else {
        let _ = w.write_str("ext");
    }
    let _ = write!(w, ") addr=0x{addr:X}\n");
    w.pos
}

/// Resolves an ASCII module basename & base address for an arbitrary `rip` using only stack buffers.
fn resolve_ext_module_basename<'a>(rip: usize, out: &'a mut [u8; 64]) -> Option<(&'a str, usize)> {
    if rip < 0x10000 {
        return None;
    }
    let mut hmod: *mut c_void = std::ptr::null_mut();
    let ok = unsafe {
        k32_get_module_handle_ex_w(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            rip as *const u16,
            &mut hmod,
        )
    };
    if ok == 0 || hmod.is_null() {
        return None;
    }
    let mut wpath = [0u16; 260];
    let n = unsafe { GetModuleFileNameW(hmod, wpath.as_mut_ptr(), wpath.len() as u32) as usize };
    if n == 0 || n >= wpath.len() {
        return None;
    }
    let mut start = 0usize;
    for (i, &cu) in wpath[..n].iter().enumerate() {
        if cu == b'\\' as u16 || cu == b'/' as u16 {
            start = i + 1;
        }
    }
    let mut len = 0usize;
    for &cu in &wpath[start..n] {
        if len >= out.len() {
            break;
        }
        out[len] = if (0x20..=0x7E).contains(&cu) {
            cu as u8
        } else {
            b'?'
        };
        len += 1;
    }
    let name = std::str::from_utf8(&out[..len]).ok()?;
    Some((name, hmod as usize))
}

unsafe extern "system" fn menyoo_unhandled_exception_filter(
    ptrs: *const WinExceptionPointers,
) -> i32 {
    if !CRASH_FILTER_FIRED.swap(true, Ordering::AcqRel)
        && menyoo_dx12::proxy_log_enabled()
        && !ptrs.is_null()
        && let Some(log_path_w) = CRASH_LOG_PATH_W.get()
    {
        let rec_ptr = unsafe { (*ptrs).exception_record };
        if !rec_ptr.is_null() {
            let rec = unsafe { &*rec_ptr };
            let code = rec.exception_code;
            let rip = rec.exception_address as usize;
            let addr = if matches!(code, EXCEPTION_ACCESS_VIOLATION | EXCEPTION_IN_PAGE_ERROR)
                && rec.number_parameters >= 2
            {
                rec.exception_information[1]
            } else {
                0
            };
            let target_base = CRASH_TARGET_BASE.load(Ordering::Acquire);
            let target_size = CRASH_TARGET_SIZE.load(Ordering::Acquire);
            let proxy_base = CRASH_PROXY_BASE.load(Ordering::Acquire);
            let proxy_size = CRASH_PROXY_SIZE.load(Ordering::Acquire);
            let mut ext_name_buf = [0u8; 64];
            let ext_mod = resolve_ext_module_basename(rip, &mut ext_name_buf);

            let mut line_buf = [0u8; 256];
            let len = format_crash_breadcrumb_line(
                &mut line_buf,
                code,
                rip,
                addr,
                target_base,
                target_size,
                proxy_base,
                proxy_size,
                ext_mod,
            );
            if len > 0 {
                let h = unsafe {
                    k32_create_file_w(
                        log_path_w.as_ptr(),
                        FILE_APPEND_DATA,
                        FILE_SHARE_RW,
                        std::ptr::null(),
                        OPEN_ALWAYS,
                        FILE_ATTRIBUTE_NORMAL,
                        std::ptr::null_mut(),
                    )
                };
                if !h.is_null() && (h as isize) != -1 {
                    let mut written = 0u32;
                    unsafe {
                        let _ = k32_write_file(
                            h,
                            line_buf.as_ptr().cast(),
                            len as u32,
                            &mut written,
                            std::ptr::null_mut(),
                        );
                        let _ = k32_flush_file_buffers(h);
                        let _ = CloseHandle(h);
                    }
                }
            }
        }
    }
    let prev = PREV_UNHANDLED_FILTER.load(Ordering::Acquire);
    if prev != 0 {
        let f: UnhandledExceptionFilterFn = unsafe { std::mem::transmute(prev) };
        return unsafe { f(ptrs) };
    }
    EXCEPTION_CONTINUE_SEARCH
}

fn install_crash_breadcrumb_filter() {
    CRASH_FILTER_INSTALLED.call_once(|| {
        let proxy_base = DLL_HMODULE.load(Ordering::Relaxed);
        if proxy_base != 0 {
            CRASH_PROXY_BASE.store(proxy_base, Ordering::Release);
            CRASH_PROXY_SIZE.store(module_image_size(proxy_base), Ordering::Release);
        }
        let log_path = proxy_stuff_dir().join("menyoo_proxy.log");
        let _ = CRASH_LOG_PATH_W.get_or_init(|| {
            use std::os::windows::ffi::OsStrExt;
            let mut wide: Vec<u16> = log_path.as_os_str().encode_wide().collect();
            wide.push(0);
            wide
        });
        let prev = unsafe {
            k32_set_unhandled_exception_filter(Some(menyoo_unhandled_exception_filter))
        };
        if let Some(f) = prev {
            let addr = f as *const () as usize;
            if addr != menyoo_unhandled_exception_filter as *const () as usize {
                PREV_UNHANDLED_FILTER.store(addr, Ordering::Release);
            }
        }
    });
}

fn update_crash_target_range(base: usize) {
    if base != 0 {
        let sz = module_image_size(base);
        CRASH_TARGET_SIZE.store(if sz != 0 { sz } else { 0x1000_0000 }, Ordering::Release);
        CRASH_TARGET_BASE.store(base, Ordering::Release);
    }
}

fn current_exe_name() -> String {
    let mut buf = [0u16; 1024];
    let n = unsafe { GetModuleFileNameW(std::ptr::null_mut(), buf.as_mut_ptr(), buf.len() as u32) as usize };
    if n > 0 && n < buf.len() {
        String::from_utf16_lossy(&buf[..n])
    } else {
        "<unknown>".into()
    }
}

fn boot_menyoo_proxy_once() {
    PROXY_BOOTED.call_once(|| {
        let stuff_dir = DLL_DIR.get().map(|d| d.join("menyooStuff"));
        if !menyoo_dx12::enable_proxy_mode(stuff_dir) {
            return;
        }
        install_host_input_iat_hooks();
        install_crash_breadcrumb_filter();
        let open_vk = menyoo_dx12::open_key_vk();
        let stuff = menyoo_dx12::config::resolve_stuff_dir();
        let rvas_init = menyoo_dx12::trainer::RvaTable::load(&stuff);
        proxy_log(&format!(
            "[Menyoo DX12] Attached pid={} exe={} stuff={} chain={} layers={} open_vk={open_vk} (0x{open_vk:02X}) rvas_loaded={} rvas_count={} plugins_loaded={}",
            std::process::id(),
            current_exe_name(),
            stuff.display(),
            CHAINED_BACKEND.get().map_or("System32\\dxgi.dll", String::as_str),
            detect_loaded_graphics_layers(),
            rvas_init.loaded,
            rvas_init.populated_count(),
            menyoo_dx12::plugins::loaded_count(),
        ));
        // Always expose the main executable base read-only for the universal Live Memory Scanner
        // so scanning works immediately on ANY DX12 game (never installs hooks by itself!).
        let main_exe = unsafe { GetModuleHandleW(std::ptr::null()) as usize };
        if main_exe != 0 {
            menyoo_dx12::set_proxy_scan_base(main_exe);
        }
        // Start a lightweight background thread to auto-detect a matching PE image base when
        // a local `menyooStuff/rvas.json` has `main_tick_callsite` configured.
        // Ramps cleanly 500 ms (5 s) -> 2 s (~55 s) -> 5 s -> 10 s to avoid VAD-lock contention!
        if !BASE_SCAN_STARTED.swap(true, Ordering::Relaxed) {
            let _ = std::thread::Builder::new()
                .name("menyoo-dx12-base-scan".into())
                .spawn(|| {
                    let stuff = menyoo_dx12::config::resolve_stuff_dir();
                    let mut rvas = menyoo_dx12::trainer::RvaTable::load(&stuff);
                    if !rvas.loaded || rvas.main_tick_callsite == 0 {
                        proxy_log("[Menyoo DX12] Universal DX12 Mode (no active rvas.json hook configured).");
                        maybe_run_proxy_verify(0);
                        return;
                    }
                    let mut attempts = 0u32;
                    let mut verify_ran = false;
                    loop {
                        if menyoo_dx12::hook::is_installed() {
                            return;
                        }
                        if attempts > 0 && attempts % 10 == 0 {
                            rvas = menyoo_dx12::trainer::RvaTable::load(&stuff);
                            if !rvas.loaded || rvas.main_tick_callsite == 0 {
                                return;
                            }
                        }
                        if let Some(base) = menyoo_dx12::auto_detect_title_image_base(&rvas) {
                            update_crash_target_range(base);
                            menyoo_dx12::set_title_image_base(base);
                            proxy_log(&format!(
                                "[Menyoo DX12] Matched target PE base=0x{base:X} hook_installed={}",
                                menyoo_dx12::hook::is_installed()
                            ));
                            maybe_run_proxy_verify(base);
                            return;
                        }
                        attempts = attempts.saturating_add(1);
                        if attempts == 35 && !verify_ran {
                            verify_ran = true;
                            if let Some(diag) = menyoo_dx12::diagnose_title_image_base_mismatch(&rvas) {
                                proxy_log(&format!(
                                    "[Menyoo DX12] Target PE callsite mismatch after ~55s ({diag}); backing off scan to 5s -> 10s..."
                                ));
                            } else {
                                proxy_log("[Menyoo DX12] Target PE not mapped yet after ~55s; backing off scan to 5s -> 10s...");
                            }
                            maybe_run_proxy_verify(0);
                        }
                        std::thread::sleep(base_scan_backoff_duration(attempts));
                    }
                });
        }
    });
}

/// Optional default-OFF self-check (`MENYOO_DX12_PROXY_VERIFY_DIR=<dir>`) that exercises
/// `RB + D-Pad Left` open/close/re-open and captures a GPU-composited PNG backbuffer proof.
fn maybe_run_proxy_verify(base: usize) {
    let Some(dir) = std::env::var_os("MENYOO_DX12_PROXY_VERIFY_DIR").filter(|v| !v.is_empty())
    else {
        return;
    };
    let dir = PathBuf::from(dir);
    let _ = std::fs::create_dir_all(&dir);
    // Wait for live 3D gameplay ticks & valid player ped before capturing proof screenshots,
    // unless `MENYOO_DX12_PROXY_VERIFY_IMMEDIATE=1` asks for immediate title-screen overlay proof.
    let immediate = std::env::var("MENYOO_DX12_PROXY_VERIFY_IMMEDIATE")
        .ok()
        .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
    if immediate {
        let dl = Instant::now() + Duration::from_secs(30);
        while Instant::now() < dl && !FIRST_PRESENT_LOGGED.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(150));
        }
        std::thread::sleep(Duration::from_secs(2));
    } else {
        let deadline = Instant::now() + Duration::from_secs(90);
        while Instant::now() < deadline {
            let ticks = menyoo_dx12::hook::tick_count();
            let stuff = menyoo_dx12::config::resolve_stuff_dir();
            let rvas = menyoo_dx12::trainer::RvaTable::load(&stuff);
            let has_ped = base != 0
                && rvas.local_player_ped != 0
                && menyoo_dx12::trainer::safe_read::<u64>(base + rvas.local_player_ped as usize)
                    .is_some_and(|p| p > 0x10000);
            if ticks >= 180 && has_ped {
                break;
            }
            std::thread::sleep(Duration::from_millis(300));
        }
        std::thread::sleep(Duration::from_secs(4));
    }

    const RB_LEFT: u32 = 0x800 | 0x100;
    const BTN_A: u32 = 0x4;
    let wait_png = |name: &str| -> bool {
        let p = dir.join(name);
        let _ = std::fs::remove_file(&p);
        menyoo_dx12::gpu::request_composited_png(p.clone());
        let dl = Instant::now() + Duration::from_secs(12);
        while Instant::now() < dl && menyoo_dx12::gpu::composited_png_pending() {
            std::thread::sleep(Duration::from_millis(80));
        }
        p.is_file() && std::fs::metadata(&p).map_or(false, |m| m.len() > 20_000)
    };

    // 1. Open with RB + D-Pad Left, release, capture GPU backbuffer PNG.
    let open1 = menyoo_dx12::feed_gamepad_buttons(RB_LEFT, true);
    let _ = menyoo_dx12::feed_gamepad_buttons(0, true);
    std::thread::sleep(Duration::from_millis(600));
    let png1 = wait_png("proxy_01_main.png");

    // 2. Press A to enter Players submenu (shows live XYZ & hook status), capture PNG.
    let _ = menyoo_dx12::feed_gamepad_buttons(BTN_A, true);
    let _ = menyoo_dx12::feed_gamepad_buttons(0, true);
    std::thread::sleep(Duration::from_millis(700));
    let png2 = wait_png("proxy_02_players.png");

    // 3. Close with RB + D-Pad Left, release, and re-open with RB + D-Pad Left!
    let closed = !menyoo_dx12::feed_gamepad_buttons(RB_LEFT, true);
    let _ = menyoo_dx12::feed_gamepad_buttons(0, true);
    let reopen = menyoo_dx12::feed_gamepad_buttons(RB_LEFT, true);
    let _ = menyoo_dx12::feed_gamepad_buttons(0, true);
    if immediate {
        // Leave Menyoo open briefly so external HWND window capture verifies actual screen presentation!
        std::thread::sleep(Duration::from_secs(8));
    }
    let _ = menyoo_dx12::feed_gamepad_buttons(RB_LEFT, true);
    let _ = menyoo_dx12::feed_gamepad_buttons(0, true);

    // 4. Optional First-Person Mode + Full New Features live GPU visual proof!
    let mut fp_report = String::new();
    if std::env::var_os("MENYOO_DX12_PROXY_PROBE_NEW5").is_some()
        && menyoo_dx12::hook::is_installed()
    {
        let stuff = menyoo_dx12::config::resolve_stuff_dir();
        let rvas = menyoo_dx12::trainer::RvaTable::load(&stuff);
        let fp_dl = Instant::now() + Duration::from_secs(75);
        while Instant::now() < fp_dl {
            if let Some((_, _, _, cam_p)) = menyoo_dx12::trainer::read_camera_mat34(base as u64, &rvas)
                && let Some(ped) = menyoo_dx12::trainer::safe_read::<u64>(base + rvas.local_player_ped as usize)
                && ped > 0x10000
                && let Some((_, _, _, ped_p)) = menyoo_dx12::trainer::read_entity_basis_and_pos(ped, &rvas)
            {
                let d2 = (cam_p[0] - ped_p[0]).powi(2)
                    + (cam_p[1] - ped_p[1]).powi(2)
                    + (cam_p[2] - ped_p[2]).powi(2);
                if d2 < 225.0 {
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(300));
        }
        std::thread::sleep(Duration::from_secs(5));

        let mut log = String::new();
        // Clear any spawn lean scenario & nudge ped slightly back onto the open floor for clear full-body shots!
        if let Some(ped) = menyoo_dx12::trainer::safe_read::<u64>(base + rvas.local_player_ped as usize)
            && ped > 0x10000
            && let Some((_, fwd, _, ppos)) = menyoo_dx12::trainer::read_entity_basis_and_pos(ped, &rvas)
        {
            let flen = fwd[0].hypot(fwd[1]).max(0.001);
            let target = [ppos[0] - (fwd[0] / flen) * 1.4, ppos[1] - (fwd[1] / flen) * 1.4, ppos[2] + 0.15];
            menyoo_dx12::hook::enqueue(menyoo_dx12::hook::MainThreadCmd::Teleport(target));
            std::thread::sleep(Duration::from_millis(900));
        }

        // 1. Baseline full-body shot + Production Fat & Muscle & Scale Verification!
        let classified = menyoo_dx12::trainer::classify_body_morph_axes(base as u64, &rvas);
        log.push_str(&format!(
            "classified_axes: fat={} belly={} muscle={} all={} presets={}\n",
            classified.fat_ids.len(),
            classified.belly_ids.len(),
            classified.muscle_ids.len(),
            classified.all_ids.len(),
            classified.presets.len(),
        ));
        let _ = wait_png("p3_00_base.png");
        // Max Fat (+1.50 Fat, 0.00 Muscle)
        menyoo_dx12::hook::enqueue(menyoo_dx12::hook::MainThreadCmd::ApplyBodyFatMuscle { fat: 1.50, muscle: 0.0 });
        std::thread::sleep(Duration::from_millis(700));
        let _ = wait_png("p3_fat_max.png");
        // Shredded / Max Muscle (-0.85 Fat, +1.50 Muscle)
        menyoo_dx12::hook::enqueue(menyoo_dx12::hook::MainThreadCmd::ApplyBodyFatMuscle { fat: -0.85, muscle: 1.50 });
        std::thread::sleep(Duration::from_millis(700));
        let _ = wait_png("p3_muscle_max.png");
        // Skinny (-1.20 Fat, 0.00 Muscle)
        menyoo_dx12::hook::enqueue(menyoo_dx12::hook::MainThreadCmd::ApplyBodyFatMuscle { fat: -1.20, muscle: 0.0 });
        std::thread::sleep(Duration::from_millis(700));
        let _ = wait_png("p3_skinny.png");
        // Giant Scale (1.28x) + Reset!
        menyoo_dx12::hook::enqueue(menyoo_dx12::hook::MainThreadCmd::SetPedPhysiqueScale(1.28));
        std::thread::sleep(Duration::from_millis(650));
        let _ = wait_png("p3_scale_giant.png");
        menyoo_dx12::hook::enqueue(menyoo_dx12::hook::MainThreadCmd::ResetBodyMorphs);
        std::thread::sleep(Duration::from_millis(550));

        // 2. Production LOD Scale (0.15x Low vs 2.50x High vs 1.00x Reset)
        menyoo_dx12::hook::enqueue(menyoo_dx12::hook::MainThreadCmd::SetLodScale(0.15));
        std::thread::sleep(Duration::from_millis(800));
        let lod_low_ok = wait_png("p3_lod_low.png");
        menyoo_dx12::hook::enqueue(menyoo_dx12::hook::MainThreadCmd::SetLodScale(2.50));
        std::thread::sleep(Duration::from_millis(800));
        let lod_high_ok = wait_png("p3_lod_high.png");
        menyoo_dx12::hook::enqueue(menyoo_dx12::hook::MainThreadCmd::SetLodScale(1.0));
        std::thread::sleep(Duration::from_millis(400));
        log.push_str(&format!("lod_low={lod_low_ok} lod_high={lod_high_ok}\n"));

        // 3. Production Outfit-by-Numeric-ID (`#15` -> black tee + blue shorts!)
        let outfits = menyoo_dx12::trainer::scan_live_player_outfits(base as u64, &rvas);
        log.push_str(&format!("live_outfits_count={}\n", outfits.len()));
        if let Some((idx, hash32)) = menyoo_dx12::trainer::resolve_outfit_id_input("#15", &outfits) {
            menyoo_dx12::hook::enqueue(menyoo_dx12::hook::MainThreadCmd::ApplyPedOutfitHandle(hash32));
            std::thread::sleep(Duration::from_millis(2100));
            let ok = wait_png("p3_outfit_id15.png");
            log.push_str(&format!("outfit_id_15: idx={idx:?} hash={hash32:#010x} png={ok}\n"));
        }

        // 4. Production Disable All NPCs + Traffic (verify 0 crashes & clean restore!)
        let prev_ex = menyoo_dx12::hook::active_loop_mask_ex();
        menyoo_dx12::hook::set_loop_mask_ex(
            prev_ex | menyoo_dx12::hook::LOOP_EX_DISABLE_NPCS | menyoo_dx12::hook::LOOP_EX_DISABLE_TRAFFIC,
        );
        std::thread::sleep(Duration::from_millis(900));
        menyoo_dx12::hook::set_loop_mask_ex(prev_ex);
        menyoo_dx12::hook::enqueue(menyoo_dx12::hook::MainThreadCmd::SetPedDensity(1.0));
        menyoo_dx12::hook::enqueue(menyoo_dx12::hook::MainThreadCmd::SetVehDensity(1.0));
        std::thread::sleep(Duration::from_millis(300));
        log.push_str("disable_npcs_traffic_ok=true\n");

        // 5. Production Player Skin Changer (swap to alternate player ped, scan its outfits, apply one, restore original!)
        let peds = menyoo_dx12::trainer::scan_live_ped_catalog(base as u64, &rvas);
        let cur_ped_before = menyoo_dx12::trainer::safe_read::<u64>(base + rvas.local_player_ped as usize).unwrap_or(0);
        let cur_h64 = (cur_ped_before > 0x10000)
            .then(|| menyoo_dx12::trainer::safe_read::<u64>((cur_ped_before + 0x20) as usize))
            .flatten()
            .filter(|&mi| mi > 0x10000)
            .and_then(|mi| menyoo_dx12::trainer::safe_read::<u64>((mi + 0x60) as usize))
            .unwrap_or(0);
        if let Some(target_skin) = peds.iter().find(|p| p.hash64 != 0 && p.hash64 != cur_h64 && p.name.contains("Player") && p.name.contains("Loaded")).cloned() {
            let seq0 = menyoo_dx12::hook::player_skin_swap_seq();
            menyoo_dx12::hook::enqueue(menyoo_dx12::hook::MainThreadCmd::SetPlayerSkinHash64(target_skin.hash64));
            let sdl = Instant::now() + Duration::from_secs(7);
            while Instant::now() < sdl && menyoo_dx12::hook::player_skin_swap_seq() == seq0 {
                std::thread::sleep(Duration::from_millis(120));
            }
            std::thread::sleep(Duration::from_millis(2200));
            let skin_ok = wait_png("p3_skin_alt_player.png");
            let alt_outfits = menyoo_dx12::trainer::scan_live_player_outfits(base as u64, &rvas);
            let mut alt_outfit_ok = false;
            if let Some(lo) = alt_outfits.get(10).or_else(|| alt_outfits.first()) {
                menyoo_dx12::hook::enqueue(menyoo_dx12::hook::MainThreadCmd::ApplyPedOutfitHandle(lo.handle));
                std::thread::sleep(Duration::from_millis(2100));
                alt_outfit_ok = wait_png("p3_skin_alt_outfit.png");
            }
            log.push_str(&format!(
                "skin_alt={} ({:#x}) png={skin_ok} alt_outfits={} alt_outfit_png={alt_outfit_ok}\n",
                target_skin.name,
                target_skin.hash64,
                alt_outfits.len(),
            ));
            let seq_r = menyoo_dx12::hook::player_skin_swap_seq();
            menyoo_dx12::hook::enqueue(menyoo_dx12::hook::MainThreadCmd::RestoreOriginalPlayerSkin);
            let rdl = Instant::now() + Duration::from_secs(7);
            while Instant::now() < rdl && menyoo_dx12::hook::player_skin_swap_seq() == seq_r {
                std::thread::sleep(Duration::from_millis(120));
            }
            std::thread::sleep(Duration::from_millis(1800));
            let rest_ok = wait_png("p3_skin_restored.png");
            log.push_str(&format!("skin_restored seq={} png={rest_ok}\n", menyoo_dx12::hook::player_skin_swap_seq()));
        }
        fp_report = log;
    } else if std::env::var_os("MENYOO_DX12_PROXY_VERIFY_FP").is_some()
        && menyoo_dx12::hook::is_installed()
    {
        // Wait until live 3rd-person gameplay begins (camera lands < 15m behind local player ped!).
        let stuff = menyoo_dx12::config::resolve_stuff_dir();
        let rvas = menyoo_dx12::trainer::RvaTable::load(&stuff);
        let fp_dl = Instant::now() + Duration::from_secs(75);
        while Instant::now() < fp_dl {
            if let Some((_, _, _, cam_p)) = menyoo_dx12::trainer::read_camera_mat34(base as u64, &rvas)
                && let Some(ped) = menyoo_dx12::trainer::safe_read::<u64>(base + rvas.local_player_ped as usize)
                && ped > 0x10000
                && let Some((_, _, _, ped_p)) = menyoo_dx12::trainer::read_entity_basis_and_pos(ped, &rvas)
            {
                let d2 = (cam_p[0] - ped_p[0]).powi(2)
                    + (cam_p[1] - ped_p[1]).powi(2)
                    + (cam_p[2] - ped_p[2]).powi(2);
                if d2 < 225.0 {
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(300));
        }
        // Let fade-in finish completely into bright daylight 3D gameplay!
        std::thread::sleep(Duration::from_secs(5));

        let read_ped_pos = || -> Option<[f32; 3]> {
            let ped = menyoo_dx12::trainer::safe_read::<u64>(base + rvas.local_player_ped as usize)?;
            (ped > 0x10000)
                .then(|| menyoo_dx12::trainer::read_entity_basis_and_pos(ped, &rvas).map(|t| t.3))
                .flatten()
        };
        let read_clock_paused = || -> u8 {
            if rvas.clock_pause_flag != 0 {
                menyoo_dx12::trainer::safe_read::<u8>(base + rvas.clock_pause_flag as usize).unwrap_or(255)
            } else {
                255
            }
        };

        // 4a. Third-Person baseline -> First-Person On-Foot -> Solo OFF Teardown Verify!
        let fp1 = wait_png("t01_third_person.png");
        let w0 = menyoo_dx12::hook::first_person_write_count();
        menyoo_dx12::hook::set_first_person_params(0.66, 0.14, 82.0, true, 0);
        let prev_ex = menyoo_dx12::hook::active_loop_mask_ex();
        menyoo_dx12::hook::set_loop_mask_ex(prev_ex | menyoo_dx12::hook::LOOP_EX_FIRST_PERSON);
        std::thread::sleep(Duration::from_millis(1200));
        let fp2 = wait_png("t02_first_person.png");
        let w1 = menyoo_dx12::hook::first_person_write_count();
        menyoo_dx12::hook::set_loop_mask_ex(prev_ex);
        std::thread::sleep(Duration::from_millis(900));
        let fp_restored = wait_png("t02b_fp_restored.png");

        // 4b. Detached Photo / Drone FreeCam (detach + rise +7.5m!)
        menyoo_dx12::hook::reset_detached_cam_seed();
        menyoo_dx12::hook::set_loop_mask_ex(prev_ex | menyoo_dx12::hook::LOOP_EX_DETACHED_CAM);
        std::thread::sleep(Duration::from_millis(500));
        let det_seeded = menyoo_dx12::hook::detached_cam_pos().is_some();
        let det_nudged = menyoo_dx12::hook::nudge_detached_cam(0.0, 0.0, 7.5);
        std::thread::sleep(Duration::from_millis(700));
        let fp_det = wait_png("t03_detached_photo_cam.png");
        menyoo_dx12::hook::set_loop_mask_ex(prev_ex);
        std::thread::sleep(Duration::from_millis(600));

        // 4c. Freeze World (Mannequin Photo Mode) ON -> verify clock=1 -> Solo OFF -> verify clock=0!
        menyoo_dx12::hook::set_loop_mask_ex(prev_ex | menyoo_dx12::hook::LOOP_EX_FREEZE_WORLD);
        std::thread::sleep(Duration::from_millis(600));
        let freeze_clk_on = read_clock_paused();
        menyoo_dx12::hook::set_loop_mask_ex(prev_ex);
        std::thread::sleep(Duration::from_millis(700));
        let freeze_clk_off = read_clock_paused();

        // 4d. Enable Player God Mode, then test Grapple Pull + Orbital Strike + Hulk Ground Slam!
        menyoo_dx12::hook::enqueue(menyoo_dx12::hook::MainThreadCmd::SetPlayerGodMode(true));
        std::thread::sleep(Duration::from_millis(300));
        let exec_before = menyoo_dx12::hook::executed_count();

        let pos_before_grapple = read_ped_pos();
        for _ in 0..8 {
            menyoo_dx12::hook::enqueue(menyoo_dx12::hook::MainThreadCmd::GrapplePullNow);
            std::thread::sleep(Duration::from_millis(75));
        }
        std::thread::sleep(Duration::from_millis(350));
        let pos_after_grapple = read_ped_pos();
        let grapple_dist = match (pos_before_grapple, pos_after_grapple) {
            (Some(a), Some(b)) => ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2) + (b[2] - a[2]).powi(2)).sqrt(),
            _ => 0.0,
        };

        menyoo_dx12::hook::enqueue(menyoo_dx12::hook::MainThreadCmd::OrbitalStrikeAtCrosshair);
        std::thread::sleep(Duration::from_millis(350));
        let fp_orb = wait_png("t04_orbital_strike.png");

        menyoo_dx12::hook::enqueue(menyoo_dx12::hook::MainThreadCmd::HulkGroundSlam);
        std::thread::sleep(Duration::from_millis(500));

        // 4e. Steal Nearest Car FIRST (before blowing up nearby cars!) + Vehicle Driver & Hood First-Person POV!
        let nearby_veh_count = read_ped_pos()
            .map(|p| {
                menyoo_dx12::trainer::find_nearby_entities_in_pool(
                    base as u64,
                    &rvas,
                    rvas.vehicle_pool,
                    p,
                    220.0,
                    &[],
                    16,
                )
                .len()
            })
            .unwrap_or(0);
        menyoo_dx12::hook::enqueue(menyoo_dx12::hook::MainThreadCmd::StealNearestVehicle);
        std::thread::sleep(Duration::from_millis(2000));
        let in_veh_after_steal = rvas.current_vehicle != 0
            && menyoo_dx12::trainer::safe_read::<u64>(base + rvas.current_vehicle as usize)
                .is_some_and(|v| v > 0x10000);
        // Capture Vehicle Driver-Seat First-Person (mode=0) AND Hood Cam (mode=1)!
        menyoo_dx12::hook::set_first_person_params(0.66, 0.14, 82.0, true, 0);
        menyoo_dx12::hook::set_loop_mask_ex(prev_ex | menyoo_dx12::hook::LOOP_EX_FIRST_PERSON);
        std::thread::sleep(Duration::from_millis(1200));
        let fp_veh_driver = wait_png("t05_vehicle_driver_fp.png");
        menyoo_dx12::hook::set_first_person_params(0.66, 0.14, 82.0, true, 1);
        std::thread::sleep(Duration::from_millis(700));
        let fp_veh_hood = wait_png("t06_vehicle_hood_fp.png");
        menyoo_dx12::hook::set_loop_mask_ex(prev_ex);
        std::thread::sleep(Duration::from_millis(500));

        // 4f. Mayhem Traffic + Launch Looked-At Car + Explode Looked-At Car!
        menyoo_dx12::hook::set_loop_mask_ex(prev_ex | menyoo_dx12::hook::LOOP_EX_MAYHEM_TRAFFIC);
        std::thread::sleep(Duration::from_millis(800));
        menyoo_dx12::hook::enqueue(menyoo_dx12::hook::MainThreadCmd::LaunchLookedAtVehicle);
        std::thread::sleep(Duration::from_millis(300));
        menyoo_dx12::hook::enqueue(menyoo_dx12::hook::MainThreadCmd::ExplodeLookedAtVehicle);
        std::thread::sleep(Duration::from_millis(450));
        menyoo_dx12::hook::set_loop_mask_ex(prev_ex);
        std::thread::sleep(Duration::from_millis(400));
        let exec_after = menyoo_dx12::hook::executed_count();

        fp_report = format!(
            "fp1={fp1}\nfp2={fp2}\nfp_restored={fp_restored}\nfp_writes={}\ndet_seeded={det_seeded}\ndet_nudged={det_nudged}\nfp_det={fp_det}\nfreeze_clk_on={freeze_clk_on}\nfreeze_clk_off={freeze_clk_off}\ngrapple_dist_m={grapple_dist:.2}\nfp_orb={fp_orb}\nnearby_veh_count={nearby_veh_count}\nin_veh_after_steal={in_veh_after_steal}\nfp_veh_driver={fp_veh_driver}\nfp_veh_hood={fp_veh_hood}\ncmds_executed={}\n",
            w1.saturating_sub(w0),
            exec_after.saturating_sub(exec_before),
        );
    }

    let report = format!(
        "base={base:#x}\nhook_installed={}\nticks={}\nrb_left_open1={open1}\nrb_left_close={closed}\nrb_left_reopen={reopen}\npng1={png1}\npng2={png2}\n{fp_report}",
        menyoo_dx12::hook::is_installed(),
        menyoo_dx12::hook::tick_count(),
    );
    let _ = std::fs::write(dir.join("proxy_verify.txt"), report);
}



fn try_register_dx12_swapchain(sc_raw: *mut c_void, device_or_queue: *mut c_void, hwnd: HWND) {
    // Only attach to DirectX 12 swapchains whose `pDevice` is a DIRECT `ID3D12CommandQueue`
    // (leaves D3D11/D3D10/compute/copy callers 100% untouched!).
    // If Streamline (`sl.interposer.dll`) wrapped `pDevice`, safely unwrap to the native queue with RAII COM refcounting!
    let Some(dev_unk) = (unsafe { IUnknown::from_raw_borrowed(&device_or_queue) }) else {
        return;
    };
    let unwrapped_q_unk = try_unwrap_streamline_iface(dev_unk);
    let sl_q_unwrapped = unwrapped_q_unk.is_some();
    if sl_q_unwrapped && !DIAG_SL_UNWRAP_LOGGED.swap(true, Ordering::Relaxed) {
        proxy_log("[Menyoo DX12] Unwrapped Streamline proxy ID3D12CommandQueue via IID_STREAMLINE_BASE.");
    }
    let q_unk_ref: &IUnknown = unwrapped_q_unk.as_ref().unwrap_or(dev_unk);
    let Ok(queue) = q_unk_ref.cast::<ID3D12CommandQueue>() else {
        if !NON_DX12_LOGGED.swap(true, Ordering::Relaxed) {
            proxy_log("[Menyoo DX12] Skipped non-DX12 swapchain (device is not ID3D12CommandQueue — e.g. D3D11/WebView2 GUI launcher). If this is a launcher UI, install dxgi.dll next to the actual DirectX 12 engine/game .exe instead.");
        }
        return;
    };
    let q_type = unsafe { queue.GetDesc().Type };
    if q_type != D3D12_COMMAND_LIST_TYPE_DIRECT {
        if !NON_DIRECT_LOGGED.swap(true, Ordering::Relaxed) {
            proxy_log(&format!(
                "[Menyoo DX12] Skipped non-DIRECT D3D12 command queue swapchain (type={}).",
                q_type.0
            ));
        }
        return;
    }
    let mut device_opt: Option<ID3D12Device> = None;
    if let Err(e) = unsafe { queue.GetDevice(&mut device_opt) } {
        proxy_log(&format!("[Menyoo DX12] Failed queue.GetDevice(ID3D12Device): {e}"));
        return;
    }
    let Some(raw_device) = device_opt else {
        proxy_log("[Menyoo DX12] queue.GetDevice returned null ID3D12Device.");
        return;
    };
    let (device, sl_dev_unwrapped) = if let Some(unwrapped_dev) = try_unwrap_streamline_iface(&raw_device) {
        (unwrapped_dev, true)
    } else {
        (raw_device, false)
    };
    let Some(sc_unk) = (unsafe { IUnknown::from_raw_borrowed(&sc_raw) }) else {
        return;
    };
    let Ok(swapchain3) = sc_unk.cast::<IDXGISwapChain3>() else {
        proxy_log("[Menyoo DX12] SwapChain does not support IDXGISwapChain3; skipping overlay attach.");
        return;
    };
    let canon_key = sc_unk
        .cast::<IUnknown>()
        .map_or(sc_raw as usize, |u| u.as_raw() as usize);

    boot_menyoo_proxy_once();

    // Create isolated command allocators, list & fence so we never interfere with host lists.
    let mut allocs_vec = Vec::with_capacity(NUM_ALLOCS);
    for i in 0..NUM_ALLOCS {
        match unsafe {
            device.CreateCommandAllocator::<ID3D12CommandAllocator>(D3D12_COMMAND_LIST_TYPE_DIRECT)
        } {
            Ok(a) => allocs_vec.push(a),
            Err(e) => {
                proxy_log(&format!("[Menyoo DX12] Failed CreateCommandAllocator[{i}]: {e}"));
                return;
            }
        }
    }
    let Ok(allocs): Result<[ID3D12CommandAllocator; NUM_ALLOCS], _> = allocs_vec.try_into() else {
        return;
    };
    let cmd_list = match unsafe {
        device.CreateCommandList::<_, _, ID3D12GraphicsCommandList>(
            0,
            D3D12_COMMAND_LIST_TYPE_DIRECT,
            &allocs[0],
            None,
        )
    } {
        Ok(cl) => cl,
        Err(e) => {
            proxy_log(&format!("[Menyoo DX12] Failed CreateCommandList: {e}"));
            return;
        }
    };
    let _ = unsafe { cmd_list.Close() };
    let fence = match unsafe { device.CreateFence::<ID3D12Fence>(0, D3D12_FENCE_FLAG_NONE) } {
        Ok(f) => f,
        Err(e) => {
            proxy_log(&format!("[Menyoo DX12] Failed CreateFence: {e}"));
            return;
        }
    };
    let ev_raw = unsafe { CreateEventW(std::ptr::null(), 0, 0, std::ptr::null()) };
    if ev_raw.is_null() {
        proxy_log("[Menyoo DX12] Failed CreateEventW for overlay fence.");
        return;
    }

    // If the caller created via CoreWindow or without passing HWND, still attempt `GetHwnd()`.
    let hwnd = if !hwnd.is_null() {
        hwnd
    } else if let Ok(sc1) = sc_unk.cast::<IDXGISwapChain1>() {
        unsafe { sc1.GetHwnd().map_or(std::ptr::null_mut(), |h| h.0 as HWND) }
    } else {
        std::ptr::null_mut()
    };
    if !hwnd.is_null() {
        install_wheel_subclass(hwnd);
    }

    // Hook IDXGISwapChain::Present (8), ResizeBuffers (13), Present1 (22), ResizeBuffers1 (39)
    // across ALL distinct COM tear-off / wrapper vtables (`sc_raw`, `IDXGISwapChain1`, `IDXGISwapChain3`)
    // so Streamline (`sl::DXGISwapChain`) & AMD FSR3 (`DXGISwapChain3FSR`) can never bypass `Present`!
    let sc1_opt = sc_unk.cast::<IDXGISwapChain1>().ok();
    let sc1_raw = sc1_opt.as_ref().map_or(0usize, |s| s.as_raw() as usize);
    if let Ok(mut hooks) = vtable_hooks().lock() {
        let mut hook_present_resize = |vt: *mut usize, has_present1: bool, has_resize1: bool| {
            if vt.is_null() {
                return;
            }
            let vt_key = vt as usize;
            if !hooks.sc_present.contains_key(&vt_key) {
                if let Some(orig) =
                    unsafe { patch_vtable_slot(vt, 8, hooked_present as *const () as usize) }
                {
                    hooks.sc_present.insert(vt_key, orig);
                    if FAST_PRESENT_VT.load(Ordering::Relaxed) == 0 {
                        FAST_PRESENT_FN.store(orig, Ordering::Relaxed);
                        FAST_PRESENT_VT.store(vt_key, Ordering::Release);
                    }
                }
            }
            if !hooks.sc_resize.contains_key(&vt_key) {
                if let Some(orig) =
                    unsafe { patch_vtable_slot(vt, 13, hooked_resize_buffers as *const () as usize) }
                {
                    hooks.sc_resize.insert(vt_key, orig);
                }
            }
            if has_present1 && !hooks.sc_present1.contains_key(&vt_key) {
                if let Some(orig) =
                    unsafe { patch_vtable_slot(vt, 22, hooked_present1 as *const () as usize) }
                {
                    hooks.sc_present1.insert(vt_key, orig);
                    if FAST_PRESENT1_VT.load(Ordering::Relaxed) == 0 {
                        FAST_PRESENT1_FN.store(orig, Ordering::Relaxed);
                        FAST_PRESENT1_VT.store(vt_key, Ordering::Release);
                    }
                }
            }
            if has_resize1 && !hooks.sc_resize1.contains_key(&vt_key) {
                if let Some(orig) =
                    unsafe { patch_vtable_slot(vt, 39, hooked_resize_buffers1 as *const () as usize) }
                {
                    hooks.sc_resize1.insert(vt_key, orig);
                }
            }
        };

        let vt = unsafe { *(sc_raw as *const *mut usize) };
        hook_present_resize(vt, false, false);
        if let Some(ref sc1) = sc1_opt {
            let vt1 = unsafe { *(sc1.as_raw() as *const *mut usize) };
            hook_present_resize(vt1, true, false);
        }
        let vt3 = unsafe { *(swapchain3.as_raw() as *const *mut usize) };
        hook_present_resize(vt3, true, true);
    }
    drop(sc1_opt);

    let adapter3 = query_adapter3_for_device(&device);
    let sc3_raw = swapchain3.as_raw() as usize;
    drop(swapchain3); // Never hold a strong COM ref on the game's swapchain!
    let now = Instant::now();
    let hwnd_key = hwnd as usize;
    // Wrap `ev_raw` in RAII `SwapChainOverlayCtx` BEFORE locking `SWAPCHAINS` so `CloseHandle`
    // is guaranteed on every error path (zero Win32 HANDLE leaks!).
    let new_ctx = SwapChainOverlayCtx {
        hwnd: hwnd_key,
        device,
        queue,
        adapter3,
        allocs,
        alloc_fence: [0; NUM_ALLOCS],
        cmd_list,
        fence,
        fence_val: 0,
        fence_event: HANDLE(ev_raw),
        frame_idx: 0,
        fps_last_time: now,
        fps_frames: 0,
        mem_last_time: now - Duration::from_secs(1),
    };
    let mut evicted: Vec<(SwapChainOverlayCtx, bool)> = Vec::new();
    if let Ok(mut reg) = swapchains().lock() {
        let mut stale_ctxs: Vec<SwapChainOverlayCtx> = Vec::new();
        // Evict any superseded swapchain context on the same HWND (e.g. resolution/HDR/device recreate)
        // so old GPU allocators, fence handles & device refs are freed cleanly.
        if hwnd_key != 0 {
            let stale_keys: Vec<usize> = reg
                .ctxs
                .iter()
                .filter_map(|(&k, v)| (v.hwnd == hwnd_key && k != canon_key).then_some(k))
                .collect();
            for k in stale_keys {
                if let Some(old) = reg.ctxs.remove(&k) {
                    stale_ctxs.push(old);
                }
                reg.aliases.retain(|_, v| *v != k);
            }
        }
        reg.aliases.insert(sc_raw as usize, canon_key);
        if sc1_raw != 0 {
            reg.aliases.insert(sc1_raw, canon_key);
        }
        reg.aliases.insert(sc3_raw, canon_key);
        if let Some(replaced) = reg.ctxs.insert(canon_key, new_ctx) {
            stale_ctxs.push(replaced);
        }
        for old in stale_ctxs {
            let old_dev = old.device.as_raw() as usize;
            let dev_still_live = reg
                .ctxs
                .values()
                .any(|c| (c.device.as_raw() as usize) == old_dev);
            evicted.push((old, dev_still_live));
        }
        proxy_log(&format!(
            "[Menyoo DX12] SwapChain registered: sc=0x{:X} canon=0x{:X} hwnd=0x{:X} sl_q={} sl_dev={} ctxs={}",
            sc_raw as usize,
            canon_key,
            hwnd_key,
            sl_q_unwrapped,
            sl_dev_unwrapped,
            reg.ctxs.len(),
        ));
    }
    // Drain & release evicted contexts outside the `SWAPCHAINS` mutex; if their `ID3D12Device`
    // has no remaining swapchains, reclaim its `GpuSurface`, PSOs & scratch VRAM immediately!
    for (old_ctx, dev_still_live) in evicted {
        let old_dev = old_ctx.device.as_raw() as usize;
        drop(old_ctx); // Waits GPU idle & closes `fence_event` HANDLE cleanly.
        if dev_still_live {
            menyoo_dx12::gpu::on_swapchain_resize(old_dev);
            menyoo_dx12::d3d12_quad::on_swapchain_resize(old_dev);
        } else {
            menyoo_dx12::gpu::release_device_resources(old_dev);
            menyoo_dx12::d3d12_quad::release_device_resources(old_dev);
        }
    }
}

fn transition_barrier(
    res: &ID3D12Resource,
    before: D3D12_RESOURCE_STATES,
    after: D3D12_RESOURCE_STATES,
) -> D3D12_RESOURCE_BARRIER {
    D3D12_RESOURCE_BARRIER {
        Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
        Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
        Anonymous: D3D12_RESOURCE_BARRIER_0 {
            Transition: std::mem::ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                pResource: std::mem::ManuallyDrop::new(Some(res.clone())),
                Subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
                StateBefore: before,
                StateAfter: after,
            }),
        },
    }
}

fn try_reclaim_idle_overlay_surface(sc_raw: *mut c_void) {
    let Some(lock) = SWAPCHAINS.get() else {
        return;
    };
    let Ok(mut reg) = lock.try_lock() else {
        return;
    };
    let Some(key) = reg.resolve_key(sc_raw) else {
        return;
    };
    let Some(dev_ptr) = reg.ctxs.get(&key).map(|c| c.device.as_raw() as usize) else {
        return;
    };
    // Strictly non-blocking GPU retirement check across ALL swapchains sharing `dev_ptr`!
    let all_retired = reg
        .ctxs
        .values()
        .filter(|c| (c.device.as_raw() as usize) == dev_ptr)
        .all(|c| {
            c.fence_val == 0 || {
                let done = unsafe { c.fence.GetCompletedValue() };
                done == u64::MAX || done >= c.fence_val
            }
        });
    drop(reg);
    if all_retired {
        menyoo_dx12::gpu::release_idle_surface(dev_ptr);
        OVERLAY_IDLE_SINCE_FRAME.store(0, Ordering::Relaxed);
    }
}

fn composite_on_swapchain(sc_raw: *mut c_void) -> bool {
    menyoo_dx12::note_present_frame();
    if !FIRST_PRESENT_LOGGED.load(Ordering::Relaxed)
        && !FIRST_PRESENT_LOGGED.swap(true, Ordering::AcqRel)
    {
        // Re-scan lazily loaded input DLLs (e.g. SDL3.dll / SDL2.dll loaded after DXGI attach).
        scan_late_input_modules_and_log();
        proxy_log("[Menyoo DX12] SwapChain Present active — overlay ready! Press your open key (default F7) or RB + D-Pad Left.");
    }

    let want_postfx = menyoo_dx12::live_postfx_params().is_some();
    let want_overlay = menyoo_dx12::has_overlay_to_draw();
    let want_fps = menyoo_dx12::wants_fps_telemetry();
    // Whenever no 2D overlay/HUD is visible (even if Vision Hax Post-FX or FPS Telemetry is active),
    // reclaim the idle `GpuSurface` (~24.9 MB VRAM -> 0.0 MB) after `OVERLAY_IDLE_RECLAIM_FRAMES`.
    if !want_overlay {
        if menyoo_dx12::gpu::has_live_surface() {
            let cur_frame = menyoo_dx12::menu::BRIDGE.frame_count.load(Ordering::Relaxed);
            let idle_since = OVERLAY_IDLE_SINCE_FRAME.load(Ordering::Relaxed);
            if idle_since == 0 {
                OVERLAY_IDLE_SINCE_FRAME.store(cur_frame.max(1), Ordering::Relaxed);
            } else if cur_frame.saturating_sub(idle_since) >= OVERLAY_IDLE_RECLAIM_FRAMES {
                try_reclaim_idle_overlay_surface(sc_raw);
            }
        }
    } else if OVERLAY_IDLE_SINCE_FRAME.load(Ordering::Relaxed) != 0 {
        OVERLAY_IDLE_SINCE_FRAME.store(0, Ordering::Relaxed);
    }
    // Ultra-fast 0.00 ms closed-menu passthrough: ZERO mutex locks, ZERO OS memory queries,
    // and ZERO Direct-queue `ExecuteCommandLists` / `Signal` submits (preserves Smooth Motion / FG!).
    if !want_postfx && !want_overlay && !want_fps {
        return true;
    }

    let Ok(mut reg) = swapchains().lock() else {
        return false;
    };
    let Some(key) = reg.resolve_key(sc_raw) else {
        if !DIAG_RESOLVE_MISS_LOGGED.swap(true, Ordering::Relaxed) {
            proxy_log(&format!(
                "[Menyoo DX12] Present skipped: swapchain 0x{:X} not in registry (ctxs={}, layers={}).",
                sc_raw as usize,
                reg.ctxs.len(),
                detect_loaded_graphics_layers(),
            ));
        }
        return false;
    };
    let Some(ctx) = reg.ctxs.get_mut(&key) else {
        return false;
    };

    if want_fps {
        // Keep live FPS, frametime (and VRAM/RAM strictly when menu or telemetry HUD is active) accurate!
        ctx.fps_frames = ctx.fps_frames.saturating_add(1);
        let elapsed = ctx.fps_last_time.elapsed();
        if elapsed >= Duration::from_millis(250) {
            let secs = elapsed.as_secs_f32().max(0.001);
            let fps = ctx.fps_frames as f32 / secs;
            let frame_ms = 1000.0 / fps.max(0.1);
            let mut snap = menyoo_dx12::host_bridge::latest_perf();
            snap.fps = fps;
            snap.frame_ms = frame_ms;
            if menyoo_dx12::wants_memory_telemetry()
                && ctx.mem_last_time.elapsed() >= Duration::from_millis(500)
            {
                if let Some(ref adapter) = ctx.adapter3 {
                    let mut vmi = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
                    if unsafe {
                        adapter.QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &mut vmi)
                    }
                    .is_ok()
                    {
                        snap.vram_used_mb = (vmi.CurrentUsage / (1024 * 1024)) as u32;
                        snap.vram_budget_mb = (vmi.Budget / (1024 * 1024)) as u32;
                    }
                }
                snap.ram_ws_mb = query_process_ram_mb();
                ctx.mem_last_time = Instant::now();
            }
            menyoo_dx12::host_bridge::update_perf(snap);
            ctx.fps_last_time = Instant::now();
            ctx.fps_frames = 0;
        }
    }

    if !want_postfx && !want_overlay {
        return true;
    }

    let slot = ctx.frame_idx % NUM_ALLOCS;
    ctx.wait_for(ctx.alloc_fence[slot]);

    let Some(sc_unk) = (unsafe { IUnknown::from_raw_borrowed(&sc_raw) }) else {
        return true;
    };
    let Ok(swapchain3) = sc_unk.cast::<IDXGISwapChain3>() else {
        return true;
    };
    let back_idx = unsafe { swapchain3.GetCurrentBackBufferIndex() };
    let raw_back = match unsafe { swapchain3.GetBuffer::<ID3D12Resource>(back_idx) } {
        Ok(b) => b,
        Err(e) => {
            if !DIAG_GETBUF_ERR_LOGGED.swap(true, Ordering::Relaxed) {
                proxy_log(&format!("[Menyoo DX12] swapchain3.GetBuffer({back_idx}) failed: {e}"));
            }
            return true;
        }
    };
    let (back, sl_back_unwrapped) = if let Some(unwrapped_res) = try_unwrap_streamline_iface(&raw_back) {
        if !DIAG_SL_BACK_UNWRAP_LOGGED.swap(true, Ordering::Relaxed) {
            proxy_log("[Menyoo DX12] Unwrapped Streamline proxy backbuffer ID3D12Resource via IID_STREAMLINE_BASE.");
        }
        (unwrapped_res, true)
    } else {
        (raw_back, false)
    };
    let desc = unsafe { back.GetDesc() };
    let format = menyoo_dx12::d3d12_quad::normalize_rtv_format(desc.Format);
    let size = (desc.Width as u32, desc.Height);
    if size.0 == 0 || size.1 == 0 {
        return true;
    }

    if let Err(e) = unsafe { ctx.allocs[slot].Reset() } {
        if !DIAG_RESET_ERR_LOGGED.swap(true, Ordering::Relaxed) {
            proxy_log(&format!("[Menyoo DX12] CommandAllocator.Reset failed: {e}"));
        }
        return true;
    }
    if let Err(e) = unsafe { ctx.cmd_list.Reset(&ctx.allocs[slot], None) } {
        if !DIAG_RESET_ERR_LOGGED.swap(true, Ordering::Relaxed) {
            proxy_log(&format!("[Menyoo DX12] CommandList.Reset failed: {e}"));
        }
        return true;
    }

    let mut b_in = transition_barrier(&back, D3D12_RESOURCE_STATE_PRESENT, D3D12_RESOURCE_STATE_RENDER_TARGET);
    unsafe {
        ctx.cmd_list.ResourceBarrier(std::slice::from_ref(&b_in));
        std::mem::ManuallyDrop::drop(&mut (*b_in.Anonymous.Transition).pResource);
    }

    let mut drew = false;
    if want_postfx {
        drew |= menyoo_dx12::record_present_postfx(&ctx.device, &ctx.cmd_list, &back, format);
    }
    if want_overlay {
        let ov_ok = menyoo_dx12::record_present_overlay(&ctx.device, &ctx.cmd_list, &back, format, size);
        // Only log an error when `has_overlay_to_draw()` is STILL true (avoids false positives on
        // natural startup-toast timeout where `has_visible_hud()` flipped false inside `tick_animations`).
        if !ov_ok
            && menyoo_dx12::has_overlay_to_draw()
            && !DIAG_OVERLAY_FAIL_LOGGED.swap(true, Ordering::Relaxed)
        {
            proxy_log(&format!(
                "[Menyoo DX12] ERROR: record_present_overlay returned false (raw_fmt={} norm_fmt={} size={}x{} back_idx={} sl_back={})",
                desc.Format.0, format.0, size.0, size.1, back_idx, sl_back_unwrapped
            ));
        }
        drew |= ov_ok;
    }

    let mut b_out = transition_barrier(&back, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_PRESENT);
    unsafe {
        ctx.cmd_list.ResourceBarrier(std::slice::from_ref(&b_out));
        std::mem::ManuallyDrop::drop(&mut (*b_out.Anonymous.Transition).pResource);
    }

    let close_res = unsafe { ctx.cmd_list.Close() };
    if let Err(ref e) = close_res {
        if !DIAG_CLOSE_ERR_LOGGED.swap(true, Ordering::Relaxed) {
            proxy_log(&format!("[Menyoo DX12] ERROR: CommandList.Close failed: {e}"));
        }
    }
    if want_overlay && !DIAG_FIRST_DRAW_LOGGED.swap(true, Ordering::Relaxed) {
        proxy_log(&format!(
            "[Menyoo DX12] First overlay composite: sc=0x{:X} back_idx={} fmt={}->{} size={}x{} sl_back={} drew={} close_ok={}",
            sc_raw as usize,
            back_idx,
            desc.Format.0,
            format.0,
            size.0,
            size.1,
            sl_back_unwrapped,
            drew,
            close_res.is_ok(),
        ));
    }
    if want_overlay && menyoo_dx12::is_open() && !DIAG_FIRST_MENU_OPEN_DRAW_LOGGED.swap(true, Ordering::Relaxed) {
        proxy_log(&format!(
            "[Menyoo DX12] First open-menu frame drawn: sc=0x{:X} back_idx={} fmt={}->{} size={}x{} drew={} close_ok={}",
            sc_raw as usize,
            back_idx,
            desc.Format.0,
            format.0,
            size.0,
            size.1,
            drew,
            close_res.is_ok(),
        ));
    }
    if close_res.is_ok() && drew {
        let lists: [Option<ID3D12CommandList>; 1] = [Some(ctx.cmd_list.clone().into())];
        unsafe { ctx.queue.ExecuteCommandLists(&lists) };
        let next_val = ctx.fence_val.wrapping_add(1).max(1);
        // Only commit `fence_val` / `alloc_fence[slot]` if `Signal` succeeded; otherwise a TDR or
        // interposer queue reset could leave `alloc_fence` waiting on an unsignaled fence forever!
        if unsafe { ctx.queue.Signal(&ctx.fence, next_val) }.is_ok() {
            ctx.fence_val = next_val;
            ctx.alloc_fence[slot] = next_val;
            ctx.frame_idx = ctx.frame_idx.wrapping_add(1);
        }
    }
    true
}

/// Hybrid sleep + micro-spin frame pacer honoring Menyoo's universal Frame Rate Cap
/// across every DirectX 12 title. Called after `Present` with zero locks held.
fn pace_fps_cap() {
    let cap = menyoo_dx12::fps_cap();
    if cap == 0 {
        LAST_FRAME_END.with(|c| {
            if c.get().is_some() {
                c.set(None);
            }
        });
        return;
    }
    let target = Duration::from_nanos(1_000_000_000 / u64::from(cap.max(1)));
    let now = Instant::now();
    let prev = LAST_FRAME_END.with(|c| c.get());
    if let Some(prev) = prev {
        let deadline = prev + target;
        if deadline > now {
            let rem = deadline - now;
            if rem > Duration::from_millis(2) {
                std::thread::sleep(rem - Duration::from_millis(2));
            }
            while Instant::now() < deadline {
                std::hint::spin_loop();
            }
        }
    }
    LAST_FRAME_END.with(|c| c.set(Some(Instant::now())));
}

const DXGI_PRESENT_TEST_FLAG: u32 = 0x1;

unsafe extern "system" fn hooked_present(
    this: *mut c_void,
    sync_interval: u32,
    flags: u32,
) -> HRESULT {
    let vt_key = unsafe { *(this as *const usize) };
    let orig_ptr = if FAST_PRESENT_VT.load(Ordering::Acquire) == vt_key {
        FAST_PRESENT_FN.load(Ordering::Relaxed)
    } else {
        vtable_hooks()
            .lock()
            .ok()
            .and_then(|h| h.sc_present.get(&vt_key).copied())
            .unwrap_or(0)
    };
    if orig_ptr == 0 {
        return HRESULT(-2147467259i32);
    }
    let orig: PresentFn = unsafe { std::mem::transmute(orig_ptr) };

    let is_test = (flags & DXGI_PRESENT_TEST_FLAG) != 0;
    let was_in = IN_PRESENT.with(|c| c.get());
    let mut matched = false;
    if !was_in && !is_test {
        IN_PRESENT.with(|c| c.set(true));
        matched = composite_on_swapchain(this);
        if !matched {
            IN_PRESENT.with(|c| c.set(false));
        }
    }
    let hr = unsafe { orig(this, sync_interval, flags) };
    if matched {
        IN_PRESENT.with(|c| c.set(was_in));
    }
    if !was_in && !is_test && hr.is_ok() {
        pace_fps_cap();
    }
    hr
}

unsafe extern "system" fn hooked_present1(
    this: *mut c_void,
    sync_interval: u32,
    flags: u32,
    present_params: *const DXGI_PRESENT_PARAMETERS,
) -> HRESULT {
    let vt_key = unsafe { *(this as *const usize) };
    let orig_ptr = if FAST_PRESENT1_VT.load(Ordering::Acquire) == vt_key {
        FAST_PRESENT1_FN.load(Ordering::Relaxed)
    } else {
        vtable_hooks()
            .lock()
            .ok()
            .and_then(|h| h.sc_present1.get(&vt_key).copied())
            .unwrap_or(0)
    };
    if orig_ptr == 0 {
        return HRESULT(-2147467259i32);
    }
    let orig: Present1Fn = unsafe { std::mem::transmute(orig_ptr) };

    let is_test = (flags & DXGI_PRESENT_TEST_FLAG) != 0;
    let was_in = IN_PRESENT.with(|c| c.get());
    let mut matched = false;
    if !was_in && !is_test {
        IN_PRESENT.with(|c| c.set(true));
        matched = composite_on_swapchain(this);
        if !matched {
            IN_PRESENT.with(|c| c.set(false));
        }
    }
    let hr = unsafe { orig(this, sync_interval, flags, present_params) };
    if matched {
        IN_PRESENT.with(|c| c.set(was_in));
    }
    if !was_in && !is_test && hr.is_ok() {
        pace_fps_cap();
    }
    hr
}

fn drain_swapchain_before_resize(sc_raw: *mut c_void) {
    let mut drained_dev = 0usize;
    if let Ok(mut reg) = swapchains().lock()
        && let Some(key) = reg.resolve_key(sc_raw)
        && let Some(ctx) = reg.ctxs.get(&key)
    {
        ctx.wait_idle();
        drained_dev = ctx.device.as_raw() as usize;
    }
    if drained_dev != 0 {
        // GPU work on this queue is 100% retired: flush any completed readback snapshot and drop
        // old-resolution Post-FX scratch textures BEFORE DXGI reallocates swapchain backbuffers!
        OVERLAY_IDLE_SINCE_FRAME.store(0, Ordering::Relaxed);
        menyoo_dx12::gpu::on_swapchain_resize(drained_dev);
        menyoo_dx12::d3d12_quad::on_swapchain_resize(drained_dev);
    }
}

unsafe extern "system" fn hooked_resize_buffers(
    this: *mut c_void,
    buffer_count: u32,
    width: u32,
    height: u32,
    new_format: DXGI_FORMAT,
    flags: u32,
) -> HRESULT {
    drain_swapchain_before_resize(this);
    let vt_key = unsafe { *(this as *const usize) };
    let orig_ptr = vtable_hooks()
        .lock()
        .ok()
        .and_then(|h| h.sc_resize.get(&vt_key).copied())
        .unwrap_or(0);
    if orig_ptr == 0 {
        return HRESULT(-2147467259i32);
    }
    let orig: ResizeBuffersFn = unsafe { std::mem::transmute(orig_ptr) };
    unsafe { orig(this, buffer_count, width, height, new_format, flags) }
}

unsafe extern "system" fn hooked_resize_buffers1(
    this: *mut c_void,
    buffer_count: u32,
    width: u32,
    height: u32,
    new_format: DXGI_FORMAT,
    swapchain_flags: u32,
    p_creation_node_mask: *const u32,
    pp_present_queue: *const *mut c_void,
) -> HRESULT {
    drain_swapchain_before_resize(this);
    let vt_key = unsafe { *(this as *const usize) };
    let orig_ptr = vtable_hooks()
        .lock()
        .ok()
        .and_then(|h| h.sc_resize1.get(&vt_key).copied())
        .unwrap_or(0);
    if orig_ptr == 0 {
        return HRESULT(-2147467259i32);
    }
    let orig: ResizeBuffers1Fn = unsafe { std::mem::transmute(orig_ptr) };
    let hr = unsafe {
        orig(
            this,
            buffer_count,
            width,
            height,
            new_format,
            swapchain_flags,
            p_creation_node_mask,
            pp_present_queue,
        )
    };
    // If `ResizeBuffers1` reassigned the swapchain's command queue (e.g. interposer / FG pacing),
    // update `ctx.queue` cleanly so subsequent overlay submits stay synchronized on the active queue!
    if hr.is_ok() && !pp_present_queue.is_null() {
        let raw_q = unsafe { *pp_present_queue };
        if !raw_q.is_null()
            && let Some(unk) = (unsafe { IUnknown::from_raw_borrowed(&raw_q) })
        {
            let unwrapped_q = try_unwrap_streamline_iface(unk);
            let q_ref: &IUnknown = unwrapped_q.as_ref().unwrap_or(unk);
            if let Ok(new_q) = q_ref.cast::<ID3D12CommandQueue>()
                && unsafe { new_q.GetDesc().Type } == D3D12_COMMAND_LIST_TYPE_DIRECT
                && let Ok(mut reg) = swapchains().lock()
                && let Some(key) = reg.resolve_key(this)
                && let Some(ctx) = reg.ctxs.get_mut(&key)
                && new_q.as_raw() != ctx.queue.as_raw()
            {
                ctx.wait_idle();
                ctx.queue = new_q;
            }
        }
    }
    hr
}

// ---------------------------------------------------------------------------
// HWND Subclass for Smooth Mouse-Wheel Scrolling & Open-Menu Key Suppression
// ---------------------------------------------------------------------------

static ORIG_WNDPROCS: OnceLock<Mutex<HashMap<usize, isize>>> = OnceLock::new();
static FAST_WNDPROC_HWND: AtomicUsize = AtomicUsize::new(0);
static FAST_WNDPROC_FN: AtomicUsize = AtomicUsize::new(0);

/// Exact `DOWN`/`UP` pairing bitmaps for `proxy_wndproc` and `RawInput` so keys/mouse buttons
/// held BEFORE opening Menyoo (even with `Block ALL Game Input While Menu Open = ON`) ALWAYS
/// deliver their release (`WM_KEYUP` / `WM_*BUTTONUP` / `RI_KEY_BREAK` / `RI_MOUSE_*_UP`) cleanly!
static WNDPROC_SWALLOWED_VKS: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
static WNDPROC_SWALLOWED_MOUSE_BTNS: AtomicU32 = AtomicU32::new(0);
static RAWINPUT_SWALLOWED_VKS: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
static RAWINPUT_SWALLOWED_MOUSE_BTNS: AtomicU32 = AtomicU32::new(0);

#[inline]
fn mark_vk_bit(table: &[AtomicU64; 4], vk: u32) {
    if vk < 256 {
        table[(vk >> 6) as usize].fetch_or(1u64 << (vk & 63), Ordering::Relaxed);
    }
}

#[inline]
fn take_vk_bit(table: &[AtomicU64; 4], vk: u32) -> bool {
    if vk >= 256 {
        return false;
    }
    let bit = 1u64 << (vk & 63);
    (table[(vk >> 6) as usize].fetch_and(!bit, Ordering::Relaxed) & bit) != 0
}

fn clear_all_swallowed_input_bitmaps() {
    for w in &WNDPROC_SWALLOWED_VKS {
        w.store(0, Ordering::Relaxed);
    }
    WNDPROC_SWALLOWED_MOUSE_BTNS.store(0, Ordering::Relaxed);
    for w in &RAWINPUT_SWALLOWED_VKS {
        w.store(0, Ordering::Relaxed);
    }
    RAWINPUT_SWALLOWED_MOUSE_BTNS.store(0, Ordering::Relaxed);
    for w in &SDL_SWALLOWED_SCANCODES {
        w.store(0, Ordering::Relaxed);
    }
    SDL_SWALLOWED_PAD_BTNS.store(0, Ordering::Relaxed);
    SDL_SWALLOWED_MOUSE_BTNS.store(0, Ordering::Relaxed);
    SDL_SWALLOWED_JOY_BTNS.store(0, Ordering::Relaxed);
    SDL_SWALLOWED_JOY_HAT.store(false, Ordering::Relaxed);
    for slot in &SDL_PAD_MASKS {
        slot.store(0, Ordering::Relaxed);
    }
    for ts in &SDL_PAD_LAST_SEEN_MS {
        ts.store(0, Ordering::Relaxed);
    }
}

fn orig_wndprocs() -> &'static Mutex<HashMap<usize, isize>> {
    ORIG_WNDPROCS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn remove_wndproc_entry(hwnd_key: usize) -> isize {
    let mut prev = 0isize;
    if let Ok(mut map) = orig_wndprocs().lock() {
        prev = map.remove(&hwnd_key).unwrap_or(0);
    }
    if FAST_WNDPROC_HWND.load(Ordering::Acquire) == hwnd_key {
        let fast = FAST_WNDPROC_FN.load(Ordering::Relaxed) as isize;
        FAST_WNDPROC_HWND.store(0, Ordering::Release);
        FAST_WNDPROC_FN.store(0, Ordering::Relaxed);
        menyoo_dx12::set_swapchain_hwnd(0);
        if prev == 0 {
            prev = fast;
        }
    }
    prev
}

fn install_wheel_subclass(hwnd: HWND) {
    let key = hwnd as usize;
    let Ok(mut map) = orig_wndprocs().lock() else {
        return;
    };
    if map.contains_key(&key) {
        return;
    }
    let prev = unsafe { SetWindowLongPtrW(hwnd, GWLP_WNDPROC, proxy_wndproc as *const () as isize) };
    if prev != 0 {
        map.insert(key, prev);
        menyoo_dx12::set_swapchain_hwnd(key);
        if FAST_WNDPROC_HWND.load(Ordering::Relaxed) == 0 {
            FAST_WNDPROC_FN.store(prev as usize, Ordering::Relaxed);
            FAST_WNDPROC_HWND.store(key, Ordering::Release);
        }
    }
}

#[inline]
fn wndproc_mouse_btn_bit(msg: u32, wparam: WPARAM) -> Option<(u32, bool)> {
    // Returns `(bit_mask, is_up)` for Win32 mouse button messages so `UP` events for buttons
    // pressed BEFORE opening Menyoo ALWAYS pass through to the game (zero stuck aim/fire!).
    match msg {
        0x0201 | 0x0203 => Some((1 << 0, false)), // WM_LBUTTONDOWN / WM_LBUTTONDBLCLK
        0x0202 => Some((1 << 0, true)),           // WM_LBUTTONUP
        0x0204 | 0x0206 => Some((1 << 1, false)), // WM_RBUTTONDOWN / WM_RBUTTONDBLCLK
        0x0205 => Some((1 << 1, true)),           // WM_RBUTTONUP
        0x0207 | 0x0209 => Some((1 << 2, false)), // WM_MBUTTONDOWN / WM_MBUTTONDBLCLK
        0x0208 => Some((1 << 2, true)),           // WM_MBUTTONUP
        0x020B | 0x020D => {
            let xbtn = ((wparam >> 16) & 0xFFFF) as u32;
            Some((if xbtn == 2 { 1 << 4 } else { 1 << 3 }, false))
        }
        0x020C => {
            let xbtn = ((wparam >> 16) & 0xFFFF) as u32;
            Some((if xbtn == 2 { 1 << 4 } else { 1 << 3 }, true))
        }
        _ => None,
    }
}

unsafe extern "system" fn proxy_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    const WM_ACTIVATE: u32 = 0x0006;
    const WM_SETFOCUS: u32 = 0x0007;
    const WM_KILLFOCUS: u32 = 0x0008;
    const WM_NCDESTROY: u32 = 0x0082;
    const WM_DEADCHAR: u32 = 0x0103;
    const WM_SYSDEADCHAR: u32 = 0x0107;
    const WM_UNICHAR: u32 = 0x0109;

    // Clean up our `ORIG_WNDPROCS` entry when the HWND is destroyed so reused HWND values
    // never dispatch to a stale WndProc and long sessions never leak map entries.
    if msg == WM_NCDESTROY {
        let prev = remove_wndproc_entry(hwnd as usize);
        if prev != 0 {
            let f: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT =
                unsafe { std::mem::transmute(prev) };
            return unsafe { CallWindowProcW(Some(f), hwnd, msg, wparam, lparam) };
        }
        return 0;
    }

    // Alt+Tab / focus-loss safety: ALWAYS clear swallowed key/mouse bitmaps & Menyoo's edge/repeat
    // state and forward focus messages verbatim so neither Menyoo nor the host game sticks keys!
    if msg == WM_KILLFOCUS || (msg == WM_ACTIVATE && (wparam & 0xFFFF) == 0) {
        clear_all_swallowed_input_bitmaps();
        menyoo_dx12::notify_focus_lost();
    }

    if msg == WM_MOUSEWHEEL {
        if menyoo_dx12::is_open() {
            let delta = ((wparam >> 16) as u16) as i16 as i32;
            menyoo_dx12::notify_mouse_wheel(delta);
            return 0;
        }
        if menyoo_dx12::telekinesis_wheel_capture_active() {
            let delta = ((wparam >> 16) as u16) as i16 as i32;
            menyoo_dx12::notify_telekinesis_wheel(delta);
            return 0;
        }
    }
    if let Some((btn_bit, is_up)) = wndproc_mouse_btn_bit(msg, wparam) {
        if is_up {
            // ONLY swallow `WM_*BUTTONUP` if we swallowed its matching `DOWN` (zero stuck buttons!).
            if (WNDPROC_SWALLOWED_MOUSE_BTNS.fetch_and(!btn_bit, Ordering::Relaxed) & btn_bit) != 0 {
                return 0;
            }
        } else if menyoo_dx12::blocks_game_all_analog_and_mouse() {
            WNDPROC_SWALLOWED_MOUSE_BTNS.fetch_or(btn_bit, Ordering::Relaxed);
            return 0;
        }
    } else if matches!(msg, 0x0200 | 0x020A | 0x020E) && menyoo_dx12::blocks_game_all_analog_and_mouse() {
        return 0;
    }
    if msg == WM_SETFOCUS
        || (matches!(msg, WM_KEYDOWN | WM_KEYUP | WM_SYSKEYDOWN | WM_SYSKEYUP)
            && (wparam & 0xFFFF) == 0x14)
    {
        if let Some(gks) = resolve_real_user32_get_key_state() {
            // SAFETY: UI-thread query of unhooked `user32!GetKeyState(VK_CAPITAL)`.
            menyoo_dx12::note_caps_lock_state(unsafe { (gks(0x14) & 1) != 0 });
        }
    }
    if matches!(msg, WM_KEYDOWN | WM_SYSKEYDOWN) {
        let vk = (wparam & 0xFFFF) as u32;
        let open_vk = menyoo_dx12::open_key_vk();
        // Forward fresh (non-repeat) open-key edges directly from the game's HWND so `F7` works
        // reliably even on `< 8 ms` taps or unusual `GetForegroundWindow()` focus setups!
        if open_vk != 0 && vk == open_vk && ((lparam as usize) & (1usize << 30)) == 0 {
            let ctrl_held = resolve_real_user32_get_key_state()
                .is_some_and(|gks| unsafe { gks(0x11) < 0 });
            menyoo_dx12::notify_wndproc_open_key(ctrl_held);
            if !DIAG_OPEN_KEY_SEEN_LOGGED.swap(true, Ordering::Relaxed) {
                proxy_log(&format!(
                    "[Menyoo DX12] Open key WM_KEYDOWN seen on hwnd=0x{:X} (vk=0x{vk:02X}, ctrl={ctrl_held}).",
                    hwnd as usize,
                ));
            }
        }
        if menyoo_dx12::blocks_game_vk(vk) {
            mark_vk_bit(&WNDPROC_SWALLOWED_VKS, vk);
            return 0;
        }
    } else if matches!(msg, WM_KEYUP | WM_SYSKEYUP) {
        let vk = (wparam & 0xFFFF) as u32;
        // Exact `DOWN`/`UP` pairing: keys held BEFORE opening Menyoo ALWAYS deliver `WM_KEYUP` cleanly!
        if take_vk_bit(&WNDPROC_SWALLOWED_VKS, vk) {
            return 0;
        }
    }
    if matches!(
        msg,
        WM_CHAR | WM_SYSCHAR | WM_DEADCHAR | WM_SYSDEADCHAR | WM_UNICHAR
    ) && menyoo_dx12::blocks_game_char()
    {
        // Forward synthetic/Unicode-keyboard (`scancode == 0`, e.g. Touch Keyboard / Steam Deck)
        // `WM_CHAR` directly into the active text prompt without double-typing physical keys!
        if msg == WM_CHAR
            && (((lparam as usize) >> 16) & 0xFF) == 0
            && let Some(ch) = char::from_u32((wparam & 0xFFFF) as u32)
        {
            menyoo_dx12::push_synthetic_text_char(ch);
        }
        return 0;
    }
    let key = hwnd as usize;
    let prev = if FAST_WNDPROC_HWND.load(Ordering::Acquire) == key {
        FAST_WNDPROC_FN.load(Ordering::Relaxed) as isize
    } else {
        orig_wndprocs()
            .lock()
            .ok()
            .and_then(|m| m.get(&key).copied())
            .unwrap_or(0)
    };
    if prev != 0 {
        let f: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT =
            unsafe { std::mem::transmute(prev) };
        return unsafe { CallWindowProcW(Some(f), hwnd, msg, wparam, lparam) };
    }
    0
}

fn resolve_real_user32_get_key_state() -> Option<GetKeyStateFn> {
    let existing = ORIG_GET_KEY_STATE.load(Ordering::Acquire);
    if existing != 0 {
        return Some(unsafe { std::mem::transmute::<usize, GetKeyStateFn>(existing) });
    }
    static FN: OnceLock<Option<GetKeyStateFn>> = OnceLock::new();
    *FN.get_or_init(|| unsafe {
        let h = GetModuleHandleA(b"user32.dll\0".as_ptr());
        if h.is_null() {
            return None;
        }
        GetProcAddress(h, b"GetKeyState\0".as_ptr()).map(|p| {
            std::mem::transmute::<unsafe extern "system" fn() -> isize, GetKeyStateFn>(p)
        })
    })
}

// ---------------------------------------------------------------------------
// Crash-Safe Host PE IAT & Dynamic GetProcAddress Input Hooks
// (Win32 + RawInput + XInput + HID + SDL3/SDL2 Universal Menu Isolation)
// ---------------------------------------------------------------------------

static INPUT_IAT_LOGGED: Once = Once::new();

static ORIG_GET_ASYNC_KEY_STATE: AtomicUsize = AtomicUsize::new(0);
static ORIG_GET_KEY_STATE: AtomicUsize = AtomicUsize::new(0);
static ORIG_GET_KEYBOARD_STATE: AtomicUsize = AtomicUsize::new(0);
static ORIG_GET_RAW_INPUT_DATA: AtomicUsize = AtomicUsize::new(0);
static ORIG_GET_RAW_INPUT_BUFFER: AtomicUsize = AtomicUsize::new(0);
static ORIG_GET_PROC_ADDRESS: AtomicUsize = AtomicUsize::new(0);
static ORIG_XINPUT_1_4: AtomicUsize = AtomicUsize::new(0);
static ORIG_XINPUT_1_4_EX: AtomicUsize = AtomicUsize::new(0);
static ORIG_XINPUT_9_1_0: AtomicUsize = AtomicUsize::new(0);
static ORIG_XINPUT_1_3: AtomicUsize = AtomicUsize::new(0);
static ORIG_XINPUT_1_3_EX: AtomicUsize = AtomicUsize::new(0);
static ORIG_HIDP_GET_USAGE_VALUE: AtomicUsize = AtomicUsize::new(0);
static ORIG_HIDP_GET_USAGES: AtomicUsize = AtomicUsize::new(0);
static ORIG_HIDD_GET_ATTRIBUTES: AtomicUsize = AtomicUsize::new(0);
static ORIG_CREATE_FILE_W: AtomicUsize = AtomicUsize::new(0);
static ORIG_READ_FILE: AtomicUsize = AtomicUsize::new(0);
static ORIG_GET_OVERLAPPED_RESULT: AtomicUsize = AtomicUsize::new(0);
static ORIG_GET_OVERLAPPED_RESULT_EX: AtomicUsize = AtomicUsize::new(0);
static ORIG_CLOSE_HANDLE: AtomicUsize = AtomicUsize::new(0);
static ORIG_SDL3_GET_GAMEPAD_BUTTON: AtomicUsize = AtomicUsize::new(0);
static ORIG_SDL2_GET_GAMEPAD_BUTTON: AtomicUsize = AtomicUsize::new(0);
static ORIG_SDL3_GET_GAMEPAD_AXIS: AtomicUsize = AtomicUsize::new(0);
static ORIG_SDL2_GET_GAMEPAD_AXIS: AtomicUsize = AtomicUsize::new(0);
static ORIG_SDL3_GET_JOYSTICK_HAT: AtomicUsize = AtomicUsize::new(0);
static ORIG_SDL2_GET_JOYSTICK_HAT: AtomicUsize = AtomicUsize::new(0);
static ORIG_SDL_GET_MOUSE_STATE: AtomicUsize = AtomicUsize::new(0);
static ORIG_SDL_GET_REL_MOUSE_STATE: AtomicUsize = AtomicUsize::new(0);
static ORIG_SDL3_POLL_EVENT: AtomicUsize = AtomicUsize::new(0);
static ORIG_SDL2_POLL_EVENT: AtomicUsize = AtomicUsize::new(0);
static ORIG_SDL3_PEEP_EVENTS: AtomicUsize = AtomicUsize::new(0);
static ORIG_SDL2_PEEP_EVENTS: AtomicUsize = AtomicUsize::new(0);
static ORIG_SDL_GET_KEYBOARD_STATE: AtomicUsize = AtomicUsize::new(0);

/// Tracks swallowed `KEY_DOWN` scancodes (`0..512`) so matching `KEY_UP` events are also
/// swallowed while keys held BEFORE the menu opened still deliver their `KEY_UP` cleanly!
static SDL_SWALLOWED_SCANCODES: [AtomicU64; 8] = [const { AtomicU64::new(0) }; 8];
/// Tracks swallowed `GAMEPAD_BUTTON_DOWN` buttons (`0..32`) for exact `DOWN`/`UP` pairing.
static SDL_SWALLOWED_PAD_BTNS: AtomicU32 = AtomicU32::new(0);
/// Tracks swallowed `MOUSE_BUTTON_DOWN` buttons (`0..32`) for exact `DOWN`/`UP` pairing.
static SDL_SWALLOWED_MOUSE_BTNS: AtomicU32 = AtomicU32::new(0);
/// Tracks swallowed `JOYSTICK_BUTTON_DOWN` buttons (`0..64`) for exact `DOWN`/`UP` pairing.
static SDL_SWALLOWED_JOY_BTNS: AtomicU64 = AtomicU64::new(0);
/// Tracks whether a non-centered `SDL_EVENT_JOYSTICK_HAT_MOTION` was swallowed so centered (`0`)
/// releases for hats held BEFORE menu open still pass through cleanly!
static SDL_SWALLOWED_JOY_HAT: AtomicBool = AtomicBool::new(false);
/// Lock-free 4-slot per-handle SDL gamepad button state table with 1 s stale-handle recycling so
/// hosts polling multiple SDL controllers (or BT sleep/wake reconnecting with new `SDL_Gamepad*`
/// pointers) never exhaust slots or flip-flop `HOST_SDL_BUTTONS`!
static SDL_PAD_HANDLES: [AtomicUsize; 4] = [const { AtomicUsize::new(0) }; 4];
static SDL_PAD_MASKS: [AtomicU32; 4] = [const { AtomicU32::new(0) }; 4];
static SDL_PAD_LAST_SEEN_MS: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
static PROXY_EPOCH: OnceLock<Instant> = OnceLock::new();
const SDL_PAD_HANDLE_STALE_MS: u64 = 1000;

#[inline]
fn proxy_monotonic_ms() -> u64 {
    (PROXY_EPOCH.get_or_init(Instant::now).elapsed().as_millis() as u64).saturating_add(1)
}

/// Lock-free deduplication table of PE module bases whose IATs have already been patched.
static HOOKED_MODULE_BASES: [AtomicUsize; 32] = [const { AtomicUsize::new(0) }; 32];
/// Bitmask of `IatHookTarget` entries patched via PE IAT (safe to update in `DllMain`).
static HOOKED_TARGET_BITS: AtomicU64 = AtomicU64::new(0);
/// Bitmask of `IatHookTarget` entries intercepted dynamically via `hook_get_proc_address`.
static DYNAMIC_HOOK_BITS: AtomicU64 = AtomicU64::new(0);
static LAST_LOGGED_IAT_BITS: AtomicU64 = AtomicU64::new(0);
static LAST_LOGGED_DYN_BITS: AtomicU64 = AtomicU64::new(0);

thread_local! {
    /// Per-thread shadow copy of SDL's keyboard state array used ONLY when menu/capture is open
    /// or `open_vk` is currently pressed (never mutates SDL's internal buffer; 0-copy when closed!).
    static SDL_KBD_SHADOW: UnsafeCell<[u8; 512]> = const { UnsafeCell::new([0u8; 512]) };
}

type GetAsyncKeyStateFn = unsafe extern "system" fn(i32) -> i16;
type GetKeyStateFn = unsafe extern "system" fn(i32) -> i16;
type GetKeyboardStateFn = unsafe extern "system" fn(*mut u8) -> i32;
type GetRawInputDataFn =
    unsafe extern "system" fn(*mut c_void, u32, *mut c_void, *mut u32, u32) -> u32;
type GetRawInputBufferFn = unsafe extern "system" fn(*mut c_void, *mut u32, u32) -> u32;
type GetProcAddressFn = unsafe extern "system" fn(*mut c_void, *const u8) -> *mut c_void;
type XInputGetStateFn = unsafe extern "system" fn(u32, *mut XInputState) -> u32;
type HidPGetUsageValueFn = unsafe extern "system" fn(
    u32,
    u16,
    u16,
    u16,
    *mut u32,
    *mut c_void,
    *mut u8,
    u32,
) -> i32;
type HidPGetUsagesFn = unsafe extern "system" fn(
    u32,
    u16,
    u16,
    *mut u16,
    *mut u32,
    *mut c_void,
    *mut u8,
    u32,
) -> i32;
#[repr(C)]
struct HidDAttributes {
    size: u32,
    vendor_id: u16,
    product_id: u16,
    version_number: u16,
}
#[repr(C)]
struct WinOverlapped {
    internal: usize,
    internal_high: usize,
    offset_or_ptr: u64,
    h_event: *mut c_void,
}
type HidDGetAttributesFn = unsafe extern "system" fn(*mut c_void, *mut HidDAttributes) -> u8;
type CreateFileWFn = unsafe extern "system" fn(
    *const u16,
    u32,
    u32,
    *const c_void,
    u32,
    u32,
    *mut c_void,
) -> *mut c_void;
type ReadFileFn = unsafe extern "system" fn(
    *mut c_void,
    *mut c_void,
    u32,
    *mut u32,
    *mut WinOverlapped,
) -> i32;
type GetOverlappedResultFn =
    unsafe extern "system" fn(*mut c_void, *mut WinOverlapped, *mut u32, i32) -> i32;
type GetOverlappedResultExFn =
    unsafe extern "system" fn(*mut c_void, *mut WinOverlapped, *mut u32, u32, i32) -> i32;
type CloseHandleFn = unsafe extern "system" fn(*mut c_void) -> i32;
type SdlGetGamepadButtonFn = unsafe extern "C" fn(*mut c_void, i32) -> u8;
type SdlGetGamepadAxisFn = unsafe extern "C" fn(*mut c_void, i32) -> i16;
type SdlGetJoystickHatFn = unsafe extern "C" fn(*mut c_void, i32) -> u8;
type SdlGetMouseStateFn = unsafe extern "C" fn(*mut u32, *mut u32) -> u32;
type SdlPollEventFn = unsafe extern "C" fn(*mut c_void) -> i32;
type SdlPeepEventsFn = unsafe extern "C" fn(*mut c_void, i32, i32, u32, u32) -> i32;
type SdlGetKeyboardStateFn = unsafe extern "C" fn(*mut i32) -> *const u8;

const HIDP_STATUS_SUCCESS: i32 = 0x0011_0000;
const HIDP_INPUT_REPORT: u32 = 0;
const HID_USAGE_PAGE_GENERIC_DESKTOP: u16 = 0x01;
const HID_USAGE_GENERIC_HATSWITCH: u16 = 0x39;
const HID_USAGE_PAGE_BUTTON: u16 = 0x09;
const HID_HATSWITCH_NEUTRAL: u32 = 8;

const RID_INPUT: u32 = 0x1000_0003;
const RIM_TYPEMOUSE: u32 = 0;
const RIM_TYPEKEYBOARD: u32 = 1;
const RIM_TYPEHID: u32 = 2;
const RIDI_DEVICEINFO: u32 = 0x2000_000B;
const SONY_VID: u32 = 0x054C;
const XINPUT_DPAD_LEFT: u16 = 0x0004;
const XINPUT_RB: u16 = 0x0200;

// Verified SDL3 / SDL2 event type constants & struct strides (`SDL_events.h`).
// Note: `0x650..=0x652` (AXIS_MOTION / BUTTON_DOWN / BUTTON_UP) are IDENTICAL in SDL2 & SDL3!
// (`0x653` is `SDL_EVENT_GAMEPAD_ADDED` and `0x654` is `SDL_EVENT_GAMEPAD_REMOVED`!)
const SDL_EVENT_KEY_DOWN: u32 = 0x300;
const SDL_EVENT_KEY_UP: u32 = 0x301;
const SDL_EVENT_TEXT_INPUT: u32 = 0x303;
const SDL_EVENT_MOUSE_MOTION: u32 = 0x400;
const SDL_EVENT_MOUSE_BUTTON_DOWN: u32 = 0x401;
const SDL_EVENT_MOUSE_BUTTON_UP: u32 = 0x402;
const SDL_EVENT_MOUSE_WHEEL: u32 = 0x403;
const SDL_EVENT_JOYSTICK_AXIS_MOTION: u32 = 0x600;
const SDL_EVENT_JOYSTICK_HAT_MOTION: u32 = 0x602;
const SDL_EVENT_JOYSTICK_BUTTON_DOWN: u32 = 0x603;
const SDL_EVENT_JOYSTICK_BUTTON_UP: u32 = 0x604;
const SDL_EVENT_JOYSTICK_REMOVED: u32 = 0x606;
const SDL3_EVENT_GAMEPAD_AXIS_MOTION: u32 = 0x650;
const SDL3_EVENT_GAMEPAD_BUTTON_DOWN: u32 = 0x651;
const SDL3_EVENT_GAMEPAD_BUTTON_UP: u32 = 0x652;
const SDL3_EVENT_GAMEPAD_REMOVED: u32 = 0x654;
const SDL2_EVENT_CONTROLLER_AXIS_MOTION: u32 = 0x650;
const SDL2_EVENT_CONTROLLER_BUTTON_DOWN: u32 = 0x651;
const SDL2_EVENT_CONTROLLER_BUTTON_UP: u32 = 0x652;
const SDL2_EVENT_CONTROLLER_REMOVED: u32 = 0x654;
const SDL3_EVENT_STRIDE: usize = 128;
const SDL2_EVENT_STRIDE: usize = 56;
const SDL_PEEKEVENT: i32 = 1;
const SDL_GETEVENT: i32 = 2;

type GetRawInputDeviceInfoWFn =
    unsafe extern "system" fn(*mut c_void, u32, *mut c_void, *mut u32) -> u32;

#[repr(C)]
#[derive(Clone, Copy)]
struct RidDeviceInfoHid {
    dw_vendor_id: u32,
    dw_product_id: u32,
    dw_version_number: u32,
    us_usage_page: u16,
    us_usage: u16,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RidDeviceInfo {
    cb_size: u32,
    dw_type: u32,
    hid: RidDeviceInfoHid,
    _union_pad: [u32; 2], // Matches largest union arm `RID_DEVICE_INFO_KEYBOARD` (24B -> total 32B)
}

#[repr(C)]
struct RawHidHeader {
    header: RawInputHeader,
    dw_size_hid: u32,
    dw_count: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SonyHidKind {
    None,
    DualSense,
    DualShock4,
}

impl SonyHidKind {
    #[inline]
    const fn to_u32(self) -> u32 {
        match self {
            Self::None => 0,
            Self::DualSense => 1,
            Self::DualShock4 => 2,
        }
    }

    #[inline]
    const fn from_u32(v: u32) -> Self {
        match v {
            1 => Self::DualSense,
            2 => Self::DualShock4,
            _ => Self::None,
        }
    }
}

#[inline]
fn classify_sony_vid_pid(vid: u32, pid: u32) -> SonyHidKind {
    if vid != SONY_VID {
        return SonyHidKind::None;
    }
    match pid {
        0x0CE6 | 0x0DF2 => SonyHidKind::DualSense,
        0x05C4 | 0x09CC | 0x0BA0 => SonyHidKind::DualShock4,
        // Never guess DualSense layout on unknown Sony PIDs (e.g. PS3/PSVR/adapters)
        // whose button/hat byte offsets differ and could decode `0x00` as D-Pad Up!
        _ => SonyHidKind::None,
    }
}

const SLOT_EMPTY: u32 = 0;
const SLOT_LOCKED: u32 = 1;
const SLOT_LIVE: u32 = 2;

const SONY_HID_HANDLE_SLOTS: usize = 8;
const PENDING_HID_OVERLAPPED_SLOTS: usize = 16;

struct SonyHidHandleSlot {
    state: AtomicU32,
    handle: AtomicUsize,
    kind: AtomicU32,
}

impl SonyHidHandleSlot {
    const fn new() -> Self {
        Self {
            state: AtomicU32::new(SLOT_EMPTY),
            handle: AtomicUsize::new(0),
            kind: AtomicU32::new(0),
        }
    }
}

struct PendingHidOverlappedSlot {
    state: AtomicU32,
    overlapped: AtomicUsize,
    h_file: AtomicUsize,
    buf: AtomicUsize,
    cap: AtomicUsize,
    kind: AtomicU32,
}

impl PendingHidOverlappedSlot {
    const fn new() -> Self {
        Self {
            state: AtomicU32::new(SLOT_EMPTY),
            overlapped: AtomicUsize::new(0),
            h_file: AtomicUsize::new(0),
            buf: AtomicUsize::new(0),
            cap: AtomicUsize::new(0),
            kind: AtomicU32::new(0),
        }
    }
}

/// Lock-free 8-slot registry of open Sony DualSense / DualShock 4 direct Win32 HID handles.
/// Fast-path `< 1 ns` bypass (`SONY_HID_HANDLE_COUNT == 0`) guarantees zero overhead for all
/// non-HID disk/pipe I/O and is 100% safe to call from any thread without touching `GetLastError`.
static SONY_HID_HANDLES: [SonyHidHandleSlot; SONY_HID_HANDLE_SLOTS] =
    [const { SonyHidHandleSlot::new() }; SONY_HID_HANDLE_SLOTS];
static SONY_HID_HANDLE_COUNT: AtomicUsize = AtomicUsize::new(0);

/// Lock-free 16-slot registry of in-flight async `OVERLAPPED` `ReadFile` calls on Sony HID handles.
static PENDING_HID_OVERLAPPED: [PendingHidOverlappedSlot; PENDING_HID_OVERLAPPED_SLOTS] =
    [const { PendingHidOverlappedSlot::new() }; PENDING_HID_OVERLAPPED_SLOTS];
static PENDING_HID_OVERLAPPED_COUNT: AtomicUsize = AtomicUsize::new(0);
static PENDING_HID_EVICT_CURSOR: AtomicUsize = AtomicUsize::new(0);

fn register_sony_hid_handle(h: usize, kind: SonyHidKind) {
    if h == 0 || h == usize::MAX || kind == SonyHidKind::None {
        return;
    }
    let kind_u32 = kind.to_u32();
    // Pass 1: idempotent update if this handle is already registered (e.g. CreateFileW + HidD_GetAttributes).
    for slot in &SONY_HID_HANDLES {
        if slot.state.load(Ordering::Acquire) == SLOT_LIVE
            && slot.handle.load(Ordering::Relaxed) == h
            && slot
                .state
                .compare_exchange(SLOT_LIVE, SLOT_LOCKED, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
        {
            let matched = slot.handle.load(Ordering::Relaxed) == h;
            if matched {
                slot.kind.store(kind_u32, Ordering::Relaxed);
            }
            slot.state.store(SLOT_LIVE, Ordering::Release);
            if matched {
                return;
            }
        }
    }
    // Pass 2: claim an empty slot cleanly.
    for slot in &SONY_HID_HANDLES {
        if slot.state.load(Ordering::Relaxed) == SLOT_EMPTY
            && slot
                .state
                .compare_exchange(SLOT_EMPTY, SLOT_LOCKED, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
        {
            slot.handle.store(h, Ordering::Relaxed);
            slot.kind.store(kind_u32, Ordering::Relaxed);
            slot.state.store(SLOT_LIVE, Ordering::Release);
            SONY_HID_HANDLE_COUNT.fetch_add(1, Ordering::Release);
            return;
        }
    }
}

#[inline]
fn lookup_sony_hid_handle(h: usize) -> SonyHidKind {
    if h == 0 || h == usize::MAX || SONY_HID_HANDLE_COUNT.load(Ordering::Acquire) == 0 {
        return SonyHidKind::None;
    }
    for slot in &SONY_HID_HANDLES {
        if slot.state.load(Ordering::Acquire) == SLOT_LIVE {
            let sh = slot.handle.load(Ordering::Relaxed);
            if sh == h {
                let sk = slot.kind.load(Ordering::Relaxed);
                if slot.state.load(Ordering::Acquire) == SLOT_LIVE
                    && slot.handle.load(Ordering::Relaxed) == h
                {
                    return SonyHidKind::from_u32(sk);
                }
            }
        }
    }
    SonyHidKind::None
}

fn unregister_sony_hid_handle(h: usize) {
    if h == 0 || h == usize::MAX {
        return;
    }
    if SONY_HID_HANDLE_COUNT.load(Ordering::Acquire) != 0 {
        for slot in &SONY_HID_HANDLES {
            if slot.state.load(Ordering::Acquire) == SLOT_LIVE
                && slot.handle.load(Ordering::Relaxed) == h
                && slot
                    .state
                    .compare_exchange(SLOT_LIVE, SLOT_LOCKED, Ordering::AcqRel, Ordering::Acquire)
                    .is_ok()
            {
                if slot.handle.load(Ordering::Relaxed) == h {
                    slot.handle.store(0, Ordering::Relaxed);
                    slot.kind.store(0, Ordering::Relaxed);
                    slot.state.store(SLOT_EMPTY, Ordering::Release);
                    SONY_HID_HANDLE_COUNT.fetch_sub(1, Ordering::AcqRel);
                    break;
                } else {
                    slot.state.store(SLOT_LIVE, Ordering::Release);
                }
            }
        }
    }
    purge_pending_hid_for_handle(h);
}

fn stash_pending_hid_overlapped(
    overlapped: usize,
    h_file: usize,
    buf: usize,
    cap: usize,
    kind: SonyHidKind,
) {
    if overlapped == 0 || buf == 0 || cap == 0 || kind == SonyHidKind::None {
        return;
    }
    let kind_u32 = kind.to_u32();
    // Pass 1: reuse existing slot for the same `OVERLAPPED*` address (standard caller reuse pattern).
    for slot in &PENDING_HID_OVERLAPPED {
        if slot.state.load(Ordering::Acquire) == SLOT_LIVE
            && slot.overlapped.load(Ordering::Relaxed) == overlapped
            && slot
                .state
                .compare_exchange(SLOT_LIVE, SLOT_LOCKED, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
        {
            let matched = slot.overlapped.load(Ordering::Relaxed) == overlapped;
            if matched {
                slot.h_file.store(h_file, Ordering::Relaxed);
                slot.buf.store(buf, Ordering::Relaxed);
                slot.cap.store(cap, Ordering::Relaxed);
                slot.kind.store(kind_u32, Ordering::Relaxed);
            }
            slot.state.store(SLOT_LIVE, Ordering::Release);
            if matched {
                return;
            }
        }
    }
    // Pass 2: claim an empty slot.
    for slot in &PENDING_HID_OVERLAPPED {
        if slot.state.load(Ordering::Relaxed) == SLOT_EMPTY
            && slot
                .state
                .compare_exchange(SLOT_EMPTY, SLOT_LOCKED, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
        {
            slot.overlapped.store(overlapped, Ordering::Relaxed);
            slot.h_file.store(h_file, Ordering::Relaxed);
            slot.buf.store(buf, Ordering::Relaxed);
            slot.cap.store(cap, Ordering::Relaxed);
            slot.kind.store(kind_u32, Ordering::Relaxed);
            slot.state.store(SLOT_LIVE, Ordering::Release);
            PENDING_HID_OVERLAPPED_COUNT.fetch_add(1, Ordering::Release);
            return;
        }
    }
    // Pass 3: ring-evict one slot if all 16 were saturated so fresh HID reads are never dropped.
    let idx = PENDING_HID_EVICT_CURSOR.fetch_add(1, Ordering::Relaxed) % PENDING_HID_OVERLAPPED_SLOTS;
    let slot = &PENDING_HID_OVERLAPPED[idx];
    if slot
        .state
        .compare_exchange(SLOT_LIVE, SLOT_LOCKED, Ordering::AcqRel, Ordering::Acquire)
        .is_ok()
    {
        slot.overlapped.store(overlapped, Ordering::Relaxed);
        slot.h_file.store(h_file, Ordering::Relaxed);
        slot.buf.store(buf, Ordering::Relaxed);
        slot.cap.store(cap, Ordering::Relaxed);
        slot.kind.store(kind_u32, Ordering::Relaxed);
        slot.state.store(SLOT_LIVE, Ordering::Release);
    }
}

fn take_pending_hid_overlapped(
    overlapped: usize,
    h_file: usize,
) -> Option<(usize, usize, SonyHidKind)> {
    if overlapped == 0 || PENDING_HID_OVERLAPPED_COUNT.load(Ordering::Acquire) == 0 {
        return None;
    }
    for slot in &PENDING_HID_OVERLAPPED {
        if slot.state.load(Ordering::Acquire) == SLOT_LIVE
            && slot.overlapped.load(Ordering::Relaxed) == overlapped
            && (h_file == 0 || slot.h_file.load(Ordering::Relaxed) == h_file)
            && slot
                .state
                .compare_exchange(SLOT_LIVE, SLOT_LOCKED, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
        {
            let matched = slot.overlapped.load(Ordering::Relaxed) == overlapped
                && (h_file == 0 || slot.h_file.load(Ordering::Relaxed) == h_file);
            if matched {
                let buf = slot.buf.load(Ordering::Relaxed);
                let cap = slot.cap.load(Ordering::Relaxed);
                let kind = SonyHidKind::from_u32(slot.kind.load(Ordering::Relaxed));
                slot.overlapped.store(0, Ordering::Relaxed);
                slot.h_file.store(0, Ordering::Relaxed);
                slot.buf.store(0, Ordering::Relaxed);
                slot.cap.store(0, Ordering::Relaxed);
                slot.kind.store(0, Ordering::Relaxed);
                slot.state.store(SLOT_EMPTY, Ordering::Release);
                PENDING_HID_OVERLAPPED_COUNT.fetch_sub(1, Ordering::AcqRel);
                return Some((buf, cap, kind));
            }
            slot.state.store(SLOT_LIVE, Ordering::Release);
        }
    }
    None
}

fn purge_pending_hid_for_handle(h_file: usize) {
    if h_file == 0 || PENDING_HID_OVERLAPPED_COUNT.load(Ordering::Acquire) == 0 {
        return;
    }
    for slot in &PENDING_HID_OVERLAPPED {
        if slot.state.load(Ordering::Acquire) == SLOT_LIVE
            && slot.h_file.load(Ordering::Relaxed) == h_file
            && slot
                .state
                .compare_exchange(SLOT_LIVE, SLOT_LOCKED, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
        {
            if slot.h_file.load(Ordering::Relaxed) == h_file {
                slot.overlapped.store(0, Ordering::Relaxed);
                slot.h_file.store(0, Ordering::Relaxed);
                slot.buf.store(0, Ordering::Relaxed);
                slot.cap.store(0, Ordering::Relaxed);
                slot.kind.store(0, Ordering::Relaxed);
                slot.state.store(SLOT_EMPTY, Ordering::Release);
                PENDING_HID_OVERLAPPED_COUNT.fetch_sub(1, Ordering::AcqRel);
            } else {
                slot.state.store(SLOT_LIVE, Ordering::Release);
            }
        }
    }
}

#[cfg(test)]
fn reset_direct_hid_tracking_tables() {
    for slot in &SONY_HID_HANDLES {
        slot.handle.store(0, Ordering::Relaxed);
        slot.kind.store(0, Ordering::Relaxed);
        slot.state.store(SLOT_EMPTY, Ordering::Release);
    }
    SONY_HID_HANDLE_COUNT.store(0, Ordering::Release);
    for slot in &PENDING_HID_OVERLAPPED {
        slot.overlapped.store(0, Ordering::Relaxed);
        slot.h_file.store(0, Ordering::Relaxed);
        slot.buf.store(0, Ordering::Relaxed);
        slot.cap.store(0, Ordering::Relaxed);
        slot.kind.store(0, Ordering::Relaxed);
        slot.state.store(SLOT_EMPTY, Ordering::Release);
    }
    PENDING_HID_OVERLAPPED_COUNT.store(0, Ordering::Release);
}

/// Ultra-fast zero-allocation classifier for Win32 `CreateFileW` HID device interface paths.
/// Rejects 99.999% of normal files on the first 8 UTF-16 code units (`\\?\hid#`), then matches
/// verified Sony DualSense (`0x0CE6`/`0x0DF2`) and DualShock 4 (`0x05C4`/`0x09CC`/`0x0BA0`)
/// VID/PID substrings across both USB (`vid_054c&pid_0ce6`) and Bluetooth (`vid&0002054c_pid&0ce6`).
unsafe fn classify_sony_hid_path_w(lp_file_name: *const u16) -> SonyHidKind {
    if lp_file_name.is_null() {
        return SonyHidKind::None;
    }
    const PREFIX: [u8; 8] = *b"\\\\?\\hid#";
    for (i, &want) in PREFIX.iter().enumerate() {
        let cu = unsafe { *lp_file_name.add(i) };
        if cu == 0 || cu > 0x7F || (cu as u8).to_ascii_lowercase() != want {
            return SonyHidKind::None;
        }
    }
    let mut lower = [0u8; 256];
    let mut len = 0usize;
    while len < lower.len() {
        let cu = unsafe { *lp_file_name.add(8 + len) };
        if cu == 0 {
            break;
        }
        lower[len] = if cu <= 0x7F {
            (cu as u8).to_ascii_lowercase()
        } else {
            b'?'
        };
        len += 1;
    }
    let Ok(s) = std::str::from_utf8(&lower[..len]) else {
        return SonyHidKind::None;
    };
    let has_sony_vid = s.contains("vid_054c")
        || s.contains("vid&0002054c")
        || s.contains("vid&0001054c")
        || s.contains("054c_pid&");
    if !has_sony_vid {
        return SonyHidKind::None;
    }
    if s.contains("pid_0ce6")
        || s.contains("pid&0ce6")
        || s.contains("pid_0df2")
        || s.contains("pid&0df2")
    {
        SonyHidKind::DualSense
    } else if s.contains("pid_05c4")
        || s.contains("pid&05c4")
        || s.contains("pid_09cc")
        || s.contains("pid&09cc")
        || s.contains("pid_0ba0")
        || s.contains("pid&0ba0")
    {
        SonyHidKind::DualShock4
    } else {
        SonyHidKind::None
    }
}

/// Standard IEEE 802.3 CRC-32 seeded with Bluetooth HIDP `DATA | INPUT` header byte `0xA1`
/// over `report[0..74]` for Sony DualSense (`0x31`, 78 B) & DualShock 4 (`0x11`, 78 B) BT reports.
#[inline]
fn crc32_ieee_step(mut crc: u32, bytes: &[u8]) -> u32 {
    for &b in bytes {
        crc ^= u32::from(b);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    crc
}

#[inline]
fn sony_bt_hid_crc32(report_prefix: &[u8]) -> u32 {
    let crc = crc32_ieee_step(0xFFFF_FFFF, &[0xA1]);
    !crc32_ieee_step(crc, report_prefix)
}

static RAW_HID_DEV_CACHE: OnceLock<Mutex<HashMap<usize, SonyHidKind>>> = OnceLock::new();

fn resolve_get_raw_input_device_info_w() -> Option<GetRawInputDeviceInfoWFn> {
    static FN: OnceLock<Option<GetRawInputDeviceInfoWFn>> = OnceLock::new();
    *FN.get_or_init(|| unsafe {
        let h = GetModuleHandleA(b"user32.dll\0".as_ptr());
        if h.is_null() {
            return None;
        }
        GetProcAddress(h, b"GetRawInputDeviceInfoW\0".as_ptr()).map(|p| {
            std::mem::transmute::<unsafe extern "system" fn() -> isize, GetRawInputDeviceInfoWFn>(p)
        })
    })
}

fn classify_raw_hid_device(h_device: *mut c_void) -> SonyHidKind {
    if h_device.is_null() {
        return SonyHidKind::None;
    }
    let key = h_device as usize;
    let cache = RAW_HID_DEV_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(map) = cache.lock()
        && let Some(&kind) = map.get(&key)
    {
        return kind;
    }
    let mut kind = SonyHidKind::None;
    if let Some(get_info) = resolve_get_raw_input_device_info_w() {
        let mut info = RidDeviceInfo {
            cb_size: std::mem::size_of::<RidDeviceInfo>() as u32,
            dw_type: 0,
            hid: RidDeviceInfoHid {
                dw_vendor_id: 0,
                dw_product_id: 0,
                dw_version_number: 0,
                us_usage_page: 0,
                us_usage: 0,
            },
            _union_pad: [0; 2],
        };
        let mut sz = std::mem::size_of::<RidDeviceInfo>() as u32;
        // SAFETY: valid `user32!GetRawInputDeviceInfoW` entrypoint & initialized 32-byte `RID_DEVICE_INFO`.
        let ret = unsafe {
            get_info(
                h_device,
                RIDI_DEVICEINFO,
                (&mut info as *mut RidDeviceInfo).cast(),
                &mut sz,
            )
        };
        if ret != u32::MAX
            && info.dw_type == RIM_TYPEHID
            && info.hid.us_usage_page == HID_USAGE_PAGE_GENERIC_DESKTOP
            && matches!(info.hid.us_usage, 0x04 | 0x05)
        {
            kind = classify_sony_vid_pid(info.hid.dw_vendor_id, info.hid.dw_product_id);
        }
    }
    if let Ok(mut map) = cache.lock() {
        if map.len() > 64 {
            map.clear();
        }
        map.insert(key, kind);
    }
    kind
}

#[inline]
fn norm_hid_u8_axis(raw: u8, invert: bool) -> f32 {
    const DZ: f32 = 0.24;
    let centered = (f32::from(raw) - 127.5) / 127.5;
    let v = if invert { -centered } else { centered };
    if v.abs() <= DZ {
        0.0
    } else {
        ((v.abs() - DZ) / (1.0 - DZ)).clamp(0.0, 1.0).copysign(v)
    }
}

struct SonyHidParsed {
    mask: u32,
    lt: u8,
    rt: u8,
    lx: f32,
    ly: f32,
    lx_i: usize,
    ly_i: usize,
    rx_i: usize,
    ry_i: usize,
    lt_i: usize,
    rt_i: usize,
    b0_i: usize,
    b1_i: usize,
    b2_i: Option<usize>,
    b2_btn_mask: u8,
    has_bt_crc: bool,
}

/// Parses standard Sony PS5 DualSense & PS4 DualShock 4 USB / Bluetooth HID input reports.
///
/// Correctly disambiguates Bluetooth short Report `0x01` even when Windows pads `dwSizeHid` to
/// 78 bytes (matching the HID descriptor's max report size for `0x31`) or 64 bytes:
/// USB DualSense Report `0x01` is specifically 64 bytes with non-zero extended tail, whereas
/// Bluetooth short Report `0x01` places `b0/b1` at bytes `5/6` and `LT/RT` at bytes `8/9`!
fn parse_sony_hid_report(kind: SonyHidKind, report: &[u8]) -> Option<SonyHidParsed> {
    if report.is_empty() {
        return None;
    }
    let (lx_i, ly_i, lt_i, rt_i, b0_i, b1_i, b2_i, b2_btn_mask, has_bt_crc) =
        match (kind, report[0], report.len()) {
            // DualSense USB (Report ID 0x01, 64B full report) vs BT short Report 0x01 zero-padded to 64B:
            (SonyHidKind::DualSense, 0x01, 64) => {
                let tail_all_zero = report[10..].iter().all(|&b| b == 0);
                if tail_all_zero && (report[5] & 0x0F) <= 8 && report[8] == 0 && report[9] == 0 {
                    // Zero-padded Bluetooth short Report 0x01 (bytes 10..64 unused, b0 @ +5, b1 @ +6, b2 @ +7, LT/RT @ +8/+9)
                    (1, 2, 8, 9, 5, 6, Some(7), 0x07, false)
                } else {
                    // Genuine DualSense USB 64B report (LT/RT @ +5/+6, b0 @ +8, b1 @ +9, b2 @ +10)
                    (1, 2, 5, 6, 8, 9, Some(10), 0x07, false)
                }
            }
            // DualSense Bluetooth short mode (Report ID 0x01, 10B..63B or 78B max-report-size padded!)
            (SonyHidKind::DualSense, 0x01, len) if len >= 10 => {
                (1, 2, 8, 9, 5, 6, Some(7), 0x07, false)
            }
            // DualSense Bluetooth extended mode (Report ID 0x31, 78B; bit 1 of byte 1 = HID data flag)
            (SonyHidKind::DualSense, 0x31, len) if len >= 12 && (report[1] & 0x02) != 0 => {
                (2, 3, 6, 7, 9, 10, Some(11), 0x07, len == 78)
            }
            // DualShock 4 USB (Report ID 0x01, 64B) & Bluetooth short mode (10B / 78B)
            (SonyHidKind::DualShock4, 0x01, len) if len >= 10 => {
                (1, 2, 8, 9, 5, 6, Some(7), 0x03, false)
            }
            // DualShock 4 Bluetooth extended mode (Report ID 0x11, 78B)
            (SonyHidKind::DualShock4, 0x11, len) if len >= 12 => {
                (3, 4, 10, 11, 7, 8, Some(9), 0x03, len == 78)
            }
            _ => return None,
        };
    let rx_i = lx_i + 2;
    let ry_i = ly_i + 2;
    let b0 = report[b0_i];
    // Standard Sony HID hat nibble is strictly `0..=7` (8 directions) or `8` (neutral); reject junk `9..=15`!
    if (b0 & 0x0F) > 8 {
        return None;
    }
    let b1 = report[b1_i];
    let mut mask = 0u32;
    match b0 & 0x0F {
        0 => mask |= 0x0040,          // N (Up)
        1 => mask |= 0x0040 | 0x0200, // NE
        2 => mask |= 0x0200,          // E (Right)
        3 => mask |= 0x0080 | 0x0200, // SE
        4 => mask |= 0x0080,          // S (Down)
        5 => mask |= 0x0080 | 0x0100, // SW
        6 => mask |= 0x0100,          // W (Left)
        7 => mask |= 0x0040 | 0x0100, // NW
        _ => {}
    }
    if (b0 & 0x10) != 0 { mask |= 0x0010; } // Square -> X
    if (b0 & 0x20) != 0 { mask |= 0x0004; } // Cross  -> A (Select)
    if (b0 & 0x40) != 0 { mask |= 0x0008; } // Circle -> B (Back)
    if (b0 & 0x80) != 0 { mask |= 0x0020; } // Triangle -> Y
    if (b1 & 0x01) != 0 { mask |= 0x0400; } // L1 -> LB
    if (b1 & 0x02) != 0 { mask |= 0x0800; } // R1 -> RB
    if (b1 & 0x10) != 0 { mask |= 0x0002; } // Create/Share -> Back
    if (b1 & 0x20) != 0 { mask |= 0x0001; } // Options -> Start
    if (b1 & 0x40) != 0 { mask |= 0x1000; } // L3
    if (b1 & 0x80) != 0 { mask |= 0x2000; } // R3
    let lt = report[lt_i];
    let rt = report[rt_i];
    let lx = norm_hid_u8_axis(report[lx_i], false);
    let ly = norm_hid_u8_axis(report[ly_i], true);
    Some(SonyHidParsed {
        mask,
        lt,
        rt,
        lx,
        ly,
        lx_i,
        ly_i,
        rx_i,
        ry_i,
        lt_i,
        rt_i,
        b0_i,
        b1_i,
        b2_i,
        b2_btn_mask,
        has_bt_crc,
    })
}

#[repr(C)]
struct RawInputHeader {
    dw_type: u32,
    dw_size: u32,
    h_device: *mut c_void,
    w_param: usize,
}

#[repr(C)]
struct RawMouse {
    us_flags: u16,
    _pad: u16,
    ul_buttons: u32,
    ul_raw_buttons: u32,
    l_last_x: i32,
    l_last_y: i32,
    ul_extra_information: u32,
}

#[repr(C)]
struct RawInputMousePacket {
    header: RawInputHeader,
    mouse: RawMouse,
}

#[repr(C)]
struct RawKeyboard {
    make_code: u16,
    flags: u16,
    reserved: u16,
    vkey: u16,
    message: u32,
    extra_information: u32,
}

#[repr(C)]
struct RawInputKeyboardPacket {
    header: RawInputHeader,
    keyboard: RawKeyboard,
}

#[repr(C)]
struct XInputGamepad {
    w_buttons: u16,
    b_left_trigger: u8,
    b_right_trigger: u8,
    s_thumb_lx: i16,
    s_thumb_ly: i16,
    s_thumb_rx: i16,
    s_thumb_ry: i16,
}

#[repr(C)]
struct XInputState {
    dw_packet_number: u32,
    gamepad: XInputGamepad,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct ImageImportDescriptor {
    original_first_thunk: u32,
    time_date_stamp: u32,
    forwarder_chain: u32,
    name: u32,
    first_thunk: u32,
}

unsafe extern "system" fn hook_get_async_key_state(vk: i32) -> i16 {
    if vk >= 0 && menyoo_dx12::blocks_game_vk(vk as u32) {
        return 0;
    }
    let orig_ptr = ORIG_GET_ASYNC_KEY_STATE.load(Ordering::Acquire);
    if orig_ptr == 0 {
        return 0;
    }
    let orig: GetAsyncKeyStateFn = unsafe { std::mem::transmute(orig_ptr) };
    unsafe { orig(vk) }
}

unsafe extern "system" fn hook_get_key_state(vk: i32) -> i16 {
    if vk >= 0 && menyoo_dx12::blocks_game_vk(vk as u32) {
        return 0;
    }
    let orig_ptr = ORIG_GET_KEY_STATE.load(Ordering::Acquire);
    if orig_ptr == 0 {
        return 0;
    }
    let orig: GetKeyStateFn = unsafe { std::mem::transmute(orig_ptr) };
    unsafe { orig(vk) }
}

unsafe extern "system" fn hook_get_keyboard_state(lp_key_state: *mut u8) -> i32 {
    let orig_ptr = ORIG_GET_KEYBOARD_STATE.load(Ordering::Acquire);
    if orig_ptr == 0 {
        return 0;
    }
    let orig: GetKeyboardStateFn = unsafe { std::mem::transmute(orig_ptr) };
    let ok = unsafe { orig(lp_key_state) };
    if ok != 0 && !lp_key_state.is_null() && menyoo_dx12::enabled() {
        for vk in 0u32..256u32 {
            if menyoo_dx12::blocks_game_vk(vk) {
                unsafe {
                    *lp_key_state.add(vk as usize) = 0;
                }
            }
        }
    }
    ok
}

/// Filters a single Sony DualSense / DualShock 4 HID input report in-place:
/// - Always feeds unmasked live state to Menyoo's lock-free RawHID poller.
/// - `Block ALL` mode: centers sticks (`128`), zeroes triggers (`0`), neutralizes hat (`0x08`),
///   and clears face/shoulder/system buttons (preserving DS4's 6-bit packet counter in `b2`).
/// - Modal capture: clears hat + face/shoulder/system buttons (preserves L3/R3 & sticks/triggers).
/// - Menu open (`Block ALL` OFF): neutralizes D-Pad hat (`0x08`) AND clears Cross (`0x20`) + Circle (`0x40`),
///   leaving Square (`0x10`), Triangle (`0x80`), L1/R1, L2/R2, sticks & triggers untouched!
/// - Closed toggle-chord / post-close release latch: masks hat and any still-latched Cross/Circle.
/// - Bluetooth extended reports (`0x31` / `0x11`, 78 B): whenever mutated, recomputes IEEE CRC-32
///   over `[0xA1] + rep[0..74]` into `rep[74..78]` so strict Bluetooth readers never drop the packet!
fn filter_sony_hid_report_in_place(kind: SonyHidKind, rep: &mut [u8]) {
    let Some(p) = parse_sony_hid_report(kind, rep) else {
        return;
    };
    menyoo_dx12::note_raw_hid_gamepad(
        p.mask,
        p.lt,
        p.rt,
        p.lx,
        p.ly,
        menyoo_dx12::PAD_KIND_PLAYSTATION,
    );
    let mut mutated = false;
    let mut set_byte = |buf: &mut [u8], idx: usize, val: u8| {
        if buf[idx] != val {
            buf[idx] = val;
            mutated = true;
        }
    };
    if menyoo_dx12::blocks_game_all_analog_and_mouse() {
        set_byte(rep, p.lx_i, 128);
        set_byte(rep, p.ly_i, 128);
        set_byte(rep, p.rx_i, 128);
        set_byte(rep, p.ry_i, 128);
        set_byte(rep, p.lt_i, 0);
        set_byte(rep, p.rt_i, 0);
        set_byte(rep, p.b0_i, 0x08);
        set_byte(rep, p.b1_i, 0);
        if let Some(b2_i) = p.b2_i {
            let masked = rep[b2_i] & !p.b2_btn_mask;
            set_byte(rep, b2_i, masked);
        }
    } else {
        let block_capture = menyoo_dx12::blocks_game_pad_capture();
        let menu_open = menyoo_dx12::is_open();
        let block_dpad = menyoo_dx12::blocks_game_dpad();
        let toggle_chord = (p.mask & (0x0800 | 0x0100)) == (0x0800 | 0x0100);
        if block_capture {
            set_byte(rep, p.b0_i, 0x08); // Neutral hat + clear Square/Cross/Circle/Triangle
            let b1_masked = rep[p.b1_i] & 0xC0; // Preserve L3/R3, clear L1/R1/L2/R2/Create/Options
            set_byte(rep, p.b1_i, b1_masked);
            if let Some(b2_i) = p.b2_i {
                let masked = rep[b2_i] & !p.b2_btn_mask;
                set_byte(rep, b2_i, masked);
            }
        } else if menu_open {
            // Neutral hat (0x08) + clear Cross (0x20) & Circle (0x40); keep Square (0x10) & Triangle (0x80)!
            let b0_masked = (rep[p.b0_i] & 0x90) | 0x08;
            set_byte(rep, p.b0_i, b0_masked);
        } else {
            let mut b0 = rep[p.b0_i];
            if block_dpad || toggle_chord {
                b0 = (b0 & 0xF0) | 0x08;
            }
            if (b0 & 0x20) != 0 && menyoo_dx12::blocks_game_sdl_gamepad_button(0) {
                b0 &= !0x20;
            }
            if (b0 & 0x40) != 0 && menyoo_dx12::blocks_game_sdl_gamepad_button(1) {
                b0 &= !0x40;
            }
            set_byte(rep, p.b0_i, b0);
        }
    }
    if mutated && p.has_bt_crc && rep.len() >= 78 {
        let crc = sony_bt_hid_crc32(&rep[..74]);
        rep[74..78].copy_from_slice(&crc.to_le_bytes());
    }
}

#[inline]
unsafe fn process_sony_direct_hid_report(kind: SonyHidKind, buf: *mut c_void, len: usize) {
    if kind == SonyHidKind::None || buf.is_null() || len < 10 || !menyoo_dx12::enabled() {
        return;
    }
    let rep = unsafe { std::slice::from_raw_parts_mut(buf as *mut u8, len) };
    filter_sony_hid_report_in_place(kind, rep);
}

/// Shared in-place filter for a single `RAWINPUT` packet returned by `GetRawInputData` or
/// `GetRawInputBuffer`, preserving exact make/break (`DOWN`/`UP`) pairing so keys & mouse buttons
/// held BEFORE opening Menyoo ALWAYS deliver their release packets cleanly to the game!
unsafe fn filter_raw_input_packet(p_data: *mut c_void, pkt_len: usize) {
    const RI_KEY_BREAK: u16 = 0x0001;
    const RI_MOUSE_BTN_PAIRS: [(u16, u16, u32); 5] = [
        (0x0001, 0x0002, 1 << 0), // LBUTTON
        (0x0004, 0x0008, 1 << 1), // RBUTTON
        (0x0010, 0x0020, 1 << 2), // MBUTTON
        (0x0040, 0x0080, 1 << 3), // XBUTTON1
        (0x0100, 0x0200, 1 << 4), // XBUTTON2
    ];
    if p_data.is_null() || pkt_len < std::mem::size_of::<RawHidHeader>() {
        return;
    }
    let hdr = unsafe { &*(p_data as *const RawInputHeader) };
    if hdr.dw_type == RIM_TYPEMOUSE && pkt_len >= std::mem::size_of::<RawInputMousePacket>() {
        let pkt = unsafe { &mut *(p_data as *mut RawInputMousePacket) };
        let block_all = menyoo_dx12::blocks_game_all_analog_and_mouse();
        if block_all {
            let orig_flags = (pkt.mouse.ul_buttons & 0xFFFF) as u16;
            let mut kept_up_flags = 0u16;
            for &(down_f, up_f, bit) in &RI_MOUSE_BTN_PAIRS {
                if (orig_flags & down_f) != 0 {
                    RAWINPUT_SWALLOWED_MOUSE_BTNS.fetch_or(bit, Ordering::Relaxed);
                }
                if (orig_flags & up_f) != 0 {
                    // Only suppress `UP` if we swallowed its matching `DOWN`; pre-open held buttons pass `UP`!
                    let was_swallowed =
                        (RAWINPUT_SWALLOWED_MOUSE_BTNS.fetch_and(!bit, Ordering::Relaxed) & bit) != 0;
                    if !was_swallowed {
                        kept_up_flags |= up_f;
                    }
                }
            }
            pkt.mouse.ul_buttons = u32::from(kept_up_flags);
            pkt.mouse.ul_raw_buttons = 0;
            pkt.mouse.l_last_x = 0;
            pkt.mouse.l_last_y = 0;
            pkt.mouse.ul_extra_information = 0;
        } else if RAWINPUT_SWALLOWED_MOUSE_BTNS.load(Ordering::Relaxed) != 0 {
            // Menu just closed: strip any trailing `UP` whose `DOWN` was swallowed while open.
            let mut flags = (pkt.mouse.ul_buttons & 0xFFFF) as u16;
            for &(_down_f, up_f, bit) in &RI_MOUSE_BTN_PAIRS {
                if (flags & up_f) != 0
                    && (RAWINPUT_SWALLOWED_MOUSE_BTNS.fetch_and(!bit, Ordering::Relaxed) & bit) != 0
                {
                    flags &= !up_f;
                }
            }
            pkt.mouse.ul_buttons = (pkt.mouse.ul_buttons & 0xFFFF_0000) | u32::from(flags);
        }
        if !block_all && menyoo_dx12::telekinesis_wheel_capture_active() {
            const RI_MOUSE_WHEEL: u32 = 0x0400;
            if (pkt.mouse.ul_buttons & RI_MOUSE_WHEEL) != 0 {
                // Keep mouse aim (`l_last_x/y`) and LMB/RMB clicks 100% live while stripping ONLY
                // vertical wheel so Telekinesis push/pull never cycles weapons in RawInput games.
                pkt.mouse.ul_buttons &= !(RI_MOUSE_WHEEL | 0xFFFF_0000);
            }
        }
    } else if hdr.dw_type == RIM_TYPEKEYBOARD && pkt_len >= std::mem::size_of::<RawInputKeyboardPacket>() {
        let pkt = unsafe { &mut *(p_data as *mut RawInputKeyboardPacket) };
        let vkey = u32::from(pkt.keyboard.vkey);
        let is_break = (pkt.keyboard.flags & RI_KEY_BREAK) != 0
            || matches!(pkt.keyboard.message, WM_KEYUP | WM_SYSKEYUP);
        let suppress = if is_break {
            // Exact make/break pairing: pre-open held keys ALWAYS deliver `RI_KEY_BREAK` cleanly!
            take_vk_bit(&RAWINPUT_SWALLOWED_VKS, vkey)
        } else {
            let block = menyoo_dx12::blocks_game_vk(vkey)
                || (vkey == 0xFF && menyoo_dx12::blocks_game_char());
            if block {
                mark_vk_bit(&RAWINPUT_SWALLOWED_VKS, vkey);
            }
            block
        };
        if suppress {
            pkt.keyboard.make_code = 0;
            pkt.keyboard.flags = 0;
            pkt.keyboard.reserved = 0;
            pkt.keyboard.vkey = 0;
            pkt.keyboard.message = 0;
            pkt.keyboard.extra_information = 0;
        }
    } else if hdr.dw_type == RIM_TYPEHID {
        let kind = classify_raw_hid_device(hdr.h_device);
        if kind != SonyHidKind::None {
            let hid_hdr = unsafe { &*(p_data as *const RawHidHeader) };
            let stride = hid_hdr.dw_size_hid as usize;
            let count = (hid_hdr.dw_count as usize).min(8);
            let data_off = std::mem::size_of::<RawHidHeader>();
            if stride >= 10 && count > 0 && data_off.saturating_add(stride.saturating_mul(count)) <= pkt_len
            {
                let base_ptr = unsafe { (p_data as *mut u8).add(data_off) };
                for i in 0..count {
                    let rep = unsafe {
                        std::slice::from_raw_parts_mut(base_ptr.add(i * stride), stride)
                    };
                    filter_sony_hid_report_in_place(kind, rep);
                }
            }
        }
    }
}

unsafe extern "system" fn hook_get_raw_input_data(
    h_raw_input: *mut c_void,
    ui_command: u32,
    p_data: *mut c_void,
    pcb_size: *mut u32,
    cb_size_header: u32,
) -> u32 {
    let orig_ptr = ORIG_GET_RAW_INPUT_DATA.load(Ordering::Acquire);
    if orig_ptr == 0 {
        return u32::MAX;
    }
    let orig: GetRawInputDataFn = unsafe { std::mem::transmute(orig_ptr) };
    let res = unsafe { orig(h_raw_input, ui_command, p_data, pcb_size, cb_size_header) };
    // Never alter size-query calls (`p_data == NULL`), errors (`u32::MAX`), or non-RID_INPUT reads.
    if p_data.is_null()
        || res == u32::MAX
        || ui_command != RID_INPUT
        || cb_size_header as usize != std::mem::size_of::<RawInputHeader>()
        || !menyoo_dx12::enabled()
    {
        return res;
    }
    unsafe { filter_raw_input_packet(p_data, res as usize) };
    res
}

/// Filters batched `RAWINPUT` packets returned by `user32!GetRawInputBuffer` (used by SDL3's
/// Windows raw-input backend!) using Win64 8-byte `NEXTRAWINPUTBLOCK` alignment.
unsafe extern "system" fn hook_get_raw_input_buffer(
    p_data: *mut c_void,
    pcb_size: *mut u32,
    cb_size_header: u32,
) -> u32 {
    let orig_ptr = ORIG_GET_RAW_INPUT_BUFFER.load(Ordering::Acquire);
    if orig_ptr == 0 {
        return u32::MAX;
    }
    let cap_bytes = if !pcb_size.is_null() {
        unsafe { *pcb_size as usize }
    } else {
        0
    };
    let orig: GetRawInputBufferFn = unsafe { std::mem::transmute(orig_ptr) };
    let count = unsafe { orig(p_data, pcb_size, cb_size_header) };
    if p_data.is_null()
        || count == 0
        || count == u32::MAX
        || cb_size_header as usize != std::mem::size_of::<RawInputHeader>()
        || cap_bytes < std::mem::size_of::<RawInputHeader>()
        || !menyoo_dx12::enabled()
    {
        return count;
    }
    let base = p_data as *mut u8;
    let base_addr = base as usize;
    let mut off = 0usize;
    let max_pkts = (count as usize).min(128);
    for _ in 0..max_pkts {
        if off.saturating_add(std::mem::size_of::<RawInputHeader>()) > cap_bytes {
            break;
        }
        let pkt_ptr = unsafe { base.add(off) };
        let pkt_sz = unsafe { (*(pkt_ptr as *const RawInputHeader)).dw_size as usize };
        if pkt_sz < std::mem::size_of::<RawInputHeader>() || off.saturating_add(pkt_sz) > cap_bytes {
            break;
        }
        unsafe { filter_raw_input_packet(pkt_ptr.cast(), pkt_sz) };
        let next_addr = base_addr
            .saturating_add(off)
            .saturating_add(pkt_sz)
            .saturating_add(7)
            & !7usize;
        let next_off = next_addr.saturating_sub(base_addr);
        if next_off <= off {
            break;
        }
        off = next_off;
    }
    count
}

#[inline]
unsafe fn xinput_get_state_filtered(
    orig_slot: &AtomicUsize,
    dw_user_index: u32,
    p_state: *mut XInputState,
) -> u32 {
    let orig_ptr = orig_slot.load(Ordering::Acquire);
    if orig_ptr == 0 {
        return 1167; // ERROR_DEVICE_NOT_CONNECTED
    }
    let orig: XInputGetStateFn = unsafe { std::mem::transmute(orig_ptr) };
    let res = unsafe { orig(dw_user_index, p_state) };
    if res == 0 && !p_state.is_null() && menyoo_dx12::enabled() {
        let gp = unsafe { &mut (*p_state).gamepad };
        if dw_user_index < 4 {
            menyoo_dx12::note_host_xinput_gamepad(
                gp.w_buttons,
                gp.b_left_trigger,
                gp.b_right_trigger,
                gp.s_thumb_lx,
                gp.s_thumb_ly,
            );
        }
        let suppress_mask =
            menyoo_dx12::xinput_suppressed_buttons_mask_for(dw_user_index, gp.w_buttons);
        if menyoo_dx12::blocks_game_all_analog_and_mouse() {
            gp.w_buttons = 0;
            gp.b_left_trigger = 0;
            gp.b_right_trigger = 0;
            gp.s_thumb_lx = 0;
            gp.s_thumb_ly = 0;
            gp.s_thumb_rx = 0;
            gp.s_thumb_ry = 0;
        } else if suppress_mask != 0 {
            gp.w_buttons &= !suppress_mask;
        } else if (gp.w_buttons & (XINPUT_RB | XINPUT_DPAD_LEFT)) == (XINPUT_RB | XINPUT_DPAD_LEFT) {
            // Suppress D-Pad Left on the exact toggle-chord frame before the 125 Hz poller wakes.
            gp.w_buttons &= !XINPUT_DPAD_LEFT;
        }
    }
    res
}

unsafe extern "system" fn hook_xinput_get_state_1_4(
    dw_user_index: u32,
    p_state: *mut XInputState,
) -> u32 {
    unsafe { xinput_get_state_filtered(&ORIG_XINPUT_1_4, dw_user_index, p_state) }
}

unsafe extern "system" fn hook_xinput_get_state_ex_1_4(
    dw_user_index: u32,
    p_state: *mut XInputState,
) -> u32 {
    unsafe { xinput_get_state_filtered(&ORIG_XINPUT_1_4_EX, dw_user_index, p_state) }
}

unsafe extern "system" fn hook_xinput_get_state_9_1_0(
    dw_user_index: u32,
    p_state: *mut XInputState,
) -> u32 {
    unsafe { xinput_get_state_filtered(&ORIG_XINPUT_9_1_0, dw_user_index, p_state) }
}

unsafe extern "system" fn hook_xinput_get_state_1_3(
    dw_user_index: u32,
    p_state: *mut XInputState,
) -> u32 {
    unsafe { xinput_get_state_filtered(&ORIG_XINPUT_1_3, dw_user_index, p_state) }
}

unsafe extern "system" fn hook_xinput_get_state_ex_1_3(
    dw_user_index: u32,
    p_state: *mut XInputState,
) -> u32 {
    unsafe { xinput_get_state_filtered(&ORIG_XINPUT_1_3_EX, dw_user_index, p_state) }
}

/// Masks ONLY the HID D-Pad Hat Switch (`UsagePage 0x01 / Usage 0x39 -> 8` neutral) on native
/// HID/DualSense/DS4 hosts while Menyoo is open or toggling, preserving sticks & triggers 100%!
unsafe extern "system" fn hook_hidp_get_usage_value(
    report_type: u32,
    usage_page: u16,
    link_collection: u16,
    usage: u16,
    usage_value: *mut u32,
    preparsed_data: *mut c_void,
    report: *mut u8,
    report_length: u32,
) -> i32 {
    let orig_ptr = ORIG_HIDP_GET_USAGE_VALUE.load(Ordering::Acquire);
    if orig_ptr == 0 {
        return -1;
    }
    let orig: HidPGetUsageValueFn = unsafe { std::mem::transmute(orig_ptr) };
    let status = unsafe {
        orig(
            report_type,
            usage_page,
            link_collection,
            usage,
            usage_value,
            preparsed_data,
            report,
            report_length,
        )
    };
    if status == HIDP_STATUS_SUCCESS
        && report_type == HIDP_INPUT_REPORT
        && usage_page == HID_USAGE_PAGE_GENERIC_DESKTOP
        && !usage_value.is_null()
    {
        if usage == HID_USAGE_GENERIC_HATSWITCH && menyoo_dx12::blocks_game_dpad() {
            unsafe {
                *usage_value = HID_HATSWITCH_NEUTRAL;
            }
        } else if menyoo_dx12::blocks_game_all_analog_and_mouse() {
            match usage {
                0x30 | 0x31 | 0x32 | 0x35 => unsafe {
                    *usage_value = if *usage_value > 0xFF { 0x8000 } else { 0x80 };
                },
                0x33 | 0x34 => unsafe {
                    *usage_value = 0;
                },
                _ => {}
            }
        }
    }
    status
}

/// Filters native HID button arrays (`UsagePage 0x09`):
/// - Modal `text_prompt` / `awaiting_rebind`: zeroes the entire button list (`*usage_length = 0`).
/// - Open menu with PlayStation DualSense/DS4 active: strips Cross (`2`) & Circle (`3`) in-place
///   while preserving Square (`1`), Triangle (`4`), L1 (`5`), R1 (`6`), etc.
unsafe extern "system" fn hook_hidp_get_usages(
    report_type: u32,
    usage_page: u16,
    link_collection: u16,
    usage_list: *mut u16,
    usage_length: *mut u32,
    preparsed_data: *mut c_void,
    report: *mut u8,
    report_length: u32,
) -> i32 {
    let orig_ptr = ORIG_HIDP_GET_USAGES.load(Ordering::Acquire);
    if orig_ptr == 0 {
        return -1;
    }
    let orig: HidPGetUsagesFn = unsafe { std::mem::transmute(orig_ptr) };
    let status = unsafe {
        orig(
            report_type,
            usage_page,
            link_collection,
            usage_list,
            usage_length,
            preparsed_data,
            report,
            report_length,
        )
    };
    if status == HIDP_STATUS_SUCCESS
        && report_type == HIDP_INPUT_REPORT
        && usage_page == HID_USAGE_PAGE_BUTTON
        && !usage_length.is_null()
    {
        if menyoo_dx12::blocks_game_pad_capture() || menyoo_dx12::blocks_game_all_analog_and_mouse() {
            unsafe {
                *usage_length = 0;
            }
        } else if menyoo_dx12::is_open()
            && menyoo_dx12::menu::BRIDGE.pad_kind.load(Ordering::Relaxed)
                == menyoo_dx12::PAD_KIND_PLAYSTATION
            && !usage_list.is_null()
        {
            let count = unsafe { *usage_length as usize };
            let mut write = 0usize;
            for read in 0..count {
                let u = unsafe { *usage_list.add(read) };
                if !matches!(u, 2 | 3) {
                    if write != read {
                        unsafe {
                            *usage_list.add(write) = u;
                        }
                    }
                    write += 1;
                }
            }
            unsafe {
                *usage_length = write as u32;
            }
        }
    }
    status
}

// ---------------------------------------------------------------------------
// Direct Win32 HID (`HidD_GetAttributes` + `CreateFileW`/`ReadFile`/`OVERLAPPED`)
// Intercepts hosts that read DualSense / DualShock 4 directly via Win32 HID I/O,
// bypassing RawInput, XInput, WinMM, and SDL entirely.
// ---------------------------------------------------------------------------

const ERROR_IO_INCOMPLETE: u32 = 996;
const ERROR_IO_PENDING: u32 = 997;
const WIN32_WAIT_TIMEOUT: u32 = 258;
const WIN32_WAIT_IO_COMPLETION: u32 = 192;

unsafe extern "system" fn hook_hidd_get_attributes(
    hid_device_object: *mut c_void,
    attributes: *mut HidDAttributes,
) -> u8 {
    let orig_ptr = ORIG_HIDD_GET_ATTRIBUTES.load(Ordering::Acquire);
    if orig_ptr == 0 {
        return 0;
    }
    let orig: HidDGetAttributesFn = unsafe { std::mem::transmute(orig_ptr) };
    let ok = unsafe { orig(hid_device_object, attributes) };
    if ok != 0 && !hid_device_object.is_null() && !attributes.is_null() {
        let attrs = unsafe { &*attributes };
        let kind = classify_sony_vid_pid(u32::from(attrs.vendor_id), u32::from(attrs.product_id));
        if kind != SonyHidKind::None {
            register_sony_hid_handle(hid_device_object as usize, kind);
        }
    }
    ok
}

unsafe extern "system" fn hook_create_file_w(
    lp_file_name: *const u16,
    dw_desired_access: u32,
    dw_share_mode: u32,
    lp_security_attributes: *const c_void,
    dw_creation_disposition: u32,
    dw_flags_and_attributes: u32,
    h_template_file: *mut c_void,
) -> *mut c_void {
    let orig_ptr = ORIG_CREATE_FILE_W.load(Ordering::Acquire);
    if orig_ptr == 0 {
        return (-1isize) as *mut c_void;
    }
    let kind = unsafe { classify_sony_hid_path_w(lp_file_name) };
    let orig: CreateFileWFn = unsafe { std::mem::transmute(orig_ptr) };
    let h = unsafe {
        orig(
            lp_file_name,
            dw_desired_access,
            dw_share_mode,
            lp_security_attributes,
            dw_creation_disposition,
            dw_flags_and_attributes,
            h_template_file,
        )
    };
    let hv = h as usize;
    if hv != 0 && hv != usize::MAX {
        if kind != SonyHidKind::None {
            register_sony_hid_handle(hv, kind);
        } else if SONY_HID_HANDLE_COUNT.load(Ordering::Relaxed) != 0 {
            // Guard against OS handle-number reuse if a tracked HID handle was closed outside our IAT.
            unregister_sony_hid_handle(hv);
        }
    }
    h
}

unsafe extern "system" fn hook_close_handle(h_object: *mut c_void) -> i32 {
    if SONY_HID_HANDLE_COUNT.load(Ordering::Relaxed) != 0 {
        unregister_sony_hid_handle(h_object as usize);
    }
    let orig_ptr = ORIG_CLOSE_HANDLE.load(Ordering::Acquire);
    if orig_ptr == 0 {
        return 0;
    }
    let orig: CloseHandleFn = unsafe { std::mem::transmute(orig_ptr) };
    unsafe { orig(h_object) }
}

unsafe extern "system" fn hook_read_file(
    h_file: *mut c_void,
    lp_buffer: *mut c_void,
    n_number_of_bytes_to_read: u32,
    lp_number_of_bytes_read: *mut u32,
    lp_overlapped: *mut WinOverlapped,
) -> i32 {
    let orig_ptr = ORIG_READ_FILE.load(Ordering::Acquire);
    if orig_ptr == 0 {
        return 0;
    }
    let orig: ReadFileFn = unsafe { std::mem::transmute(orig_ptr) };
    // `< 1 ns` fast-path for all normal disk/pipe I/O when no Sony HID handles are open.
    let kind = if SONY_HID_HANDLE_COUNT.load(Ordering::Relaxed) == 0 {
        SonyHidKind::None
    } else {
        lookup_sony_hid_handle(h_file as usize)
    };
    let ok = unsafe {
        orig(
            h_file,
            lp_buffer,
            n_number_of_bytes_to_read,
            lp_number_of_bytes_read,
            lp_overlapped,
        )
    };
    if kind == SonyHidKind::None || lp_buffer.is_null() {
        return ok;
    }
    if ok != 0 {
        // If the caller reused an `OVERLAPPED` after an earlier cancelled async read, purge any
        // stale pending record before filtering this synchronous completion.
        if !lp_overlapped.is_null() && PENDING_HID_OVERLAPPED_COUNT.load(Ordering::Relaxed) != 0 {
            let _ = take_pending_hid_overlapped(lp_overlapped as usize, h_file as usize);
        }
        // Synchronous completion (even on `FILE_FLAG_OVERLAPPED` handles when a HID report is ready).
        let len = if !lp_number_of_bytes_read.is_null() {
            unsafe { *lp_number_of_bytes_read as usize }
        } else if !lp_overlapped.is_null() {
            unsafe { (*lp_overlapped).internal_high }
        } else {
            0
        }
        .min(n_number_of_bytes_to_read as usize);
        unsafe {
            process_sony_direct_hid_report(kind, lp_buffer, len);
        }
    } else if !lp_overlapped.is_null() {
        let err = unsafe { GetLastError() };
        if err == ERROR_IO_PENDING {
            stash_pending_hid_overlapped(
                lp_overlapped as usize,
                h_file as usize,
                lp_buffer as usize,
                n_number_of_bytes_to_read as usize,
                kind,
            );
        } else if PENDING_HID_OVERLAPPED_COUNT.load(Ordering::Relaxed) != 0 {
            // Hard read error (e.g. `ERROR_DEVICE_NOT_CONNECTED` on USB unplug): drop any stale
            // pending slot for this `OVERLAPPED` so a later call never touches freed caller memory.
            let _ = take_pending_hid_overlapped(lp_overlapped as usize, h_file as usize);
        }
        unsafe {
            SetLastError(err);
        }
    }
    ok
}

#[inline]
unsafe fn finish_overlapped_hid_result(
    h_file: *mut c_void,
    lp_overlapped: *mut WinOverlapped,
    lp_bytes_transferred: *mut u32,
    ok: i32,
) {
    if lp_overlapped.is_null() {
        return;
    }
    if ok != 0 {
        if let Some((buf, cap, kind)) =
            take_pending_hid_overlapped(lp_overlapped as usize, h_file as usize)
        {
            let len = if !lp_bytes_transferred.is_null() {
                unsafe { *lp_bytes_transferred as usize }
            } else {
                unsafe { (*lp_overlapped).internal_high }
            }
            .min(cap);
            unsafe {
                process_sony_direct_hid_report(kind, buf as *mut c_void, len);
            }
        }
    } else {
        let err = unsafe { GetLastError() };
        if !matches!(
            err,
            ERROR_IO_INCOMPLETE | WIN32_WAIT_TIMEOUT | WIN32_WAIT_IO_COMPLETION
        ) {
            let _ = take_pending_hid_overlapped(lp_overlapped as usize, h_file as usize);
        }
        unsafe {
            SetLastError(err);
        }
    }
}

unsafe extern "system" fn hook_get_overlapped_result(
    h_file: *mut c_void,
    lp_overlapped: *mut WinOverlapped,
    lp_number_of_bytes_transferred: *mut u32,
    b_wait: i32,
) -> i32 {
    let orig_ptr = ORIG_GET_OVERLAPPED_RESULT.load(Ordering::Acquire);
    if orig_ptr == 0 {
        return 0;
    }
    let orig: GetOverlappedResultFn = unsafe { std::mem::transmute(orig_ptr) };
    if PENDING_HID_OVERLAPPED_COUNT.load(Ordering::Relaxed) == 0 {
        return unsafe { orig(h_file, lp_overlapped, lp_number_of_bytes_transferred, b_wait) };
    }
    let ok = unsafe { orig(h_file, lp_overlapped, lp_number_of_bytes_transferred, b_wait) };
    unsafe {
        finish_overlapped_hid_result(h_file, lp_overlapped, lp_number_of_bytes_transferred, ok);
    }
    ok
}

unsafe extern "system" fn hook_get_overlapped_result_ex(
    h_file: *mut c_void,
    lp_overlapped: *mut WinOverlapped,
    lp_number_of_bytes_transferred: *mut u32,
    dw_milliseconds: u32,
    b_alertable: i32,
) -> i32 {
    let orig_ptr = ORIG_GET_OVERLAPPED_RESULT_EX.load(Ordering::Acquire);
    if orig_ptr == 0 {
        return 0;
    }
    let orig: GetOverlappedResultExFn = unsafe { std::mem::transmute(orig_ptr) };
    if PENDING_HID_OVERLAPPED_COUNT.load(Ordering::Relaxed) == 0 {
        return unsafe {
            orig(
                h_file,
                lp_overlapped,
                lp_number_of_bytes_transferred,
                dw_milliseconds,
                b_alertable,
            )
        };
    }
    let ok = unsafe {
        orig(
            h_file,
            lp_overlapped,
            lp_number_of_bytes_transferred,
            dw_milliseconds,
            b_alertable,
        )
    };
    unsafe {
        finish_overlapped_hid_result(h_file, lp_overlapped, lp_number_of_bytes_transferred, ok);
    }
    ok
}

// ---------------------------------------------------------------------------
// SDL3 / SDL2 Universal Input Suppression & Lock-Free Gamepad Snooping
// ---------------------------------------------------------------------------

/// Merges button state across up to 4 concurrently polled SDL gamepad handles so polling an
/// idle secondary controller never flip-flops an active controller's button bits at 60 Hz!
#[inline]
fn update_sdl_pad_handle_button_at(
    gamepad: *mut c_void,
    button: i32,
    pressed: bool,
    now_ms: u64,
) -> bool {
    if !(0..=14).contains(&button) || gamepad.is_null() {
        return pressed;
    }
    let h = gamepad as usize;
    let bit = 1u32 << (button as u32);

    // Reclaim any disconnected / BT-sleeping handle slot not polled for > 1 s so hot-plug
    // cycles with fresh `SDL_Gamepad*` pointers can never exhaust the 4-slot table!
    for i in 0..4 {
        let cur = SDL_PAD_HANDLES[i].load(Ordering::Acquire);
        if cur != 0 && cur != h {
            let last = SDL_PAD_LAST_SEEN_MS[i].load(Ordering::Relaxed);
            if last != 0 && now_ms.saturating_sub(last) > SDL_PAD_HANDLE_STALE_MS {
                SDL_PAD_MASKS[i].store(0, Ordering::Relaxed);
                SDL_PAD_LAST_SEEN_MS[i].store(0, Ordering::Relaxed);
                let _ = SDL_PAD_HANDLES[i].compare_exchange(cur, 0, Ordering::AcqRel, Ordering::Acquire);
            }
        }
    }

    let mut slot_idx = None;
    for (i, slot) in SDL_PAD_HANDLES.iter().enumerate() {
        let cur = slot.load(Ordering::Acquire);
        if cur == h {
            slot_idx = Some(i);
            break;
        }
        if cur == 0 {
            match slot.compare_exchange(0, h, Ordering::AcqRel, Ordering::Acquire) {
                Ok(_) => {
                    SDL_PAD_MASKS[i].store(0, Ordering::Relaxed);
                    slot_idx = Some(i);
                    break;
                }
                Err(existing) if existing == h => {
                    slot_idx = Some(i);
                    break;
                }
                Err(_) => continue,
            }
        }
    }
    if let Some(i) = slot_idx {
        SDL_PAD_LAST_SEEN_MS[i].store(now_ms, Ordering::Relaxed);
        if pressed {
            SDL_PAD_MASKS[i].fetch_or(bit, Ordering::Relaxed);
        } else {
            SDL_PAD_MASKS[i].fetch_and(!bit, Ordering::Relaxed);
        }
        let mut merged = 0u32;
        for m in &SDL_PAD_MASKS {
            merged |= m.load(Ordering::Relaxed);
        }
        (merged & bit) != 0
    } else {
        pressed
    }
}

#[inline]
fn update_sdl_pad_handle_button(gamepad: *mut c_void, button: i32, pressed: bool) -> bool {
    update_sdl_pad_handle_button_at(gamepad, button, pressed, proxy_monotonic_ms())
}

#[inline]
unsafe fn sdl_get_gamepad_button_impl(
    orig_slot: &AtomicUsize,
    gamepad: *mut c_void,
    button: i32,
) -> u8 {
    let orig_ptr = orig_slot.load(Ordering::Acquire);
    if orig_ptr == 0 {
        return 0;
    }
    let orig: SdlGetGamepadButtonFn = unsafe { std::mem::transmute(orig_ptr) };
    let raw = unsafe { orig(gamepad, button) };
    if menyoo_dx12::enabled() {
        let pressed = raw != 0;
        let merged_pressed = update_sdl_pad_handle_button(gamepad, button, pressed);
        menyoo_dx12::note_host_sdl_gamepad_button(button, merged_pressed);
        if pressed && menyoo_dx12::blocks_game_sdl_gamepad_button(button) {
            return 0;
        }
    }
    raw
}

unsafe extern "C" fn hook_sdl3_get_gamepad_button(gamepad: *mut c_void, button: i32) -> u8 {
    unsafe { sdl_get_gamepad_button_impl(&ORIG_SDL3_GET_GAMEPAD_BUTTON, gamepad, button) }
}

unsafe extern "C" fn hook_sdl2_get_gamepad_button(gamepad: *mut c_void, button: i32) -> u8 {
    unsafe { sdl_get_gamepad_button_impl(&ORIG_SDL2_GET_GAMEPAD_BUTTON, gamepad, button) }
}

#[inline]
unsafe fn sdl_get_gamepad_axis_impl(
    orig_slot: &AtomicUsize,
    gamepad: *mut c_void,
    axis: i32,
) -> i16 {
    if menyoo_dx12::blocks_game_all_analog_and_mouse() {
        return 0;
    }
    let orig_ptr = orig_slot.load(Ordering::Acquire);
    if orig_ptr == 0 {
        return 0;
    }
    let orig: SdlGetGamepadAxisFn = unsafe { std::mem::transmute(orig_ptr) };
    unsafe { orig(gamepad, axis) }
}

unsafe extern "C" fn hook_sdl3_get_gamepad_axis(gamepad: *mut c_void, axis: i32) -> i16 {
    unsafe { sdl_get_gamepad_axis_impl(&ORIG_SDL3_GET_GAMEPAD_AXIS, gamepad, axis) }
}

unsafe extern "C" fn hook_sdl2_get_gamepad_axis(gamepad: *mut c_void, axis: i32) -> i16 {
    unsafe { sdl_get_gamepad_axis_impl(&ORIG_SDL2_GET_GAMEPAD_AXIS, gamepad, axis) }
}

/// Masks `SDL_GetJoystickHat` (SDL3) / `SDL_JoystickGetHat` (SDL2) to `0` (`SDL_HAT_CENTERED`)
/// whenever Menyoo is suppressing D-Pad navigation so D-Pad Up never opens the in-game phone!
#[inline]
unsafe fn sdl_get_joystick_hat_impl(
    orig_slot: &AtomicUsize,
    joystick: *mut c_void,
    hat: i32,
) -> u8 {
    if menyoo_dx12::blocks_game_dpad() {
        return 0; // SDL_HAT_CENTERED
    }
    let orig_ptr = orig_slot.load(Ordering::Acquire);
    if orig_ptr == 0 {
        return 0;
    }
    let orig: SdlGetJoystickHatFn = unsafe { std::mem::transmute(orig_ptr) };
    unsafe { orig(joystick, hat) }
}

unsafe extern "C" fn hook_sdl3_get_joystick_hat(joystick: *mut c_void, hat: i32) -> u8 {
    unsafe { sdl_get_joystick_hat_impl(&ORIG_SDL3_GET_JOYSTICK_HAT, joystick, hat) }
}

unsafe extern "C" fn hook_sdl2_get_joystick_hat(joystick: *mut c_void, hat: i32) -> u8 {
    unsafe { sdl_get_joystick_hat_impl(&ORIG_SDL2_GET_JOYSTICK_HAT, joystick, hat) }
}

unsafe extern "C" fn hook_sdl_get_mouse_state(x: *mut u32, y: *mut u32) -> u32 {
    let orig_ptr = ORIG_SDL_GET_MOUSE_STATE.load(Ordering::Acquire);
    if orig_ptr == 0 {
        return 0;
    }
    let orig: SdlGetMouseStateFn = unsafe { std::mem::transmute(orig_ptr) };
    let mask = unsafe { orig(x, y) };
    if menyoo_dx12::blocks_game_all_analog_and_mouse() {
        0
    } else {
        mask
    }
}

unsafe extern "C" fn hook_sdl_get_rel_mouse_state(x: *mut u32, y: *mut u32) -> u32 {
    let orig_ptr = ORIG_SDL_GET_REL_MOUSE_STATE.load(Ordering::Acquire);
    if orig_ptr == 0 {
        return 0;
    }
    let orig: SdlGetMouseStateFn = unsafe { std::mem::transmute(orig_ptr) };
    let mask = unsafe { orig(x, y) };
    if menyoo_dx12::blocks_game_all_analog_and_mouse() {
        // Bit pattern `0u32` equals both `0i32` (SDL2) and `0.0f32` (SDL3)!
        if !x.is_null() {
            unsafe { *x = 0 };
        }
        if !y.is_null() {
            unsafe { *y = 0 };
        }
        return 0;
    }
    mask
}

/// Evaluates whether a single `SDL_Event` should be swallowed from the host game, with exact
/// `DOWN`/`UP` pairing so keys/buttons held BEFORE opening Menyoo never get stuck!
///
/// Verified Win64 struct offsets:
/// - SDL3: `SDL_KeyboardEvent.scancode` @ `+24` (`u32`), `SDL_GamepadButtonEvent.button` @ `+20` (`u8`).
/// - SDL2: `SDL_KeyboardEvent.keysym.scancode` @ `+16` (`u32`), `SDL_ControllerButtonEvent.button` @ `+12` (`u8`).
unsafe fn should_swallow_sdl_event(ev_ptr: *const c_void, is_v2: bool, consume: bool) -> bool {
    if ev_ptr.is_null() {
        return false;
    }
    let base = ev_ptr as *const u8;
    let ev_type = unsafe { *(base as *const u32) };
    match ev_type {
        SDL_EVENT_KEY_DOWN => {
            let sc_off = if is_v2 { 16usize } else { 24usize };
            let sc = unsafe { *(base.add(sc_off) as *const u32) };
            if menyoo_dx12::blocks_game_sdl_scancode(sc) {
                if consume && (sc as usize) < 512 {
                    SDL_SWALLOWED_SCANCODES[(sc >> 6) as usize]
                        .fetch_or(1u64 << (sc & 63), Ordering::Relaxed);
                }
                return true;
            }
            false
        }
        SDL_EVENT_KEY_UP => {
            let sc_off = if is_v2 { 16usize } else { 24usize };
            let sc = unsafe { *(base.add(sc_off) as *const u32) };
            if (sc as usize) < 512 {
                let word = &SDL_SWALLOWED_SCANCODES[(sc >> 6) as usize];
                let bit = 1u64 << (sc & 63);
                let prev = if consume {
                    word.fetch_and(!bit, Ordering::Relaxed)
                } else {
                    word.load(Ordering::Relaxed)
                };
                if (prev & bit) != 0 {
                    return true;
                }
            }
            false
        }
        SDL_EVENT_TEXT_INPUT => menyoo_dx12::blocks_game_char(),
        SDL_EVENT_MOUSE_BUTTON_DOWN => {
            let btn_off = if is_v2 { 16usize } else { 24usize };
            let btn = unsafe { *base.add(btn_off) };
            if menyoo_dx12::blocks_game_all_analog_and_mouse() {
                if consume && btn < 32 {
                    SDL_SWALLOWED_MOUSE_BTNS.fetch_or(1u32 << btn, Ordering::Relaxed);
                }
                return true;
            }
            false
        }
        SDL_EVENT_MOUSE_BUTTON_UP => {
            let btn_off = if is_v2 { 16usize } else { 24usize };
            let btn = unsafe { *base.add(btn_off) };
            if btn < 32 {
                let bit = 1u32 << btn;
                let prev = if consume {
                    SDL_SWALLOWED_MOUSE_BTNS.fetch_and(!bit, Ordering::Relaxed)
                } else {
                    SDL_SWALLOWED_MOUSE_BTNS.load(Ordering::Relaxed)
                };
                if (prev & bit) != 0 {
                    return true;
                }
            }
            false
        }
        SDL_EVENT_JOYSTICK_BUTTON_DOWN => {
            let btn_off = if is_v2 { 12usize } else { 20usize };
            let btn = unsafe { *base.add(btn_off) };
            if menyoo_dx12::blocks_game_all_analog_and_mouse() {
                if consume && btn < 64 {
                    SDL_SWALLOWED_JOY_BTNS.fetch_or(1u64 << btn, Ordering::Relaxed);
                }
                return true;
            }
            false
        }
        SDL_EVENT_JOYSTICK_BUTTON_UP => {
            let btn_off = if is_v2 { 12usize } else { 20usize };
            let btn = unsafe { *base.add(btn_off) };
            if btn < 64 {
                let bit = 1u64 << btn;
                let prev = if consume {
                    SDL_SWALLOWED_JOY_BTNS.fetch_and(!bit, Ordering::Relaxed)
                } else {
                    SDL_SWALLOWED_JOY_BTNS.load(Ordering::Relaxed)
                };
                if (prev & bit) != 0 {
                    return true;
                }
            }
            false
        }
        SDL_EVENT_JOYSTICK_HAT_MOTION => {
            // `SDL_JoyHatEvent.value` (`Uint8`): +21 in SDL3, +13 in SDL2 (`0 = SDL_HAT_CENTERED`).
            // Always suppress directional hat presses while Menyoo is open/toggling (`blocks_game_dpad()`),
            // even when `Block ALL Game Input` is OFF, while letting pre-open centered (`0`) releases pass!
            let val_off = if is_v2 { 13usize } else { 21usize };
            let hat_val = unsafe { *base.add(val_off) };
            if hat_val == 0 {
                if consume {
                    SDL_SWALLOWED_JOY_HAT.swap(false, Ordering::Relaxed)
                } else {
                    SDL_SWALLOWED_JOY_HAT.load(Ordering::Relaxed)
                }
            } else if menyoo_dx12::blocks_game_dpad() {
                if consume {
                    SDL_SWALLOWED_JOY_HAT.store(true, Ordering::Relaxed);
                }
                true
            } else {
                false
            }
        }
        SDL_EVENT_JOYSTICK_REMOVED => {
            if consume {
                SDL_SWALLOWED_JOY_BTNS.store(0, Ordering::Relaxed);
                SDL_SWALLOWED_JOY_HAT.store(false, Ordering::Relaxed);
            }
            false
        }
        SDL_EVENT_MOUSE_WHEEL => {
            menyoo_dx12::blocks_game_all_analog_and_mouse()
                || menyoo_dx12::telekinesis_wheel_capture_active()
        }
        SDL_EVENT_MOUSE_MOTION | SDL_EVENT_JOYSTICK_AXIS_MOTION => {
            menyoo_dx12::blocks_game_all_analog_and_mouse()
        }
        t if (!is_v2 && t == SDL3_EVENT_GAMEPAD_REMOVED)
            || (is_v2 && t == SDL2_EVENT_CONTROLLER_REMOVED) =>
        {
            if consume {
                for m in &SDL_PAD_MASKS {
                    m.store(0, Ordering::Relaxed);
                }
                for h in &SDL_PAD_HANDLES {
                    h.store(0, Ordering::Relaxed);
                }
                for ts in &SDL_PAD_LAST_SEEN_MS {
                    ts.store(0, Ordering::Relaxed);
                }
                SDL_SWALLOWED_PAD_BTNS.store(0, Ordering::Relaxed);
                SDL_SWALLOWED_JOY_BTNS.store(0, Ordering::Relaxed);
                SDL_SWALLOWED_JOY_HAT.store(false, Ordering::Relaxed);
                menyoo_dx12::clear_host_sdl_gamepad();
            }
            false
        }
        t if (!is_v2 && t == SDL3_EVENT_GAMEPAD_AXIS_MOTION)
            || (is_v2 && t == SDL2_EVENT_CONTROLLER_AXIS_MOTION) =>
        {
            menyoo_dx12::blocks_game_all_analog_and_mouse()
        }
        t if (!is_v2 && t == SDL3_EVENT_GAMEPAD_BUTTON_DOWN)
            || (is_v2 && t == SDL2_EVENT_CONTROLLER_BUTTON_DOWN) =>
        {
            let btn_off = if is_v2 { 12usize } else { 20usize };
            let btn = unsafe { i32::from(*base.add(btn_off)) };
            if consume {
                menyoo_dx12::note_host_sdl_gamepad_button(btn, true);
            }
            if menyoo_dx12::blocks_game_sdl_gamepad_button(btn) {
                if consume && (0..32).contains(&btn) {
                    SDL_SWALLOWED_PAD_BTNS.fetch_or(1u32 << (btn as u32), Ordering::Relaxed);
                }
                return true;
            }
            false
        }
        t if (!is_v2 && t == SDL3_EVENT_GAMEPAD_BUTTON_UP)
            || (is_v2 && t == SDL2_EVENT_CONTROLLER_BUTTON_UP) =>
        {
            let btn_off = if is_v2 { 12usize } else { 20usize };
            let btn = unsafe { i32::from(*base.add(btn_off)) };
            if consume {
                menyoo_dx12::note_host_sdl_gamepad_button(btn, false);
            }
            if (0..32).contains(&btn) {
                let bit = 1u32 << (btn as u32);
                let prev = if consume {
                    SDL_SWALLOWED_PAD_BTNS.fetch_and(!bit, Ordering::Relaxed)
                } else {
                    SDL_SWALLOWED_PAD_BTNS.load(Ordering::Relaxed)
                };
                if (prev & bit) != 0 {
                    return true;
                }
            }
            false
        }
        _ => false,
    }
}

#[inline]
unsafe fn sdl_poll_event_impl(
    orig_slot: &AtomicUsize,
    event: *mut c_void,
    is_v2: bool,
) -> i32 {
    let orig_ptr = orig_slot.load(Ordering::Acquire);
    if orig_ptr == 0 {
        return 0;
    }
    let orig: SdlPollEventFn = unsafe { std::mem::transmute(orig_ptr) };
    // `SDL_PollEvent(NULL)` only peeks queue non-emptiness; pass through verbatim.
    if event.is_null() {
        return unsafe { orig(event) };
    }
    for _ in 0..64 {
        let ret = unsafe { orig(event) };
        let has_ev = if is_v2 { ret != 0 } else { (ret & 0xFF) != 0 };
        if !has_ev {
            return 0;
        }
        if !menyoo_dx12::enabled() || !unsafe { should_swallow_sdl_event(event, is_v2, true) } {
            return 1;
        }
    }
    0
}

unsafe extern "C" fn hook_sdl3_poll_event(event: *mut c_void) -> i32 {
    unsafe { sdl_poll_event_impl(&ORIG_SDL3_POLL_EVENT, event, false) }
}

unsafe extern "C" fn hook_sdl2_poll_event(event: *mut c_void) -> i32 {
    unsafe { sdl_poll_event_impl(&ORIG_SDL2_POLL_EVENT, event, true) }
}

#[inline]
unsafe fn sdl_peep_events_impl(
    orig_slot: &AtomicUsize,
    events: *mut c_void,
    numevents: i32,
    action: i32,
    min_type: u32,
    max_type: u32,
    is_v2: bool,
) -> i32 {
    let orig_ptr = orig_slot.load(Ordering::Acquire);
    if orig_ptr == 0 {
        return -1;
    }
    let orig: SdlPeepEventsFn = unsafe { std::mem::transmute(orig_ptr) };
    let count = unsafe { orig(events, numevents, action, min_type, max_type) };
    if count <= 0
        || events.is_null()
        || !matches!(action, SDL_PEEKEVENT | SDL_GETEVENT)
        || !menyoo_dx12::enabled()
    {
        return count;
    }
    let stride = if is_v2 {
        SDL2_EVENT_STRIDE
    } else {
        SDL3_EVENT_STRIDE
    };
    let consume = action == SDL_GETEVENT;
    let base = events as *mut u8;
    let mut write_idx = 0usize;
    for read_idx in 0..(count as usize) {
        let src = unsafe { base.add(read_idx * stride) };
        if !unsafe { should_swallow_sdl_event(src.cast(), is_v2, consume) } {
            if write_idx != read_idx {
                unsafe {
                    std::ptr::copy_nonoverlapping(src, base.add(write_idx * stride), stride);
                }
            }
            write_idx += 1;
        }
    }
    write_idx as i32
}

unsafe extern "C" fn hook_sdl3_peep_events(
    events: *mut c_void,
    numevents: i32,
    action: i32,
    min_type: u32,
    max_type: u32,
) -> i32 {
    unsafe {
        sdl_peep_events_impl(
            &ORIG_SDL3_PEEP_EVENTS,
            events,
            numevents,
            action,
            min_type,
            max_type,
            false,
        )
    }
}

unsafe extern "C" fn hook_sdl2_peep_events(
    events: *mut c_void,
    numevents: i32,
    action: i32,
    min_type: u32,
    max_type: u32,
) -> i32 {
    unsafe {
        sdl_peep_events_impl(
            &ORIG_SDL2_PEEP_EVENTS,
            events,
            numevents,
            action,
            min_type,
            max_type,
            true,
        )
    }
}

/// Zero-copy closed fast-path `SDL_GetKeyboardState` wrapper:
/// returns SDL's original pointer verbatim when Menyoo is closed and `open_vk` is idle;
/// otherwise populates a thread-local 512-byte shadow copy with suppressed nav scancodes zeroed
/// (never mutates SDL's internal keyboard buffer!).
unsafe extern "C" fn hook_sdl_get_keyboard_state(numkeys: *mut i32) -> *const u8 {
    let orig_ptr = ORIG_SDL_GET_KEYBOARD_STATE.load(Ordering::Acquire);
    if orig_ptr == 0 {
        return std::ptr::null();
    }
    let orig: SdlGetKeyboardStateFn = unsafe { std::mem::transmute(orig_ptr) };
    let mut local_n = 0i32;
    let ptr = unsafe { orig(&mut local_n) };
    if !numkeys.is_null() {
        unsafe {
            *numkeys = local_n;
        }
    }
    if ptr.is_null() || !menyoo_dx12::enabled() {
        return ptr;
    }
    let n = (local_n.max(0) as usize).min(512);
    if !menyoo_dx12::is_open() && !menyoo_dx12::blocks_game_char() {
        let open_sc = menyoo_dx12::open_key_sdl_scancode() as usize;
        if open_sc == 0 || open_sc >= n || unsafe { *ptr.add(open_sc) } == 0 {
            return ptr;
        }
    }
    SDL_KBD_SHADOW.with(|cell| {
        let dst = unsafe { &mut *cell.get() };
        unsafe {
            std::ptr::copy_nonoverlapping(ptr, dst.as_mut_ptr(), n);
        }
        if n < 512 {
            dst[n..].fill(0);
        }
        for (sc, slot) in dst[..n].iter_mut().enumerate() {
            if *slot != 0 && menyoo_dx12::blocks_game_sdl_scancode(sc as u32) {
                *slot = 0;
            }
        }
        dst.as_ptr()
    })
}

// ---------------------------------------------------------------------------
// Dynamic `kernel32!GetProcAddress` Interceptor (Catches LoadLibrary + SDL3/XInput)
// ---------------------------------------------------------------------------

#[inline]
fn bind_dynamic_hook(target: IatHookTarget, real: usize) -> *mut c_void {
    let (slot, hook_fn, _label) = target.spec();
    if real == 0 || real == hook_fn {
        return real as *mut c_void;
    }
    match slot.compare_exchange(0, real, Ordering::AcqRel, Ordering::Acquire) {
        Ok(_) => {
            DYNAMIC_HOOK_BITS.fetch_or(target.bit(), Ordering::Relaxed);
            hook_fn as *mut c_void
        }
        Err(existing) if existing == real => {
            DYNAMIC_HOOK_BITS.fetch_or(target.bit(), Ordering::Relaxed);
            hook_fn as *mut c_void
        }
        Err(_) => real as *mut c_void,
    }
}

#[inline]
fn module_equals_cstr(h_module: *mut c_void, dll_cstr: &[u8]) -> bool {
    if h_module.is_null() {
        return false;
    }
    let loaded = unsafe { GetModuleHandleA(dll_cstr.as_ptr()) };
    !loaded.is_null() && loaded == h_module
}

/// Intercepts dynamic `GetProcAddress` calls from the host executable (and `SDL3.dll`/`SDL2.dll`)
/// so runtime-loaded `SDL_*`, `XInputGetState`, `user32`, and `hid` input entry points are
/// transparently routed through Menyoo's input isolation hooks!
///
/// Fast-path first-byte filter (`'S' | 'X' | 'G' | 'H'` or ordinal `2 | 4 | 100`) ensures ~3 ns
/// overhead on unrelated dynamic lookups; `dxgi.dll` itself never calls through this hook.
unsafe extern "system" fn hook_get_proc_address(
    h_module: *mut c_void,
    lp_proc_name: *const u8,
) -> *mut c_void {
    let orig_ptr = ORIG_GET_PROC_ADDRESS.load(Ordering::Acquire);
    if orig_ptr == 0 {
        return std::ptr::null_mut();
    }
    let orig: GetProcAddressFn = unsafe { std::mem::transmute(orig_ptr) };
    let real = unsafe { orig(h_module, lp_proc_name) };
    if real.is_null() || h_module.is_null() || lp_proc_name.is_null() {
        return real;
    }
    let real_addr = real as usize;
    let raw_name = lp_proc_name as usize;
    // Ordinal lookup (`HIWORD(lpProcName) == 0`): only XInput ordinals #2, #4, #100 matter!
    if raw_name <= 0xFFFF {
        let target = match raw_name as u16 {
            2 if module_equals_cstr(h_module, b"xinput1_4.dll\0") => Some(IatHookTarget::XInput14),
            2 if module_equals_cstr(h_module, b"xinput1_3.dll\0") => Some(IatHookTarget::XInput13),
            4 if module_equals_cstr(h_module, b"xinput9_1_0.dll\0") => Some(IatHookTarget::XInput910),
            100 if module_equals_cstr(h_module, b"xinput1_4.dll\0") => Some(IatHookTarget::XInput14Ex),
            100 if module_equals_cstr(h_module, b"xinput1_3.dll\0") => Some(IatHookTarget::XInput13Ex),
            _ => None,
        };
        return target.map_or(real, |t| bind_dynamic_hook(t, real_addr));
    }

    // Ultra-fast first-byte filter (~3 ns reject on >98% of calls).
    let b0 = unsafe { *lp_proc_name };
    if !matches!(b0, b'S' | b'X' | b'G' | b'H' | b'C' | b'R') {
        return real;
    }
    let mut name_buf = [0u8; 40];
    let mut len = 0usize;
    while len < name_buf.len() {
        let ch = unsafe { *lp_proc_name.add(len) };
        if ch == 0 {
            break;
        }
        name_buf[len] = ch;
        len += 1;
    }
    if len == name_buf.len() {
        return real; // Longer than any tracked export name.
    }
    let name = &name_buf[..len];

    match name {
        b"SDL_GetGamepadButton" => {
            hook_module_input_iat_once(h_module as usize);
            bind_dynamic_hook(IatHookTarget::Sdl3GetGamepadButton, real_addr)
        }
        b"SDL_GameControllerGetButton" => {
            hook_module_input_iat_once(h_module as usize);
            bind_dynamic_hook(IatHookTarget::Sdl2GetGamepadButton, real_addr)
        }
        b"SDL_GetGamepadAxis" => {
            hook_module_input_iat_once(h_module as usize);
            bind_dynamic_hook(IatHookTarget::Sdl3GetGamepadAxis, real_addr)
        }
        b"SDL_GameControllerGetAxis" => {
            hook_module_input_iat_once(h_module as usize);
            bind_dynamic_hook(IatHookTarget::Sdl2GetGamepadAxis, real_addr)
        }
        b"SDL_GetJoystickHat" => {
            hook_module_input_iat_once(h_module as usize);
            bind_dynamic_hook(IatHookTarget::Sdl3GetJoystickHat, real_addr)
        }
        b"SDL_JoystickGetHat" => {
            hook_module_input_iat_once(h_module as usize);
            bind_dynamic_hook(IatHookTarget::Sdl2GetJoystickHat, real_addr)
        }
        b"SDL_GetMouseState" => {
            hook_module_input_iat_once(h_module as usize);
            bind_dynamic_hook(IatHookTarget::SdlGetMouseState, real_addr)
        }
        b"SDL_GetRelativeMouseState" => {
            hook_module_input_iat_once(h_module as usize);
            bind_dynamic_hook(IatHookTarget::SdlGetRelativeMouseState, real_addr)
        }
        b"SDL_PollEvent" => {
            hook_module_input_iat_once(h_module as usize);
            let is_v2 = unsafe {
                orig(h_module, b"SDL_GetGamepadButton\0".as_ptr()).is_null()
                    && !orig(h_module, b"SDL_GameControllerGetButton\0".as_ptr()).is_null()
            };
            let t = if is_v2 {
                IatHookTarget::Sdl2PollEvent
            } else {
                IatHookTarget::Sdl3PollEvent
            };
            bind_dynamic_hook(t, real_addr)
        }
        b"SDL_PeepEvents" => {
            hook_module_input_iat_once(h_module as usize);
            let is_v2 = unsafe {
                orig(h_module, b"SDL_GetGamepadButton\0".as_ptr()).is_null()
                    && !orig(h_module, b"SDL_GameControllerGetButton\0".as_ptr()).is_null()
            };
            let t = if is_v2 {
                IatHookTarget::Sdl2PeepEvents
            } else {
                IatHookTarget::Sdl3PeepEvents
            };
            bind_dynamic_hook(t, real_addr)
        }
        b"SDL_GetKeyboardState" => {
            hook_module_input_iat_once(h_module as usize);
            bind_dynamic_hook(IatHookTarget::SdlGetKeyboardState, real_addr)
        }
        b"XInputGetState" => {
            let t = if module_equals_cstr(h_module, b"xinput9_1_0.dll\0") {
                IatHookTarget::XInput910
            } else if module_equals_cstr(h_module, b"xinput1_3.dll\0") {
                IatHookTarget::XInput13
            } else if module_equals_cstr(h_module, b"xinput1_4.dll\0") {
                IatHookTarget::XInput14
            } else {
                return real;
            };
            bind_dynamic_hook(t, real_addr)
        }
        b"XInputGetStateEx" => {
            let t = if module_equals_cstr(h_module, b"xinput1_3.dll\0") {
                IatHookTarget::XInput13Ex
            } else if module_equals_cstr(h_module, b"xinput1_4.dll\0") {
                IatHookTarget::XInput14Ex
            } else {
                return real;
            };
            bind_dynamic_hook(t, real_addr)
        }
        b"GetAsyncKeyState" if module_equals_cstr(h_module, b"user32.dll\0") => {
            bind_dynamic_hook(IatHookTarget::GetAsyncKeyState, real_addr)
        }
        b"GetKeyState" if module_equals_cstr(h_module, b"user32.dll\0") => {
            bind_dynamic_hook(IatHookTarget::GetKeyState, real_addr)
        }
        b"GetKeyboardState" if module_equals_cstr(h_module, b"user32.dll\0") => {
            bind_dynamic_hook(IatHookTarget::GetKeyboardState, real_addr)
        }
        b"GetRawInputData" if module_equals_cstr(h_module, b"user32.dll\0") => {
            bind_dynamic_hook(IatHookTarget::GetRawInputData, real_addr)
        }
        b"GetRawInputBuffer" if module_equals_cstr(h_module, b"user32.dll\0") => {
            bind_dynamic_hook(IatHookTarget::GetRawInputBuffer, real_addr)
        }
        b"HidP_GetUsageValue" if module_equals_cstr(h_module, b"hid.dll\0") => {
            bind_dynamic_hook(IatHookTarget::HidPGetUsageValue, real_addr)
        }
        b"HidP_GetUsages" if module_equals_cstr(h_module, b"hid.dll\0") => {
            bind_dynamic_hook(IatHookTarget::HidPGetUsages, real_addr)
        }
        b"HidD_GetAttributes" if module_equals_cstr(h_module, b"hid.dll\0") => {
            bind_dynamic_hook(IatHookTarget::HidDGetAttributes, real_addr)
        }
        b"CreateFileW"
            if module_equals_cstr(h_module, b"kernel32.dll\0")
                || module_equals_cstr(h_module, b"kernelbase.dll\0") =>
        {
            bind_dynamic_hook(IatHookTarget::CreateFileW, real_addr)
        }
        b"ReadFile"
            if module_equals_cstr(h_module, b"kernel32.dll\0")
                || module_equals_cstr(h_module, b"kernelbase.dll\0") =>
        {
            bind_dynamic_hook(IatHookTarget::ReadFile, real_addr)
        }
        b"GetOverlappedResult"
            if module_equals_cstr(h_module, b"kernel32.dll\0")
                || module_equals_cstr(h_module, b"kernelbase.dll\0") =>
        {
            bind_dynamic_hook(IatHookTarget::GetOverlappedResult, real_addr)
        }
        b"GetOverlappedResultEx"
            if module_equals_cstr(h_module, b"kernel32.dll\0")
                || module_equals_cstr(h_module, b"kernelbase.dll\0") =>
        {
            bind_dynamic_hook(IatHookTarget::GetOverlappedResultEx, real_addr)
        }
        b"CloseHandle"
            if module_equals_cstr(h_module, b"kernel32.dll\0")
                || module_equals_cstr(h_module, b"kernelbase.dll\0") =>
        {
            bind_dynamic_hook(IatHookTarget::CloseHandle, real_addr)
        }
        _ => real,
    }
}

/// Zero-allocation PE C-string reader (100% loader-lock-safe for `DllMain`).
fn read_pe_cstr_buf(base: usize, rva: usize, image_size: usize, out: &mut [u8]) -> Option<usize> {
    if rva == 0 || rva >= image_size {
        return None;
    }
    let limit = out.len().min(image_size - rva);
    let mut len = 0usize;
    while len < limit {
        let b = menyoo_dx12::trainer::safe_read::<u8>(base.checked_add(rva + len)?)?;
        if b == 0 {
            break;
        }
        out[len] = b;
        len += 1;
    }
    (len > 0).then_some(len)
}

fn extract_dll_basename_lower<'a>(raw: &[u8], out: &'a mut [u8; 96]) -> Option<&'a str> {
    let start = raw
        .iter()
        .rposition(|&b| b == b'\\' || b == b'/')
        .map_or(0, |i| i + 1);
    let slice = &raw[start..];
    if slice.is_empty() || slice.len() > out.len() {
        return None;
    }
    for (dst, &src) in out.iter_mut().zip(slice.iter()) {
        *dst = src.to_ascii_lowercase();
    }
    std::str::from_utf8(&out[..slice.len()]).ok()
}

fn patch_iat_slot(slot_ptr: *mut usize, hook_fn: usize, orig_slot: &AtomicUsize) -> bool {
    let Some(prev) = menyoo_dx12::trainer::safe_read::<usize>(slot_ptr as usize) else {
        return false;
    };
    if prev == 0 || prev == hook_fn {
        return false;
    }
    // Publish original target BEFORE overwriting the IAT slot so concurrent host threads
    // immediately observe a valid function pointer on the very first hooked call.
    let _ = orig_slot.compare_exchange(0, prev, Ordering::AcqRel, Ordering::Acquire);

    let mut old_prot = 0u32;
    let ok = unsafe {
        VirtualProtect(
            slot_ptr.cast(),
            std::mem::size_of::<usize>(),
            PAGE_READWRITE,
            &mut old_prot,
        ) != 0
    };
    if !ok {
        return false;
    }
    unsafe {
        AtomicUsize::from_ptr(slot_ptr).store(hook_fn, Ordering::Release);
        let mut tmp = 0u32;
        let _ = VirtualProtect(
            slot_ptr.cast(),
            std::mem::size_of::<usize>(),
            old_prot,
            &mut tmp,
        );
    }
    true
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum IatHookTarget {
    GetAsyncKeyState = 0,
    GetKeyState = 1,
    GetKeyboardState = 2,
    GetRawInputData = 3,
    GetRawInputBuffer = 4,
    GetProcAddress = 5,
    XInput14 = 6,
    XInput14Ex = 7,
    XInput910 = 8,
    XInput13 = 9,
    XInput13Ex = 10,
    HidPGetUsageValue = 11,
    HidPGetUsages = 12,
    Sdl3GetGamepadButton = 13,
    Sdl3PollEvent = 14,
    Sdl3PeepEvents = 15,
    SdlGetKeyboardState = 16,
    Sdl2GetGamepadButton = 17,
    Sdl2PollEvent = 18,
    Sdl2PeepEvents = 19,
    Sdl3GetGamepadAxis = 20,
    Sdl2GetGamepadAxis = 21,
    SdlGetMouseState = 22,
    SdlGetRelativeMouseState = 23,
    Sdl3GetJoystickHat = 24,
    Sdl2GetJoystickHat = 25,
    HidDGetAttributes = 26,
    CreateFileW = 27,
    ReadFile = 28,
    GetOverlappedResult = 29,
    GetOverlappedResultEx = 30,
    CloseHandle = 31,
}

const ALL_IAT_TARGETS: [IatHookTarget; 32] = [
    IatHookTarget::GetAsyncKeyState,
    IatHookTarget::GetKeyState,
    IatHookTarget::GetKeyboardState,
    IatHookTarget::GetRawInputData,
    IatHookTarget::GetRawInputBuffer,
    IatHookTarget::GetProcAddress,
    IatHookTarget::XInput14,
    IatHookTarget::XInput14Ex,
    IatHookTarget::XInput910,
    IatHookTarget::XInput13,
    IatHookTarget::XInput13Ex,
    IatHookTarget::HidPGetUsageValue,
    IatHookTarget::HidPGetUsages,
    IatHookTarget::Sdl3GetGamepadButton,
    IatHookTarget::Sdl3PollEvent,
    IatHookTarget::Sdl3PeepEvents,
    IatHookTarget::SdlGetKeyboardState,
    IatHookTarget::Sdl2GetGamepadButton,
    IatHookTarget::Sdl2PollEvent,
    IatHookTarget::Sdl2PeepEvents,
    IatHookTarget::Sdl3GetGamepadAxis,
    IatHookTarget::Sdl2GetGamepadAxis,
    IatHookTarget::SdlGetMouseState,
    IatHookTarget::SdlGetRelativeMouseState,
    IatHookTarget::Sdl3GetJoystickHat,
    IatHookTarget::Sdl2GetJoystickHat,
    IatHookTarget::HidDGetAttributes,
    IatHookTarget::CreateFileW,
    IatHookTarget::ReadFile,
    IatHookTarget::GetOverlappedResult,
    IatHookTarget::GetOverlappedResultEx,
    IatHookTarget::CloseHandle,
];

impl IatHookTarget {
    #[inline]
    const fn bit(self) -> u64 {
        1u64 << (self as u32)
    }

    fn spec(self) -> (&'static AtomicUsize, usize, &'static str) {
        match self {
            Self::GetAsyncKeyState => (
                &ORIG_GET_ASYNC_KEY_STATE,
                hook_get_async_key_state as *const () as usize,
                "user32.dll!GetAsyncKeyState",
            ),
            Self::GetKeyState => (
                &ORIG_GET_KEY_STATE,
                hook_get_key_state as *const () as usize,
                "user32.dll!GetKeyState",
            ),
            Self::GetKeyboardState => (
                &ORIG_GET_KEYBOARD_STATE,
                hook_get_keyboard_state as *const () as usize,
                "user32.dll!GetKeyboardState",
            ),
            Self::GetRawInputData => (
                &ORIG_GET_RAW_INPUT_DATA,
                hook_get_raw_input_data as *const () as usize,
                "user32.dll!GetRawInputData",
            ),
            Self::GetRawInputBuffer => (
                &ORIG_GET_RAW_INPUT_BUFFER,
                hook_get_raw_input_buffer as *const () as usize,
                "user32.dll!GetRawInputBuffer",
            ),
            Self::GetProcAddress => (
                &ORIG_GET_PROC_ADDRESS,
                hook_get_proc_address as *const () as usize,
                "kernel32.dll!GetProcAddress",
            ),
            Self::XInput14 => (
                &ORIG_XINPUT_1_4,
                hook_xinput_get_state_1_4 as *const () as usize,
                "xinput1_4.dll!XInputGetState",
            ),
            Self::XInput14Ex => (
                &ORIG_XINPUT_1_4_EX,
                hook_xinput_get_state_ex_1_4 as *const () as usize,
                "xinput1_4.dll!#100",
            ),
            Self::XInput910 => (
                &ORIG_XINPUT_9_1_0,
                hook_xinput_get_state_9_1_0 as *const () as usize,
                "xinput9_1_0.dll!XInputGetState",
            ),
            Self::XInput13 => (
                &ORIG_XINPUT_1_3,
                hook_xinput_get_state_1_3 as *const () as usize,
                "xinput1_3.dll!XInputGetState",
            ),
            Self::XInput13Ex => (
                &ORIG_XINPUT_1_3_EX,
                hook_xinput_get_state_ex_1_3 as *const () as usize,
                "xinput1_3.dll!#100",
            ),
            Self::HidPGetUsageValue => (
                &ORIG_HIDP_GET_USAGE_VALUE,
                hook_hidp_get_usage_value as *const () as usize,
                "hid.dll!HidP_GetUsageValue",
            ),
            Self::HidPGetUsages => (
                &ORIG_HIDP_GET_USAGES,
                hook_hidp_get_usages as *const () as usize,
                "hid.dll!HidP_GetUsages",
            ),
            Self::Sdl3GetGamepadButton => (
                &ORIG_SDL3_GET_GAMEPAD_BUTTON,
                hook_sdl3_get_gamepad_button as *const () as usize,
                "SDL3.dll!SDL_GetGamepadButton",
            ),
            Self::Sdl3PollEvent => (
                &ORIG_SDL3_POLL_EVENT,
                hook_sdl3_poll_event as *const () as usize,
                "SDL3.dll!SDL_PollEvent",
            ),
            Self::Sdl3PeepEvents => (
                &ORIG_SDL3_PEEP_EVENTS,
                hook_sdl3_peep_events as *const () as usize,
                "SDL3.dll!SDL_PeepEvents",
            ),
            Self::SdlGetKeyboardState => (
                &ORIG_SDL_GET_KEYBOARD_STATE,
                hook_sdl_get_keyboard_state as *const () as usize,
                "SDL!SDL_GetKeyboardState",
            ),
            Self::Sdl2GetGamepadButton => (
                &ORIG_SDL2_GET_GAMEPAD_BUTTON,
                hook_sdl2_get_gamepad_button as *const () as usize,
                "SDL2.dll!SDL_GameControllerGetButton",
            ),
            Self::Sdl2PollEvent => (
                &ORIG_SDL2_POLL_EVENT,
                hook_sdl2_poll_event as *const () as usize,
                "SDL2.dll!SDL_PollEvent",
            ),
            Self::Sdl2PeepEvents => (
                &ORIG_SDL2_PEEP_EVENTS,
                hook_sdl2_peep_events as *const () as usize,
                "SDL2.dll!SDL_PeepEvents",
            ),
            Self::Sdl3GetGamepadAxis => (
                &ORIG_SDL3_GET_GAMEPAD_AXIS,
                hook_sdl3_get_gamepad_axis as *const () as usize,
                "SDL3.dll!SDL_GetGamepadAxis",
            ),
            Self::Sdl2GetGamepadAxis => (
                &ORIG_SDL2_GET_GAMEPAD_AXIS,
                hook_sdl2_get_gamepad_axis as *const () as usize,
                "SDL2.dll!SDL_GameControllerGetAxis",
            ),
            Self::SdlGetMouseState => (
                &ORIG_SDL_GET_MOUSE_STATE,
                hook_sdl_get_mouse_state as *const () as usize,
                "SDL!SDL_GetMouseState",
            ),
            Self::SdlGetRelativeMouseState => (
                &ORIG_SDL_GET_REL_MOUSE_STATE,
                hook_sdl_get_rel_mouse_state as *const () as usize,
                "SDL!SDL_GetRelativeMouseState",
            ),
            Self::Sdl3GetJoystickHat => (
                &ORIG_SDL3_GET_JOYSTICK_HAT,
                hook_sdl3_get_joystick_hat as *const () as usize,
                "SDL3.dll!SDL_GetJoystickHat",
            ),
            Self::Sdl2GetJoystickHat => (
                &ORIG_SDL2_GET_JOYSTICK_HAT,
                hook_sdl2_get_joystick_hat as *const () as usize,
                "SDL2.dll!SDL_JoystickGetHat",
            ),
            Self::HidDGetAttributes => (
                &ORIG_HIDD_GET_ATTRIBUTES,
                hook_hidd_get_attributes as *const () as usize,
                "hid.dll!HidD_GetAttributes",
            ),
            Self::CreateFileW => (
                &ORIG_CREATE_FILE_W,
                hook_create_file_w as *const () as usize,
                "kernel32.dll!CreateFileW",
            ),
            Self::ReadFile => (
                &ORIG_READ_FILE,
                hook_read_file as *const () as usize,
                "kernel32.dll!ReadFile",
            ),
            Self::GetOverlappedResult => (
                &ORIG_GET_OVERLAPPED_RESULT,
                hook_get_overlapped_result as *const () as usize,
                "kernel32.dll!GetOverlappedResult",
            ),
            Self::GetOverlappedResultEx => (
                &ORIG_GET_OVERLAPPED_RESULT_EX,
                hook_get_overlapped_result_ex as *const () as usize,
                "kernel32.dll!GetOverlappedResultEx",
            ),
            Self::CloseHandle => (
                &ORIG_CLOSE_HANDLE,
                hook_close_handle as *const () as usize,
                "kernel32.dll!CloseHandle",
            ),
        }
    }
}

fn format_hook_bits(bits: u64) -> String {
    let mut labels = Vec::new();
    for t in ALL_IAT_TARGETS {
        if (bits & t.bit()) != 0 {
            labels.push(t.spec().2);
        }
    }
    if labels.is_empty() {
        "none".to_owned()
    } else {
        labels.join(", ")
    }
}

fn match_iat_by_name(dll_lower: &str, fn_name: &str) -> Option<IatHookTarget> {
    match dll_lower {
        "user32.dll" => match fn_name {
            "GetAsyncKeyState" => Some(IatHookTarget::GetAsyncKeyState),
            "GetKeyState" => Some(IatHookTarget::GetKeyState),
            "GetKeyboardState" => Some(IatHookTarget::GetKeyboardState),
            "GetRawInputData" => Some(IatHookTarget::GetRawInputData),
            "GetRawInputBuffer" => Some(IatHookTarget::GetRawInputBuffer),
            _ => None,
        },
        "kernel32.dll" | "kernelbase.dll" => match fn_name {
            "GetProcAddress" => Some(IatHookTarget::GetProcAddress),
            "CreateFileW" => Some(IatHookTarget::CreateFileW),
            "ReadFile" => Some(IatHookTarget::ReadFile),
            "GetOverlappedResult" => Some(IatHookTarget::GetOverlappedResult),
            "GetOverlappedResultEx" => Some(IatHookTarget::GetOverlappedResultEx),
            "CloseHandle" => Some(IatHookTarget::CloseHandle),
            _ => None,
        },
        "api-ms-win-core-libraryloader-l1-2-0.dll"
        | "api-ms-win-core-libraryloader-l1-1-0.dll"
        | "api-ms-win-core-libraryloader-l1-2-1.dll"
            if fn_name == "GetProcAddress" =>
        {
            Some(IatHookTarget::GetProcAddress)
        }
        "api-ms-win-core-file-l1-1-0.dll"
        | "api-ms-win-core-file-l1-2-0.dll"
        | "api-ms-win-core-file-l1-2-1.dll"
        | "api-ms-win-core-file-l1-2-2.dll" => match fn_name {
            "CreateFileW" => Some(IatHookTarget::CreateFileW),
            "ReadFile" => Some(IatHookTarget::ReadFile),
            _ => None,
        },
        "api-ms-win-core-io-l1-1-0.dll" | "api-ms-win-core-io-l1-1-1.dll" => match fn_name {
            "GetOverlappedResult" => Some(IatHookTarget::GetOverlappedResult),
            "GetOverlappedResultEx" => Some(IatHookTarget::GetOverlappedResultEx),
            _ => None,
        },
        "api-ms-win-core-handle-l1-1-0.dll" if fn_name == "CloseHandle" => {
            Some(IatHookTarget::CloseHandle)
        }
        "xinput1_4.dll" if fn_name == "XInputGetState" => Some(IatHookTarget::XInput14),
        "xinput9_1_0.dll" if fn_name == "XInputGetState" => Some(IatHookTarget::XInput910),
        "xinput1_3.dll" if fn_name == "XInputGetState" => Some(IatHookTarget::XInput13),
        "hid.dll" => match fn_name {
            "HidP_GetUsageValue" => Some(IatHookTarget::HidPGetUsageValue),
            "HidP_GetUsages" => Some(IatHookTarget::HidPGetUsages),
            "HidD_GetAttributes" => Some(IatHookTarget::HidDGetAttributes),
            _ => None,
        },
        "sdl3.dll" => match fn_name {
            "SDL_GetGamepadButton" => Some(IatHookTarget::Sdl3GetGamepadButton),
            "SDL_GetGamepadAxis" => Some(IatHookTarget::Sdl3GetGamepadAxis),
            "SDL_GetJoystickHat" => Some(IatHookTarget::Sdl3GetJoystickHat),
            "SDL_GetMouseState" => Some(IatHookTarget::SdlGetMouseState),
            "SDL_GetRelativeMouseState" => Some(IatHookTarget::SdlGetRelativeMouseState),
            "SDL_PollEvent" => Some(IatHookTarget::Sdl3PollEvent),
            "SDL_PeepEvents" => Some(IatHookTarget::Sdl3PeepEvents),
            "SDL_GetKeyboardState" => Some(IatHookTarget::SdlGetKeyboardState),
            _ => None,
        },
        "sdl2.dll" => match fn_name {
            "SDL_GameControllerGetButton" => Some(IatHookTarget::Sdl2GetGamepadButton),
            "SDL_GameControllerGetAxis" => Some(IatHookTarget::Sdl2GetGamepadAxis),
            "SDL_JoystickGetHat" => Some(IatHookTarget::Sdl2GetJoystickHat),
            "SDL_GetMouseState" => Some(IatHookTarget::SdlGetMouseState),
            "SDL_GetRelativeMouseState" => Some(IatHookTarget::SdlGetRelativeMouseState),
            "SDL_PollEvent" => Some(IatHookTarget::Sdl2PollEvent),
            "SDL_PeepEvents" => Some(IatHookTarget::Sdl2PeepEvents),
            "SDL_GetKeyboardState" => Some(IatHookTarget::SdlGetKeyboardState),
            _ => None,
        },
        _ => None,
    }
}

fn match_iat_by_ordinal(dll_lower: &str, ordinal: u16) -> Option<IatHookTarget> {
    match (dll_lower, ordinal) {
        // Verified System32 export ordinals:
        // xinput1_4.dll & xinput1_3.dll: #2 = XInputGetState, #100 = XInputGetStateEx
        // xinput9_1_0.dll:               #4 = XInputGetState (#2 is XInputGetCapabilities!)
        ("xinput1_4.dll", 2) => Some(IatHookTarget::XInput14),
        ("xinput1_4.dll", 100) => Some(IatHookTarget::XInput14Ex),
        ("xinput1_3.dll", 2) => Some(IatHookTarget::XInput13),
        ("xinput1_3.dll", 100) => Some(IatHookTarget::XInput13Ex),
        ("xinput9_1_0.dll", 4) => Some(IatHookTarget::XInput910),
        _ => None,
    }
}

fn match_iat_by_resolved_addr(dll_lower: &str, iat_addr: usize) -> Option<IatHookTarget> {
    let resolve_export = |dll_cstr: &[u8], proc_name: *const u8| -> usize {
        unsafe {
            let h = GetModuleHandleA(dll_cstr.as_ptr());
            if h.is_null() {
                return 0;
            }
            GetProcAddress(h, proc_name).map_or(0, |f| f as usize)
        }
    };
    match dll_lower {
        "user32.dll" => {
            for (name, target) in [
                (b"GetAsyncKeyState\0".as_slice(), IatHookTarget::GetAsyncKeyState),
                (b"GetKeyState\0".as_slice(), IatHookTarget::GetKeyState),
                (b"GetKeyboardState\0".as_slice(), IatHookTarget::GetKeyboardState),
                (b"GetRawInputData\0".as_slice(), IatHookTarget::GetRawInputData),
                (b"GetRawInputBuffer\0".as_slice(), IatHookTarget::GetRawInputBuffer),
            ] {
                if resolve_export(b"user32.dll\0", name.as_ptr()) == iat_addr {
                    return Some(target);
                }
            }
            None
        }
        "kernel32.dll"
        | "kernelbase.dll"
        | "api-ms-win-core-libraryloader-l1-2-0.dll"
        | "api-ms-win-core-libraryloader-l1-1-0.dll"
        | "api-ms-win-core-libraryloader-l1-2-1.dll"
        | "api-ms-win-core-file-l1-1-0.dll"
        | "api-ms-win-core-file-l1-2-0.dll"
        | "api-ms-win-core-file-l1-2-1.dll"
        | "api-ms-win-core-file-l1-2-2.dll"
        | "api-ms-win-core-io-l1-1-0.dll"
        | "api-ms-win-core-io-l1-1-1.dll"
        | "api-ms-win-core-handle-l1-1-0.dll" => {
            for (name, target) in [
                (b"GetProcAddress\0".as_slice(), IatHookTarget::GetProcAddress),
                (b"CreateFileW\0".as_slice(), IatHookTarget::CreateFileW),
                (b"ReadFile\0".as_slice(), IatHookTarget::ReadFile),
                (
                    b"GetOverlappedResult\0".as_slice(),
                    IatHookTarget::GetOverlappedResult,
                ),
                (
                    b"GetOverlappedResultEx\0".as_slice(),
                    IatHookTarget::GetOverlappedResultEx,
                ),
                (b"CloseHandle\0".as_slice(), IatHookTarget::CloseHandle),
            ] {
                if resolve_export(b"kernel32.dll\0", name.as_ptr()) == iat_addr
                    || resolve_export(b"kernelbase.dll\0", name.as_ptr()) == iat_addr
                {
                    return Some(target);
                }
            }
            None
        }
        "xinput1_4.dll" => {
            if resolve_export(b"xinput1_4.dll\0", b"XInputGetState\0".as_ptr()) == iat_addr {
                return Some(IatHookTarget::XInput14);
            }
            if resolve_export(b"xinput1_4.dll\0", 100usize as *const u8) == iat_addr {
                return Some(IatHookTarget::XInput14Ex);
            }
            None
        }
        "xinput9_1_0.dll" => {
            if resolve_export(b"xinput9_1_0.dll\0", b"XInputGetState\0".as_ptr()) == iat_addr {
                return Some(IatHookTarget::XInput910);
            }
            None
        }
        "xinput1_3.dll" => {
            if resolve_export(b"xinput1_3.dll\0", b"XInputGetState\0".as_ptr()) == iat_addr {
                return Some(IatHookTarget::XInput13);
            }
            if resolve_export(b"xinput1_3.dll\0", 100usize as *const u8) == iat_addr {
                return Some(IatHookTarget::XInput13Ex);
            }
            None
        }
        "hid.dll" => {
            if resolve_export(b"hid.dll\0", b"HidP_GetUsageValue\0".as_ptr()) == iat_addr {
                return Some(IatHookTarget::HidPGetUsageValue);
            }
            if resolve_export(b"hid.dll\0", b"HidP_GetUsages\0".as_ptr()) == iat_addr {
                return Some(IatHookTarget::HidPGetUsages);
            }
            if resolve_export(b"hid.dll\0", b"HidD_GetAttributes\0".as_ptr()) == iat_addr {
                return Some(IatHookTarget::HidDGetAttributes);
            }
            None
        }
        "sdl3.dll" => {
            for (name, target) in [
                (b"SDL_GetGamepadButton\0".as_slice(), IatHookTarget::Sdl3GetGamepadButton),
                (b"SDL_GetGamepadAxis\0".as_slice(), IatHookTarget::Sdl3GetGamepadAxis),
                (b"SDL_GetJoystickHat\0".as_slice(), IatHookTarget::Sdl3GetJoystickHat),
                (b"SDL_GetMouseState\0".as_slice(), IatHookTarget::SdlGetMouseState),
                (b"SDL_GetRelativeMouseState\0".as_slice(), IatHookTarget::SdlGetRelativeMouseState),
                (b"SDL_PollEvent\0".as_slice(), IatHookTarget::Sdl3PollEvent),
                (b"SDL_PeepEvents\0".as_slice(), IatHookTarget::Sdl3PeepEvents),
                (b"SDL_GetKeyboardState\0".as_slice(), IatHookTarget::SdlGetKeyboardState),
            ] {
                if resolve_export(b"SDL3.dll\0", name.as_ptr()) == iat_addr {
                    return Some(target);
                }
            }
            None
        }
        "sdl2.dll" => {
            for (name, target) in [
                (b"SDL_GameControllerGetButton\0".as_slice(), IatHookTarget::Sdl2GetGamepadButton),
                (b"SDL_GameControllerGetAxis\0".as_slice(), IatHookTarget::Sdl2GetGamepadAxis),
                (b"SDL_JoystickGetHat\0".as_slice(), IatHookTarget::Sdl2GetJoystickHat),
                (b"SDL_GetMouseState\0".as_slice(), IatHookTarget::SdlGetMouseState),
                (b"SDL_GetRelativeMouseState\0".as_slice(), IatHookTarget::SdlGetRelativeMouseState),
                (b"SDL_PollEvent\0".as_slice(), IatHookTarget::Sdl2PollEvent),
                (b"SDL_PeepEvents\0".as_slice(), IatHookTarget::Sdl2PeepEvents),
                (b"SDL_GetKeyboardState\0".as_slice(), IatHookTarget::SdlGetKeyboardState),
            ] {
                if resolve_export(b"SDL2.dll\0", name.as_ptr()) == iat_addr {
                    return Some(target);
                }
            }
            None
        }
        _ => None,
    }
}

fn claim_module_base(base: usize) -> bool {
    if base < 0x10000 {
        return false;
    }
    let self_hmod = DLL_HMODULE.load(Ordering::Relaxed);
    if self_hmod != 0 && base == self_hmod {
        return false;
    }
    for slot in &HOOKED_MODULE_BASES {
        let cur = slot.load(Ordering::Acquire);
        if cur == base {
            return false;
        }
        if cur == 0 {
            match slot.compare_exchange(0, base, Ordering::AcqRel, Ordering::Acquire) {
                Ok(_) => return true,
                Err(existing) if existing == base => return false,
                Err(_) => continue,
            }
        }
    }
    false
}

/// Loader-lock-safe IAT hooker for a single PE module (deduplicated per module base).
/// Never performs file I/O, never calls `LoadLibrary`, and never self-hooks `dxgi.dll`.
fn hook_module_input_iat_once(base: usize) -> u64 {
    if !claim_module_base(base) {
        return 0;
    }
    let bits = hook_module_input_iat(base);
    if bits != 0 {
        HOOKED_TARGET_BITS.fetch_or(bits, Ordering::Relaxed);
    }
    bits
}

fn scan_known_input_modules_silent() {
    let main_base = unsafe { GetModuleHandleW(std::ptr::null()) as usize };
    hook_module_input_iat_once(main_base);
    for dll in [b"SDL3.dll\0".as_slice(), b"SDL2.dll\0".as_slice()] {
        let h = unsafe { GetModuleHandleA(dll.as_ptr()) as usize };
        if h >= 0x10000 {
            hook_module_input_iat_once(h);
        }
    }
}

/// Called directly from `DllMain(DLL_PROCESS_ATTACH)` (strictly loader-lock-safe: ZERO file I/O,
/// ZERO `LoadLibrary`, ZERO mutexes) so `GetProcAddress` and input IAT slots are patched before
/// the host executable initializes SDL3/SDL2/XInput/RawInput!
fn install_early_input_iat_hooks() {
    scan_known_input_modules_silent();
}

/// Ensures host `.exe` + loaded `SDL3.dll`/`SDL2.dll` IATs are patched and logs installed hooks
/// cleanly outside `DllMain`.
fn install_host_input_iat_hooks() {
    INPUT_IAT_LOGGED.call_once(|| {
        scan_known_input_modules_silent();
        let iat_bits = HOOKED_TARGET_BITS.load(Ordering::Relaxed);
        let dyn_bits = DYNAMIC_HOOK_BITS.load(Ordering::Relaxed);
        LAST_LOGGED_IAT_BITS.store(iat_bits, Ordering::Relaxed);
        LAST_LOGGED_DYN_BITS.store(dyn_bits, Ordering::Relaxed);
        proxy_log(&format!(
            "[Menyoo DX12] Input hooks active: iat=[{}] dynamic=[{}]",
            format_hook_bits(iat_bits),
            format_hook_bits(dyn_bits),
        ));
    });
}

/// Called once on first `Present` to catch any `SDL3.dll`/`SDL2.dll` loaded lazily after DXGI init.
fn scan_late_input_modules_and_log() {
    scan_known_input_modules_silent();
    let iat_bits = HOOKED_TARGET_BITS.load(Ordering::Relaxed);
    let dyn_bits = DYNAMIC_HOOK_BITS.load(Ordering::Relaxed);
    let prev_iat = LAST_LOGGED_IAT_BITS.swap(iat_bits, Ordering::Relaxed);
    let prev_dyn = LAST_LOGGED_DYN_BITS.swap(dyn_bits, Ordering::Relaxed);
    if iat_bits != prev_iat || dyn_bits != prev_dyn {
        proxy_log(&format!(
            "[Menyoo DX12] Input hooks updated on Present: iat=[{}] dynamic=[{}]",
            format_hook_bits(iat_bits),
            format_hook_bits(dyn_bits),
        ));
    }
}

fn hook_module_input_iat(base: usize) -> u64 {
    let mut hooked_bits = 0u64;
    // 1. Validate DOS header (`MZ`) and `e_lfanew`.
    if menyoo_dx12::trainer::safe_read::<u16>(base) != Some(0x5A4D) {
        return 0;
    }
    let Some(e_lfanew) = menyoo_dx12::trainer::safe_read::<u32>(base + 0x3C) else {
        return 0;
    };
    if !(0x40..0x10000).contains(&e_lfanew) {
        return 0;
    }
    // 2. Validate NT64 signature (`PE\0\0`) and PE32+ optional header magic (`0x020B`).
    let Some(nt) = base.checked_add(e_lfanew as usize) else {
        return 0;
    };
    if menyoo_dx12::trainer::safe_read::<u32>(nt) != Some(0x0000_4550) {
        return 0;
    }
    let opt = nt + 0x18;
    if menyoo_dx12::trainer::safe_read::<u16>(opt) != Some(0x020B) {
        return 0;
    }
    let Some(size_of_image) = menyoo_dx12::trainer::safe_read::<u32>(opt + 0x38).map(|v| v as usize)
    else {
        return 0;
    };
    if size_of_image < 0x1000 {
        return 0;
    }
    let Some(num_dirs) = menyoo_dx12::trainer::safe_read::<u32>(opt + 0x6C) else {
        return 0;
    };
    if num_dirs <= 1 {
        return 0;
    }
    // DataDirectory[1] = IMAGE_DIRECTORY_ENTRY_IMPORT (offset +0x78 from OptionalHeader).
    let Some(import_rva) = menyoo_dx12::trainer::safe_read::<u32>(opt + 0x78).map(|v| v as usize)
    else {
        return 0;
    };
    if import_rva == 0 || import_rva + std::mem::size_of::<ImageImportDescriptor>() > size_of_image
    {
        return 0;
    }

    // 3. Walk IMAGE_IMPORT_DESCRIPTOR table with strict bounds checks & zero heap allocations.
    const DESC_SIZE: usize = std::mem::size_of::<ImageImportDescriptor>();
    let mut dll_raw_buf = [0u8; 256];
    let mut dll_lower_buf = [0u8; 96];
    let mut fn_raw_buf = [0u8; 128];
    for desc_idx in 0..1024usize {
        let Some(desc_rva) = import_rva.checked_add(desc_idx * DESC_SIZE) else {
            break;
        };
        if desc_rva + DESC_SIZE > size_of_image {
            break;
        }
        let Some(desc) =
            menyoo_dx12::trainer::safe_read::<ImageImportDescriptor>(base + desc_rva)
        else {
            break;
        };
        if desc.original_first_thunk == 0 && desc.name == 0 && desc.first_thunk == 0 {
            break;
        }
        if desc.name == 0 || desc.first_thunk == 0 {
            continue;
        }
        let Some(dll_len) = read_pe_cstr_buf(base, desc.name as usize, size_of_image, &mut dll_raw_buf)
        else {
            continue;
        };
        let Some(dll_base) = extract_dll_basename_lower(&dll_raw_buf[..dll_len], &mut dll_lower_buf)
        else {
            continue;
        };
        if !matches!(
            dll_base,
            "user32.dll"
                | "kernel32.dll"
                | "kernelbase.dll"
                | "api-ms-win-core-libraryloader-l1-2-0.dll"
                | "api-ms-win-core-libraryloader-l1-1-0.dll"
                | "api-ms-win-core-libraryloader-l1-2-1.dll"
                | "api-ms-win-core-file-l1-1-0.dll"
                | "api-ms-win-core-file-l1-2-0.dll"
                | "api-ms-win-core-file-l1-2-1.dll"
                | "api-ms-win-core-file-l1-2-2.dll"
                | "api-ms-win-core-io-l1-1-0.dll"
                | "api-ms-win-core-io-l1-1-1.dll"
                | "api-ms-win-core-handle-l1-1-0.dll"
                | "xinput1_4.dll"
                | "xinput9_1_0.dll"
                | "xinput1_3.dll"
                | "hid.dll"
                | "sdl3.dll"
                | "sdl2.dll"
        ) {
            continue;
        }

        let iat_base_rva = desc.first_thunk as usize;
        let ilt_base_rva = desc.original_first_thunk as usize;
        for thunk_idx in 0..8192usize {
            let Some(iat_rva) = iat_base_rva.checked_add(thunk_idx * 8) else {
                break;
            };
            if iat_rva + 8 > size_of_image {
                break;
            }
            let Some(iat_val) = menyoo_dx12::trainer::safe_read::<u64>(base + iat_rva) else {
                break;
            };
            if iat_val == 0 {
                break;
            }

            let target = if ilt_base_rva != 0 {
                let Some(ilt_rva) = ilt_base_rva.checked_add(thunk_idx * 8) else {
                    break;
                };
                if ilt_rva + 8 > size_of_image {
                    break;
                }
                let Some(ilt_val) = menyoo_dx12::trainer::safe_read::<u64>(base + ilt_rva) else {
                    break;
                };
                if ilt_val == 0 {
                    break;
                }
                if (ilt_val & (1u64 << 63)) != 0 {
                    match_iat_by_ordinal(dll_base, (ilt_val & 0xFFFF) as u16)
                } else {
                    let name_rva = (ilt_val as usize).saturating_add(2);
                    read_pe_cstr_buf(base, name_rva, size_of_image, &mut fn_raw_buf)
                        .and_then(|n| std::str::from_utf8(&fn_raw_buf[..n]).ok())
                        .and_then(|fn_name| match_iat_by_name(dll_base, fn_name))
                }
            } else {
                match_iat_by_resolved_addr(dll_base, iat_val as usize)
            };

            if let Some(t) = target {
                let (orig_slot, hook_fn, _label) = t.spec();
                if patch_iat_slot((base + iat_rva) as *mut usize, hook_fn, orig_slot) {
                    hooked_bits |= t.bit();
                }
            }
        }
    }
    hooked_bits
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Serializes proxy hook tests that mutate global `ORIG_*` slots or `BRIDGE` atomics.
    static TEST_HOOK_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn base_scan_backoff_schedule_ramps_cleanly() {
        assert_eq!(base_scan_backoff_duration(0), Duration::from_millis(500));
        assert_eq!(base_scan_backoff_duration(9), Duration::from_millis(500));
        assert_eq!(base_scan_backoff_duration(10), Duration::from_secs(2));
        assert_eq!(base_scan_backoff_duration(34), Duration::from_secs(2));
        assert_eq!(base_scan_backoff_duration(35), Duration::from_secs(5));
        assert_eq!(base_scan_backoff_duration(49), Duration::from_secs(5));
        assert_eq!(base_scan_backoff_duration(50), Duration::from_secs(10));
        assert_eq!(base_scan_backoff_duration(500), Duration::from_secs(10));
    }

    #[test]
    fn raw_input_and_xinput_struct_layouts_match_win64_abi() {
        assert_eq!(std::mem::size_of::<RawInputHeader>(), 24);
        assert_eq!(std::mem::size_of::<RawMouse>(), 24);
        assert_eq!(std::mem::size_of::<RawInputMousePacket>(), 48);
        assert_eq!(std::mem::size_of::<RawKeyboard>(), 16);
        assert_eq!(std::mem::size_of::<RawInputKeyboardPacket>(), 40);
        assert_eq!(std::mem::size_of::<XInputGamepad>(), 12);
        assert_eq!(std::mem::size_of::<XInputState>(), 16);
        assert_eq!(std::mem::size_of::<ImageImportDescriptor>(), 20);
        assert_eq!(std::mem::size_of::<HidDAttributes>(), 12);
        assert_eq!(std::mem::size_of::<WinOverlapped>(), 32);
        assert_eq!(IatHookTarget::CloseHandle.bit(), 1u64 << 31);
    }

    #[test]
    fn iat_matcher_maps_exact_dll_names_and_ordinals() {
        assert!(matches!(
            match_iat_by_name("user32.dll", "GetAsyncKeyState"),
            Some(IatHookTarget::GetAsyncKeyState)
        ));
        assert!(matches!(
            match_iat_by_name("user32.dll", "GetKeyState"),
            Some(IatHookTarget::GetKeyState)
        ));
        assert!(matches!(
            match_iat_by_name("user32.dll", "GetKeyboardState"),
            Some(IatHookTarget::GetKeyboardState)
        ));
        assert!(matches!(
            match_iat_by_name("user32.dll", "GetRawInputData"),
            Some(IatHookTarget::GetRawInputData)
        ));
        assert!(matches!(
            match_iat_by_name("user32.dll", "GetRawInputBuffer"),
            Some(IatHookTarget::GetRawInputBuffer)
        ));
        assert!(match_iat_by_name("user32.dll", "GetMessageW").is_none());

        assert!(matches!(
            match_iat_by_name("kernel32.dll", "GetProcAddress"),
            Some(IatHookTarget::GetProcAddress)
        ));
        assert!(matches!(
            match_iat_by_name("api-ms-win-core-libraryloader-l1-2-0.dll", "GetProcAddress"),
            Some(IatHookTarget::GetProcAddress)
        ));
        assert!(matches!(
            match_iat_by_name("hid.dll", "HidD_GetAttributes"),
            Some(IatHookTarget::HidDGetAttributes)
        ));
        assert!(matches!(
            match_iat_by_name("kernel32.dll", "CreateFileW"),
            Some(IatHookTarget::CreateFileW)
        ));
        assert!(matches!(
            match_iat_by_name("api-ms-win-core-file-l1-1-0.dll", "CreateFileW"),
            Some(IatHookTarget::CreateFileW)
        ));
        assert!(matches!(
            match_iat_by_name("api-ms-win-core-file-l1-2-0.dll", "ReadFile"),
            Some(IatHookTarget::ReadFile)
        ));
        assert!(matches!(
            match_iat_by_name("api-ms-win-core-io-l1-1-0.dll", "GetOverlappedResult"),
            Some(IatHookTarget::GetOverlappedResult)
        ));
        assert!(matches!(
            match_iat_by_name("api-ms-win-core-io-l1-1-1.dll", "GetOverlappedResultEx"),
            Some(IatHookTarget::GetOverlappedResultEx)
        ));
        assert!(matches!(
            match_iat_by_name("api-ms-win-core-handle-l1-1-0.dll", "CloseHandle"),
            Some(IatHookTarget::CloseHandle)
        ));
        assert!(match_iat_by_name("kernel32.dll", "LoadLibraryW").is_none());

        assert!(matches!(
            match_iat_by_name("sdl3.dll", "SDL_GetGamepadButton"),
            Some(IatHookTarget::Sdl3GetGamepadButton)
        ));
        assert!(matches!(
            match_iat_by_name("sdl3.dll", "SDL_PollEvent"),
            Some(IatHookTarget::Sdl3PollEvent)
        ));
        assert!(matches!(
            match_iat_by_name("sdl3.dll", "SDL_PeepEvents"),
            Some(IatHookTarget::Sdl3PeepEvents)
        ));
        assert!(matches!(
            match_iat_by_name("sdl3.dll", "SDL_GetKeyboardState"),
            Some(IatHookTarget::SdlGetKeyboardState)
        ));
        assert!(matches!(
            match_iat_by_name("sdl2.dll", "SDL_GameControllerGetButton"),
            Some(IatHookTarget::Sdl2GetGamepadButton)
        ));
        assert!(matches!(
            match_iat_by_name("sdl2.dll", "SDL_PollEvent"),
            Some(IatHookTarget::Sdl2PollEvent)
        ));
        assert!(matches!(
            match_iat_by_name("sdl2.dll", "SDL_PeepEvents"),
            Some(IatHookTarget::Sdl2PeepEvents)
        ));
        assert!(matches!(
            match_iat_by_name("sdl2.dll", "SDL_GetKeyboardState"),
            Some(IatHookTarget::SdlGetKeyboardState)
        ));

        assert!(matches!(
            match_iat_by_name("xinput1_4.dll", "XInputGetState"),
            Some(IatHookTarget::XInput14)
        ));
        assert!(matches!(
            match_iat_by_ordinal("xinput1_4.dll", 2),
            Some(IatHookTarget::XInput14)
        ));
        assert!(matches!(
            match_iat_by_ordinal("xinput1_4.dll", 100),
            Some(IatHookTarget::XInput14Ex)
        ));
        // Critical safety check: ordinal #2 on xinput9_1_0.dll is XInputGetCapabilities, NOT XInputGetState (#4)!
        assert!(match_iat_by_ordinal("xinput9_1_0.dll", 2).is_none());
        assert!(matches!(
            match_iat_by_ordinal("xinput9_1_0.dll", 4),
            Some(IatHookTarget::XInput910)
        ));
        assert!(matches!(
            match_iat_by_ordinal("xinput1_3.dll", 2),
            Some(IatHookTarget::XInput13)
        ));
    }

    #[test]
    fn hooks_suppress_only_arrows_dpad_and_open_key_while_open() {
        let _guard = TEST_HOOK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        unsafe extern "system" fn mock_get_async(vk: i32) -> i16 {
            let _ = vk;
            -32768i16 // 0x8000 (key held)
        }
        unsafe extern "system" fn mock_get_kbd_state(buf: *mut u8) -> i32 {
            if !buf.is_null() {
                unsafe { std::ptr::write_bytes(buf, 0x80, 256) };
            }
            1
        }
        unsafe extern "system" fn mock_get_raw_input(
            h_raw: *mut c_void,
            ui_cmd: u32,
            p_data: *mut c_void,
            pcb_size: *mut u32,
            cb_hdr: u32,
        ) -> u32 {
            let _ = (ui_cmd, cb_hdr);
            let sz = std::mem::size_of::<RawInputKeyboardPacket>() as u32;
            if p_data.is_null() {
                if !pcb_size.is_null() {
                    unsafe { *pcb_size = sz };
                }
                return 0;
            }
            let vk = (h_raw as usize & 0xFFFF) as u16;
            let dw_type = ((h_raw as usize >> 16) & 0xFFFF) as u32;
            let pkt = unsafe { &mut *(p_data as *mut RawInputKeyboardPacket) };
            pkt.header = RawInputHeader {
                dw_type,
                dw_size: sz,
                h_device: std::ptr::null_mut(),
                w_param: 0,
            };
            pkt.keyboard = RawKeyboard {
                make_code: 0x48,
                flags: 0,
                reserved: 0,
                vkey: vk,
                message: WM_KEYDOWN,
                extra_information: 0x1234,
            };
            sz
        }
        unsafe extern "system" fn mock_xinput(idx: u32, p_state: *mut XInputState) -> u32 {
            if p_state.is_null() {
                return 1167;
            }
            unsafe {
                (*p_state) = XInputState {
                    dw_packet_number: 7,
                    gamepad: XInputGamepad {
                        w_buttons: idx as u16,
                        b_left_trigger: 200,
                        b_right_trigger: 150,
                        s_thumb_lx: 12345,
                        s_thumb_ly: -23456,
                        s_thumb_rx: 4321,
                        s_thumb_ry: -8765,
                    },
                };
            }
            0
        }

        let tmp = std::env::temp_dir().join("menyoo_proxy_unit_test_stuff");
        let _ = std::fs::create_dir_all(&tmp);
        assert!(menyoo_dx12::enable_proxy_mode(Some(tmp.clone())));
        let prev_block = menyoo_dx12::block_all_game_input_while_open();

        ORIG_GET_ASYNC_KEY_STATE.store(mock_get_async as *const () as usize, Ordering::Release);
        ORIG_GET_KEY_STATE.store(mock_get_async as *const () as usize, Ordering::Release);
        ORIG_GET_KEYBOARD_STATE.store(mock_get_kbd_state as *const () as usize, Ordering::Release);
        ORIG_GET_RAW_INPUT_DATA.store(mock_get_raw_input as *const () as usize, Ordering::Release);
        ORIG_XINPUT_1_4.store(mock_xinput as *const () as usize, Ordering::Release);

        const RB_LEFT: u32 = 0x800 | 0x100;
        // Open menu via controller toggle chord, then release.
        if !menyoo_dx12::is_open() {
            assert!(menyoo_dx12::feed_gamepad_buttons(RB_LEFT, true));
            let _ = menyoo_dx12::feed_gamepad_buttons(0, true);
        }
        assert!(menyoo_dx12::is_open());

        let open_vk = menyoo_dx12::open_key_vk() as i32;
        // 0. Default-ON mode (`block_all_game_input_while_open = true`) blocks WASD, mouse & sticks
        //    for the game while STILL allowing menu nav + F7 + RB+Left toggle!
        menyoo_dx12::set_block_all_game_input_while_open(true);
        assert!(menyoo_dx12::blocks_game_all_analog_and_mouse());
        for vk in [0x01, 0x02, 0x57, 0x41, 0x53, 0x44, 0x26, open_vk] {
            assert_eq!(unsafe { hook_get_async_key_state(vk) }, 0);
            assert_eq!(unsafe { hook_get_key_state(vk) }, 0);
        }
        let mut xst_def = XInputState {
            dw_packet_number: 0,
            gamepad: XInputGamepad {
                w_buttons: 0,
                b_left_trigger: 0,
                b_right_trigger: 0,
                s_thumb_lx: 0,
                s_thumb_ly: 0,
                s_thumb_rx: 0,
                s_thumb_ry: 0,
            },
        };
        assert_eq!(unsafe { hook_xinput_get_state_1_4(0xFFFF, &mut xst_def) }, 0);
        assert_eq!(xst_def.gamepad.w_buttons, 0);
        assert_eq!(xst_def.gamepad.b_left_trigger, 0);
        assert_eq!(xst_def.gamepad.b_right_trigger, 0);
        assert_eq!(xst_def.gamepad.s_thumb_lx, 0);
        assert_eq!(xst_def.gamepad.s_thumb_ry, 0);
        // Menu still closes and re-opens cleanly via RB + D-Pad Left while block_all = true!
        assert!(!menyoo_dx12::feed_gamepad_buttons(RB_LEFT, true));
        let _ = menyoo_dx12::feed_gamepad_buttons(0, true);
        assert!(!menyoo_dx12::is_open());
        assert!(menyoo_dx12::feed_gamepad_buttons(RB_LEFT, true));
        let _ = menyoo_dx12::feed_gamepad_buttons(0, true);
        assert!(menyoo_dx12::is_open());

        // 1. Optional OFF mode (`block_all_game_input_while_open = false`): block ONLY arrows + open_vk.
        menyoo_dx12::set_block_all_game_input_while_open(false);
        for vk in [0x25, 0x26, 0x27, 0x28, open_vk] {
            assert_eq!(unsafe { hook_get_async_key_state(vk) }, 0);
            assert_eq!(unsafe { hook_get_key_state(vk) }, 0);
        }
        for vk in [0x57, 0x41, 0x53, 0x44, 0x0D, 0x08, 0x20, 0x1B, 0x68] {
            assert_eq!(unsafe { hook_get_async_key_state(vk) }, -32768);
            assert_eq!(unsafe { hook_get_key_state(vk) }, -32768);
        }

        // 2. GetKeyboardState: zeroes ONLY arrows + open_vk.
        let mut ks = [0u8; 256];
        assert_eq!(unsafe { hook_get_keyboard_state(ks.as_mut_ptr()) }, 1);
        for vk in [0x25usize, 0x26, 0x27, 0x28, open_vk as usize] {
            assert_eq!(ks[vk], 0);
        }
        for vk in [0x57usize, 0x41, 0x53, 0x44, 0x0D, 0x08, 0x20, 0x1B] {
            assert_eq!(ks[vk], 0x80);
        }

        // 3. GetRawInputData: size query untouched, VK_UP neutralized, W & mouse untouched.
        let mut qsz = 0u32;
        let hdr_sz = std::mem::size_of::<RawInputHeader>() as u32;
        assert_eq!(
            unsafe {
                hook_get_raw_input_data(
                    std::ptr::null_mut(),
                    RID_INPUT,
                    std::ptr::null_mut(),
                    &mut qsz,
                    hdr_sz,
                )
            },
            0
        );
        assert_eq!(qsz, std::mem::size_of::<RawInputKeyboardPacket>() as u32);

        let mut pkt = RawInputKeyboardPacket {
            header: RawInputHeader {
                dw_type: 0,
                dw_size: 0,
                h_device: std::ptr::null_mut(),
                w_param: 0,
            },
            keyboard: RawKeyboard {
                make_code: 0,
                flags: 0,
                reserved: 0,
                vkey: 0,
                message: 0,
                extra_information: 0,
            },
        };
        let mut psz = qsz;
        let h_up = ((RIM_TYPEKEYBOARD as usize) << 16) | 0x26;
        let n = unsafe {
            hook_get_raw_input_data(
                h_up as *mut c_void,
                RID_INPUT,
                (&mut pkt as *mut RawInputKeyboardPacket).cast(),
                &mut psz,
                hdr_sz,
            )
        };
        assert_eq!(n, qsz);
        assert_eq!(pkt.keyboard.vkey, 0);
        assert_eq!(pkt.keyboard.make_code, 0);
        assert_eq!(pkt.keyboard.message, 0);

        let h_w = ((RIM_TYPEKEYBOARD as usize) << 16) | 0x57;
        let _ = unsafe {
            hook_get_raw_input_data(
                h_w as *mut c_void,
                RID_INPUT,
                (&mut pkt as *mut RawInputKeyboardPacket).cast(),
                &mut psz,
                hdr_sz,
            )
        };
        assert_eq!(pkt.keyboard.vkey, 0x57);
        assert_eq!(pkt.keyboard.message, WM_KEYDOWN);

        // 4. XInputGetState: while open, clears D-Pad + A + B (0x300F); preserves X/Y/RB/sticks/triggers!
        let mut xst = XInputState {
            dw_packet_number: 0,
            gamepad: XInputGamepad {
                w_buttons: 0,
                b_left_trigger: 0,
                b_right_trigger: 0,
                s_thumb_lx: 0,
                s_thumb_ly: 0,
                s_thumb_rx: 0,
                s_thumb_ry: 0,
            },
        };
        let btns_all: u32 = 0x1000 | 0x2000 | 0x4000 | 0x8000 | 0x0200 | 0x000F; // A + B + X + Y + RB + all 4 D-Pad
        assert_eq!(unsafe { hook_xinput_get_state_1_4(btns_all, &mut xst) }, 0);
        assert_eq!(xst.gamepad.w_buttons, 0xC200); // X + Y + RB intact, D-Pad + A + B masked!
        assert_eq!(xst.gamepad.b_left_trigger, 200);
        assert_eq!(xst.gamepad.b_right_trigger, 150);
        assert_eq!(xst.gamepad.s_thumb_lx, 12345);
        assert_eq!(xst.gamepad.s_thumb_ly, -23456);

        // 5. While text prompt is active, ENTIRE keyboard (0x08..=0xFE) + WM_CHAR are blocked across ALL hooks!
        menyoo_dx12::menu::BRIDGE
            .text_prompt_active
            .store(true, Ordering::Release);
        assert!(menyoo_dx12::blocks_game_char());
        for vk in [0x57, 0x41, 0x53, 0x44, 0x0D, 0x08, 0x20, 0x1B, 0x26] {
            assert_eq!(unsafe { hook_get_async_key_state(vk) }, 0);
            assert_eq!(unsafe { hook_get_key_state(vk) }, 0);
        }
        let mut ks_prompt = [0u8; 256];
        assert_eq!(unsafe { hook_get_keyboard_state(ks_prompt.as_mut_ptr()) }, 1);
        for vk in 0x08usize..=0xFEusize {
            assert_eq!(ks_prompt[vk], 0, "expected vk {vk:#x} zeroed during text_prompt");
        }
        assert_eq!(ks_prompt[0x01], 0x80, "mouse button must remain untouched during text_prompt");
        let _ = unsafe {
            hook_get_raw_input_data(
                h_w as *mut c_void,
                RID_INPUT,
                (&mut pkt as *mut RawInputKeyboardPacket).cast(),
                &mut psz,
                hdr_sz,
            )
        };
        assert_eq!(pkt.keyboard.vkey, 0);
        assert_eq!(pkt.keyboard.message, 0);
        menyoo_dx12::menu::BRIDGE
            .text_prompt_active
            .store(false, Ordering::Release);
        assert!(!menyoo_dx12::blocks_game_char());

        // Close menu cleanly, verify release clears latch and closed D-Pad passes EXCEPT RB + D-Pad Left chord!
        assert!(!menyoo_dx12::feed_gamepad_buttons(RB_LEFT, true));
        let _ = menyoo_dx12::feed_gamepad_buttons(0, true);
        assert!(!menyoo_dx12::is_open());
        assert_eq!(unsafe { hook_xinput_get_state_1_4(0x0000, &mut xst) }, 0);
        assert_eq!(unsafe { hook_xinput_get_state_1_4(0x0001, &mut xst) }, 0);
        assert_eq!(xst.gamepad.w_buttons, 0x0001); // D-Pad Up untouched while closed!
        assert_eq!(unsafe { hook_xinput_get_state_1_4(0x0204, &mut xst) }, 0);
        assert_eq!(xst.gamepad.w_buttons, 0x0200); // RB + D-Pad Left chord strips ONLY D-Pad Left!

        menyoo_dx12::set_block_all_game_input_while_open(prev_block);
        ORIG_GET_ASYNC_KEY_STATE.store(0, Ordering::Release);
        ORIG_GET_KEY_STATE.store(0, Ordering::Release);
        ORIG_GET_KEYBOARD_STATE.store(0, Ordering::Release);
        ORIG_GET_RAW_INPUT_DATA.store(0, Ordering::Release);
        ORIG_XINPUT_1_4.store(0, Ordering::Release);
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn hooks_suppress_controller_capture_during_text_prompt_and_rebind() {
        use std::sync::atomic::AtomicU16;
        use std::time::Duration;

        static MOCK_PAD_BUTTONS: AtomicU16 = AtomicU16::new(0);
        unsafe extern "system" fn mock_xinput_atomic(idx: u32, p_state: *mut XInputState) -> u32 {
            if p_state.is_null() || idx >= 4 {
                return 1167;
            }
            unsafe {
                (*p_state) = XInputState {
                    dw_packet_number: 11,
                    gamepad: XInputGamepad {
                        w_buttons: MOCK_PAD_BUTTONS.load(Ordering::Relaxed),
                        b_left_trigger: 180,
                        b_right_trigger: 90,
                        s_thumb_lx: 9876,
                        s_thumb_ly: -5432,
                        s_thumb_rx: 2222,
                        s_thumb_ry: -3333,
                    },
                };
            }
            0
        }

        let _guard = TEST_HOOK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let tmp = std::env::temp_dir().join(format!(
            "menyoo_proxy_pad_capture_test_stuff_{}",
            std::process::id()
        ));
        let _ = std::fs::create_dir_all(&tmp);
        assert!(menyoo_dx12::enable_proxy_mode(Some(tmp.clone())));
        let prev_block = menyoo_dx12::block_all_game_input_while_open();
        menyoo_dx12::set_block_all_game_input_while_open(false);
        ORIG_XINPUT_1_4.store(mock_xinput_atomic as *const () as usize, Ordering::Release);

        const RB_LEFT: u32 = 0x800 | 0x100;
        const ALL_CAPTURED: u16 = menyoo_dx12::XINPUT_CAPTURE_BUTTONS_MASK; // 0xF33F
        const L3_R3: u16 = 0x00C0;

        // Ensure menu is open in normal navigation mode.
        if !menyoo_dx12::is_open() {
            assert!(menyoo_dx12::feed_gamepad_buttons(RB_LEFT, true));
            let _ = menyoo_dx12::feed_gamepad_buttons(0, true);
        }
        assert!(menyoo_dx12::is_open());

        let mut xst = XInputState {
            dw_packet_number: 0,
            gamepad: XInputGamepad {
                w_buttons: 0,
                b_left_trigger: 0,
                b_right_trigger: 0,
                s_thumb_lx: 0,
                s_thumb_ly: 0,
                s_thumb_rx: 0,
                s_thumb_ry: 0,
            },
        };

        // 1. Normal open-menu mode: mask D-Pad + A + B (0x300F); X/Y/LB/RB/Start/Back/L3/R3 pass!
        MOCK_PAD_BUTTONS.store(ALL_CAPTURED | L3_R3, Ordering::Relaxed);
        assert_eq!(unsafe { hook_xinput_get_state_1_4(0, &mut xst) }, 0);
        assert_eq!(
            xst.gamepad.w_buttons,
            (ALL_CAPTURED | L3_R3) & !menyoo_dx12::XINPUT_MENU_NAV_MASK
        );
        assert_eq!(xst.gamepad.b_left_trigger, 180);
        assert_eq!(xst.gamepad.s_thumb_lx, 9876);

        // 2. text_prompt active: mask ALL D-Pad + A/B/X/Y/LB/RB/Start/Back (0xF33F), keep L3/R3 + analog!
        menyoo_dx12::menu::BRIDGE
            .text_prompt_active
            .store(true, Ordering::Release);
        MOCK_PAD_BUTTONS.store(ALL_CAPTURED | L3_R3, Ordering::Relaxed);
        assert_eq!(unsafe { hook_xinput_get_state_1_4(0, &mut xst) }, 0);
        assert_eq!(xst.gamepad.w_buttons, L3_R3);
        assert_eq!(xst.gamepad.b_left_trigger, 180);
        assert_eq!(xst.gamepad.b_right_trigger, 90);
        assert_eq!(xst.gamepad.s_thumb_lx, 9876);
        assert_eq!(xst.gamepad.s_thumb_ly, -5432);
        // Toggle chord must NOT close the menu behind an open text_prompt!
        assert!(menyoo_dx12::feed_gamepad_buttons(RB_LEFT, true));
        assert!(menyoo_dx12::is_open());

        // 3. Exit text_prompt while holding X (0x4000): grace window suppresses 0xF33F, then per-button latch holds X!
        MOCK_PAD_BUTTONS.store(0x4000, Ordering::Relaxed);
        assert_eq!(unsafe { hook_xinput_get_state_1_4(0, &mut xst) }, 0);
        assert_eq!(xst.gamepad.w_buttons, 0);
        menyoo_dx12::menu::BRIDGE
            .text_prompt_active
            .store(false, Ordering::Release);
        // Immediately on exit (inside 50 ms grace): all 0xF33F remain suppressed.
        MOCK_PAD_BUTTONS.store(ALL_CAPTURED | L3_R3, Ordering::Relaxed);
        assert_eq!(unsafe { hook_xinput_get_state_1_4(0, &mut xst) }, 0);
        assert_eq!(xst.gamepad.w_buttons, L3_R3);
        // Hold ONLY X (0x4000) across the end of the 50 ms grace window.
        MOCK_PAD_BUTTONS.store(0x4000, Ordering::Relaxed);
        assert_eq!(unsafe { hook_xinput_get_state_1_4(0, &mut xst) }, 0);
        let _ = menyoo_dx12::feed_gamepad_buttons(0, true);
        std::thread::sleep(Duration::from_millis(65));
        // X stays suppressed while still held, whereas freshly pressed Y (0x8000) passes!
        MOCK_PAD_BUTTONS.store(0x4000 | 0x8000 | 0x0001, Ordering::Relaxed);
        assert_eq!(unsafe { hook_xinput_get_state_1_4(0, &mut xst) }, 0);
        assert_eq!(xst.gamepad.w_buttons, 0x8000);
        // Release X -> release latch clears immediately, returning to normal D-Pad+A+B open mode!
        MOCK_PAD_BUTTONS.store(0x0000, Ordering::Relaxed);
        assert_eq!(unsafe { hook_xinput_get_state_1_4(0, &mut xst) }, 0);
        let _ = menyoo_dx12::feed_gamepad_buttons(0, true);
        assert!(!menyoo_dx12::blocks_game_pad_capture());
        MOCK_PAD_BUTTONS.store(ALL_CAPTURED, Ordering::Relaxed);
        assert_eq!(unsafe { hook_xinput_get_state_1_4(0, &mut xst) }, 0);
        assert_eq!(xst.gamepad.w_buttons, ALL_CAPTURED & !menyoo_dx12::XINPUT_MENU_NAV_MASK);

        // 4. awaiting_rebind active: mask ALL 0xF33F + suppress toggle chord + release latch on exit!
        menyoo_dx12::menu::BRIDGE
            .awaiting_rebind
            .store(true, Ordering::Release);
        MOCK_PAD_BUTTONS.store(ALL_CAPTURED | L3_R3, Ordering::Relaxed);
        assert_eq!(unsafe { hook_xinput_get_state_1_4(0, &mut xst) }, 0);
        assert_eq!(xst.gamepad.w_buttons, L3_R3);
        assert!(menyoo_dx12::feed_gamepad_buttons(RB_LEFT, true));
        assert!(menyoo_dx12::is_open());

        menyoo_dx12::menu::BRIDGE
            .awaiting_rebind
            .store(false, Ordering::Release);
        MOCK_PAD_BUTTONS.store(ALL_CAPTURED, Ordering::Relaxed);
        assert_eq!(unsafe { hook_xinput_get_state_1_4(0, &mut xst) }, 0);
        assert_eq!(xst.gamepad.w_buttons, 0);
        MOCK_PAD_BUTTONS.store(0x0000, Ordering::Relaxed);
        assert_eq!(unsafe { hook_xinput_get_state_1_4(0, &mut xst) }, 0);
        let _ = menyoo_dx12::feed_gamepad_buttons(0, true);
        std::thread::sleep(Duration::from_millis(65));
        assert_eq!(unsafe { hook_xinput_get_state_1_4(0, &mut xst) }, 0);
        let _ = menyoo_dx12::feed_gamepad_buttons(0, true);
        assert!(!menyoo_dx12::blocks_game_pad_capture());

        // Close menu cleanly and restore static hook slots.
        assert!(!menyoo_dx12::feed_gamepad_buttons(RB_LEFT, true));
        let _ = menyoo_dx12::feed_gamepad_buttons(0, true);
        assert!(!menyoo_dx12::is_open());
        menyoo_dx12::set_block_all_game_input_while_open(prev_block);
        ORIG_XINPUT_1_4.store(0, Ordering::Release);
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn hid_iat_hooks_mask_dpad_hatswitch_when_open_and_buttons_only_in_modal() {
        let _guard = TEST_HOOK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        assert!(matches!(
            match_iat_by_name("hid.dll", "HidP_GetUsageValue"),
            Some(IatHookTarget::HidPGetUsageValue)
        ));
        assert!(matches!(
            match_iat_by_name("hid.dll", "HidP_GetUsages"),
            Some(IatHookTarget::HidPGetUsages)
        ));

        unsafe extern "system" fn mock_hid_val(
            _rt: u32,
            _up: u16,
            _lc: u16,
            _u: u16,
            val: *mut u32,
            _ppd: *mut c_void,
            _rep: *mut u8,
            _len: u32,
        ) -> i32 {
            if !val.is_null() {
                unsafe { *val = 6 }; // West (D-Pad Left)
            }
            HIDP_STATUS_SUCCESS
        }
        unsafe extern "system" fn mock_hid_usages(
            _rt: u32,
            _up: u16,
            _lc: u16,
            list: *mut u16,
            len: *mut u32,
            _ppd: *mut c_void,
            _rep: *mut u8,
            _rlen: u32,
        ) -> i32 {
            if !list.is_null() && !len.is_null() && unsafe { *len } >= 2 {
                unsafe {
                    *list = 2; // Cross
                    *list.add(1) = 6; // R1
                    *len = 2;
                }
            }
            HIDP_STATUS_SUCCESS
        }

        let tmp = std::env::temp_dir().join(format!("menyoo_proxy_hid_test_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&tmp);
        assert!(menyoo_dx12::enable_proxy_mode(Some(tmp.clone())));
        let prev_block = menyoo_dx12::block_all_game_input_while_open();
        menyoo_dx12::set_block_all_game_input_while_open(false);
        ORIG_HIDP_GET_USAGE_VALUE.store(mock_hid_val as *const () as usize, Ordering::Release);
        ORIG_HIDP_GET_USAGES.store(mock_hid_usages as *const () as usize, Ordering::Release);

        const RB_LEFT: u32 = 0x800 | 0x100;
        if menyoo_dx12::is_open() {
            let _ = menyoo_dx12::feed_gamepad_buttons(RB_LEFT, true);
            let _ = menyoo_dx12::feed_gamepad_buttons(0, true);
        }

        // Closed: Hat Switch (0x01/0x39) and Buttons (0x09) pass through untouched!
        let mut val = 0u32;
        assert_eq!(
            unsafe {
                hook_hidp_get_usage_value(0, 0x01, 0, 0x39, &mut val, std::ptr::null_mut(), std::ptr::null_mut(), 0)
            },
            HIDP_STATUS_SUCCESS
        );
        assert_eq!(val, 6);
        let mut btns = [0u16; 8];
        let mut blen = 8u32;
        assert_eq!(
            unsafe {
                hook_hidp_get_usages(0, 0x09, 0, btns.as_mut_ptr(), &mut blen, std::ptr::null_mut(), std::ptr::null_mut(), 0)
            },
            HIDP_STATUS_SUCCESS
        );
        assert_eq!(blen, 2);

        // Open normal nav: Hat Switch (D-Pad) masked to 8 (neutral); Left Stick X (0x30) & Buttons (0x09) untouched!
        assert!(menyoo_dx12::feed_gamepad_buttons(RB_LEFT, true));
        let _ = menyoo_dx12::feed_gamepad_buttons(0, true);
        assert!(menyoo_dx12::is_open());

        assert_eq!(
            unsafe {
                hook_hidp_get_usage_value(0, 0x01, 0, 0x39, &mut val, std::ptr::null_mut(), std::ptr::null_mut(), 0)
            },
            HIDP_STATUS_SUCCESS
        );
        assert_eq!(val, HID_HATSWITCH_NEUTRAL);
        assert_eq!(
            unsafe {
                hook_hidp_get_usage_value(0, 0x01, 0, 0x30, &mut val, std::ptr::null_mut(), std::ptr::null_mut(), 0)
            },
            HIDP_STATUS_SUCCESS
        );
        assert_eq!(val, 6, "stick axis must NOT be masked");
        // Non-PlayStation generic HID: non-modal button page stays intact (avoid mis-mapping).
        let prev_pad_kind = menyoo_dx12::menu::BRIDGE
            .pad_kind
            .swap(menyoo_dx12::PAD_KIND_XBOX, Ordering::Relaxed);
        blen = 8;
        assert_eq!(
            unsafe {
                hook_hidp_get_usages(0, 0x09, 0, btns.as_mut_ptr(), &mut blen, std::ptr::null_mut(), std::ptr::null_mut(), 0)
            },
            HIDP_STATUS_SUCCESS
        );
        assert_eq!(blen, 2, "generic HID face buttons stay untouched in normal menu nav");

        // PlayStation DualSense/DS4 active: Cross (2) & Circle (3) are stripped while R1 (6) stays intact!
        menyoo_dx12::menu::BRIDGE
            .pad_kind
            .store(menyoo_dx12::PAD_KIND_PLAYSTATION, Ordering::Relaxed);
        blen = 8;
        assert_eq!(
            unsafe {
                hook_hidp_get_usages(0, 0x09, 0, btns.as_mut_ptr(), &mut blen, std::ptr::null_mut(), std::ptr::null_mut(), 0)
            },
            HIDP_STATUS_SUCCESS
        );
        assert_eq!(blen, 1, "DualSense Cross(2) must be stripped while open");
        assert_eq!(btns[0], 6, "DualSense R1(6) must remain untouched");
        menyoo_dx12::menu::BRIDGE
            .pad_kind
            .store(prev_pad_kind, Ordering::Relaxed);

        // Modal text_prompt active: Button Page (0x09) zeroed (`blen == 0`)!
        menyoo_dx12::menu::BRIDGE
            .text_prompt_active
            .store(true, Ordering::Release);
        blen = 8;
        assert_eq!(
            unsafe {
                hook_hidp_get_usages(0, 0x09, 0, btns.as_mut_ptr(), &mut blen, std::ptr::null_mut(), std::ptr::null_mut(), 0)
            },
            HIDP_STATUS_SUCCESS
        );
        assert_eq!(blen, 0);
        menyoo_dx12::menu::BRIDGE
            .text_prompt_active
            .store(false, Ordering::Release);

        // Cleanup
        let _ = menyoo_dx12::feed_gamepad_buttons(RB_LEFT, true);
        let _ = menyoo_dx12::feed_gamepad_buttons(0, true);
        menyoo_dx12::set_block_all_game_input_while_open(prev_block);
        ORIG_HIDP_GET_USAGE_VALUE.store(0, Ordering::Release);
        ORIG_HIDP_GET_USAGES.store(0, Ordering::Release);
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn sony_dualsense_and_ds4_raw_hid_reports_parse_usb_and_bluetooth() {
        assert_eq!(std::mem::size_of::<RawHidHeader>(), 32);
        assert_eq!(std::mem::size_of::<RidDeviceInfo>(), 32);

        // 1. DualSense USB (Report ID 0x01, 64B): R1 (b9=0x02) + D-Pad Left (b8 low=6) + Cross (b8=0x20)
        let mut ds_usb = [0u8; 64];
        ds_usb[0] = 0x01;
        ds_usb[1] = 128;
        ds_usb[2] = 128;
        ds_usb[5] = 0;
        ds_usb[6] = 255; // R2 full
        ds_usb[8] = 0x20 | 6; // Cross + West (D-Pad Left)
        ds_usb[9] = 0x02; // R1
        let p = parse_sony_hid_report(SonyHidKind::DualSense, &ds_usb).expect("DualSense USB");
        assert_eq!(p.mask, 0x0800 | 0x0100 | 0x0004);
        assert_eq!((p.lt, p.rt, p.b0_i, p.b1_i), (0, 255, 8, 9));

        // 2. DualSense Bluetooth Short Mode (Report ID 0x01, 10B): R1 + D-Pad Left + Circle
        let mut ds_bt10 = [0u8; 10];
        ds_bt10[0] = 0x01;
        ds_bt10[1] = 128;
        ds_bt10[2] = 128;
        ds_bt10[5] = 0x40 | 6; // Circle + West (D-Pad Left)
        ds_bt10[6] = 0x02; // R1
        let p = parse_sony_hid_report(SonyHidKind::DualSense, &ds_bt10).expect("DualSense BT 10B");
        assert_eq!(p.mask, 0x0800 | 0x0100 | 0x0008);
        assert_eq!((p.b0_i, p.b1_i), (5, 6));

        // 3. DualSense Bluetooth Extended Mode (Report ID 0x31, 78B): R1 + D-Pad Left + Right Stick/LX
        let mut ds_bt78 = [0u8; 78];
        ds_bt78[0] = 0x31;
        ds_bt78[1] = 0x02;
        ds_bt78[2] = 255; // Left stick full right
        ds_bt78[3] = 128;
        ds_bt78[9] = 6; // D-Pad Left
        ds_bt78[10] = 0x02; // R1
        let p = parse_sony_hid_report(SonyHidKind::DualSense, &ds_bt78).expect("DualSense BT 78B");
        assert_eq!(p.mask, 0x0800 | 0x0100);
        assert!(p.lx > 0.9);
        assert_eq!((p.b0_i, p.b1_i), (9, 10));

        // 4. DualShock 4 USB (0x01) and Bluetooth (0x11)
        let mut ds4_usb = [0u8; 64];
        ds4_usb[0] = 0x01;
        ds4_usb[1] = 128;
        ds4_usb[2] = 128;
        ds4_usb[5] = 0x20 | 0; // Cross + D-Pad Up
        ds4_usb[6] = 0x01; // L1
        let p = parse_sony_hid_report(SonyHidKind::DualShock4, &ds4_usb).expect("DS4 USB");
        assert_eq!(p.mask, 0x0004 | 0x0040 | 0x0400);

        let mut ds4_bt = [0u8; 78];
        ds4_bt[0] = 0x11;
        ds4_bt[3] = 128;
        ds4_bt[4] = 128;
        ds4_bt[7] = 6; // D-Pad Left
        ds4_bt[8] = 0x02; // R1
        let p = parse_sony_hid_report(SonyHidKind::DualShock4, &ds4_bt).expect("DS4 BT");
        assert_eq!(p.mask, 0x0800 | 0x0100);
    }

    #[test]
    fn sdl3_and_sdl2_gamepad_keyboard_and_event_hooks_suppress_nav_and_prevent_stuck_keys() {
        let _guard = TEST_HOOK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let tmp = std::env::temp_dir().join(format!("menyoo_proxy_sdl_test_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&tmp);
        assert!(menyoo_dx12::enable_proxy_mode(Some(tmp.clone())));
        let prev_block = menyoo_dx12::block_all_game_input_while_open();
        menyoo_dx12::set_block_all_game_input_while_open(false);

        static MOCK_SDL_BTN_MASK: AtomicU32 = AtomicU32::new(0);
        static MOCK_SDL_KBD: Mutex<[u8; 512]> = Mutex::new([0u8; 512]);
        static MOCK_SDL3_QUEUE: Mutex<Vec<[u8; SDL3_EVENT_STRIDE]>> = Mutex::new(Vec::new());
        static MOCK_SDL2_QUEUE: Mutex<Vec<[u8; SDL2_EVENT_STRIDE]>> = Mutex::new(Vec::new());

        unsafe extern "C" fn mock_sdl_get_btn(_pad: *mut c_void, btn: i32) -> u8 {
            if (0..32).contains(&btn) && (MOCK_SDL_BTN_MASK.load(Ordering::Relaxed) & (1u32 << btn)) != 0
            {
                1
            } else {
                0
            }
        }
        unsafe extern "C" fn mock_sdl_get_kbd(numkeys: *mut i32) -> *const u8 {
            if !numkeys.is_null() {
                unsafe { *numkeys = 512 };
            }
            // Return pointer to a static copy updated from MOCK_SDL_KBD under TEST_HOOK_LOCK.
            static mut KBD_SNAPSHOT: [u8; 512] = [0u8; 512];
            if let Ok(g) = MOCK_SDL_KBD.lock() {
                unsafe {
                    KBD_SNAPSHOT = *g;
                }
            }
            std::ptr::addr_of!(KBD_SNAPSHOT).cast()
        }
        unsafe extern "C" fn mock_sdl3_poll(ev: *mut c_void) -> i32 {
            let mut q = MOCK_SDL3_QUEUE.lock().unwrap_or_else(|e| e.into_inner());
            if q.is_empty() {
                // Intentionally set upper junk byte to prove SDL3 `bool` (low byte) check works!
                return 0x0000_7F00;
            }
            if ev.is_null() {
                return 1;
            }
            let item = q.remove(0);
            unsafe {
                std::ptr::copy_nonoverlapping(item.as_ptr(), ev as *mut u8, SDL3_EVENT_STRIDE);
            }
            1
        }
        unsafe extern "C" fn mock_sdl3_peep(
            events: *mut c_void,
            numevents: i32,
            action: i32,
            _min: u32,
            _max: u32,
        ) -> i32 {
            if events.is_null() || numevents <= 0 || !matches!(action, SDL_PEEKEVENT | SDL_GETEVENT)
            {
                return 0;
            }
            let mut q = MOCK_SDL3_QUEUE.lock().unwrap_or_else(|e| e.into_inner());
            let take = (numevents as usize).min(q.len());
            for i in 0..take {
                let item = if action == SDL_GETEVENT { q.remove(0) } else { q[i] };
                unsafe {
                    std::ptr::copy_nonoverlapping(
                        item.as_ptr(),
                        (events as *mut u8).add(i * SDL3_EVENT_STRIDE),
                        SDL3_EVENT_STRIDE,
                    );
                }
            }
            take as i32
        }
        unsafe extern "C" fn mock_sdl2_peep(
            events: *mut c_void,
            numevents: i32,
            action: i32,
            _min: u32,
            _max: u32,
        ) -> i32 {
            if events.is_null() || numevents <= 0 || !matches!(action, SDL_PEEKEVENT | SDL_GETEVENT)
            {
                return 0;
            }
            let mut q = MOCK_SDL2_QUEUE.lock().unwrap_or_else(|e| e.into_inner());
            let take = (numevents as usize).min(q.len());
            for i in 0..take {
                let item = if action == SDL_GETEVENT { q.remove(0) } else { q[i] };
                unsafe {
                    std::ptr::copy_nonoverlapping(
                        item.as_ptr(),
                        (events as *mut u8).add(i * SDL2_EVENT_STRIDE),
                        SDL2_EVENT_STRIDE,
                    );
                }
            }
            take as i32
        }

        let make_sdl3_key = |ev_type: u32, scancode: u32| -> [u8; SDL3_EVENT_STRIDE] {
            let mut b = [0u8; SDL3_EVENT_STRIDE];
            b[0..4].copy_from_slice(&ev_type.to_le_bytes());
            b[24..28].copy_from_slice(&scancode.to_le_bytes());
            b
        };
        let make_sdl3_pad = |ev_type: u32, btn: u8| -> [u8; SDL3_EVENT_STRIDE] {
            let mut b = [0u8; SDL3_EVENT_STRIDE];
            b[0..4].copy_from_slice(&ev_type.to_le_bytes());
            b[20] = btn;
            b
        };
        let make_sdl2_key = |ev_type: u32, scancode: u32| -> [u8; SDL2_EVENT_STRIDE] {
            let mut b = [0u8; SDL2_EVENT_STRIDE];
            b[0..4].copy_from_slice(&ev_type.to_le_bytes());
            b[16..20].copy_from_slice(&scancode.to_le_bytes());
            b
        };
        let make_sdl2_pad = |ev_type: u32, btn: u8| -> [u8; SDL2_EVENT_STRIDE] {
            let mut b = [0u8; SDL2_EVENT_STRIDE];
            b[0..4].copy_from_slice(&ev_type.to_le_bytes());
            b[12] = btn;
            b
        };

        ORIG_SDL3_GET_GAMEPAD_BUTTON.store(mock_sdl_get_btn as *const () as usize, Ordering::Release);
        ORIG_SDL_GET_KEYBOARD_STATE.store(mock_sdl_get_kbd as *const () as usize, Ordering::Release);
        ORIG_SDL3_POLL_EVENT.store(mock_sdl3_poll as *const () as usize, Ordering::Release);
        ORIG_SDL3_PEEP_EVENTS.store(mock_sdl3_peep as *const () as usize, Ordering::Release);
        ORIG_SDL2_PEEP_EVENTS.store(mock_sdl2_peep as *const () as usize, Ordering::Release);
        for w in &SDL_SWALLOWED_SCANCODES {
            w.store(0, Ordering::Relaxed);
        }
        SDL_SWALLOWED_PAD_BTNS.store(0, Ordering::Relaxed);

        const RB_LEFT: u32 = 0x800 | 0x100;
        if menyoo_dx12::is_open() {
            let _ = menyoo_dx12::feed_gamepad_buttons(RB_LEFT, true);
            let _ = menyoo_dx12::feed_gamepad_buttons(0, true);
        }
        assert!(!menyoo_dx12::is_open());

        // 1. Closed zero-copy fast path for `SDL_GetKeyboardState`: returns SDL's exact raw ptr!
        {
            let mut kbd = MOCK_SDL_KBD.lock().unwrap();
            kbd.fill(0);
            kbd[26] = 1; // W
            kbd[82] = 1; // UP arrow (passes when closed!)
        }
        let mut nk = 0i32;
        let orig_ptr = unsafe { mock_sdl_get_kbd(&mut nk) };
        let closed_ptr = unsafe { hook_sdl_get_keyboard_state(&mut nk) };
        assert_eq!(closed_ptr, orig_ptr, "closed fast path must return SDL's pointer with 0 copies");
        assert_eq!(unsafe { *closed_ptr.add(82) }, 1);

        // 2. Open menu: `SDL_GetKeyboardState` returns shadow copy zeroing UP(82)/RETURN(40)/BACKSPACE(42)/F7(64),
        //    leaving W(26) intact AND never mutating SDL's internal buffer!
        assert!(menyoo_dx12::feed_gamepad_buttons(RB_LEFT, true));
        let _ = menyoo_dx12::feed_gamepad_buttons(0, true);
        assert!(menyoo_dx12::is_open());
        let open_sc = menyoo_dx12::open_key_sdl_scancode() as usize;
        {
            let mut kbd = MOCK_SDL_KBD.lock().unwrap();
            kbd.fill(0);
            kbd[26] = 1; // W (keep!)
            kbd[82] = 1; // UP (block!)
            kbd[40] = 1; // RETURN (block!)
            kbd[42] = 1; // BACKSPACE (block!)
            if open_sc > 0 && open_sc < 512 {
                kbd[open_sc] = 1;
            }
        }
        let shadow_ptr = unsafe { hook_sdl_get_keyboard_state(&mut nk) };
        assert_ne!(shadow_ptr, orig_ptr, "open menu must use shadow copy, never mutate SDL buffer");
        assert_eq!(unsafe { *shadow_ptr.add(26) }, 1, "W must pass through");
        assert_eq!(unsafe { *shadow_ptr.add(82) }, 0, "UP must be zeroed");
        assert_eq!(unsafe { *shadow_ptr.add(40) }, 0, "RETURN must be zeroed");
        assert_eq!(unsafe { *shadow_ptr.add(42) }, 0, "BACKSPACE must be zeroed");
        if open_sc > 0 && open_sc < 512 {
            assert_eq!(unsafe { *shadow_ptr.add(open_sc) }, 0, "open key must be zeroed");
        }
        // Verify SDL's own internal buffer remained untouched!
        assert_eq!(unsafe { *orig_ptr.add(82) }, 1);

        // 3. `SDL_GetGamepadButton` while open: suppresses DPAD_UP(11), A(0), B(1); preserves X(2), Y(3), RB(10)!
        MOCK_SDL_BTN_MASK.store(
            (1 << 0) | (1 << 1) | (1 << 2) | (1 << 3) | (1 << 10) | (1 << 11) | (1 << 13),
            Ordering::Relaxed,
        );
        for blocked in [0, 1, 11, 13] {
            assert_eq!(
                unsafe { hook_sdl3_get_gamepad_button(std::ptr::null_mut(), blocked) },
                0,
                "SDL button {blocked} must be suppressed while open"
            );
        }
        for allowed in [2, 3, 10] {
            assert_eq!(
                unsafe { hook_sdl3_get_gamepad_button(std::ptr::null_mut(), allowed) },
                1,
                "SDL button {allowed} must pass through while open"
            );
        }

        // 4. `SDL_PollEvent` (SDL3 +24 scancode / +20 button): swallows UP DOWN + matching UP,
        //    swallows DPAD_UP(11) & A(0) DOWN + matching UP, delivers W(26) & pre-existing KEY_UP(4)!
        {
            let mut q = MOCK_SDL3_QUEUE.lock().unwrap();
            q.clear();
            q.push(make_sdl3_key(SDL_EVENT_KEY_DOWN, 82)); // UP DOWN -> swallow
            q.push(make_sdl3_key(SDL_EVENT_KEY_UP, 82));   // UP UP (matched!) -> swallow
            q.push(make_sdl3_pad(SDL3_EVENT_GAMEPAD_BUTTON_DOWN, 11)); // DPAD_UP DOWN -> swallow
            q.push(make_sdl3_pad(SDL3_EVENT_GAMEPAD_BUTTON_UP, 11));   // DPAD_UP UP -> swallow
            q.push(make_sdl3_pad(SDL3_EVENT_GAMEPAD_BUTTON_DOWN, 0));  // A/Cross DOWN -> swallow
            q.push(make_sdl3_key(SDL_EVENT_KEY_UP, 4));    // A-key UP held from before -> MUST DELIVER!
            q.push(make_sdl3_key(SDL_EVENT_KEY_DOWN, 26)); // W DOWN -> MUST DELIVER!
        }
        let mut ev3 = [0u8; SDL3_EVENT_STRIDE];
        assert_eq!(unsafe { hook_sdl3_poll_event(ev3.as_mut_ptr().cast()) }, 1);
        assert_eq!(u32::from_le_bytes(ev3[0..4].try_into().unwrap()), SDL_EVENT_KEY_UP);
        assert_eq!(u32::from_le_bytes(ev3[24..28].try_into().unwrap()), 4);
        assert_eq!(unsafe { hook_sdl3_poll_event(ev3.as_mut_ptr().cast()) }, 1);
        assert_eq!(u32::from_le_bytes(ev3[0..4].try_into().unwrap()), SDL_EVENT_KEY_DOWN);
        assert_eq!(u32::from_le_bytes(ev3[24..28].try_into().unwrap()), 26);
        // Empty queue returns 0 even when mock returns junk upper byte `0x7F00`!
        assert_eq!(unsafe { hook_sdl3_poll_event(ev3.as_mut_ptr().cast()) }, 0);

        // 5. `SDL_PeepEvents` (SDL3 128B & SDL2 56B) compacts surviving events in-place!
        {
            let mut q = MOCK_SDL3_QUEUE.lock().unwrap();
            q.clear();
            q.push(make_sdl3_key(SDL_EVENT_KEY_DOWN, 82)); // swallow
            q.push(make_sdl3_key(SDL_EVENT_KEY_DOWN, 26)); // keep
            q.push(make_sdl3_pad(SDL3_EVENT_GAMEPAD_BUTTON_DOWN, 1)); // B/Circle -> swallow
            q.push(make_sdl3_pad(SDL3_EVENT_GAMEPAD_BUTTON_DOWN, 2)); // X/Square -> keep
        }
        let mut batch3 = [[0u8; SDL3_EVENT_STRIDE]; 4];
        let kept3 = unsafe { hook_sdl3_peep_events(batch3.as_mut_ptr().cast(), 4, SDL_GETEVENT, 0, u32::MAX) };
        assert_eq!(kept3, 2);
        assert_eq!(u32::from_le_bytes(batch3[0][24..28].try_into().unwrap()), 26);
        assert_eq!(batch3[1][20], 2);

        {
            let mut q2 = MOCK_SDL2_QUEUE.lock().unwrap();
            q2.clear();
            q2.push(make_sdl2_key(SDL_EVENT_KEY_DOWN, 82)); // swallow (+16)
            q2.push(make_sdl2_key(SDL_EVENT_KEY_DOWN, 26)); // keep (+16)
            q2.push(make_sdl2_pad(SDL2_EVENT_CONTROLLER_BUTTON_DOWN, 11)); // swallow (+12)
            q2.push(make_sdl2_pad(SDL2_EVENT_CONTROLLER_BUTTON_DOWN, 3));  // Y -> keep (+12)
        }
        let mut batch2 = [[0u8; SDL2_EVENT_STRIDE]; 4];
        let kept2 = unsafe { hook_sdl2_peep_events(batch2.as_mut_ptr().cast(), 4, SDL_GETEVENT, 0, u32::MAX) };
        assert_eq!(kept2, 2);
        assert_eq!(u32::from_le_bytes(batch2[0][16..20].try_into().unwrap()), 26);
        assert_eq!(batch2[1][12], 3);

        // 6. Close menu while B(1) is held -> `SDL_GetGamepadButton(1)` stays latched until released!
        MOCK_SDL_BTN_MASK.store(1 << 1, Ordering::Relaxed);
        assert_eq!(unsafe { hook_sdl3_get_gamepad_button(std::ptr::null_mut(), 1) }, 0);
        assert!(!menyoo_dx12::feed_gamepad_buttons(0x0008, true)); // B closes Main Menu
        assert!(!menyoo_dx12::is_open());
        assert_eq!(
            unsafe { hook_sdl3_get_gamepad_button(std::ptr::null_mut(), 1) },
            0,
            "still-held B(1) must remain suppressed immediately after menu close"
        );
        // Release B(1) -> clears latch -> fresh B(1) passes straight through!
        MOCK_SDL_BTN_MASK.store(0, Ordering::Relaxed);
        assert_eq!(unsafe { hook_sdl3_get_gamepad_button(std::ptr::null_mut(), 1) }, 0);
        MOCK_SDL_BTN_MASK.store(1 << 1, Ordering::Relaxed);
        assert_eq!(
            unsafe { hook_sdl3_get_gamepad_button(std::ptr::null_mut(), 1) },
            1,
            "fresh B(1) after release must pass through to game"
        );

        // Cleanup
        MOCK_SDL_BTN_MASK.store(0, Ordering::Relaxed);
        let _ = unsafe { hook_sdl3_get_gamepad_button(std::ptr::null_mut(), 1) };
        let _ = menyoo_dx12::feed_gamepad_buttons(0, true);
        menyoo_dx12::set_block_all_game_input_while_open(prev_block);
        ORIG_SDL3_GET_GAMEPAD_BUTTON.store(0, Ordering::Release);
        ORIG_SDL_GET_KEYBOARD_STATE.store(0, Ordering::Release);
        ORIG_SDL3_POLL_EVENT.store(0, Ordering::Release);
        ORIG_SDL3_PEEP_EVENTS.store(0, Ordering::Release);
        ORIG_SDL2_PEEP_EVENTS.store(0, Ordering::Release);
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn get_raw_input_buffer_sony_hid_and_get_proc_address_hooks_work_cleanly() {
        let _guard = TEST_HOOK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let tmp = std::env::temp_dir().join(format!("menyoo_proxy_gpa_test_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&tmp);
        assert!(menyoo_dx12::enable_proxy_mode(Some(tmp.clone())));
        let prev_block = menyoo_dx12::block_all_game_input_while_open();
        menyoo_dx12::set_block_all_game_input_while_open(false);

        // Open menu for filtering checks.
        const RB_LEFT: u32 = 0x800 | 0x100;
        if !menyoo_dx12::is_open() {
            assert!(menyoo_dx12::feed_gamepad_buttons(RB_LEFT, true));
            let _ = menyoo_dx12::feed_gamepad_buttons(0, true);
        }
        assert!(menyoo_dx12::is_open());

        // 1. `GetRawInputBuffer`: 2 batched 8-byte aligned keyboard packets (VK_UP blocked, VK_W preserved).
        unsafe extern "system" fn mock_get_raw_buf(
            p_data: *mut c_void,
            pcb_size: *mut u32,
            _cb_hdr: u32,
        ) -> u32 {
            let sz = std::mem::size_of::<RawInputKeyboardPacket>() as u32;
            if p_data.is_null() {
                if !pcb_size.is_null() {
                    unsafe { *pcb_size = sz * 2 };
                }
                return 0;
            }
            let pkts = p_data as *mut RawInputKeyboardPacket;
            unsafe {
                (*pkts).header = RawInputHeader {
                    dw_type: RIM_TYPEKEYBOARD,
                    dw_size: sz,
                    h_device: std::ptr::null_mut(),
                    w_param: 0,
                };
                (*pkts).keyboard = RawKeyboard {
                    make_code: 0x48,
                    flags: 0,
                    reserved: 0,
                    vkey: 0x26, // VK_UP -> neutralize!
                    message: WM_KEYDOWN,
                    extra_information: 1,
                };
                (*pkts.add(1)).header = RawInputHeader {
                    dw_type: RIM_TYPEKEYBOARD,
                    dw_size: sz,
                    h_device: std::ptr::null_mut(),
                    w_param: 0,
                };
                (*pkts.add(1)).keyboard = RawKeyboard {
                    make_code: 0x11,
                    flags: 0,
                    reserved: 0,
                    vkey: 0x57, // VK_W -> keep!
                    message: WM_KEYDOWN,
                    extra_information: 2,
                };
            }
            2
        }
        ORIG_GET_RAW_INPUT_BUFFER.store(mock_get_raw_buf as *const () as usize, Ordering::Release);
        let mut buf = [0u64; 16]; // 128 bytes, 8-byte aligned
        let mut bsz = (buf.len() * 8) as u32;
        let cnt = unsafe {
            hook_get_raw_input_buffer(
                buf.as_mut_ptr().cast(),
                &mut bsz,
                std::mem::size_of::<RawInputHeader>() as u32,
            )
        };
        assert_eq!(cnt, 2);
        let pkts = buf.as_ptr() as *const RawInputKeyboardPacket;
        unsafe {
            assert_eq!((*pkts).keyboard.vkey, 0, "batched VK_UP must be neutralized");
            assert_eq!((*pkts).keyboard.message, 0);
            assert_eq!((*pkts.add(1)).keyboard.vkey, 0x57, "batched VK_W must remain untouched");
            assert_eq!((*pkts.add(1)).keyboard.message, WM_KEYDOWN);
        }

        // 2. Sony DualSense HID in-place masking while open: neutralizes Hat + clears Cross(0x20) & Circle(0x40),
        //    preserving Square(0x10) & Triangle(0x80)!
        let mut ds = [0u8; 64];
        ds[0] = 0x01;
        ds[1] = 128;
        ds[2] = 128;
        ds[8] = 0x10 | 0x20 | 0x40 | 0x80 | 0x00; // Square+Cross+Circle+Triangle + D-Pad Up(0)
        ds[9] = 0x02; // R1
        filter_sony_hid_report_in_place(SonyHidKind::DualSense, &mut ds);
        assert_eq!(ds[8], 0x98, "expected Hat=8 + Square(0x10) + Triangle(0x80), Cross & Circle cleared");
        assert_eq!(ds[9], 0x02, "R1 must stay untouched");

        // 3. `hook_get_proc_address` intercepts SDL3 dynamic lookups & fast-rejects unrelated exports!
        unsafe extern "system" fn mock_gpa(_hmod: *mut c_void, name: *const u8) -> *mut c_void {
            if (name as usize) <= 0xFFFF {
                return std::ptr::null_mut();
            }
            let mut len = 0usize;
            while len < 64 && unsafe { *name.add(len) } != 0 {
                len += 1;
            }
            let s = unsafe { std::slice::from_raw_parts(name, len) };
            match s {
                b"SDL_GetGamepadButton" => 0xDEAD_0001usize as *mut c_void,
                b"SDL_PollEvent" => 0xDEAD_0002usize as *mut c_void,
                b"SDL_PeepEvents" => 0xDEAD_0003usize as *mut c_void,
                b"SDL_GetKeyboardState" => 0xDEAD_0004usize as *mut c_void,
                b"vkCreateInstance" => 0xDEAD_0099usize as *mut c_void,
                _ => std::ptr::null_mut(),
            }
        }
        ORIG_GET_PROC_ADDRESS.store(mock_gpa as *const () as usize, Ordering::Release);
        ORIG_SDL3_GET_GAMEPAD_BUTTON.store(0, Ordering::Release);
        ORIG_SDL3_POLL_EVENT.store(0, Ordering::Release);
        ORIG_SDL3_PEEP_EVENTS.store(0, Ordering::Release);
        ORIG_SDL_GET_KEYBOARD_STATE.store(0, Ordering::Release);

        let fake_sdl3 = 0x1234usize as *mut c_void;
        let p_btn = unsafe { hook_get_proc_address(fake_sdl3, b"SDL_GetGamepadButton\0".as_ptr()) };
        let p_poll = unsafe { hook_get_proc_address(fake_sdl3, b"SDL_PollEvent\0".as_ptr()) };
        let p_peep = unsafe { hook_get_proc_address(fake_sdl3, b"SDL_PeepEvents\0".as_ptr()) };
        let p_kbd = unsafe { hook_get_proc_address(fake_sdl3, b"SDL_GetKeyboardState\0".as_ptr()) };
        let p_vk = unsafe { hook_get_proc_address(fake_sdl3, b"vkCreateInstance\0".as_ptr()) };

        assert_eq!(p_btn as usize, hook_sdl3_get_gamepad_button as *const () as usize);
        assert_eq!(p_poll as usize, hook_sdl3_poll_event as *const () as usize);
        assert_eq!(p_peep as usize, hook_sdl3_peep_events as *const () as usize);
        assert_eq!(p_kbd as usize, hook_sdl_get_keyboard_state as *const () as usize);
        assert_eq!(p_vk as usize, 0xDEAD_0099usize);
        assert_eq!(ORIG_SDL3_GET_GAMEPAD_BUTTON.load(Ordering::Acquire), 0xDEAD_0001usize);
        assert_eq!(ORIG_SDL3_POLL_EVENT.load(Ordering::Acquire), 0xDEAD_0002usize);
        assert_eq!(ORIG_SDL3_PEEP_EVENTS.load(Ordering::Acquire), 0xDEAD_0003usize);
        assert_eq!(ORIG_SDL_GET_KEYBOARD_STATE.load(Ordering::Acquire), 0xDEAD_0004usize);

        // Cleanup
        let _ = menyoo_dx12::feed_gamepad_buttons(RB_LEFT, true);
        let _ = menyoo_dx12::feed_gamepad_buttons(0, true);
        menyoo_dx12::set_block_all_game_input_while_open(prev_block);
        ORIG_GET_RAW_INPUT_BUFFER.store(0, Ordering::Release);
        ORIG_GET_PROC_ADDRESS.store(0, Ordering::Release);
        ORIG_SDL3_GET_GAMEPAD_BUTTON.store(0, Ordering::Release);
        ORIG_SDL3_POLL_EVENT.store(0, Ordering::Release);
        ORIG_SDL3_PEEP_EVENTS.store(0, Ordering::Release);
        ORIG_SDL_GET_KEYBOARD_STATE.store(0, Ordering::Release);
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn text_prompt_blocks_symbol_vks_and_deadchars_in_proxy_hooks() {
        let _guard = TEST_HOOK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let tmp = std::env::temp_dir().join(format!(
            "menyoo_proxy_sym_test_{}",
            std::process::id()
        ));
        let _ = std::fs::create_dir_all(&tmp);
        assert!(menyoo_dx12::enable_proxy_mode(Some(tmp.clone())));
        if menyoo_dx12::is_open() {
            let _ = menyoo_dx12::feed_gamepad_buttons(0x800 | 0x100, true);
            let _ = menyoo_dx12::feed_gamepad_buttons(0, true);
        }

        menyoo_dx12::menu::BRIDGE
            .text_prompt_active
            .store(true, Ordering::Release);
        assert!(menyoo_dx12::blocks_game_char());

        // Symbol VKs (`:` 0xBA, `[` 0xDB, `]` 0xDD, `.` 0xBE, `-` 0xBD, `/` 0xBF, `@` 0x32, `V` 0x56)
        // must all be suppressed from the host game while `text_prompt` is active!
        for vk in [0xBAu32, 0xDB, 0xDD, 0xBE, 0xBD, 0xBF, 0x32, 0x56, 0x10, 0x11] {
            assert!(
                menyoo_dx12::blocks_game_vk(vk),
                "expected symbol/modifier VK {vk:#x} blocked from game during text_prompt"
            );
        }

        // `proxy_wndproc` swallows `WM_CHAR` (`':'`), `WM_DEADCHAR` (`0x0103`), and `WM_UNICHAR` (`0x0109`).
        let fake_hwnd = std::ptr::null_mut();
        assert_eq!(unsafe { proxy_wndproc(fake_hwnd, WM_CHAR, ':' as usize, 0) }, 0);
        assert_eq!(unsafe { proxy_wndproc(fake_hwnd, 0x0103, '^' as usize, 0) }, 0);
        assert_eq!(unsafe { proxy_wndproc(fake_hwnd, 0x0109, '[' as usize, 0) }, 0);

        menyoo_dx12::menu::BRIDGE
            .text_prompt_active
            .store(false, Ordering::Release);
        assert!(!menyoo_dx12::blocks_game_char());
        for vk in [0xBAu32, 0xDB, 0xDD, 0xBE, 0xBD, 0xBF, 0x32, 0x56] {
            assert!(
                !menyoo_dx12::blocks_game_vk(vk),
                "expected symbol VK {vk:#x} unblocked after closing text_prompt"
            );
        }
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn dxgi_chain_export_resolver_blocks_self_forwarder_loops() {
        const SELF_BASE: usize = 0x7FF8_1000_0000;
        const SELF_SIZE: usize = 0x0040_0000;
        const SYS_EXPORT: usize = 0x7FFA_9900_1234;
        const CHAIN_EXPORT: usize = 0x7FF9_5500_ABCD;

        // Distinct export inside `dxgi_chain.dll` is chosen over `System32\dxgi.dll`.
        assert_eq!(
            resolve_chained_export_addr(CHAIN_EXPORT, SYS_EXPORT, SELF_BASE, SELF_SIZE),
            CHAIN_EXPORT
        );
        // Missing export (`0`) falls back cleanly to `System32\dxgi.dll`.
        assert_eq!(
            resolve_chained_export_addr(0, SYS_EXPORT, SELF_BASE, SELF_SIZE),
            SYS_EXPORT
        );
        // Export forwarder pointing back inside our own `dxgi.dll` image (`dxgi.CreateDXGIFactory1`)
        // MUST fall back to `System32\dxgi.dll` so chaining never recurses!
        assert_eq!(
            resolve_chained_export_addr(SELF_BASE + 0x1234, SYS_EXPORT, SELF_BASE, SELF_SIZE),
            SYS_EXPORT
        );
        // Module size parser works cleanly on our own executable image.
        let main_mod = unsafe { GetModuleHandleW(std::ptr::null()) as usize };
        assert!(module_image_size(main_mod) >= 0x1000);
    }

    #[test]
    fn block_all_game_input_while_open_zeroes_analog_mouse_hid_and_sdl_in_proxy() {
        let _guard = TEST_HOOK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let tmp = std::env::temp_dir().join(format!(
            "menyoo_proxy_block_all_test_{}",
            std::process::id()
        ));
        let _ = std::fs::create_dir_all(&tmp);
        assert!(menyoo_dx12::enable_proxy_mode(Some(tmp.clone())));
        let prev_block = menyoo_dx12::block_all_game_input_while_open();

        const RB_LEFT: u32 = 0x800 | 0x100;
        if !menyoo_dx12::is_open() {
            assert!(menyoo_dx12::feed_gamepad_buttons(RB_LEFT, true));
            let _ = menyoo_dx12::feed_gamepad_buttons(0, true);
        }
        assert!(menyoo_dx12::is_open());

        menyoo_dx12::set_block_all_game_input_while_open(true);
        assert!(menyoo_dx12::blocks_game_all_analog_and_mouse());

        // 1. XInput: zeroes ALL buttons, triggers, AND both thumbsticks!
        unsafe extern "system" fn mock_xinput(_idx: u32, st: *mut XInputState) -> u32 {
            unsafe {
                (*st).gamepad = XInputGamepad {
                    w_buttons: 0xFFFF,
                    b_left_trigger: 200,
                    b_right_trigger: 255,
                    s_thumb_lx: 28000,
                    s_thumb_ly: -24000,
                    s_thumb_rx: 19000,
                    s_thumb_ry: -15000,
                };
            }
            0
        }
        ORIG_XINPUT_1_4.store(mock_xinput as *const () as usize, Ordering::Release);
        let mut st = XInputState {
            dw_packet_number: 1,
            gamepad: XInputGamepad {
                w_buttons: 0,
                b_left_trigger: 0,
                b_right_trigger: 0,
                s_thumb_lx: 0,
                s_thumb_ly: 0,
                s_thumb_rx: 0,
                s_thumb_ry: 0,
            },
        };
        assert_eq!(unsafe { hook_xinput_get_state_1_4(0, &mut st) }, 0);
        assert_eq!(st.gamepad.w_buttons, 0);
        assert_eq!(st.gamepad.b_left_trigger, 0);
        assert_eq!(st.gamepad.b_right_trigger, 0);
        assert_eq!(st.gamepad.s_thumb_lx, 0);
        assert_eq!(st.gamepad.s_thumb_ly, 0);
        assert_eq!(st.gamepad.s_thumb_rx, 0);
        assert_eq!(st.gamepad.s_thumb_ry, 0);

        // 2. RawInput `RIM_TYPEMOUSE`: zeroes relative motion & mouse button flags!
        let mut mp = RawInputMousePacket {
            header: RawInputHeader {
                dw_type: RIM_TYPEMOUSE,
                dw_size: std::mem::size_of::<RawInputMousePacket>() as u32,
                h_device: std::ptr::null_mut(),
                w_param: 0,
            },
            mouse: RawMouse {
                us_flags: 0,
                _pad: 0,
                ul_buttons: 0x0001,
                ul_raw_buttons: 0x0001,
                l_last_x: 42,
                l_last_y: -31,
                ul_extra_information: 7,
            },
        };
        unsafe {
            filter_raw_input_packet(
                (&mut mp as *mut RawInputMousePacket).cast(),
                std::mem::size_of::<RawInputMousePacket>(),
            );
        }
        assert_eq!(mp.mouse.ul_buttons, 0);
        assert_eq!(mp.mouse.l_last_x, 0);
        assert_eq!(mp.mouse.l_last_y, 0);

        // 3. Sony DualSense HID: centers ALL 4 sticks to 128, zeroes L2/R2, clears all buttons!
        let mut ds = [0u8; 64];
        ds[0] = 0x01;
        ds[1] = 250; // LX
        ds[2] = 10;  // LY
        ds[3] = 240; // RX
        ds[4] = 20;  // RY
        ds[5] = 200; // LT
        ds[6] = 255; // RT
        ds[8] = 0xF0; // all face + Up
        ds[9] = 0xFF; // shoulders/options/L3/R3
        filter_sony_hid_report_in_place(SonyHidKind::DualSense, &mut ds);
        assert_eq!([ds[1], ds[2], ds[3], ds[4]], [128, 128, 128, 128]);
        assert_eq!([ds[5], ds[6]], [0, 0]);
        assert_eq!(ds[8], 0x08);
        assert_eq!(ds[9], 0x00);

        // 4. `proxy_wndproc` swallows mouse move & click messages (`0x0200`, `0x0201`).
        assert_eq!(unsafe { proxy_wndproc(std::ptr::null_mut(), 0x0200, 0, 0) }, 0);
        assert_eq!(unsafe { proxy_wndproc(std::ptr::null_mut(), 0x0201, 1, 0) }, 0);

        // 5. SDL3 axis, relative mouse, and mouse/axis events are suppressed cleanly!
        unsafe extern "C" fn mock_sdl_axis(_gp: *mut c_void, _ax: i32) -> i16 {
            24500
        }
        unsafe extern "C" fn mock_sdl_rel(x: *mut u32, y: *mut u32) -> u32 {
            if !x.is_null() { unsafe { *x = 123 }; }
            if !y.is_null() { unsafe { *y = 456 }; }
            1
        }
        ORIG_SDL3_GET_GAMEPAD_AXIS.store(mock_sdl_axis as *const () as usize, Ordering::Release);
        ORIG_SDL_GET_REL_MOUSE_STATE.store(mock_sdl_rel as *const () as usize, Ordering::Release);
        assert_eq!(unsafe { hook_sdl3_get_gamepad_axis(std::ptr::null_mut(), 0) }, 0);
        let (mut mx, mut my) = (99u32, 88u32);
        assert_eq!(unsafe { hook_sdl_get_rel_mouse_state(&mut mx, &mut my) }, 0);
        assert_eq!((mx, my), (0, 0));

        let mut ev_axis = [0u8; SDL3_EVENT_STRIDE];
        ev_axis[0..4].copy_from_slice(&SDL3_EVENT_GAMEPAD_AXIS_MOTION.to_le_bytes());
        assert!(unsafe { should_swallow_sdl_event(ev_axis.as_ptr().cast(), false, true) });
        let mut ev_mouse = [0u8; SDL3_EVENT_STRIDE];
        ev_mouse[0..4].copy_from_slice(&SDL_EVENT_MOUSE_MOTION.to_le_bytes());
        assert!(unsafe { should_swallow_sdl_event(ev_mouse.as_ptr().cast(), false, true) });

        // 6. Turn setting OFF: sticks, triggers, and mouse flow straight through again!
        menyoo_dx12::set_block_all_game_input_while_open(false);
        assert_eq!(unsafe { hook_sdl3_get_gamepad_axis(std::ptr::null_mut(), 0) }, 24500);
        assert_eq!(unsafe { hook_sdl_get_rel_mouse_state(&mut mx, &mut my) }, 1);
        assert_eq!((mx, my), (123, 456));
        assert!(!unsafe { should_swallow_sdl_event(ev_axis.as_ptr().cast(), false, true) });
        assert!(!unsafe { should_swallow_sdl_event(ev_mouse.as_ptr().cast(), false, true) });

        // Cleanup
        menyoo_dx12::set_block_all_game_input_while_open(prev_block);
        let _ = menyoo_dx12::feed_gamepad_buttons(RB_LEFT, true);
        let _ = menyoo_dx12::feed_gamepad_buttons(0, true);
        ORIG_XINPUT_1_4.store(0, Ordering::Release);
        ORIG_SDL3_GET_GAMEPAD_AXIS.store(0, Ordering::Release);
        ORIG_SDL_GET_REL_MOUSE_STATE.store(0, Ordering::Release);
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn v313_sdl3_event_ids_dualsense_bt_padding_and_joystick_hat_phone_isolation() {
        let _guard = TEST_HOOK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let tmp = std::env::temp_dir().join(format!(
            "menyoo_proxy_v313_pad_test_{}",
            std::process::id()
        ));
        let _ = std::fs::create_dir_all(&tmp);
        assert!(menyoo_dx12::enable_proxy_mode(Some(tmp.clone())));
        let prev_block = menyoo_dx12::block_all_game_input_while_open();
        menyoo_dx12::set_block_all_game_input_while_open(false);
        clear_all_swallowed_input_bitmaps();
        menyoo_dx12::clear_host_sdl_gamepad();

        // 1. Exact SDL3 `SDL_events.h` event IDs (`0x650` axis, `0x651` down, `0x652` up, `0x654` removed).
        assert_eq!(SDL3_EVENT_GAMEPAD_AXIS_MOTION, 0x650);
        assert_eq!(SDL3_EVENT_GAMEPAD_BUTTON_DOWN, 0x651);
        assert_eq!(SDL3_EVENT_GAMEPAD_BUTTON_UP, 0x652);
        assert_eq!(SDL3_EVENT_GAMEPAD_REMOVED, 0x654);

        const RB_LEFT: u32 = 0x800 | 0x100;
        if !menyoo_dx12::is_open() {
            assert!(menyoo_dx12::feed_gamepad_buttons(RB_LEFT, true));
            let _ = menyoo_dx12::feed_gamepad_buttons(0, true);
        }
        assert!(menyoo_dx12::is_open());

        // `SDL_EVENT_GAMEPAD_ADDED (0x653)` with junk byte `11` (DPAD_UP) at +20 MUST NOT be
        // misread as a button press or swallowed!
        let mut ev_added = [0u8; SDL3_EVENT_STRIDE];
        ev_added[0..4].copy_from_slice(&0x653u32.to_le_bytes());
        ev_added[20] = 11;
        assert!(
            !unsafe { should_swallow_sdl_event(ev_added.as_ptr().cast(), false, true) },
            "SDL_EVENT_GAMEPAD_ADDED (0x653) must never be swallowed or treated as BUTTON_DOWN"
        );

        // `SDL_EVENT_GAMEPAD_BUTTON_DOWN (0x651)` for DPAD_UP (11) IS swallowed while open (`block_all=false`)!
        let mut ev_dpad_up_down = [0u8; SDL3_EVENT_STRIDE];
        ev_dpad_up_down[0..4].copy_from_slice(&SDL3_EVENT_GAMEPAD_BUTTON_DOWN.to_le_bytes());
        ev_dpad_up_down[20] = 11;
        assert!(unsafe { should_swallow_sdl_event(ev_dpad_up_down.as_ptr().cast(), false, true) });
        let mut ev_dpad_up_up = [0u8; SDL3_EVENT_STRIDE];
        ev_dpad_up_up[0..4].copy_from_slice(&SDL3_EVENT_GAMEPAD_BUTTON_UP.to_le_bytes());
        ev_dpad_up_up[20] = 11;
        assert!(unsafe { should_swallow_sdl_event(ev_dpad_up_up.as_ptr().cast(), false, true) });

        // `SDL_EVENT_JOYSTICK_HAT_MOTION (0x602)`: pre-open centered (`0`) passes through;
        // in-menu UP (`1`) + matching centered (`0`) are BOTH swallowed even when `block_all=false`!
        let mut ev_hat = [0u8; SDL3_EVENT_STRIDE];
        ev_hat[0..4].copy_from_slice(&SDL_EVENT_JOYSTICK_HAT_MOTION.to_le_bytes());
        ev_hat[21] = 0; // Pre-open hat released -> MUST pass through!
        assert!(!unsafe { should_swallow_sdl_event(ev_hat.as_ptr().cast(), false, true) });
        ev_hat[21] = 1; // SDL_HAT_UP while open -> SWALLOW (never opens in-game phone!)
        assert!(unsafe { should_swallow_sdl_event(ev_hat.as_ptr().cast(), false, true) });
        ev_hat[21] = 0; // Matching release of swallowed hat -> SWALLOW
        assert!(unsafe { should_swallow_sdl_event(ev_hat.as_ptr().cast(), false, true) });

        // `SDL_GetJoystickHat` / `SDL_JoystickGetHat` return `0` (`SDL_HAT_CENTERED`) while open!
        unsafe extern "C" fn mock_joy_hat(_j: *mut c_void, _h: i32) -> u8 {
            1 // SDL_HAT_UP
        }
        ORIG_SDL3_GET_JOYSTICK_HAT.store(mock_joy_hat as *const () as usize, Ordering::Release);
        ORIG_SDL2_GET_JOYSTICK_HAT.store(mock_joy_hat as *const () as usize, Ordering::Release);
        assert_eq!(unsafe { hook_sdl3_get_joystick_hat(std::ptr::null_mut(), 0) }, 0);
        assert_eq!(unsafe { hook_sdl2_get_joystick_hat(std::ptr::null_mut(), 0) }, 0);

        // Multi-gamepad `SDL_GetGamepadButton` merging: pad A holds UP(11), pad B is idle -> merged stays true!
        assert!(update_sdl_pad_handle_button(0x1111usize as *mut c_void, 11, true));
        assert!(update_sdl_pad_handle_button(0x2222usize as *mut c_void, 11, false));
        assert!(!update_sdl_pad_handle_button(0x1111usize as *mut c_void, 11, false));

        // DualSense Bluetooth short Report `0x01` padded by Windows to `78B` (or zero-padded `64B`):
        // byte 5 = `0x08` (neutral hat), byte 8 = `0x00` (LT released). MUST NOT decode as D-Pad Up!
        let mut ds_bt78_pad = [0u8; 78];
        ds_bt78_pad[0] = 0x01;
        ds_bt78_pad[1] = 128;
        ds_bt78_pad[2] = 128;
        ds_bt78_pad[5] = 0x08; // neutral hat
        let p_bt78 = parse_sony_hid_report(SonyHidKind::DualSense, &ds_bt78_pad).expect("BT78 short");
        assert_eq!(p_bt78.mask, 0, "padded 78B DualSense BT Report 0x01 must be neutral");
        assert_eq!((p_bt78.b0_i, p_bt78.b1_i), (5, 6));

        let mut ds_bt64_pad = [0u8; 64];
        ds_bt64_pad[0] = 0x01;
        ds_bt64_pad[1] = 128;
        ds_bt64_pad[2] = 128;
        ds_bt64_pad[5] = 0x08; // neutral hat; bytes 10..64 all zero
        let p_bt64 = parse_sony_hid_report(SonyHidKind::DualSense, &ds_bt64_pad).expect("BT64 short");
        assert_eq!(p_bt64.mask, 0, "zero-padded 64B DualSense BT Report 0x01 must be neutral");
        assert_eq!((p_bt64.b0_i, p_bt64.b1_i), (5, 6));

        // While open, DualSense BT padded 78B report with D-Pad Up (`0x00`) at byte 5 masks byte 5 -> `0x08`!
        ds_bt78_pad[5] = 0x00; // D-Pad Up
        filter_sony_hid_report_in_place(SonyHidKind::DualSense, &mut ds_bt78_pad);
        assert_eq!(ds_bt78_pad[5], 0x08, "BT DualSense D-Pad Up at byte 5 must neutralize to 0x08!");

        // Reject invalid hat nibble (`0x0F`) and non-HID-data `0x31` packets (`report[1] == 0x00`).
        let mut bad_hat = [0u8; 10];
        bad_hat[0] = 0x01;
        bad_hat[5] = 0x0F;
        assert!(parse_sony_hid_report(SonyHidKind::DualSense, &bad_hat).is_none());
        let mut bad_31 = [0u8; 78];
        bad_31[0] = 0x31;
        bad_31[1] = 0x00;
        assert!(parse_sony_hid_report(SonyHidKind::DualSense, &bad_31).is_none());

        // Close menu -> `SDL_GetJoystickHat` returns live hat (`1` = UP) cleanly!
        let _ = menyoo_dx12::feed_gamepad_buttons(RB_LEFT, true);
        let _ = menyoo_dx12::feed_gamepad_buttons(0, true);
        assert!(!menyoo_dx12::is_open());
        assert_eq!(unsafe { hook_sdl3_get_joystick_hat(std::ptr::null_mut(), 0) }, 1);
        assert_eq!(unsafe { hook_sdl2_get_joystick_hat(std::ptr::null_mut(), 0) }, 1);

        // Cleanup
        menyoo_dx12::set_block_all_game_input_while_open(prev_block);
        ORIG_SDL3_GET_JOYSTICK_HAT.store(0, Ordering::Release);
        ORIG_SDL2_GET_JOYSTICK_HAT.store(0, Ordering::Release);
        clear_all_swallowed_input_bitmaps();
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn v313_block_all_down_up_pairing_alt_tab_ncdestroy_and_streamline_iid() {
        let _guard = TEST_HOOK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let tmp = std::env::temp_dir().join(format!(
            "menyoo_proxy_v313_latch_test_{}",
            std::process::id()
        ));
        let _ = std::fs::create_dir_all(&tmp);
        assert!(menyoo_dx12::enable_proxy_mode(Some(tmp.clone())));
        let prev_block = menyoo_dx12::block_all_game_input_while_open();
        clear_all_swallowed_input_bitmaps();

        static MOCK_ORIG_CALLS: AtomicU32 = AtomicU32::new(0);
        static MOCK_LAST_MSG: AtomicU32 = AtomicU32::new(0);
        unsafe extern "system" fn mock_orig_wndproc(
            _hwnd: HWND,
            msg: u32,
            _wparam: WPARAM,
            _lparam: LPARAM,
        ) -> LRESULT {
            MOCK_ORIG_CALLS.fetch_add(1, Ordering::Relaxed);
            MOCK_LAST_MSG.store(msg, Ordering::Relaxed);
            777
        }

        let fake_hwnd = 0x1234_5678usize as HWND;
        if let Ok(mut map) = orig_wndprocs().lock() {
            map.insert(fake_hwnd as usize, mock_orig_wndproc as *const () as isize);
        }
        FAST_WNDPROC_FN.store(mock_orig_wndproc as *const () as usize, Ordering::Relaxed);
        FAST_WNDPROC_HWND.store(fake_hwnd as usize, Ordering::Release);

        const RB_LEFT: u32 = 0x800 | 0x100;
        if !menyoo_dx12::is_open() {
            assert!(menyoo_dx12::feed_gamepad_buttons(RB_LEFT, true));
            let _ = menyoo_dx12::feed_gamepad_buttons(0, true);
        }
        menyoo_dx12::set_block_all_game_input_while_open(true);
        assert!(menyoo_dx12::blocks_game_all_analog_and_mouse());

        // 1. Pre-open held `W` (0x57) & `LMB` (0x0201) were NOT swallowed on DOWN -> their `UP`
        //    messages MUST pass straight through to the game (`777`) so nothing gets stuck!
        MOCK_ORIG_CALLS.store(0, Ordering::Relaxed);
        assert_eq!(unsafe { proxy_wndproc(fake_hwnd, WM_KEYUP, 0x57, 0) }, 777);
        assert_eq!(unsafe { proxy_wndproc(fake_hwnd, 0x0202, 0, 0) }, 777); // WM_LBUTTONUP
        assert_eq!(MOCK_ORIG_CALLS.load(Ordering::Relaxed), 2);

        // Newly pressed `D` (0x44) & `RMB` (0x0204) while open -> BOTH DOWN and UP are swallowed (`0`)!
        assert_eq!(unsafe { proxy_wndproc(fake_hwnd, WM_KEYDOWN, 0x44, 0) }, 0);
        assert_eq!(unsafe { proxy_wndproc(fake_hwnd, WM_KEYUP, 0x44, 0) }, 0);
        assert_eq!(unsafe { proxy_wndproc(fake_hwnd, 0x0204, 0, 0) }, 0); // WM_RBUTTONDOWN
        assert_eq!(unsafe { proxy_wndproc(fake_hwnd, 0x0205, 0, 0) }, 0); // WM_RBUTTONUP
        assert_eq!(MOCK_ORIG_CALLS.load(Ordering::Relaxed), 2);

        // 2. RawInput exact make/break & mouse button pairing:
        //    Pre-open held `W` `RI_KEY_BREAK` passes through intact; newly pressed `D` DOWN+BREAK both neutralized!
        let mut kp_w_up = RawInputKeyboardPacket {
            header: RawInputHeader {
                dw_type: RIM_TYPEKEYBOARD,
                dw_size: std::mem::size_of::<RawInputKeyboardPacket>() as u32,
                h_device: std::ptr::null_mut(),
                w_param: 0,
            },
            keyboard: RawKeyboard {
                make_code: 0x11,
                flags: 0x0001, // RI_KEY_BREAK
                reserved: 0,
                vkey: 0x57,
                message: WM_KEYUP,
                extra_information: 0,
            },
        };
        unsafe {
            filter_raw_input_packet(
                (&mut kp_w_up as *mut RawInputKeyboardPacket).cast(),
                std::mem::size_of::<RawInputKeyboardPacket>(),
            );
        }
        assert_eq!(kp_w_up.keyboard.vkey, 0x57, "pre-open RawInput RI_KEY_BREAK(W) must pass through");

        // RawInput mouse: pre-open `RI_MOUSE_LEFT_BUTTON_UP (0x0002)` passes through while motion is zeroed;
        // newly pressed `RI_MOUSE_RIGHT_BUTTON_DOWN (0x0004)` + `UP (0x0008)` are both stripped!
        let mut mp = RawInputMousePacket {
            header: RawInputHeader {
                dw_type: RIM_TYPEMOUSE,
                dw_size: std::mem::size_of::<RawInputMousePacket>() as u32,
                h_device: std::ptr::null_mut(),
                w_param: 0,
            },
            mouse: RawMouse {
                us_flags: 0,
                _pad: 0,
                ul_buttons: 0x0002 | 0x0004, // pre-open LMB UP + new RMB DOWN
                ul_raw_buttons: 0x0002,
                l_last_x: 30,
                l_last_y: -15,
                ul_extra_information: 1,
            },
        };
        unsafe {
            filter_raw_input_packet(
                (&mut mp as *mut RawInputMousePacket).cast(),
                std::mem::size_of::<RawInputMousePacket>(),
            );
        }
        assert_eq!(mp.mouse.ul_buttons, 0x0002, "pre-open LMB UP must pass, new RMB DOWN stripped");
        assert_eq!((mp.mouse.l_last_x, mp.mouse.l_last_y), (0, 0));
        mp.mouse.ul_buttons = 0x0008; // Matching RMB UP -> stripped!
        unsafe {
            filter_raw_input_packet(
                (&mut mp as *mut RawInputMousePacket).cast(),
                std::mem::size_of::<RawInputMousePacket>(),
            );
        }
        assert_eq!(mp.mouse.ul_buttons, 0, "matching RMB UP must be stripped");

        // 3. SDL mouse & joystick button `DOWN`/`UP` pairing:
        let mut ev_m = [0u8; SDL3_EVENT_STRIDE];
        ev_m[0..4].copy_from_slice(&SDL_EVENT_MOUSE_BUTTON_UP.to_le_bytes());
        ev_m[24] = 1; // Pre-open LMB UP -> MUST deliver!
        assert!(!unsafe { should_swallow_sdl_event(ev_m.as_ptr().cast(), false, true) });
        ev_m[0..4].copy_from_slice(&SDL_EVENT_MOUSE_BUTTON_DOWN.to_le_bytes());
        ev_m[24] = 3; // New RMB DOWN -> SWALLOW!
        assert!(unsafe { should_swallow_sdl_event(ev_m.as_ptr().cast(), false, true) });
        ev_m[0..4].copy_from_slice(&SDL_EVENT_MOUSE_BUTTON_UP.to_le_bytes());
        ev_m[24] = 3; // Matching RMB UP -> SWALLOW!
        assert!(unsafe { should_swallow_sdl_event(ev_m.as_ptr().cast(), false, true) });

        // 4. `Alt+Tab` (`WM_KILLFOCUS = 0x0008`): clears swallowed bitmaps AND forwards to orig WndProc!
        assert_eq!(unsafe { proxy_wndproc(fake_hwnd, WM_KEYDOWN, 0x41, 0) }, 0);
        assert_eq!(unsafe { proxy_wndproc(fake_hwnd, 0x0008, 0, 0) }, 777);
        assert_eq!(MOCK_LAST_MSG.load(Ordering::Relaxed), 0x0008);
        assert_eq!(
            unsafe { proxy_wndproc(fake_hwnd, WM_KEYUP, 0x41, 0) },
            777,
            "WM_KILLFOCUS must clear swallowed VKs so subsequent WM_KEYUP passes cleanly"
        );

        // 5. `WM_NCDESTROY (0x0082)` removes `fake_hwnd` from `ORIG_WNDPROCS` & clears fast cache!
        assert_eq!(unsafe { proxy_wndproc(fake_hwnd, 0x0082, 0, 0) }, 777);
        assert_eq!(FAST_WNDPROC_HWND.load(Ordering::Acquire), 0);
        assert!(!orig_wndprocs().lock().unwrap().contains_key(&(fake_hwnd as usize)));

        // 6. Verify NVIDIA Streamline `IID_STREAMLINE_BASE` bytes (`{ADEC44E2-61F0-45C3-AD9F-1B37379284FF}`).
        assert_eq!(IID_STREAMLINE_BASE.data1, 0xadec_44e2);
        assert_eq!(IID_STREAMLINE_BASE.data2, 0x61f0);
        assert_eq!(IID_STREAMLINE_BASE.data3, 0x45c3);
        assert_eq!(IID_STREAMLINE_BASE.data4, [0xad, 0x9f, 0x1b, 0x37, 0x37, 0x92, 0x84, 0xff]);

        // Cleanup
        menyoo_dx12::set_block_all_game_input_while_open(prev_block);
        let _ = menyoo_dx12::feed_gamepad_buttons(RB_LEFT, true);
        let _ = menyoo_dx12::feed_gamepad_buttons(0, true);
        clear_all_swallowed_input_bitmaps();
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn v314_sdl_hotplug_slot_recycling_joystick_removed_and_wheel_closed_gate() {
        let _guard = TEST_HOOK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let tmp = std::env::temp_dir().join(format!(
            "menyoo_proxy_v314_hotplug_test_{}",
            std::process::id()
        ));
        let _ = std::fs::create_dir_all(&tmp);
        assert!(menyoo_dx12::enable_proxy_mode(Some(tmp.clone())));
        clear_all_swallowed_input_bitmaps();
        for h in &SDL_PAD_HANDLES {
            h.store(0, Ordering::Relaxed);
        }

        // 1. Fill all 4 SDL gamepad handle slots with pressed buttons at t=100, then simulate BT
        //    sleep/reconnect with a 5th fresh `SDL_Gamepad*` pointer at t=1500 (> 1000 ms stale):
        //    stale handles MUST evict cleanly & their old pressed bits MUST NOT leak into slot 5!
        for i in 0..4usize {
            let h = (0x5000 + i * 0x100) as *mut c_void;
            assert!(update_sdl_pad_handle_button_at(h, 11, true, 100));
        }
        let h5 = 0x9000usize as *mut c_void;
        assert!(
            !update_sdl_pad_handle_button_at(h5, 11, false, 1500),
            "stale disconnected SDL handles must be evicted and never leak held DPAD_UP into new handle"
        );
        assert!(update_sdl_pad_handle_button_at(h5, 11, true, 1500));
        assert!(!update_sdl_pad_handle_button_at(h5, 11, false, 1505));

        // 2. `SDL_EVENT_JOYSTICK_REMOVED (0x606)` clears swallowed joystick hat/buttons on unplug!
        SDL_SWALLOWED_JOY_HAT.store(true, Ordering::Relaxed);
        SDL_SWALLOWED_JOY_BTNS.store(0xFFFF, Ordering::Relaxed);
        let mut ev_rem = [0u8; SDL3_EVENT_STRIDE];
        ev_rem[0..4].copy_from_slice(&SDL_EVENT_JOYSTICK_REMOVED.to_le_bytes());
        assert!(!unsafe { should_swallow_sdl_event(ev_rem.as_ptr().cast(), false, true) });
        assert!(!SDL_SWALLOWED_JOY_HAT.load(Ordering::Relaxed));
        assert_eq!(SDL_SWALLOWED_JOY_BTNS.load(Ordering::Relaxed), 0);

        // 3. Closed menu `WM_MOUSEWHEEL` forwards straight to game (does NOT swallow!).
        const RB_LEFT: u32 = 0x800 | 0x100;
        if menyoo_dx12::is_open() {
            let _ = menyoo_dx12::feed_gamepad_buttons(RB_LEFT, true);
            let _ = menyoo_dx12::feed_gamepad_buttons(0, true);
        }
        assert!(!menyoo_dx12::is_open());
        static WHEEL_FWD: AtomicU32 = AtomicU32::new(0);
        unsafe extern "system" fn mock_wheel_proc(
            _hwnd: HWND,
            msg: u32,
            _wp: WPARAM,
            _lp: LPARAM,
        ) -> LRESULT {
            if msg == WM_MOUSEWHEEL {
                WHEEL_FWD.fetch_add(1, Ordering::Relaxed);
            }
            42
        }
        let fake_hwnd = 0x2222_3333usize as HWND;
        if let Ok(mut map) = orig_wndprocs().lock() {
            map.insert(fake_hwnd as usize, mock_wheel_proc as *const () as isize);
        }
        FAST_WNDPROC_FN.store(mock_wheel_proc as *const () as usize, Ordering::Relaxed);
        FAST_WNDPROC_HWND.store(fake_hwnd as usize, Ordering::Release);
        WHEEL_FWD.store(0, Ordering::Relaxed);
        assert_eq!(unsafe { proxy_wndproc(fake_hwnd, WM_MOUSEWHEEL, 120 << 16, 0) }, 42);
        assert_eq!(WHEEL_FWD.load(Ordering::Relaxed), 1);

        // Cleanup
        let _ = remove_wndproc_entry(fake_hwnd as usize);
        clear_all_swallowed_input_bitmaps();
        for h in &SDL_PAD_HANDLES {
            h.store(0, Ordering::Relaxed);
        }
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn v314_direct_hid_readfile_and_overlapped_dualsense_ds4_phone_isolation() {
        let _guard = TEST_HOOK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let tmp = std::env::temp_dir().join(format!(
            "menyoo_proxy_v314_direct_hid_test_{}",
            std::process::id()
        ));
        let _ = std::fs::create_dir_all(&tmp);
        assert!(menyoo_dx12::enable_proxy_mode(Some(tmp.clone())));
        let prev_block = menyoo_dx12::block_all_game_input_while_open();
        clear_all_swallowed_input_bitmaps();
        reset_direct_hid_tracking_tables();

        // 0. Verify standard IEEE 802.3 CRC-32 check vector (`"123456789"` -> `0xCBF43926`).
        assert_eq!(!crc32_ieee_step(0xFFFF_FFFF, b"123456789"), 0xCBF4_3926);

        // 1. `CreateFileW` path classification (USB + Bluetooth Sony HID vs disk/non-Sony HID)
        //    + `HidD_GetAttributes` handle tracking (idempotent) + `CloseHandle` eviction!
        let to_wide = |s: &str| -> Vec<u16> { s.encode_utf16().chain(std::iter::once(0)).collect() };
        let usb_ds_path = to_wide(
            r"\\?\HID#VID_054C&PID_0CE6&MI_03#8&1a2b3c4d&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}",
        );
        let bt_ds_path = to_wide(
            r"\\?\hid#{00001124-0000-1000-8000-00805f9b34fb}_vid&0002054c_pid&0ce6#a&1234#{4d1e55b2-f16f-11cf-88cb-001111000030}",
        );
        let ds4_path = to_wide(r"\\?\hid#vid_054c&pid_09cc#7&deadbeef#{4d1e55b2-f16f-11cf-88cb-001111000030}");
        let xbox_hid_path = to_wide(r"\\?\hid#vid_045e&pid_02ea#7&1234#{4d1e55b2-f16f-11cf-88cb-001111000030}");
        let disk_path = to_wide(r"D:\saves\profile.dat");

        assert_eq!(unsafe { classify_sony_hid_path_w(usb_ds_path.as_ptr()) }, SonyHidKind::DualSense);
        assert_eq!(unsafe { classify_sony_hid_path_w(bt_ds_path.as_ptr()) }, SonyHidKind::DualSense);
        assert_eq!(unsafe { classify_sony_hid_path_w(ds4_path.as_ptr()) }, SonyHidKind::DualShock4);
        assert_eq!(unsafe { classify_sony_hid_path_w(xbox_hid_path.as_ptr()) }, SonyHidKind::None);
        assert_eq!(unsafe { classify_sony_hid_path_w(disk_path.as_ptr()) }, SonyHidKind::None);

        const H_DS_USB: usize = 0x4100;
        const H_DS_BT: usize = 0x4200;
        const H_DS4_ATTR: usize = 0x4300;
        const H_DISK: usize = 0x4400;

        static NEXT_HANDLE: AtomicUsize = AtomicUsize::new(0);
        unsafe extern "system" fn mock_create_file_w(
            _name: *const u16,
            _acc: u32,
            _share: u32,
            _sec: *const c_void,
            _disp: u32,
            _flags: u32,
            _tmpl: *mut c_void,
        ) -> *mut c_void {
            NEXT_HANDLE.load(Ordering::Acquire) as *mut c_void
        }
        unsafe extern "system" fn mock_hidd_get_attrs(
            h: *mut c_void,
            attrs: *mut HidDAttributes,
        ) -> u8 {
            if !attrs.is_null() {
                unsafe {
                    (*attrs).size = std::mem::size_of::<HidDAttributes>() as u32;
                    (*attrs).vendor_id = 0x054C;
                    (*attrs).product_id = if (h as usize) == H_DS4_ATTR { 0x09CC } else { 0x0CE6 };
                    (*attrs).version_number = 0x0100;
                }
            }
            1
        }
        unsafe extern "system" fn mock_close_handle(_h: *mut c_void) -> i32 {
            1
        }

        ORIG_CREATE_FILE_W.store(mock_create_file_w as *const () as usize, Ordering::Release);
        ORIG_HIDD_GET_ATTRIBUTES.store(mock_hidd_get_attrs as *const () as usize, Ordering::Release);
        ORIG_CLOSE_HANDLE.store(mock_close_handle as *const () as usize, Ordering::Release);

        NEXT_HANDLE.store(H_DS_USB, Ordering::Release);
        let h_usb = unsafe { hook_create_file_w(usb_ds_path.as_ptr(), 0, 0, std::ptr::null(), 3, 0, std::ptr::null_mut()) };
        assert_eq!(h_usb as usize, H_DS_USB);
        assert_eq!(lookup_sony_hid_handle(H_DS_USB), SonyHidKind::DualSense);
        assert_eq!(SONY_HID_HANDLE_COUNT.load(Ordering::Acquire), 1);

        // Calling `HidD_GetAttributes` on the SAME already-tracked handle must be idempotent (count stays 1)!
        let mut attrs = HidDAttributes { size: 12, vendor_id: 0, product_id: 0, version_number: 0 };
        assert_eq!(unsafe { hook_hidd_get_attributes(h_usb, &mut attrs) }, 1);
        assert_eq!(SONY_HID_HANDLE_COUNT.load(Ordering::Acquire), 1);

        // Register a Bluetooth DualSense via `CreateFileW` + a DS4 purely via `HidD_GetAttributes` + a non-Sony disk file!
        NEXT_HANDLE.store(H_DS_BT, Ordering::Release);
        let h_bt = unsafe { hook_create_file_w(bt_ds_path.as_ptr(), 0, 0, std::ptr::null(), 3, 0, std::ptr::null_mut()) };
        assert_eq!(lookup_sony_hid_handle(h_bt as usize), SonyHidKind::DualSense);

        assert_eq!(unsafe { hook_hidd_get_attributes(H_DS4_ATTR as *mut c_void, &mut attrs) }, 1);
        assert_eq!(lookup_sony_hid_handle(H_DS4_ATTR), SonyHidKind::DualShock4);

        NEXT_HANDLE.store(H_DISK, Ordering::Release);
        let h_disk = unsafe { hook_create_file_w(disk_path.as_ptr(), 0, 0, std::ptr::null(), 3, 0, std::ptr::null_mut()) };
        assert_eq!(lookup_sony_hid_handle(h_disk as usize), SonyHidKind::None);
        assert_eq!(SONY_HID_HANDLE_COUNT.load(Ordering::Acquire), 3);

        // Open Menyoo for navigation suppression tests.
        const RB_LEFT: u32 = 0x800 | 0x100;
        if !menyoo_dx12::is_open() {
            assert!(menyoo_dx12::feed_gamepad_buttons(RB_LEFT, true));
            let _ = menyoo_dx12::feed_gamepad_buttons(0, true);
        }
        assert!(menyoo_dx12::is_open());

        // 2. Wired USB DualSense `0x01` (64B) sync `ReadFile` with D-Pad Up (`b0 = 0x00`) + Cross + Square:
        //    - `Block ALL = OFF`: D-Pad Up neutralized (`0x08`), Cross cleared, Square kept (`0x18`), sticks kept!
        //    - `Block ALL = ON`: ALL sticks centered (`128`), triggers `0`, `b0 = 0x08`, `b1 = 0`, `b2 = 0`!
        unsafe extern "system" fn mock_read_file_sync(
            _h: *mut c_void,
            buf: *mut c_void,
            n: u32,
            bytes_read: *mut u32,
            _ov: *mut WinOverlapped,
        ) -> i32 {
            let s = unsafe { std::slice::from_raw_parts_mut(buf as *mut u8, n as usize) };
            s.fill(0);
            s[0] = 0x01;
            s[1] = 240; // LX deflected
            s[2] = 20;  // LY deflected
            s[3] = 250; // RX deflected
            s[4] = 10;  // RY deflected
            s[5] = 200; // L2
            s[6] = 180; // R2
            s[7] = 0x33; // USB sequence counter
            s[8] = 0x10 | 0x20 | 0x00; // Square + Cross + D-Pad Up (0x00)
            s[9] = 0x02; // R1
            s[10] = 0x02; // Touchpad click
            s[12] = 0x42; // Non-zero USB sensor timestamp byte
            s[53] = 0x18; // USB charging/battery byte
            if !bytes_read.is_null() {
                unsafe { *bytes_read = n };
            }
            1
        }
        ORIG_READ_FILE.store(mock_read_file_sync as *const () as usize, Ordering::Release);

        // 2a. `Block ALL = OFF`: D-Pad Up -> `0x08` neutral (phone NEVER opens!), Square preserved, sticks preserved!
        menyoo_dx12::set_block_all_game_input_while_open(false);
        let mut usb_buf = [0u8; 64];
        let mut got = 0u32;
        assert_eq!(
            unsafe { hook_read_file(h_usb, usb_buf.as_mut_ptr().cast(), 64, &mut got, std::ptr::null_mut()) },
            1
        );
        assert_eq!(got, 64);
        assert_eq!(usb_buf[8], 0x18, "USB DualSense D-Pad Up must neutralize to 0x08 & clear Cross while keeping Square");
        assert_eq!(usb_buf[9], 0x02, "R1 preserved when Block ALL is OFF");
        assert_eq!(usb_buf[1], 240, "sticks preserved when Block ALL is OFF");

        // 2b. `Block ALL = ON`: full neutralization of sticks, triggers, hat, b1, b2!
        menyoo_dx12::set_block_all_game_input_while_open(true);
        assert_eq!(
            unsafe { hook_read_file(h_usb, usb_buf.as_mut_ptr().cast(), 64, &mut got, std::ptr::null_mut()) },
            1
        );
        assert_eq!([usb_buf[1], usb_buf[2], usb_buf[3], usb_buf[4]], [128, 128, 128, 128]);
        assert_eq!([usb_buf[5], usb_buf[6]], [0, 0]);
        assert_eq!([usb_buf[8], usb_buf[9], usb_buf[10]], [0x08, 0, 0]);

        // 2c. Non-Sony disk file `ReadFile` MUST bypass completely untouched even with `Block ALL = ON`!
        let mut disk_buf = [0u8; 64];
        assert_eq!(
            unsafe { hook_read_file(h_disk, disk_buf.as_mut_ptr().cast(), 64, &mut got, std::ptr::null_mut()) },
            1
        );
        assert_eq!(disk_buf[8], 0x30, "non-Sony disk ReadFile must NEVER be altered");
        assert_eq!(disk_buf[1], 240, "non-Sony disk ReadFile bytes must stay intact");

        // 3. Async `OVERLAPPED` DualSense USB `ReadFile` (`ERROR_IO_PENDING`) -> `GetOverlappedResult`:
        //    Verifies `GetLastError() == 997` preservation AND masking when `GetOverlappedResult` completes!
        static ASYNC_TARGET_BUF: AtomicUsize = AtomicUsize::new(0);
        unsafe extern "system" fn mock_read_file_async(
            _h: *mut c_void,
            buf: *mut c_void,
            _n: u32,
            _bytes_read: *mut u32,
            _ov: *mut WinOverlapped,
        ) -> i32 {
            ASYNC_TARGET_BUF.store(buf as usize, Ordering::Release);
            unsafe { SetLastError(ERROR_IO_PENDING) };
            0
        }
        unsafe extern "system" fn mock_get_overlapped_result(
            _h: *mut c_void,
            _ov: *mut WinOverlapped,
            transferred: *mut u32,
            _wait: i32,
        ) -> i32 {
            let ptr = ASYNC_TARGET_BUF.load(Ordering::Acquire) as *mut u8;
            if !ptr.is_null() {
                let s = unsafe { std::slice::from_raw_parts_mut(ptr, 64) };
                s.fill(0);
                s[0] = 0x01;
                s[1] = 255;
                s[2] = 0;
                s[5] = 255;
                s[8] = 0x00; // Pure D-Pad Up!
                s[9] = 0x01; // L1
                s[12] = 0x99; // USB sensor timestamp
            }
            if !transferred.is_null() {
                unsafe { *transferred = 64 };
            }
            1
        }
        ORIG_READ_FILE.store(mock_read_file_async as *const () as usize, Ordering::Release);
        ORIG_GET_OVERLAPPED_RESULT.store(
            mock_get_overlapped_result as *const () as usize,
            Ordering::Release,
        );

        let mut ov = WinOverlapped {
            internal: 0,
            internal_high: 0,
            offset_or_ptr: 0,
            h_event: std::ptr::null_mut(),
        };
        let mut async_buf = [0u8; 64];
        assert_eq!(
            unsafe { hook_read_file(h_usb, async_buf.as_mut_ptr().cast(), 64, std::ptr::null_mut(), &mut ov) },
            0
        );
        assert_eq!(
            unsafe { GetLastError() },
            ERROR_IO_PENDING,
            "ReadFile hook MUST preserve ERROR_IO_PENDING (997)"
        );
        assert_eq!(PENDING_HID_OVERLAPPED_COUNT.load(Ordering::Acquire), 1);

        let mut xfer = 0u32;
        assert_eq!(
            unsafe { hook_get_overlapped_result(h_usb, &mut ov, &mut xfer, 1) },
            1
        );
        assert_eq!(xfer, 64);
        assert_eq!(PENDING_HID_OVERLAPPED_COUNT.load(Ordering::Acquire), 0);
        assert_eq!(async_buf[8], 0x08, "async OVERLAPPED USB DualSense D-Pad Up must neutralize to 0x08!");
        assert_eq!([async_buf[1], async_buf[2], async_buf[5], async_buf[9]], [128, 128, 0, 0]);

        // 4. Bluetooth DualSense `0x31` (78B) via `GetOverlappedResultEx` + exact IEEE CRC-32 recomputation!
        unsafe extern "system" fn mock_get_overlapped_result_ex_bt31(
            _h: *mut c_void,
            _ov: *mut WinOverlapped,
            transferred: *mut u32,
            _ms: u32,
            _alertable: i32,
        ) -> i32 {
            let ptr = ASYNC_TARGET_BUF.load(Ordering::Acquire) as *mut u8;
            if !ptr.is_null() {
                let s = unsafe { std::slice::from_raw_parts_mut(ptr, 78) };
                s.fill(0);
                s[0] = 0x31;
                s[1] = 0x02; // HID data flag
                s[2] = 255;  // LX
                s[3] = 10;   // LY
                s[4] = 200;  // RX
                s[5] = 40;   // RY
                s[6] = 250;  // L2
                s[7] = 190;  // R2
                s[9] = 0x20 | 0x00; // Cross + D-Pad Up
                s[10] = 0x03; // L1 + R1
                s[11] = 0x07; // PS + Touchpad + Mute
                let orig_crc = sony_bt_hid_crc32(&s[..74]);
                s[74..78].copy_from_slice(&orig_crc.to_le_bytes());
            }
            if !transferred.is_null() {
                unsafe { *transferred = 78 };
            }
            1
        }
        ORIG_GET_OVERLAPPED_RESULT_EX.store(
            mock_get_overlapped_result_ex_bt31 as *const () as usize,
            Ordering::Release,
        );

        let mut bt_buf = [0u8; 78];
        assert_eq!(
            unsafe { hook_read_file(h_bt, bt_buf.as_mut_ptr().cast(), 78, std::ptr::null_mut(), &mut ov) },
            0
        );
        assert_eq!(unsafe { GetLastError() }, ERROR_IO_PENDING);
        assert_eq!(
            unsafe { hook_get_overlapped_result_ex(h_bt, &mut ov, &mut xfer, 10, 0) },
            1
        );
        assert_eq!(xfer, 78);
        assert_eq!([bt_buf[2], bt_buf[3], bt_buf[4], bt_buf[5]], [128, 128, 128, 128]);
        assert_eq!([bt_buf[6], bt_buf[7]], [0, 0]);
        assert_eq!([bt_buf[9], bt_buf[10], bt_buf[11]], [0x08, 0, 0]);
        let expected_bt31_crc = sony_bt_hid_crc32(&bt_buf[..74]);
        let actual_bt31_crc = u32::from_le_bytes([bt_buf[74], bt_buf[75], bt_buf[76], bt_buf[77]]);
        assert_eq!(
            actual_bt31_crc, expected_bt31_crc,
            "mutated BT DualSense 0x31 report MUST carry valid IEEE CRC-32 over [0xA1] + report[0..74]"
        );

        // 5. Bluetooth DS4 `0x11` (78B): clears buttons & sticks, preserves 6-bit sequence counter in `b2[2..7]`, updates CRC-32!
        let mut ds4_bt = [0u8; 78];
        ds4_bt[0] = 0x11;
        ds4_bt[3] = 255; // LX
        ds4_bt[4] = 0;   // LY
        ds4_bt[7] = 0x20 | 0x00; // Cross + D-Pad Up
        ds4_bt[8] = 0x02; // R1
        ds4_bt[9] = 0xA4 | 0x03; // 6-bit seq counter `0xA4` + PS(0x01) + Touchpad(0x02)
        ds4_bt[10] = 255; // L2
        ds4_bt[11] = 255; // R2
        filter_sony_hid_report_in_place(SonyHidKind::DualShock4, &mut ds4_bt);
        assert_eq!([ds4_bt[3], ds4_bt[4], ds4_bt[5], ds4_bt[6]], [128, 128, 128, 128]);
        assert_eq!([ds4_bt[7], ds4_bt[8], ds4_bt[9]], [0x08, 0, 0xA4]);
        assert_eq!([ds4_bt[10], ds4_bt[11]], [0, 0]);
        assert_eq!(
            u32::from_le_bytes([ds4_bt[74], ds4_bt[75], ds4_bt[76], ds4_bt[77]]),
            sony_bt_hid_crc32(&ds4_bt[..74]),
            "mutated BT DS4 0x11 report MUST carry valid IEEE CRC-32"
        );

        // 6. `CloseHandle` cleanly evicts Sony handles AND purges any pending `OVERLAPPED` entries!
        assert_eq!(
            unsafe { hook_read_file(h_usb, async_buf.as_mut_ptr().cast(), 64, std::ptr::null_mut(), &mut ov) },
            0
        );
        assert_eq!(PENDING_HID_OVERLAPPED_COUNT.load(Ordering::Acquire), 1);
        assert_eq!(unsafe { hook_close_handle(h_usb) }, 1);
        assert_eq!(lookup_sony_hid_handle(H_DS_USB), SonyHidKind::None);
        assert_eq!(PENDING_HID_OVERLAPPED_COUNT.load(Ordering::Acquire), 0);
        assert_eq!(unsafe { hook_close_handle(h_bt) }, 1);
        assert_eq!(unsafe { hook_close_handle(H_DS4_ATTR as *mut c_void) }, 1);
        assert_eq!(SONY_HID_HANDLE_COUNT.load(Ordering::Acquire), 0);

        // Cleanup
        menyoo_dx12::set_block_all_game_input_while_open(prev_block);
        let _ = menyoo_dx12::feed_gamepad_buttons(RB_LEFT, true);
        let _ = menyoo_dx12::feed_gamepad_buttons(0, true);
        ORIG_CREATE_FILE_W.store(0, Ordering::Release);
        ORIG_HIDD_GET_ATTRIBUTES.store(0, Ordering::Release);
        ORIG_READ_FILE.store(0, Ordering::Release);
        ORIG_GET_OVERLAPPED_RESULT.store(0, Ordering::Release);
        ORIG_GET_OVERLAPPED_RESULT_EX.store(0, Ordering::Release);
        ORIG_CLOSE_HANDLE.store(0, Ordering::Release);
        reset_direct_hid_tracking_tables();
        clear_all_swallowed_input_bitmaps();
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn v316_telekinesis_closed_menu_mouse_wheel_capture_and_rawinput_aim_isolation() {
        let _guard = TEST_HOOK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let tmp = std::env::temp_dir().join(format!(
            "menyoo_proxy_v316_tk_wheel_test_{}",
            std::process::id()
        ));
        let _ = std::fs::create_dir_all(&tmp);
        assert!(menyoo_dx12::enable_proxy_mode(Some(tmp.clone())));
        const RB_LEFT: u32 = 0x800 | 0x100;
        if menyoo_dx12::is_open() {
            let _ = menyoo_dx12::feed_gamepad_buttons(RB_LEFT, true);
            let _ = menyoo_dx12::feed_gamepad_buttons(0, true);
        }
        assert!(!menyoo_dx12::is_open());
        menyoo_dx12::set_telekinesis_wheel_capture(false);

        static TK_WHEEL_FWD: AtomicU32 = AtomicU32::new(0);
        unsafe extern "system" fn mock_tk_wndproc(
            _hwnd: HWND,
            msg: u32,
            _wp: WPARAM,
            _lp: LPARAM,
        ) -> LRESULT {
            if msg == WM_MOUSEWHEEL {
                TK_WHEEL_FWD.fetch_add(1, Ordering::Relaxed);
            }
            99
        }
        let fake_hwnd = 0x3333_4444usize as HWND;
        if let Ok(mut map) = orig_wndprocs().lock() {
            map.insert(fake_hwnd as usize, mock_tk_wndproc as *const () as isize);
        }
        FAST_WNDPROC_FN.store(mock_tk_wndproc as *const () as usize, Ordering::Relaxed);
        FAST_WNDPROC_HWND.store(fake_hwnd as usize, Ordering::Release);
        TK_WHEEL_FWD.store(0, Ordering::Relaxed);

        // 1. Capture OFF: closed-menu `WM_MOUSEWHEEL` + RawInput `RI_MOUSE_WHEEL` pass straight through!
        assert_eq!(unsafe { proxy_wndproc(fake_hwnd, WM_MOUSEWHEEL, (120u16 as usize) << 16, 0) }, 99);
        assert_eq!(TK_WHEEL_FWD.load(Ordering::Relaxed), 1);
        assert_eq!(menyoo_dx12::take_telekinesis_wheel_delta(), 0);

        let mut mp = RawInputMousePacket {
            header: RawInputHeader {
                dw_type: RIM_TYPEMOUSE,
                dw_size: std::mem::size_of::<RawInputMousePacket>() as u32,
                h_device: std::ptr::null_mut(),
                w_param: 0,
            },
            mouse: RawMouse {
                us_flags: 0,
                _pad: 0,
                ul_buttons: ((120u32) << 16) | 0x0400 | 0x0001, // RI_MOUSE_WHEEL + LMB down
                ul_raw_buttons: 0,
                l_last_x: 18,
                l_last_y: -9,
                ul_extra_information: 0,
            },
        };
        unsafe {
            filter_raw_input_packet(
                (&mut mp as *mut RawInputMousePacket).cast(),
                std::mem::size_of::<RawInputMousePacket>(),
            );
        }
        assert_eq!(mp.mouse.ul_buttons & 0x0400, 0x0400, "RawInput wheel untouched when Telekinesis capture OFF");

        // 2. Capture ON (levitating entity while menu closed):
        //    - `WM_MOUSEWHEEL` swallowed (`0`) & accumulated into `take_telekinesis_wheel_delta()`!
        //    - `RawInput` strips ONLY `RI_MOUSE_WHEEL` while keeping aim (`l_last_x/y`) & LMB click 100% live!
        //    - `SDL_EVENT_MOUSE_WHEEL` swallowed cleanly!
        menyoo_dx12::set_telekinesis_wheel_capture(true);
        assert_eq!(unsafe { proxy_wndproc(fake_hwnd, WM_MOUSEWHEEL, (120u16 as usize) << 16, 0) }, 0);
        let neg_wp = ((-120i16 as u16) as usize) << 16;
        assert_eq!(unsafe { proxy_wndproc(fake_hwnd, WM_MOUSEWHEEL, neg_wp, 0) }, 0);
        assert_eq!(unsafe { proxy_wndproc(fake_hwnd, WM_MOUSEWHEEL, (240u16 as usize) << 16, 0) }, 0);
        assert_eq!(TK_WHEEL_FWD.load(Ordering::Relaxed), 1, "Telekinesis wheel must not leak to game WndProc");
        assert_eq!(menyoo_dx12::take_telekinesis_wheel_delta(), 240);

        unsafe {
            filter_raw_input_packet(
                (&mut mp as *mut RawInputMousePacket).cast(),
                std::mem::size_of::<RawInputMousePacket>(),
            );
        }
        assert_eq!(mp.mouse.ul_buttons, 0x0001, "RI_MOUSE_WHEEL stripped while LMB throw click stays intact");
        assert_eq!((mp.mouse.l_last_x, mp.mouse.l_last_y), (18, -9), "mouse aiming stays 100% live");

        let mut ev_w = [0u8; SDL3_EVENT_STRIDE];
        ev_w[0..4].copy_from_slice(&SDL_EVENT_MOUSE_WHEEL.to_le_bytes());
        assert!(unsafe { should_swallow_sdl_event(ev_w.as_ptr().cast(), false, true) });

        // 3. Capture OFF again: normal game scroll resumes immediately!
        menyoo_dx12::set_telekinesis_wheel_capture(false);
        assert_eq!(unsafe { proxy_wndproc(fake_hwnd, WM_MOUSEWHEEL, (120u16 as usize) << 16, 0) }, 99);
        assert_eq!(TK_WHEEL_FWD.load(Ordering::Relaxed), 2);
        assert!(!unsafe { should_swallow_sdl_event(ev_w.as_ptr().cast(), false, true) });

        // Cleanup
        let _ = remove_wndproc_entry(fake_hwnd as usize);
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn v317_direct_hid_overlapped_reused_sync_and_unplug_purge() {
        const ERROR_DEVICE_NOT_CONNECTED: u32 = 1167;
        let _guard = TEST_HOOK_LOCK.lock().unwrap_or_else(|e| e.into_inner());

        static MODE: AtomicU32 = AtomicU32::new(0);
        unsafe extern "system" fn fake_read_file(
            _h: *mut c_void,
            buf: *mut c_void,
            cap: u32,
            bytes_read: *mut u32,
            ov: *mut WinOverlapped,
        ) -> i32 {
            match MODE.load(Ordering::Relaxed) {
                0 => {
                    unsafe { SetLastError(ERROR_IO_PENDING) };
                    0
                }
                1 => {
                    // Synchronous completion reusing the same OVERLAPPED with DualSense USB report (D-Pad Up = 0)
                    let s = unsafe { std::slice::from_raw_parts_mut(buf as *mut u8, cap as usize) };
                    s.fill(0);
                    s[0] = 0x01;
                    s[1] = 128;
                    s[2] = 128;
                    s[3] = 128;
                    s[4] = 128;
                    s[8] = 0x00; // D-Pad Up
                    if !bytes_read.is_null() {
                        unsafe { *bytes_read = 64 };
                    }
                    if !ov.is_null() {
                        unsafe { (*ov).internal_high = 64 };
                    }
                    1
                }
                _ => {
                    unsafe { SetLastError(ERROR_DEVICE_NOT_CONNECTED) };
                    0
                }
            }
        }

        let prev_read = ORIG_READ_FILE.swap(fake_read_file as *const () as usize, Ordering::AcqRel);
        let h_usb = 0x4567_8900usize as *mut c_void;
        register_sony_hid_handle(h_usb as usize, SonyHidKind::DualSense);

        let mut buf = [0u8; 64];
        let mut ov = WinOverlapped {
            internal: 0,
            internal_high: 0,
            offset_or_ptr: 0,
            h_event: std::ptr::null_mut(),
        };

        // 1. Pending async read stashes OVERLAPPED entry.
        MODE.store(0, Ordering::Relaxed);
        assert_eq!(
            unsafe { hook_read_file(h_usb, buf.as_mut_ptr().cast(), 64, std::ptr::null_mut(), &mut ov) },
            0
        );
        assert_eq!(PENDING_HID_OVERLAPPED_COUNT.load(Ordering::Acquire), 1);

        // 2. Reused OVERLAPPED completing synchronously purges stale pending entry cleanly!
        MODE.store(1, Ordering::Relaxed);
        let mut got = 0u32;
        assert_eq!(
            unsafe { hook_read_file(h_usb, buf.as_mut_ptr().cast(), 64, &mut got, &mut ov) },
            1
        );
        assert_eq!(PENDING_HID_OVERLAPPED_COUNT.load(Ordering::Acquire), 0);

        // 3. Re-stash pending async read, then simulate USB unplug (`ERROR_DEVICE_NOT_CONNECTED`):
        //    stale entry must purge and `GetLastError()` must remain `ERROR_DEVICE_NOT_CONNECTED`!
        MODE.store(0, Ordering::Relaxed);
        assert_eq!(
            unsafe { hook_read_file(h_usb, buf.as_mut_ptr().cast(), 64, std::ptr::null_mut(), &mut ov) },
            0
        );
        assert_eq!(PENDING_HID_OVERLAPPED_COUNT.load(Ordering::Acquire), 1);

        MODE.store(2, Ordering::Relaxed);
        assert_eq!(
            unsafe { hook_read_file(h_usb, buf.as_mut_ptr().cast(), 64, std::ptr::null_mut(), &mut ov) },
            0
        );
        assert_eq!(unsafe { GetLastError() }, ERROR_DEVICE_NOT_CONNECTED);
        assert_eq!(PENDING_HID_OVERLAPPED_COUNT.load(Ordering::Acquire), 0);

        // Cleanup
        unregister_sony_hid_handle(h_usb as usize);
        ORIG_READ_FILE.store(prev_read, Ordering::Release);
    }

    #[test]
    fn format_crash_breadcrumb_line_classifies_target_proxy_and_ext_cleanly() {
        assert_eq!(std::mem::offset_of!(WinExceptionRecord, exception_code), 0x00);
        assert_eq!(std::mem::offset_of!(WinExceptionRecord, exception_address), 0x10);
        assert_eq!(std::mem::offset_of!(WinExceptionRecord, number_parameters), 0x18);
        assert_eq!(std::mem::offset_of!(WinExceptionRecord, exception_information), 0x20);

        let mut buf = [0u8; 256];
        let t_base = 0x7FF8_0000_0000usize;
        let p_base = 0x7FF9_1000_0000usize;

        // 1. Fault inside target PE image
        let n1 = format_crash_breadcrumb_line(
            &mut buf,
            EXCEPTION_ACCESS_VIOLATION,
            t_base + 0x0012_3456,
            0x0000_0000_0000_0028,
            t_base,
            0x0C00_0000,
            p_base,
            0x0045_0000,
            None,
        );
        assert_eq!(
            std::str::from_utf8(&buf[..n1]).unwrap(),
            "[Menyoo Crash] exc=0xC0000005 rip=0x7FF800123456 (target+0x123456) addr=0x28\n"
        );

        // 2. Fault inside proxy dxgi.dll image
        let n2 = format_crash_breadcrumb_line(
            &mut buf,
            EXCEPTION_ACCESS_VIOLATION,
            p_base + 0x4_ABCD,
            0xDEAD_BEEF,
            t_base,
            0x0C00_0000,
            p_base,
            0x0045_0000,
            None,
        );
        assert_eq!(
            std::str::from_utf8(&buf[..n2]).unwrap(),
            "[Menyoo Crash] exc=0xC0000005 rip=0x7FF91004ABCD (proxy+0x4ABCD) addr=0xDEADBEEF\n"
        );

        // 3. Fault inside external module with resolved basename
        let n3 = format_crash_breadcrumb_line(
            &mut buf,
            0xC000_001D,
            0x7FFA_2000_1234,
            0,
            t_base,
            0x0C00_0000,
            p_base,
            0x0045_0000,
            Some(("d3d12core.dll", 0x7FFA_2000_0000)),
        );
        assert_eq!(
            std::str::from_utf8(&buf[..n3]).unwrap(),
            "[Menyoo Crash] exc=0xC000001D rip=0x7FFA20001234 (ext:d3d12core.dll+0x1234) addr=0x0\n"
        );

        // 4. Fault outside known modules + tiny buffer truncation safety
        let n4 = format_crash_breadcrumb_line(
            &mut buf,
            EXCEPTION_ACCESS_VIOLATION,
            0x1234_5678,
            0x10,
            t_base,
            0x0C00_0000,
            p_base,
            0x0045_0000,
            None,
        );
        assert_eq!(
            std::str::from_utf8(&buf[..n4]).unwrap(),
            "[Menyoo Crash] exc=0xC0000005 rip=0x12345678 (ext) addr=0x10\n"
        );
        let mut tiny = [0u8; 16];
        let nt = format_crash_breadcrumb_line(&mut tiny, 0xC000_0005, 0x1, 0x2, 0, 0, 0, 0, None);
        assert_eq!(nt, 16);
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn MenyooControllerMenuOpen() -> u32 { u32::from(menyoo_dx12::is_open()) }
#[unsafe(no_mangle)]
pub extern "system" fn MenyooControllerToggleMenu() { menyoo_dx12::controller_toggle_menu(); }
#[unsafe(no_mangle)]
pub extern "system" fn MenyooControllerRepairVehicle() { menyoo_dx12::controller_repair_vehicle(); }
