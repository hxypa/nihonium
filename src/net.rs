//! Wi-Fi, Bluetooth and sound outputs: what is there, and changing it. Everything here can
//! take seconds, so it lives on its own thread and reports back through `Net`.

use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::{Interface, Result, GUID, HSTRING, PCWSTR, PWSTR};
use windows::Devices::Radios::{Radio, RadioAccessStatus, RadioKind, RadioState};
use windows::Win32::Devices::Bluetooth::*;
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, HANDLE};
use windows::Win32::Media::Audio::*;
use windows::Win32::Media::KernelStreaming::{IKsControl, KSIDENTIFIER, KSIDENTIFIER_0, KSIDENTIFIER_0_0};
use windows::Win32::NetworkManagement::IpHelper::GetBestInterface;
use windows::Win32::NetworkManagement::WiFi::*;
use windows::Win32::System::Com::*;

#[derive(Clone, Default, Debug, PartialEq)]
pub struct Network {
    pub ssid: String,
    /// 0..100
    pub signal: u32,
    pub secured: bool,
    /// Windows has a saved profile for it.
    pub saved: bool,
    pub connected: bool,
    pub(crate) profile: String,
    pub(crate) auth: i32,
}

#[derive(Clone, Default, Debug, PartialEq)]
pub struct Device {
    pub name: String,
    pub connected: bool,
    /// Bluetooth "major class": 2 phone, 4 audio, 5 keyboard or mouse.
    pub class: u32,
    /// Only sound devices can be connected from here; others connect themselves.
    pub audio: bool,
}

#[derive(Clone, Default, Debug, PartialEq)]
pub struct Output {
    pub id: String,
    pub name: String,
    pub current: bool,
}

#[derive(Clone, Default, Debug, PartialEq)]
pub struct Net {
    pub wifi: Option<bool>,
    pub bluetooth: Option<bool>,
    pub networks: Vec<Network>,
    pub devices: Vec<Device>,
    pub outputs: Vec<Output>,
    /// There is a way out to the internet, wired or not.
    pub online: bool,
    /// Windows keeps the network list back until location access is on.
    pub blocked: bool,
    /// What is being worked on, for example a network name.
    pub busy: String,
    pub error: String,
}

impl Net {
    pub fn network(&self) -> Option<&Network> {
        self.networks.iter().find(|n| n.connected)
    }
}

#[derive(Clone, Debug)]
pub enum NetCmd {
    /// Someone is looking: refresh now, and keep refreshing for a while.
    Look,
    Wifi(bool),
    Bluetooth(bool),
    /// Network name and, for one that isn't saved yet, the password the user typed.
    Join(String, String),
    Leave,
    Device(String, bool),
    Output(String),
}

pub fn start(notify: impl Fn() + Send + 'static) -> (Arc<Mutex<Net>>, Sender<NetCmd>) {
    let state = Arc::new(Mutex::new(Net::default()));
    let (tx, rx) = channel();
    let out = state.clone();
    std::thread::Builder::new()
        .name("net".into())
        .spawn(move || {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            }
            let wlan = Wlan::open();
            let mut until = Instant::now();
            loop {
                let wait = if Instant::now() < until { 3 } else { 20 };
                let cmd = match rx.recv_timeout(Duration::from_secs(wait)) {
                    Ok(c) => Some(c),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => return,
                };
                let asked = cmd.is_some();
                if let Some(c) = cmd {
                    until = Instant::now() + Duration::from_secs(60);
                    {
                        let mut n = out.lock().unwrap();
                        n.error.clear();
                        n.busy = match &c {
                            NetCmd::Wifi(_) => "Wi-Fi".into(),
                            NetCmd::Bluetooth(_) => "Bluetooth".into(),
                            NetCmd::Join(s, _) | NetCmd::Device(s, _) => s.clone(),
                            _ => String::new(),
                        };
                    }
                    notify();
                    let error = run(&c, wlan.as_ref()).err().unwrap_or_default();
                    let mut n = out.lock().unwrap();
                    n.busy.clear();
                    n.error = error;
                }
                let new = look(wlan.as_ref());
                let mut n = out.lock().unwrap();
                let new = Net { busy: n.busy.clone(), error: n.error.clone(), ..new };
                let changed = *n != new;
                *n = new;
                drop(n);
                if changed || asked {
                    notify();
                }
            }
        })
        .expect("net thread");
    let _ = tx.send(NetCmd::Look);
    (state, tx)
}


