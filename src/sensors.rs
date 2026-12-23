//! Hardware and performance sampling. Runs on its own thread, needs no admin rights.
//!
//! CPU temperature on desktop CPUs is only reachable through a kernel driver, so it is
//! read from a tool that already has one: MSI Afterburner, then HWiNFO, through the
//! shared memory both publish. GPU data comes straight from NVIDIA's NVML, with
//! Afterburner as the fallback for other vendors.

use std::collections::{HashMap, VecDeque};
use std::ffi::c_void;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::{s, w, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2};
use windows::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::Memory::{
    MapViewOfFile, OpenFileMappingW, UnmapViewOfFile, VirtualQuery, FILE_MAP_READ, MEMORY_BASIC_INFORMATION,
};
use windows::Win32::System::Performance::*;
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::SystemInformation::{GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX};

pub const HISTORY: usize = 90;

#[derive(Clone, Default, Debug)]
pub struct Disk {
    pub letter: char,
    pub label: String,
    pub used: u64,
    pub total: u64,
}

#[derive(Clone, Default, Debug)]
pub struct Proc {
    pub name: String,
    pub cpu: f32,
    pub mem: u64,
}

#[derive(Clone, Default, Debug)]
pub struct Snapshot {
    pub cpu_name: String,
    pub cpu: f32,
    pub cores: Vec<f32>,
    pub cpu_clock: f32,
    pub cpu_temp: Option<f32>,
    pub cpu_power: Option<f32>,
    pub cpu_source: &'static str,
    pub gpu_name: String,
    pub gpu: Option<f32>,
    pub gpu_temp: Option<f32>,
    pub gpu_power: Option<f32>,
    pub gpu_fan: Option<f32>,
    pub gpu_clock: Option<f32>,
    pub vram_used: u64,
    pub vram_total: u64,
    pub gpu_source: &'static str,
    pub ram_used: u64,
    pub ram_total: u64,
    pub down: f64,
    pub up: f64,
    pub disk_read: f64,
    pub disk_write: f64,
    pub disks: Vec<Disk>,
    pub procs: Vec<Proc>,
    pub uptime: u64,
    pub battery: Option<u8>,
    pub hist: Hist,
}

#[derive(Clone, Default, Debug)]
pub struct Hist {
    pub cpu: VecDeque<f32>,
    pub gpu: VecDeque<f32>,
    pub cpu_temp: VecDeque<f32>,
    pub gpu_temp: VecDeque<f32>,
    pub down: VecDeque<f32>,
    pub up: VecDeque<f32>,
}

impl Snapshot {
    pub fn ram_pct(&self) -> f32 {
        pct(self.ram_used, self.ram_total)
    }
    pub fn vram_pct(&self) -> f32 {
        pct(self.vram_used, self.vram_total)
    }
}

fn pct(a: u64, b: u64) -> f32 {
    if b == 0 {
        0.0
    } else {
        a as f32 / b as f32 * 100.0
    }
}

fn push(q: &mut VecDeque<f32>, v: f32) {
    if q.len() >= HISTORY {
        q.pop_front();
    }
    q.push_back(v);
}

pub struct Shared {
    pub latest: Mutex<Arc<Snapshot>>,
    pub interval_ms: AtomicU32,
}

/// Starts sampling. `notify` runs on the sampler thread after every sample.
pub fn start(interval_ms: u32, notify: impl Fn() + Send + 'static) -> Arc<Shared> {
    let shared = Arc::new(Shared { latest: Mutex::new(Arc::new(Snapshot::default())), interval_ms: AtomicU32::new(interval_ms) });
    let out = shared.clone();
    std::thread::Builder::new()
        .name("sensors".into())
        .spawn(move || {
            let mut s = Sampler::new();
            loop {
                let snap = Arc::new(s.sample());
                *out.latest.lock().unwrap() = snap;
                notify();
                std::thread::sleep(Duration::from_millis(out.interval_ms.load(Ordering::Relaxed) as u64));
            }
        })
        .expect("sensor thread");
    shared
}

// ---------------------------------------------------------------- ntdll

