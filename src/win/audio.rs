use crate::types::{AudioDevice, AudioDeviceKind, AudioState};
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Foundation::{PROPERTYKEY, RPC_E_CHANGED_MODE};
use windows::Win32::Media::Audio::Endpoints::{
    IAudioEndpointVolume, IAudioEndpointVolumeCallback, IAudioEndpointVolumeCallback_Impl,
};
use windows::Win32::Media::Audio::{
    AUDIO_VOLUME_NOTIFICATION_DATA, DEVICE_STATE, DEVICE_STATE_ACTIVE, EDataFlow, ERole,
    IMMDevice, IMMDeviceEnumerator, IMMNotificationClient, IMMNotificationClient_Impl,
    MMDeviceEnumerator, eCapture, eCommunications, eConsole, eMultimedia, eRender,
};
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
    CoUninitialize, STGM_READ,
};
use windows_core::{GUID, HRESULT, HSTRING, IUnknown, IUnknown_Vtbl, PCWSTR, PWSTR, implement, interface};

// Undocumented Windows Core Audio policy configuration COM interface used to switch default audio endpoints.
const CLSID_POLICY_CONFIG_CLIENT: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);

#[interface("f8679f50-850a-41cf-9c72-430f290290c8")]
unsafe trait IPolicyConfig: IUnknown {
    unsafe fn get_mix_format(
        &self,
        device_name: PCWSTR,
        format: *mut *mut core::ffi::c_void,
    ) -> HRESULT;
    unsafe fn get_device_format(
        &self,
        device_name: PCWSTR,
        default: i32,
        format: *mut *mut core::ffi::c_void,
    ) -> HRESULT;
    unsafe fn reset_device_format(&self, device_name: PCWSTR) -> HRESULT;
    unsafe fn set_device_format(
        &self,
        device_name: PCWSTR,
        endpoint_format: *mut core::ffi::c_void,
        mix_format: *mut core::ffi::c_void,
    ) -> HRESULT;
    unsafe fn get_processing_period(
        &self,
        device_name: PCWSTR,
        default: i32,
        default_period: *mut i64,
        min_period: *mut i64,
    ) -> HRESULT;
    unsafe fn set_processing_period(&self, device_name: PCWSTR, period: *mut i64) -> HRESULT;
    unsafe fn get_share_mode(
        &self,
        device_name: PCWSTR,
        mode: *mut core::ffi::c_void,
    ) -> HRESULT;
    unsafe fn set_share_mode(
        &self,
        device_name: PCWSTR,
        mode: *mut core::ffi::c_void,
    ) -> HRESULT;
    unsafe fn get_property_value(
        &self,
        device_name: PCWSTR,
        store_type: i32,
        key: *const PROPERTYKEY,
        value: *mut PROPVARIANT,
    ) -> HRESULT;
    unsafe fn set_property_value(
        &self,
        device_name: PCWSTR,
        store_type: i32,
        key: *const PROPERTYKEY,
        value: *const PROPVARIANT,
    ) -> HRESULT;
    unsafe fn set_default_endpoint(&self, device_id: PCWSTR, role: ERole) -> HRESULT;
    unsafe fn set_endpoint_visibility(&self, device_id: PCWSTR, visible: i32) -> HRESULT;
}

struct ComGuard {
    should_uninit: bool,
}

impl ComGuard {
    fn new() -> Result<Self, String> {
        unsafe {
            let hr = CoInitializeEx(None, COINIT_MULTITHREADED);
            if hr.is_ok() {
                Ok(Self { should_uninit: true })
            } else if hr == RPC_E_CHANGED_MODE {
                Ok(Self {
                    should_uninit: false,
                })
            } else {
                Err(format!("CoInitializeEx failed: {hr:?}"))
            }
        }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            unsafe {
                CoUninitialize();
            }
        }
    }
}