fn look(wlan: Option<&Wlan>) -> Net {
    let mut n = Net::default();
    let _ = (|| -> Result<()> {
        for r in Radio::GetRadiosAsync()?.get()? {
            let on = r.State()? == RadioState::On;
            match r.Kind()? {
                RadioKind::WiFi => n.wifi = Some(on),
                RadioKind::Bluetooth => n.bluetooth = Some(on),
                _ => {}
            }
        }
        Ok(())
    })();
    if n.wifi == Some(true) {
        (n.networks, n.blocked) = wlan.map(|w| (w.networks(), w.blocked())).unwrap_or_default();
    }
    let mut via = 0;
    n.online = unsafe { GetBestInterface(u32::from_ne_bytes([1, 1, 1, 1]), &mut via) } == 0;
    n.outputs = outputs().unwrap_or_default();
    if n.bluetooth == Some(true) {
        n.devices = devices();
    }
    n
}

fn run(c: &NetCmd, wlan: Option<&Wlan>) -> std::result::Result<(), String> {
    match c {
        NetCmd::Look => {
            if let Some(w) = wlan {
                w.scan();
            }
            Ok(())
        }
        NetCmd::Wifi(on) => set_radio(RadioKind::WiFi, *on),
        NetCmd::Bluetooth(on) => set_radio(RadioKind::Bluetooth, *on),
        NetCmd::Join(ssid, key) => wlan.ok_or("Windows' Wi-Fi service isn't running")?.join(ssid, key),
        NetCmd::Leave => {
            wlan.map(|w| w.leave());
            Ok(())
        }
        NetCmd::Device(name, on) => connect_audio(name, *on),
        NetCmd::Output(id) => set_output(id).map_err(|e| format!("Couldn't switch output: {}", e.message())),
    }
}

fn set_radio(kind: RadioKind, on: bool) -> std::result::Result<(), String> {
    let name = if kind == RadioKind::WiFi { "Wi-Fi" } else { "Bluetooth" };
    let go = || -> Result<Option<RadioAccessStatus>> {
        Radio::RequestAccessAsync()?.get()?;
        let mut last = None;
        for r in Radio::GetRadiosAsync()?.get()? {
            if r.Kind()? == kind {
                last = Some(r.SetStateAsync(if on { RadioState::On } else { RadioState::Off })?.get()?);
            }
        }
        Ok(last)
    };
    match go() {
        Ok(Some(RadioAccessStatus::Allowed)) => Ok(()),
        Ok(Some(RadioAccessStatus::DeniedByUser | RadioAccessStatus::DeniedBySystem)) => Err("Turn on Settings > Privacy > Radios for desktop apps".into()),
        Ok(Some(_)) => Err(format!("Windows refused to switch {name}")),
        Ok(None) => Err(format!("No {name} adapter found")),
        Err(e) => Err(format!("{name}: {}", e.message())),
    }
}

// ---------------------------------------------------------------- Wi-Fi

struct Wlan(HANDLE);

const CONNECTED: u32 = 1;
const HAS_PROFILE: u32 = 2;

impl Wlan {
    fn open() -> Option<Wlan> {
        let (mut v, mut h) = (0, HANDLE::default());
        (unsafe { WlanOpenHandle(2, None, &mut v, &mut h) } == 0).then_some(Wlan(h))
    }

    fn adapter(&self) -> Option<GUID> {
        unsafe {
            let mut p = std::ptr::null_mut();
            if WlanEnumInterfaces(self.0, None, &mut p) != 0 || p.is_null() {
                return None;
            }
            let id = ((*p).dwNumberOfItems > 0).then(|| (*p).InterfaceInfo[0].InterfaceGuid);
            WlanFreeMemory(p as _);
            id
        }
    }

    fn blocked(&self) -> bool {
        self.adapter().is_some_and(|a| unsafe {
            let mut p = std::ptr::null_mut();
            let e = WlanGetAvailableNetworkList(self.0, &a, 0, None, &mut p);
            if !p.is_null() {
                WlanFreeMemory(p as _);
            }
            e == ERROR_ACCESS_DENIED.0
        })
    }

    fn scan(&self) {
        if let Some(a) = self.adapter() {
            unsafe {
                WlanScan(self.0, &a, None, None, None);
            }
        }
    }