#[link(name = "ntdll")]
extern "system" {
    fn NtQuerySystemInformation(class: u32, buf: *mut c_void, len: u32, ret: *mut u32) -> i32;
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct CoreTimes {
    idle: i64,
    kernel: i64, // includes idle
    user: i64,
    dpc: i64,
    interrupt: i64,
    interrupts: u32,
}

#[repr(C)]
struct ProcInfo {
    next: u32,
    threads: u32,
    private_ws: i64,
    hard_faults: u32,
    threads_peak: u32,
    cycles: u64,
    created: i64,
    user: i64,
    kernel: i64,
    name_len: u16,
    name_max: u16,
    name: *const u16,
    priority: i32,
    pid: usize,
}

// ---------------------------------------------------------------- sampler

struct Sampler {
    snap: Snapshot,
    cores: Vec<CoreTimes>,
    procs: HashMap<usize, i64>,
    procs_at: Instant,
    net: Option<(u64, u64, Instant)>,
    pdh: Option<Pdh>,
    base_mhz: f32,
    nvml: Option<Nvml>,
    tick: u64,
    buf: Vec<u64>,
}

struct Pdh {
    query: PDH_HQUERY,
    perf: PDH_HCOUNTER,
    read: PDH_HCOUNTER,
    write: PDH_HCOUNTER,
}

impl Pdh {
    fn new() -> Option<Pdh> {
        unsafe {
            let mut query = PDH_HQUERY::default();
            if PdhOpenQueryW(PCWSTR::null(), 0, &mut query) != 0 {
                return None;
            }
            let add = |p: PCWSTR| {
                let mut c = PDH_HCOUNTER::default();
                PdhAddEnglishCounterW(query, p, 0, &mut c);
                c
            };
            let me = Pdh {
                query,
                perf: add(w!(r"\Processor Information(_Total)\% Processor Performance")),
                read: add(w!(r"\PhysicalDisk(_Total)\Disk Read Bytes/sec")),
                write: add(w!(r"\PhysicalDisk(_Total)\Disk Write Bytes/sec")),
            };
            PdhCollectQueryData(query);
            Some(me)
        }
    }
    fn value(&self, c: PDH_HCOUNTER) -> Option<f64> {
        unsafe {
            let mut v = PDH_FMT_COUNTERVALUE::default();
            let r = PdhGetFormattedCounterValue(c, PDH_FMT(PDH_FMT_DOUBLE.0 | 0x8000 /* PDH_FMT_NOCAP100 */), None, &mut v);
            (r == 0 && v.CStatus == 0).then(|| v.Anonymous.doubleValue)
        }
    }
}

impl Sampler {
    fn new() -> Self {
        let snap = Snapshot { cpu_name: clean_cpu_name(&reg_string("ProcessorNameString")), ..Default::default() };
        let mut s = Sampler {
            snap,
            cores: vec![],
            procs: HashMap::new(),
            procs_at: Instant::now(),
            net: None,
            pdh: Pdh::new(),
            base_mhz: reg_mhz(),
            nvml: Nvml::load(),
            tick: 0,
            buf: vec![0; 64 * 1024],
        };
        // Prime the counters so the first visible sample is a real difference.
        s.cpu();
        s.processes();
        s.network();
        std::thread::sleep(Duration::from_millis(250));
        s
    }

    fn sample(&mut self) -> Snapshot {
        self.cpu();
        self.memory();
        self.network();
        self.counters();
        self.temperatures();
        if self.tick % 2 == 0 {
            self.processes();
        }
        if self.tick % 15 == 0 {
            self.snap.disks = disks();
        }
        unsafe {
            self.snap.uptime = GetTickCount64() / 1000;
            let mut p = SYSTEM_POWER_STATUS::default();
            self.snap.battery = (GetSystemPowerStatus(&mut p).is_ok() && p.BatteryFlag & 128 == 0 && p.BatteryLifePercent <= 100)
                .then_some(p.BatteryLifePercent);
        }
        let s = &mut self.snap;
        push(&mut s.hist.cpu, s.cpu);
        push(&mut s.hist.gpu, s.gpu.unwrap_or(0.0));
        if let Some(t) = s.cpu_temp {
            push(&mut s.hist.cpu_temp, t);
        }
        if let Some(t) = s.gpu_temp {
            push(&mut s.hist.gpu_temp, t);
        }
        push(&mut s.hist.down, s.down as f32);
        push(&mut s.hist.up, s.up as f32);
        self.tick += 1;
        self.snap.clone()
    }

    fn cpu(&mut self) {
        let mut now = vec![CoreTimes::default(); 256];
        let mut len = 0u32;
        let size = std::mem::size_of::<CoreTimes>();
        let ok = unsafe { NtQuerySystemInformation(8, now.as_mut_ptr() as _, (now.len() * size) as u32, &mut len) };
        if ok != 0 {
            return;
        }
        now.truncate(len as usize / size);
        if self.cores.len() == now.len() {
            let (mut busy_all, mut total_all) = (0i64, 0i64);
            self.snap.cores = now
                .iter()
                .zip(&self.cores)
                .map(|(n, o)| {
                    let total = (n.kernel - o.kernel) + (n.user - o.user);
                    let busy = total - (n.idle - o.idle);
                    busy_all += busy;
                    total_all += total;
                    if total > 0 { (busy as f32 / total as f32 * 100.0).clamp(0.0, 100.0) } else { 0.0 }
                })
                .collect();
            if total_all > 0 {
                self.snap.cpu = (busy_all as f32 / total_all as f32 * 100.0).clamp(0.0, 100.0);
            }
        }
        self.cores = now;
    }

    fn processes(&mut self) {
        let mut need = 0u32;
        loop {
            let bytes = (self.buf.len() * 8) as u32;
            let r = unsafe { NtQuerySystemInformation(5, self.buf.as_mut_ptr() as _, bytes, &mut need) };
            if r == 0 {
                break;
            }
            // STATUS_INFO_LENGTH_MISMATCH: grow and retry.
            if r as u32 != 0xC000_0004 || need > 64 << 20 {
                return;
            }
            self.buf.resize(need as usize / 8 + 8192, 0);
        }
        let elapsed = self.procs_at.elapsed().as_secs_f32().max(0.05);
        self.procs_at = Instant::now();
        let cpus = self.cores.len().max(1) as f32;
        let mut times = HashMap::with_capacity(self.procs.len() + 16);
        let mut by_name: HashMap<String, Proc> = HashMap::new();
        let base = self.buf.as_ptr() as *const u8;
        let mut off = 0usize;
        loop {
            // The kernel lays entries out 8-byte aligned inside the buffer it filled.
            let p = unsafe { &*(base.add(off) as *const ProcInfo) };
            if p.pid != 0 {
                let t = p.user + p.kernel;
                let used = self.procs.get(&p.pid).map_or(0, |old| (t - old).max(0));
                times.insert(p.pid, t);
                let name = if p.name.is_null() {
                    "System".to_string()
                } else {
                    String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(p.name, p.name_len as usize / 2) })
                };
                let name = name.strip_suffix(".exe").unwrap_or(&name).to_string();
                let e = by_name.entry(name.clone()).or_insert(Proc { name, cpu: 0.0, mem: 0 });
                e.cpu += used as f32 / 1e7 / elapsed / cpus * 100.0;
                e.mem += p.private_ws.max(0) as u64;
            }
            if p.next == 0 {
                break;
            }
            off += p.next as usize;
        }
        self.procs = times;
        let mut v: Vec<Proc> = by_name.into_values().collect();
        // Keep the leaders of both rankings; widgets sort by whichever they show.
        v.sort_by(|a, b| b.mem.cmp(&a.mem));
        let mut keep: Vec<Proc> = v.iter().take(6).cloned().collect();
        v.sort_by(|a, b| b.cpu.total_cmp(&a.cpu));
        for p in v.into_iter().take(6) {
            if !keep.iter().any(|k| k.name == p.name) {
                keep.push(p);
            }
        }
        self.snap.procs = keep;
    }

    fn memory(&mut self) {
        let mut m = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        if unsafe { GlobalMemoryStatusEx(&mut m) }.is_ok() {
            self.snap.ram_total = m.ullTotalPhys;
            self.snap.ram_used = m.ullTotalPhys - m.ullAvailPhys;
        }
    }

    fn network(&mut self) {
        let (mut rx, mut tx) = (0u64, 0u64);
        unsafe {
            let mut t: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
            if GetIfTable2(&mut t).0 != 0 || t.is_null() {
                return;
            }
            let rows = std::slice::from_raw_parts((*t).Table.as_ptr(), (*t).NumEntries as usize);
            for r in rows {
                // Bit 0 marks a hardware interface; skipping the rest avoids counting traffic twice.
                if r.InterfaceAndOperStatusFlags._bitfield & 1 != 0 {
                    rx += r.InOctets;
                    tx += r.OutOctets;
                }
            }
            FreeMibTable(t as _);
        }
        let now = Instant::now();
        if let Some((orx, otx, at)) = self.net {
            let dt = (now - at).as_secs_f64().max(0.05);
            self.snap.down = rx.saturating_sub(orx) as f64 / dt;
            self.snap.up = tx.saturating_sub(otx) as f64 / dt;
        }
        self.net = Some((rx, tx, now));
    }

    fn counters(&mut self) {
        if let Some(p) = &self.pdh {
            unsafe { PdhCollectQueryData(p.query) };
            if let Some(v) = p.value(p.perf) {
                self.snap.cpu_clock = self.base_mhz * v as f32 / 100.0;
            }
            self.snap.disk_read = p.value(p.read).unwrap_or(0.0);
            self.snap.disk_write = p.value(p.write).unwrap_or(0.0);
        }
    }

    fn temperatures(&mut self) {
        let s = &mut self.snap;
        s.cpu_temp = None;
        s.cpu_power = None;
        s.cpu_source = "";
        s.gpu = None;
        s.gpu_temp = None;
        s.gpu_power = None;
        s.gpu_fan = None;
        s.gpu_clock = None;
        s.gpu_source = "";

        if let Some(n) = &self.nvml {
            if n.read(s) {
                s.gpu_source = "NVIDIA driver";
            }
        }
        if let Some(list) = afterburner() {
            let find = |id: u32| list.iter().find(|e| e.id == id && e.gpu == u32::MAX).map(|e| e.value);
            if let Some(t) = find(0x80).filter(|t| *t > 1.0) {
                s.cpu_temp = Some(t);
                s.cpu_source = "MSI Afterburner";
            }
            s.cpu_power = find(0x100);
            if let Some(c) = find(0xA0).filter(|c| *c > 1.0) {
                s.cpu_clock = c;
            }
            if s.gpu.is_none() {
                // Without NVML, take the adapter using the most video memory.
                let best = list.iter().filter(|e| e.id == 0x31).max_by(|a, b| a.value.total_cmp(&b.value)).map(|e| e.gpu);
                if let Some(g) = best {
                    let get = |id: u32| list.iter().find(|e| e.id == id && e.gpu == g).map(|e| e.value);
                    s.gpu = get(0x30);
                    s.gpu_temp = get(0x00);
                    s.gpu_power = get(0x61);
                    s.gpu_fan = get(0x10);
                    s.gpu_clock = get(0x20);
                    s.vram_used = (get(0x31).unwrap_or(0.0) * 1048576.0) as u64;
                    if s.gpu_name.is_empty() {
                        s.gpu_name = "Graphics".into();
                    }
                    s.gpu_source = "MSI Afterburner";
                }
            }
        }
        if s.cpu_temp.is_none() {
            if let Some(t) = hwinfo_cpu_temp() {
                s.cpu_temp = Some(t);
                s.cpu_source = "HWiNFO";
            }
        }
    }
}