fn pwstr_to_string_and_free(pwstr: PWSTR) -> String {
    if pwstr.is_null() {
        return String::new();
    }
    unsafe {
        let s = pwstr.to_string().unwrap_or_default();
        CoTaskMemFree(Some(pwstr.0 as *const core::ffi::c_void));
        s
    }
}

fn get_device_id(device: &IMMDevice) -> Option<String> {
    unsafe {
        let pwstr = device.GetId().ok()?;
        let id = pwstr_to_string_and_free(pwstr);
        if id.is_empty() { None } else { Some(id) }
    }
}

fn get_device_friendly_name(device: &IMMDevice) -> String {
    unsafe {
        let Ok(store) = device.OpenPropertyStore(STGM_READ) else {
            return String::from("Unknown Audio Device");
        };
        let Ok(prop) = store.GetValue(&PKEY_Device_FriendlyName) else {
            return String::from("Unknown Audio Device");
        };
        let name = prop.to_string();
        if name.trim().is_empty() {
            String::from("Unknown Audio Device")
        } else {
            name
        }
    }
}

fn create_enumerator() -> Result<IMMDeviceEnumerator, String> {
    unsafe {
        CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
            .map_err(|e| format!("Failed to create IMMDeviceEnumerator: {e}"))
    }
}

fn default_endpoint_volume(enumerator: &IMMDeviceEnumerator) -> Result<IAudioEndpointVolume, String> {
    unsafe {
        let endpoint = enumerator
            .GetDefaultAudioEndpoint(eRender, eConsole)
            .map_err(|e| format!("GetDefaultAudioEndpoint failed: {e}"))?;
        endpoint
            .Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None)
            .map_err(|e| format!("Activate IAudioEndpointVolume failed: {e}"))
    }
}

fn enumerate_devices(
    enumerator: &IMMDeviceEnumerator,
    flow: EDataFlow,
    kind: AudioDeviceKind,
) -> Vec<AudioDevice> {
    let default_id = unsafe {
        enumerator
            .GetDefaultAudioEndpoint(flow, eConsole)
            .ok()
            .and_then(|dev| get_device_id(&dev))
    };

    let Ok(collection) = (unsafe { enumerator.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE) }) else {
        return Vec::new();
    };

    let count = unsafe { collection.GetCount().unwrap_or(0) };
    let mut devices = Vec::with_capacity(count as usize);

    for i in 0..count {
        let Ok(device) = (unsafe { collection.Item(i) }) else {
            continue;
        };
        let Some(id) = get_device_id(&device) else {
            continue;
        };
        let name = get_device_friendly_name(&device);
        let is_default = default_id.as_deref() == Some(id.as_str());
        devices.push(AudioDevice {
            id,
            name,
            is_default,
            kind,
        });
    }

    devices
}

pub fn get_audio_state() -> AudioState {
    let Ok(_com) = ComGuard::new() else {
        return AudioState::default();
    };
    let Ok(enumerator) = create_enumerator() else {
        return AudioState::default();
    };

    let (master_volume, is_muted) = match default_endpoint_volume(&enumerator) {
        Ok(vol) => unsafe {
            let level = vol.GetMasterVolumeLevelScalar().unwrap_or(0.5).clamp(0.0, 1.0);
            let muted = vol.GetMute().map(|b| b.as_bool()).unwrap_or(false);
            (level, muted)
        },
        Err(_) => (0.5, false),
    };

    let playback_devices = enumerate_devices(&enumerator, eRender, AudioDeviceKind::Playback);
    let recording_devices = enumerate_devices(&enumerator, eCapture, AudioDeviceKind::Recording);

    AudioState {
        master_volume,
        is_muted,
        playback_devices,
        recording_devices,
    }
}

#[allow(dead_code)]
pub fn set_master_volume(level: f32) -> Result<(), String> {
    let _com = ComGuard::new()?;
    let enumerator = create_enumerator()?;
    let endpoint_vol = default_endpoint_volume(&enumerator)?;
    let clamped = level.clamp(0.0, 1.0);

    unsafe {
        endpoint_vol
            .SetMasterVolumeLevelScalar(clamped, std::ptr::null())
            .map_err(|e| format!("SetMasterVolumeLevelScalar failed: {e}"))
    }
}