    fn networks(&self) -> Vec<Network> {
        let Some(a) = self.adapter() else { return vec![] };
        let mut v: Vec<Network> = vec![];
        unsafe {
            let mut p = std::ptr::null_mut();
            if WlanGetAvailableNetworkList(self.0, &a, 0, None, &mut p) != 0 || p.is_null() {
                return v;
            }
            let all = std::slice::from_raw_parts((*p).Network.as_ptr(), (*p).dwNumberOfItems as usize);
            for n in all {
                let len = (n.dot11Ssid.uSSIDLength as usize).min(32);
                let ssid = String::from_utf8_lossy(&n.dot11Ssid.ucSSID[..len]).into_owned();
                if ssid.is_empty() {
                    continue;
                }
                let end = n.strProfileName.iter().position(|c| *c == 0).unwrap_or(0);
                let new = Network {
                    ssid,
                    signal: n.wlanSignalQuality,
                    secured: n.bSecurityEnabled.as_bool(),
                    saved: n.dwFlags & HAS_PROFILE != 0,
                    connected: n.dwFlags & CONNECTED != 0,
                    profile: String::from_utf16_lossy(&n.strProfileName[..end]),
                    auth: n.dot11DefaultAuthAlgorithm.0,
                };
                // A saved network is listed twice: once by profile, once by name.
                match v.iter_mut().find(|o| o.ssid == new.ssid) {
                    Some(o) if new.connected || (new.saved && !o.saved) => *o = new,
                    Some(_) => {}
                    None => v.push(new),
                }
            }
            WlanFreeMemory(p as _);
        }
        v.sort_by_key(|n| (!n.connected, !n.saved, 100 - n.signal.min(100)));
        v
    }

    fn join(&self, ssid: &str, key: &str) -> std::result::Result<(), String> {
        let a = self.adapter().ok_or("No Wi-Fi adapter found")?;
        let n = self.networks().into_iter().find(|n| n.ssid == ssid).ok_or("That network is out of range now")?;
        let fresh = !n.saved || !key.is_empty();
        let profile = if fresh { ssid.to_string() } else { n.profile.clone() };
        unsafe {
            if fresh {
                let xml = profile_xml(ssid, key, n.secured, n.auth).ok_or("This network needs a work or school sign-in. Use Windows' own Wi-Fi list")?;
                let mut why = 0;
                if WlanSetProfile(self.0, &a, 0, &HSTRING::from(xml), PCWSTR::null(), true, None, &mut why) != 0 {
                    return Err("That password isn't valid for this network".into());
                }
            }
            let name = HSTRING::from(&profile);
            let p = WLAN_CONNECTION_PARAMETERS {
                wlanConnectionMode: wlan_connection_mode_profile,
                strProfile: PCWSTR(name.as_ptr()),
                dot11BssType: dot11_BSS_type_any,
                ..Default::default()
            };
            let mut ok = WlanConnect(self.0, &a, &p, None) == 0;
            if ok {
                let start = Instant::now();
                ok = loop {
                    std::thread::sleep(Duration::from_millis(500));
                    if self.networks().iter().any(|n| n.ssid == ssid && n.connected) {
                        break true;
                    }
                    if start.elapsed() > Duration::from_secs(15) {
                        break false;
                    }
                };
            }
            if !ok {
                if fresh && !n.saved {
                    // Don't leave a profile with a wrong password behind.
                    WlanDeleteProfile(self.0, &a, &name, None);
                }
                return Err(format!("Couldn't connect to {ssid}{}", if fresh && n.secured { ". Check the password" } else { "" }));
            }
        }
        Ok(())
    }

    fn leave(&self) {
        if let Some(a) = self.adapter() {
            unsafe {
                WlanDisconnect(self.0, &a, None);
            }
        }
    }
}