fn disks() -> Vec<Disk> {
    let mut out = vec![];
    let mask = unsafe { GetLogicalDrives() };
    for i in 0..26u32 {
        if mask & (1 << i) == 0 {
            continue;
        }
        let letter = (b'A' + i as u8) as char;
        let root: Vec<u16> = format!("{letter}:\\\0").encode_utf16().collect();
        let p = PCWSTR(root.as_ptr());
        unsafe {
            if GetDriveTypeW(p) != 3 {
                continue; // fixed drives only
            }
            let (mut free, mut total) = (0u64, 0u64);
            if GetDiskFreeSpaceExW(p, None, Some(&mut total), Some(&mut free)).is_err() || total == 0 {
                continue;
            }
            let mut name = [0u16; 64];
            let _ = GetVolumeInformationW(p, Some(&mut name), None, None, None, None);
            let n = name.iter().position(|c| *c == 0).unwrap_or(0);
            let label = String::from_utf16_lossy(&name[..n]);
            let label = if label.is_empty() { "Local disk".into() } else { label };
            out.push(Disk { letter, label, used: total - free, total });
        }
    }
    out
}

fn reg_string(value: &str) -> String {
    use windows::Win32::System::Registry::*;
    let v: Vec<u16> = value.encode_utf16().chain([0]).collect();
    let mut buf = [0u16; 256];
    let mut len = 512u32;
    unsafe {
        let r = RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0"),
            PCWSTR(v.as_ptr()),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr() as _),
            Some(&mut len),
        );
        if r.is_err() {
            return String::new();
        }
    }
    String::from_utf16_lossy(&buf[..(len as usize / 2).saturating_sub(1)]).trim().to_string()
}