#[allow(dead_code)]
pub fn set_mute(muted: bool) -> Result<(), String> {
    let _com = ComGuard::new()?;
    let enumerator = create_enumerator()?;
    let endpoint_vol = default_endpoint_volume(&enumerator)?;

    unsafe {
        endpoint_vol
            .SetMute(muted, std::ptr::null())
            .map_err(|e| format!("SetMute failed: {e}"))
    }
}

pub fn set_default_audio_device(device_id: &str) -> Result<(), String> {
    if device_id.trim().is_empty() {
        return Err("Audio device ID cannot be empty".to_string());
    }

    let _com = ComGuard::new()?;
    let wide_id = HSTRING::from(device_id);
    let id_pcwstr = PCWSTR::from_raw(wide_id.as_ptr());

    unsafe {
        let policy: IPolicyConfig =
            CoCreateInstance(&CLSID_POLICY_CONFIG_CLIENT, None, CLSCTX_ALL)
                .map_err(|e| format!("Failed to create IPolicyConfig client: {e}"))?;

        for role in [eConsole, eMultimedia, eCommunications] {
            policy
                .set_default_endpoint(id_pcwstr, role)
                .ok()
                .map_err(|e| format!("SetDefaultEndpoint failed for role {role:?}: {e}"))?;
        }
    }

    Ok(())
}

#[derive(Default)]
struct PendingAudioControl {
    volume: Option<f32>,
    mute: Option<bool>,
    invalidate_cache: bool,
    shutdown: bool,
}

/// Persistent COM background controller that coalesces high-frequency volume slider drags
/// without re-initializing COM or spawning tasks on every frame.
pub struct AudioController {
    shared: std::sync::Arc<(std::sync::Mutex<PendingAudioControl>, std::sync::Condvar)>,
}

impl AudioController {
    pub fn new() -> Self {
        let shared = std::sync::Arc::new((
            std::sync::Mutex::new(PendingAudioControl::default()),
            std::sync::Condvar::new(),
        ));
        let worker_shared = std::sync::Arc::clone(&shared);

        std::thread::Builder::new()
            .name("xeneon-audio-ctrl".to_string())
            .spawn(move || {
                let Ok(_com) = ComGuard::new() else {
                    return;
                };
                let mut enumerator = create_enumerator().ok();
                let mut endpoint: Option<IAudioEndpointVolume> = enumerator
                    .as_ref()
                    .and_then(|e| default_endpoint_volume(e).ok());

                loop {
                    let (vol, mute, invalidate, shutdown) = {
                        let Ok(mut guard) = worker_shared.0.lock() else {
                            break;
                        };
                        while guard.volume.is_none()
                            && guard.mute.is_none()
                            && !guard.invalidate_cache
                            && !guard.shutdown
                        {
                            guard = match worker_shared.1.wait(guard) {
                                Ok(g) => g,
                                Err(_) => return,
                            };
                        }
                        let out = (
                            guard.volume.take(),
                            guard.mute.take(),
                            guard.invalidate_cache,
                            guard.shutdown,
                        );
                        guard.invalidate_cache = false;
                        out
                    };

                    if shutdown {
                        break;
                    }

                    if invalidate {
                        endpoint = None;
                    }

                    if enumerator.is_none() {
                        enumerator = create_enumerator().ok();
                    }
                    if endpoint.is_none() {
                        endpoint = enumerator
                            .as_ref()
                            .and_then(|e| default_endpoint_volume(e).ok());
                    }

                    if let Some(level) = vol {
                        let clamped = level.clamp(0.0, 1.0);
                        let mut applied = false;
                        if let Some(ep) = &endpoint {
                            if unsafe {
                                ep.SetMasterVolumeLevelScalar(clamped, std::ptr::null())
                                    .is_ok()
                            } {
                                applied = true;
                            }
                        }
                        if !applied {
                            endpoint = enumerator
                                .as_ref()
                                .and_then(|e| default_endpoint_volume(e).ok());
                            if let Some(ep) = &endpoint {
                                let _ = unsafe {
                                    ep.SetMasterVolumeLevelScalar(clamped, std::ptr::null())
                                };
                            }
                        }
                    }

                    if let Some(muted) = mute {
                        let mut applied = false;
                        if let Some(ep) = &endpoint {
                            if unsafe { ep.SetMute(muted, std::ptr::null()).is_ok() } {
                                applied = true;
                            }
                        }
                        if !applied {
                            endpoint = enumerator
                                .as_ref()
                                .and_then(|e| default_endpoint_volume(e).ok());
                            if let Some(ep) = &endpoint {
                                let _ = unsafe { ep.SetMute(muted, std::ptr::null()) };
                            }
                        }
                    }
                }
            })
            .ok();

        Self { shared }
    }