/// None for networks that sign in with an account rather than a password.
fn profile_xml(ssid: &str, key: &str, secured: bool, auth: i32) -> Option<String> {
    let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;");
    let security = if !secured {
        "<authEncryption><authentication>open</authentication><encryption>none</encryption><useOneX>false</useOneX></authEncryption>".to_string()
    } else {
        let kind = match auth {
            4 => "WPAPSK",
            7 => "WPA2PSK",
            9 => "WPA3SAE",
            _ => return None,
        };
        format!(
            "<authEncryption><authentication>{kind}</authentication><encryption>AES</encryption><useOneX>false</useOneX></authEncryption>\
             <sharedKey><keyType>passPhrase</keyType><protected>false</protected><keyMaterial>{}</keyMaterial></sharedKey>",
            esc(key)
        )
    };
    Some(format!(
        "<?xml version=\"1.0\"?><WLANProfile xmlns=\"http://www.microsoft.com/networking/WLAN/profile/v1\"><name>{0}</name>\
         <SSIDConfig><SSID><name>{0}</name></SSID></SSIDConfig><connectionType>ESS</connectionType><connectionMode>auto</connectionMode>\
         <MSM><security>{security}</security></MSM></WLANProfile>",
        esc(ssid)
    ))
}

// ---------------------------------------------------------------- sound outputs

fn enumerator() -> Result<IMMDeviceEnumerator> {
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
}

unsafe fn owned(p: PWSTR) -> String {
    let s = p.to_string().unwrap_or_default();
    CoTaskMemFree(Some(p.0 as _));
    s
}

fn endpoints(state: DEVICE_STATE) -> Result<Vec<(IMMDevice, String, String)>> {
    unsafe {
        let all = enumerator()?.EnumAudioEndpoints(eRender, state)?;
        let mut v = vec![];
        for i in 0..all.GetCount()? {
            let d = all.Item(i)?;
            let name = d.OpenPropertyStore(STGM_READ)?.GetValue(&PKEY_Device_FriendlyName)?.to_string();
            let id = owned(d.GetId()?);
            v.push((d, id, name));
        }
        Ok(v)
    }
}

fn outputs() -> Result<Vec<Output>> {
    let now = unsafe { owned(enumerator()?.GetDefaultAudioEndpoint(eRender, eConsole)?.GetId()?) };
    Ok(endpoints(DEVICE_STATE_ACTIVE)?.into_iter().map(|(_, id, name)| Output { current: id == now, id, name }).collect())
}

/// What the Sound control panel uses to change the default device. Not documented, but
/// unchanged since Windows 7.
#[windows::core::interface("f8679f50-850a-41cf-9c72-430f290290c8")]
unsafe trait IPolicyConfig: windows::core::IUnknown {
    unsafe fn a(&self) -> windows::core::HRESULT;
    unsafe fn b(&self) -> windows::core::HRESULT;
    unsafe fn c(&self) -> windows::core::HRESULT;
    unsafe fn d(&self) -> windows::core::HRESULT;
    unsafe fn e(&self) -> windows::core::HRESULT;
    unsafe fn f(&self) -> windows::core::HRESULT;
    unsafe fn g(&self) -> windows::core::HRESULT;
    unsafe fn h(&self) -> windows::core::HRESULT;
    unsafe fn i(&self) -> windows::core::HRESULT;
    unsafe fn j(&self) -> windows::core::HRESULT;
    unsafe fn set_default_endpoint(&self, id: PCWSTR, role: ERole) -> windows::core::HRESULT;
}

fn set_output(id: &str) -> Result<()> {
    unsafe {
        let p: IPolicyConfig = CoCreateInstance(&GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9), None, CLSCTX_ALL)?;
        let id = HSTRING::from(id);
        for role in [eConsole, eMultimedia, eCommunications] {
            p.set_default_endpoint(PCWSTR(id.as_ptr()), role).ok()?;
        }
        Ok(())
    }
}

// ---------------------------------------------------------------- Bluetooth

fn devices() -> Vec<Device> {
    let mut v: Vec<Device> = vec![];
    let sound = endpoints(DEVICE_STATE(DEVICE_STATE_ACTIVE.0 | DEVICE_STATE_UNPLUGGED.0)).unwrap_or_default();
    unsafe {
        let ask = BLUETOOTH_DEVICE_SEARCH_PARAMS {
            dwSize: std::mem::size_of::<BLUETOOTH_DEVICE_SEARCH_PARAMS>() as u32,
            fReturnAuthenticated: true.into(),
            fReturnRemembered: true.into(),
            fReturnConnected: true.into(),
            ..Default::default()
        };
        let mut i = BLUETOOTH_DEVICE_INFO { dwSize: std::mem::size_of::<BLUETOOTH_DEVICE_INFO>() as u32, ..Default::default() };
        let Ok(find) = BluetoothFindFirstDevice(&ask, &mut i) else { return v };
        loop {
            let end = i.szName.iter().position(|c| *c == 0).unwrap_or(0);
            let name = String::from_utf16_lossy(&i.szName[..end]);
            if !name.is_empty() && !v.iter().any(|d| d.name == name) {
                v.push(Device { audio: sound.iter().any(|s| s.2.contains(&name)), connected: i.fConnected.as_bool(), class: i.ulClassofDevice >> 8 & 31, name });
            }
            if BluetoothFindNextDevice(find, &mut i).is_err() {
                break;
            }
        }
        let _ = BluetoothFindDeviceClose(find);
    }
    v.sort_by_key(|d| (!d.connected, !d.audio, d.name.to_lowercase()));
    v
}