fn reg_mhz() -> f32 {
    use windows::Win32::System::Registry::*;
    let mut v = 0u32;
    let mut len = 4u32;
    unsafe {
        let _ = RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0"),
            w!("~MHz"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut v as *mut u32 as _),
            Some(&mut len),
        );
    }
    v as f32
}

/// "AMD Ryzen 7 9800X3D 8-Core Processor" -> "Ryzen 7 9800X3D"
fn clean_cpu_name(s: &str) -> String {
    let mut s = s.replace("(R)", "").replace("(TM)", "").replace("AMD ", "").replace("Intel ", "");
    if let Some(i) = s.find(" CPU") {
        s.truncate(i);
    }
    let words: Vec<&str> = s.split_whitespace().take_while(|w| !w.ends_with("-Core") && *w != "Processor" && *w != "with").collect();
    words.join(" ")
}

// ---------------------------------------------------------------- shared memory sources

struct Mapping {
    handle: HANDLE,
    ptr: *const u8,
    len: usize,
}

impl Mapping {
    fn open(name: PCWSTR) -> Option<Mapping> {
        unsafe {
            let handle = OpenFileMappingW(FILE_MAP_READ.0, false, name).ok()?;
            let view = MapViewOfFile(handle, FILE_MAP_READ, 0, 0, 0);
            if view.Value.is_null() {
                let _ = CloseHandle(handle);
                return None;
            }
            let mut info = MEMORY_BASIC_INFORMATION::default();
            VirtualQuery(Some(view.Value), &mut info, std::mem::size_of::<MEMORY_BASIC_INFORMATION>());
            Some(Mapping { handle, ptr: view.Value as _, len: info.RegionSize })
        }
    }
    /// Bounds-checked unaligned read: another process owns this memory.
    fn get<T: Copy>(&self, off: usize) -> Option<T> {
        let end = off.checked_add(std::mem::size_of::<T>())?;
        (end <= self.len).then(|| unsafe { (self.ptr.add(off) as *const T).read_unaligned() })
    }
    fn text(&self, off: usize, max: usize) -> String {
        (0..max).map_while(|i| self.get::<u8>(off + i).filter(|b| *b != 0)).map(|b| b as char).collect()
    }
}