    pub fn set_volume(&self, level: f32) {
        if let Ok(mut guard) = self.shared.0.lock() {
            guard.volume = Some(level.clamp(0.0, 1.0));
            self.shared.1.notify_one();
        }
    }

    pub fn set_mute(&self, muted: bool) {
        if let Ok(mut guard) = self.shared.0.lock() {
            guard.mute = Some(muted);
            self.shared.1.notify_one();
        }
    }

    pub fn invalidate_cache(&self) {
        if let Ok(mut guard) = self.shared.0.lock() {
            guard.invalidate_cache = true;
            self.shared.1.notify_one();
        }
    }
}

impl Drop for AudioController {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.shared.0.lock() {
            guard.shutdown = true;
            self.shared.1.notify_one();
        }
    }
}

// ---------------------------------------------------------------------------
// Event-driven audio watcher
//
// Instead of polling Windows for the current audio state, we register two COM
// notification objects and let the OS push changes to us:
//
//   * IAudioEndpointVolumeCallback  -> master volume / mute changes on the
//     current default render endpoint (fires for changes made anywhere:
//     keyboard keys, tray, other apps).
//   * IMMNotificationClient         -> device add/remove/state changes and
//     default-endpoint switches.
// ---------------------------------------------------------------------------

/// Reason the watcher woke up. The subscriber re-fetches full state for any of
/// these, so the variants only exist for debugging/logging purposes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioWatchEvent {
    VolumeChanged,
    DefaultDeviceChanged,
    DeviceListChanged,
}

struct WatcherInner {
    enumerator: Option<IMMDeviceEnumerator>,
    endpoint: Option<IAudioEndpointVolume>,
    volume_cb: Option<IAudioEndpointVolumeCallback>,
    device_client: Option<IMMNotificationClient>,
}

impl Default for WatcherInner {
    fn default() -> Self {
        Self {
            enumerator: None,
            endpoint: None,
            volume_cb: None,
            device_client: None,
        }
    }
}

struct AudioWatcherShared {
    tx: tokio::sync::mpsc::UnboundedSender<AudioWatchEvent>,
    inner: std::sync::Mutex<WatcherInner>,
}

/// (Re-)attaches the volume notification to the current default render endpoint.
/// Unregisters any previous callback first so the stale endpoint stops firing.
fn attach_default_volume_callback(shared: &std::sync::Arc<AudioWatcherShared>) {
    let Ok(mut inner) = shared.inner.lock() else {
        return;
    };
    let Some(enumerator) = &inner.enumerator else {
        return;
    };

    let new_endpoint = default_endpoint_volume(enumerator).ok();

    if let (Some(old_endpoint), Some(cb)) = (&inner.endpoint, &inner.volume_cb) {
        unsafe {
            old_endpoint.UnregisterControlChangeNotify(cb).ok();
        }
    }

    if new_endpoint.is_some() {
        if inner.volume_cb.is_none() {
            inner.volume_cb = Some(
                VolumeNotificationClient {
                    shared: std::sync::Arc::clone(shared),
                }
                .into(),
            );
        }
        if let (Some(endpoint), Some(cb)) = (&new_endpoint, &inner.volume_cb) {
            unsafe {
                endpoint.RegisterControlChangeNotify(cb).ok();
            }
        }
    }

    inner.endpoint = new_endpoint;
}