/// Asks the Bluetooth audio driver to connect or drop a headset, the way Quick Settings does.
fn connect_audio(name: &str, on: bool) -> std::result::Result<(), String> {
    let all = endpoints(DEVICE_STATE(DEVICE_STATE_ACTIVE.0 | DEVICE_STATE_UNPLUGGED.0)).map_err(|e| e.message())?;
    let mut done = false;
    for (d, _, _) in all.iter().filter(|e| e.2.contains(name)) {
        done |= one_shot(d, on).is_ok();
    }
    if !done {
        return Err(format!("{name} didn't answer. Is it switched on?"));
    }
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(12) {
        std::thread::sleep(Duration::from_millis(500));
        if devices().iter().any(|d| d.name == name && d.connected == on) {
            return Ok(());
        }
    }
    Err(format!("{name} didn't {}. Is it switched on and nearby?", if on { "connect" } else { "disconnect" }))
}

fn one_shot(d: &IMMDevice, on: bool) -> Result<()> {
    unsafe {
        let t: IDeviceTopology = d.Activate(CLSCTX_ALL, None)?;
        let part: IPart = t.GetConnector(0)?.GetConnectedTo()?.cast()?;
        let id = part.GetTopologyObject()?.GetDeviceId()?;
        let adapter = enumerator()?.GetDevice(PCWSTR(id.0));
        CoTaskMemFree(Some(id.0 as _));
        let ks: IKsControl = adapter?.Activate(CLSCTX_ALL, None)?;
        // KSPROPSETID_BtAudio: 0 is "reconnect once", 1 is "disconnect once"; both are reads.
        let ask = KSIDENTIFIER {
            Anonymous: KSIDENTIFIER_0 {
                Anonymous: KSIDENTIFIER_0_0 { Set: GUID::from_u128(0x7fa06c40_b8f6_4c7e_8556_e8c33a12e54d), Id: !on as u32, Flags: 1 },
            },
        };
        let mut n = 0;
        ks.KsProperty(&ask, std::mem::size_of::<KSIDENTIFIER>() as u32, std::ptr::null_mut(), 0, &mut n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profiles_escape_names_and_refuse_enterprise() {
        let x = profile_xml("Tom & <Jo>", "a\"b", true, 7).unwrap();
        assert!(x.contains("<name>Tom &amp; &lt;Jo&gt;</name>") && x.contains("a&quot;b") && x.contains("WPA2PSK"));
        assert!(profile_xml("x", "", false, 1).unwrap().contains(">open<"));
        assert!(profile_xml("x", "k", true, 6).is_none());
    }

    /// Lists what is there and sets things to the state they are already in, so nothing changes.
    #[test]
    #[ignore = "talks to real adapters"]
    fn adapters_answer() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let w = Wlan::open();
        let n = look(w.as_ref());
        println!(
            "wifi {:?}, bluetooth {:?}, networks {}, connected {}, devices {} ({} connected, {} audio), outputs {}",
            n.wifi,
            n.bluetooth,
            n.networks.len(),
            n.network().is_some(),
            n.devices.len(),
            n.devices.iter().filter(|d| d.connected).count(),
            n.devices.iter().filter(|d| d.audio).count(),
            n.outputs.len()
        );
        if let Some(on) = n.wifi {
            println!("set wifi to {on}: {:?}", set_radio(RadioKind::WiFi, on));
        }
        if let Some(on) = n.bluetooth {
            println!("set bluetooth to {on}: {:?}", set_radio(RadioKind::Bluetooth, on));
        }
        if let Some(o) = n.outputs.iter().find(|o| o.current) {
            println!("set output to the current one: {:?}", set_output(&o.id));
        }
    }
}