impl Drop for Mapping {
    fn drop(&mut self) {
        unsafe {
            let _ = UnmapViewOfFile(windows::Win32::System::Memory::MEMORY_MAPPED_VIEW_ADDRESS { Value: self.ptr as _ });
            let _ = CloseHandle(self.handle);
        }
    }
}

struct AbEntry {
    value: f32,
    gpu: u32,
    id: u32,
}

fn afterburner() -> Option<Vec<AbEntry>> {
    let m = Mapping::open(w!("MAHMSharedMemory"))?;
    if m.get::<u32>(0)? != 0x4D41_484D {
        return None; // closing or not ready
    }
    let (header, count, size) = (m.get::<u32>(8)? as usize, m.get::<u32>(12)? as usize, m.get::<u32>(16)? as usize);
    if size < 1324 {
        return None;
    }
    let mut out = Vec::with_capacity(count.min(512));
    for i in 0..count.min(512) {
        let o = header + i * size;
        let value = m.get::<f32>(o + 1300)?;
        // FLT_MAX marks "no data".
        if value.is_finite() && value < 1e30 {
            out.push(AbEntry { value, gpu: m.get(o + 1316)?, id: m.get(o + 1320)? });
        }
    }
    Some(out)
}

fn hwinfo_cpu_temp() -> Option<f32> {
    let m = Mapping::open(w!(r"Global\HWiNFO_SENS_SM2"))?;
    let (off, size, n) = (m.get::<u32>(32)? as usize, m.get::<u32>(36)? as usize, m.get::<u32>(40)? as usize);
    let mut best: Option<(u8, f32)> = None;
    for i in 0..n.min(4096) {
        let o = off + i * size;
        if m.get::<u32>(o)? != 1 {
            continue;
        }
        let label = m.text(o + 12, 128).to_lowercase();
        let rank = if label.contains("tctl") || label == "cpu package" {
            3
        } else if label.contains("cpu die") {
            2
        } else if label == "cpu" {
            1
        } else {
            continue;
        };
        let v = m.get::<f64>(o + 284)? as f32;
        if v > 1.0 && best.map_or(true, |b| rank > b.0) {
            best = Some((rank, v));
        }
    }
    best.map(|b| b.1)
}