/// Watches the default render endpoint and pushes an event whenever anything
/// relevant changes. Runs until the channel receiver is dropped.
pub fn run_audio_watcher(tx: tokio::sync::mpsc::UnboundedSender<AudioWatchEvent>) {
    let Ok(_com) = ComGuard::new() else {
        return;
    };

    let shared = std::sync::Arc::new(AudioWatcherShared {
        tx,
        inner: std::sync::Mutex::new(WatcherInner::default()),
    });

    {
        let Ok(mut inner) = shared.inner.lock() else {
            return;
        };
        match create_enumerator() {
            Ok(enumerator) => {
                let client: IMMNotificationClient = DeviceNotificationClient {
                    shared: std::sync::Arc::clone(&shared),
                }
                .into();
                unsafe {
                    enumerator.RegisterEndpointNotificationCallback(&client).ok();
                }
                inner.device_client = Some(client);
                inner.enumerator = Some(enumerator);
            }
            Err(_) => return,
        }
    }
    attach_default_volume_callback(&shared);

    // Park until the subscriber goes away. Callbacks keep firing on their own
    // COM threads while we hold the COM references alive.
    while !shared.tx.is_closed() {
        std::thread::park_timeout(std::time::Duration::from_secs(30));
    }
}

#[implement(IAudioEndpointVolumeCallback)]
struct VolumeNotificationClient {
    shared: std::sync::Arc<AudioWatcherShared>,
}

impl IAudioEndpointVolumeCallback_Impl for VolumeNotificationClient_Impl {
    fn OnNotify(&self, _pnotify: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> windows_core::Result<()> {
        // Notifications arrive on audio threads; just signal, no COM work here.
        let _ = self.shared.tx.send(AudioWatchEvent::VolumeChanged);
        Ok(())
    }
}

#[implement(IMMNotificationClient)]
struct DeviceNotificationClient {
    shared: std::sync::Arc<AudioWatcherShared>,
}

impl IMMNotificationClient_Impl for DeviceNotificationClient_Impl {
    fn OnDeviceStateChanged(
        &self,
        _pwstrdeviceid: &windows_core::PCWSTR,
        _dwnewstate: DEVICE_STATE,
    ) -> windows_core::Result<()> {
        let _ = self.shared.tx.send(AudioWatchEvent::DeviceListChanged);
        Ok(())
    }

    fn OnDeviceAdded(&self, _pwstrdeviceid: &windows_core::PCWSTR) -> windows_core::Result<()> {
        let _ = self.shared.tx.send(AudioWatchEvent::DeviceListChanged);
        Ok(())
    }

    fn OnDeviceRemoved(&self, _pwstrdeviceid: &windows_core::PCWSTR) -> windows_core::Result<()> {
        let _ = self.shared.tx.send(AudioWatchEvent::DeviceListChanged);
        Ok(())
    }

    fn OnDefaultDeviceChanged(
        &self,
        flow: EDataFlow,
        role: ERole,
        _pwstrdefaultdeviceid: &windows_core::PCWSTR,
    ) -> windows_core::Result<()> {
        if flow == eRender && role == eConsole {
            // Move the volume callback over to the new default endpoint.
            attach_default_volume_callback(&self.shared);
            let _ = self.shared.tx.send(AudioWatchEvent::DefaultDeviceChanged);
        }
        Ok(())
    }

    fn OnPropertyValueChanged(
        &self,
        _pwstrdeviceid: &windows_core::PCWSTR,
        _key: &PROPERTYKEY,
    ) -> windows_core::Result<()> {
        Ok(())
    }
}