// ---------------------------------------------------------------- NVML

type Dev = *mut c_void;

struct Nvml {
    dev: Dev,
    temp: unsafe extern "C" fn(Dev, u32, *mut u32) -> i32,
    util: unsafe extern "C" fn(Dev, *mut [u32; 2]) -> i32,
    mem: unsafe extern "C" fn(Dev, *mut [u64; 3]) -> i32,
    power: unsafe extern "C" fn(Dev, *mut u32) -> i32,
    fan: unsafe extern "C" fn(Dev, *mut u32) -> i32,
    clock: unsafe extern "C" fn(Dev, u32, *mut u32) -> i32,
    name: String,
}

impl Nvml {
    fn load() -> Option<Nvml> {
        unsafe {
            let lib = LoadLibraryW(w!("nvml.dll")).ok()?;
            macro_rules! sym {
                ($n:literal) => {
                    std::mem::transmute(GetProcAddress(lib, s!($n))?)
                };
            }
            let init: unsafe extern "C" fn() -> i32 = sym!("nvmlInit_v2");
            let by_index: unsafe extern "C" fn(u32, *mut Dev) -> i32 = sym!("nvmlDeviceGetHandleByIndex_v2");
            let get_name: unsafe extern "C" fn(Dev, *mut u8, u32) -> i32 = sym!("nvmlDeviceGetName");
            if init() != 0 {
                return None;
            }
            let mut dev: Dev = std::ptr::null_mut();
            if by_index(0, &mut dev) != 0 {
                return None;
            }
            let mut b = [0u8; 96];
            get_name(dev, b.as_mut_ptr(), 96);
            let n = b.iter().position(|c| *c == 0).unwrap_or(0);
            let name = String::from_utf8_lossy(&b[..n]).replace("NVIDIA ", "").replace("GeForce ", "");
            Some(Nvml {
                dev,
                temp: sym!("nvmlDeviceGetTemperature"),
                util: sym!("nvmlDeviceGetUtilizationRates"),
                mem: sym!("nvmlDeviceGetMemoryInfo"),
                power: sym!("nvmlDeviceGetPowerUsage"),
                fan: sym!("nvmlDeviceGetFanSpeed"),
                clock: sym!("nvmlDeviceGetClockInfo"),
                name,
            })
        }
    }

    fn read(&self, s: &mut Snapshot) -> bool {
        unsafe {
            let mut v = 0u32;
            let mut u = [0u32; 2];
            if (self.util)(self.dev, &mut u) != 0 {
                return false;
            }
            s.gpu = Some(u[0] as f32);
            s.gpu_name = self.name.clone();
            if (self.temp)(self.dev, 0, &mut v) == 0 {
                s.gpu_temp = Some(v as f32);
            }
            if (self.power)(self.dev, &mut v) == 0 {
                s.gpu_power = Some(v as f32 / 1000.0);
            }
            if (self.fan)(self.dev, &mut v) == 0 {
                s.gpu_fan = Some(v as f32);
            }
            if (self.clock)(self.dev, 0, &mut v) == 0 {
                s.gpu_clock = Some(v as f32);
            }
            let mut m = [0u64; 3]; // total, free, used
            if (self.mem)(self.dev, &mut m) == 0 {
                s.vram_total = m[0];
                s.vram_used = m[2];
            }
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortens_cpu_names() {
        assert_eq!(clean_cpu_name("AMD Ryzen 7 9800X3D 8-Core Processor"), "Ryzen 7 9800X3D");
        assert_eq!(clean_cpu_name("Intel(R) Core(TM) i7-9700K CPU @ 3.60GHz"), "Core i7-9700K");
    }

    #[test]
    fn samples_this_machine() {
        let mut s = Sampler::new();
        let a = s.sample();
        println!("{a:#?}");
        assert!(!a.cores.is_empty());
        assert!(a.ram_total > a.ram_used && a.ram_used > 0);
        assert!((0.0..=100.0).contains(&a.cpu));
        assert!(!a.procs.is_empty() && !a.disks.is_empty());
    }
}
