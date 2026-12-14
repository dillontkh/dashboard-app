//! Windows Core Audio volume, mute, default-device switching, and hot-swap notifications.

use super::com::{ComGuard, pwstr_to_string_and_free};
use crate::types::{AudioDevice, AudioDeviceKind, AudioState};
use std::fmt;
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Foundation::{ERROR_NOT_FOUND, PROPERTYKEY};
use windows::Win32::Media::Audio::Endpoints::{
    IAudioEndpointVolume, IAudioEndpointVolumeCallback, IAudioEndpointVolumeCallback_Impl,
};
use windows::Win32::Media::Audio::{
    AUDIO_VOLUME_NOTIFICATION_DATA, DEVICE_STATE, DEVICE_STATE_ACTIVE, EDataFlow, ERole, IMMDevice,
    IMMDeviceEnumerator, IMMNotificationClient, IMMNotificationClient_Impl, MMDeviceEnumerator,
    eCapture, eCommunications, eConsole, eMultimedia, eRender,
};
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, STGM_READ};
use windows_core::{GUID, HRESULT, HSTRING, IUnknown, IUnknown_Vtbl, PCWSTR, implement, interface};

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
    unsafe fn get_share_mode(&self, device_name: PCWSTR, mode: *mut core::ffi::c_void) -> HRESULT;
    unsafe fn set_share_mode(&self, device_name: PCWSTR, mode: *mut core::ffi::c_void) -> HRESULT;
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

fn get_device_id(device: &IMMDevice) -> Option<String> {
    // SAFETY: `device` is an active COM `IMMDevice`; `GetId` allocates a CoTaskMem `PWSTR`
    // that `pwstr_to_string_and_free` frees before returning.
    unsafe {
        let pwstr = device.GetId().ok()?;
        let id = pwstr_to_string_and_free(pwstr);
        if id.is_empty() { None } else { Some(id) }
    }
}

fn get_device_friendly_name(device: &IMMDevice) -> String {
    // SAFETY: `device` is a live COM object; `OpenPropertyStore` / `GetValue` initialize COM types
    // safely via `windows` wrappers.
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
    // SAFETY: Caller has initialized COM on the current thread via `ComGuard`.
    unsafe {
        CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
            .map_err(|e| format!("Failed to create IMMDeviceEnumerator: {e}"))
    }
}

fn default_endpoint_volume(
    enumerator: &IMMDeviceEnumerator,
) -> Result<IAudioEndpointVolume, String> {
    // SAFETY: `enumerator` is an initialized COM `IMMDeviceEnumerator` on the current thread.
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
    // SAFETY: `enumerator` and its enumerated `IMMDeviceCollection` / `IMMDevice` instances are
    // valid COM objects on this thread.
    let default_id = unsafe {
        enumerator
            .GetDefaultAudioEndpoint(flow, eConsole)
            .ok()
            .and_then(|dev| get_device_id(&dev))
    };

    // SAFETY: `enumerator` is an active COM `IMMDeviceEnumerator`; we only enumerate active endpoints.
    let Ok(collection) = (unsafe { enumerator.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE) })
    else {
        return Vec::new();
    };

    // SAFETY: `collection` is a valid `IMMDeviceCollection` obtained above.
    let count = unsafe { collection.GetCount().unwrap_or(0) };
    let mut devices = Vec::with_capacity(count as usize);

    for i in 0..count {
        // SAFETY: `i < count` is within `collection`'s element count.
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
    let _com = match ComGuard::new() {
        Ok(guard) => guard,
        Err(err) => {
            crate::app_log::log_line(&format!("get_audio_state COM init failed: {err}"));
            return AudioState::default();
        }
    };
    let enumerator = match create_enumerator() {
        Ok(e) => e,
        Err(err) => {
            crate::app_log::log_line(&format!("get_audio_state enumerator failed: {err}"));
            return AudioState::default();
        }
    };

    let (master_volume, is_muted) = match default_endpoint_volume(&enumerator) {
        Ok(vol) => {
            // SAFETY: `vol` is an activated `IAudioEndpointVolume` on this thread.
            unsafe {
                let raw = vol.GetMasterVolumeLevelScalar().unwrap_or(0.5);
                let level = if raw.is_finite() {
                    raw.clamp(0.0, 1.0)
                } else {
                    0.5
                };
                let muted = vol.GetMute().is_ok_and(windows_core::BOOL::as_bool);
                (level, muted)
            }
        }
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

pub fn set_default_audio_device(device_id: &str) -> Result<(), String> {
    if device_id.trim().is_empty() {
        return Err("Audio device ID cannot be empty".to_string());
    }

    let _com = ComGuard::new()?;
    let wide_id = HSTRING::from(device_id);
    let id_pcwstr = PCWSTR::from_raw(wide_id.as_ptr());

    // SAFETY: `ComGuard` initialized COM on this thread and `wide_id` stays alive across all
    // `IPolicyConfig::set_default_endpoint` calls.
    unsafe {
        let policy: IPolicyConfig = CoCreateInstance(&CLSID_POLICY_CONFIG_CLIENT, None, CLSCTX_ALL)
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

        if let Err(err) = std::thread::Builder::new()
            .name("xeneon-audio-ctrl".to_string())
            .spawn(move || {
                let _com = match ComGuard::new() {
                    Ok(guard) => guard,
                    Err(err) => {
                        crate::app_log::log_line(&format!(
                            "audio controller COM init failed: {err}"
                        ));
                        return;
                    }
                };
                let mut enumerator = create_enumerator().ok();
                let mut endpoint: Option<IAudioEndpointVolume> = enumerator
                    .as_ref()
                    .and_then(|e| default_endpoint_volume(e).ok());

                let apply_with_retry = |enumerator: &mut Option<IMMDeviceEnumerator>,
                                        endpoint: &mut Option<IAudioEndpointVolume>,
                                        op: &dyn Fn(
                    &IAudioEndpointVolume,
                )
                    -> windows_core::Result<()>| {
                    if let Some(ep) = endpoint.as_ref() {
                        if op(ep).is_ok() {
                            return;
                        }
                    }
                    *endpoint = enumerator
                        .as_ref()
                        .and_then(|e| default_endpoint_volume(e).ok());
                    let retry_ok = endpoint.as_ref().is_some_and(|ep| op(ep).is_ok());
                    if !retry_ok {
                        *endpoint = None;
                        *enumerator = create_enumerator().ok();
                    }
                };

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
                        let clamped = if level.is_finite() {
                            level.clamp(0.0, 1.0)
                        } else {
                            continue;
                        };
                        apply_with_retry(&mut enumerator, &mut endpoint, &|ep| {
                            // SAFETY: `ep` is an active `IAudioEndpointVolume` on this MTA thread.
                            unsafe { ep.SetMasterVolumeLevelScalar(clamped, std::ptr::null()) }
                        });
                    }

                    if let Some(muted) = mute {
                        apply_with_retry(&mut enumerator, &mut endpoint, &|ep| {
                            // SAFETY: `ep` is an active `IAudioEndpointVolume` on this MTA thread.
                            unsafe { ep.SetMute(muted, std::ptr::null()) }
                        });
                    }
                }
            })
        {
            crate::app_log::log_line(&format!("failed to spawn audio controller thread: {err}"));
        }

        Self { shared }
    }

    pub fn set_volume(&self, level: f32) {
        if !level.is_finite() {
            return;
        }
        let mut guard = self
            .shared
            .0
            .lock()
            .expect("audio controller mutex poisoned");
        guard.volume = Some(level.clamp(0.0, 1.0));
        self.shared.1.notify_one();
    }

    pub fn set_mute(&self, muted: bool) {
        let mut guard = self
            .shared
            .0
            .lock()
            .expect("audio controller mutex poisoned");
        guard.mute = Some(muted);
        self.shared.1.notify_one();
    }

    pub fn invalidate_cache(&self) {
        let mut guard = self
            .shared
            .0
            .lock()
            .expect("audio controller mutex poisoned");
        guard.invalidate_cache = true;
        self.shared.1.notify_one();
    }
}

impl Default for AudioController {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for AudioController {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AudioController").finish_non_exhaustive()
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
//
// Microsoft's Core Audio contract forbids blocking, acquiring locks that may
// contend, calling MMDevice/notification-registration APIs, or releasing final
// references to MMDevice objects inside `IMMNotificationClient` or
// `IAudioEndpointVolumeCallback` callbacks. Callbacks therefore only post
// lightweight messages; all COM registration, re-attachment, and teardown
// happens exclusively on the dedicated `xeneon-audio-watch` MTA thread.
// ---------------------------------------------------------------------------

const WATCHER_HEALTHY_INTERVAL: std::time::Duration = std::time::Duration::from_secs(30);
const WATCHER_RETRY_INTERVAL: std::time::Duration = std::time::Duration::from_millis(500);
const MAX_NO_DEVICE_RETRIES: u8 = 3;

/// Reason the watcher woke up. The subscriber re-fetches full state for any of
/// these, so the variants only exist for debugging/logging purposes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioWatchEvent {
    Volume,
    DefaultDevice,
    DeviceList,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum WatcherCommand {
    Reconcile { force: bool },
    DeviceChanged(Option<String>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EndpointError {
    NoDevice,
    Other,
}

impl EndpointError {
    fn from_hresult(hr: HRESULT) -> Self {
        if hr == HRESULT::from_win32(ERROR_NOT_FOUND.0) {
            Self::NoDevice
        } else {
            Self::Other
        }
    }
}

trait WatcherBackend {
    type Enumerator;
    type Endpoint;

    fn device_id(endpoint: &Self::Endpoint) -> &str;
    fn create_enumerator(&mut self) -> Result<Self::Enumerator, ()>;
    fn destroy_enumerator(&mut self, enumerator: Self::Enumerator);
    fn default_device_id(&mut self, enumerator: &Self::Enumerator)
    -> Result<String, EndpointError>;
    fn attach_default_endpoint(
        &mut self,
        enumerator: &Self::Enumerator,
    ) -> Result<Self::Endpoint, EndpointError>;
    fn detach_endpoint(&mut self, endpoint: Self::Endpoint);
    fn notify_state_refresh(&mut self);
}

struct AudioWatcherCore<B: WatcherBackend> {
    backend: B,
    enumerator: Option<B::Enumerator>,
    endpoint: Option<B::Endpoint>,
    no_device_retries: u8,
    last_error_other: bool,
}

impl<B: WatcherBackend> AudioWatcherCore<B> {
    fn new(backend: B) -> Self {
        Self {
            backend,
            enumerator: None,
            endpoint: None,
            no_device_retries: 0,
            last_error_other: false,
        }
    }

    fn detach_current_endpoint(&mut self) {
        if let Some(old) = self.endpoint.take() {
            self.backend.detach_endpoint(old);
        }
    }

    fn reset_enumerator(&mut self) {
        self.detach_current_endpoint();
        if let Some(old_enum) = self.enumerator.take() {
            self.backend.destroy_enumerator(old_enum);
        }
    }

    fn ensure_enumerator(&mut self) -> bool {
        if self.enumerator.is_some() {
            return true;
        }
        match self.backend.create_enumerator() {
            Ok(enumerator) => {
                self.enumerator = Some(enumerator);
                true
            }
            Err(()) => {
                self.last_error_other = true;
                false
            }
        }
    }

    fn reconcile(&mut self, force: bool) {
        self.last_error_other = false;

        if !self.ensure_enumerator() {
            return;
        }

        if !force {
            if let Some(current_ep) = self.endpoint.as_ref() {
                let current_id = B::device_id(current_ep).to_owned();
                let Some(enumerator) = self.enumerator.as_ref() else {
                    return;
                };
                match self.backend.default_device_id(enumerator) {
                    Ok(default_id) if default_id == current_id => {
                        self.no_device_retries = 0;
                        return;
                    }
                    Ok(_) => {}
                    Err(EndpointError::NoDevice) => {
                        self.detach_current_endpoint();
                        self.no_device_retries = self.no_device_retries.saturating_add(1);
                        self.backend.notify_state_refresh();
                        return;
                    }
                    Err(EndpointError::Other) => {
                        self.reset_enumerator();
                        if !self.ensure_enumerator() {
                            return;
                        }
                    }
                }
            }
        }

        let had_endpoint = self.endpoint.is_some();
        self.detach_current_endpoint();

        let Some(enumerator) = self.enumerator.as_ref() else {
            return;
        };
        match self.backend.attach_default_endpoint(enumerator) {
            Ok(new_ep) => {
                self.endpoint = Some(new_ep);
                self.no_device_retries = 0;
                self.backend.notify_state_refresh();
            }
            Err(EndpointError::NoDevice) => {
                self.no_device_retries = self.no_device_retries.saturating_add(1);
                if had_endpoint {
                    self.backend.notify_state_refresh();
                }
            }
            Err(EndpointError::Other) => {
                self.reset_enumerator();
                self.last_error_other = true;
            }
        }
    }

    fn handle_commands(&mut self, commands: impl IntoIterator<Item = WatcherCommand>) {
        let mut force = false;
        let attached_id = self.endpoint.as_ref().map(|ep| B::device_id(ep).to_owned());

        for cmd in commands {
            match cmd {
                WatcherCommand::Reconcile { force: f } => force |= f,
                WatcherCommand::DeviceChanged(changed_id) => {
                    let matches_attached = match (&attached_id, &changed_id) {
                        (Some(cur), Some(id)) => cur == id,
                        (Some(_), None) => true,
                        (None, _) => false,
                    };
                    if matches_attached {
                        force = true;
                    }
                }
            }
        }

        // Fresh external device activity may clear an earlier transient NoDevice state.
        self.no_device_retries = 0;
        self.reconcile(force);
    }

    fn next_poll_interval(&self) -> std::time::Duration {
        if self.enumerator.is_none() || self.last_error_other {
            return WATCHER_RETRY_INTERVAL;
        }
        if self.endpoint.is_none() && self.no_device_retries < MAX_NO_DEVICE_RETRIES {
            return WATCHER_RETRY_INTERVAL;
        }
        WATCHER_HEALTHY_INTERVAL
    }

    fn shutdown(&mut self) {
        self.reset_enumerator();
    }
}

impl<B: WatcherBackend> Drop for AudioWatcherCore<B> {
    fn drop(&mut self) {
        self.shutdown();
    }
}

struct ComAttachedEndpoint {
    device_id: String,
    // Drop the activated endpoint volume before its parent `IMMDevice`.
    volume: IAudioEndpointVolume,
    _device: IMMDevice,
}

struct ComWatcherBackend {
    app_tx: tokio::sync::mpsc::UnboundedSender<AudioWatchEvent>,
    volume_cb: IAudioEndpointVolumeCallback,
    device_client: IMMNotificationClient,
}

impl WatcherBackend for ComWatcherBackend {
    type Enumerator = IMMDeviceEnumerator;
    type Endpoint = ComAttachedEndpoint;

    fn device_id(endpoint: &Self::Endpoint) -> &str {
        &endpoint.device_id
    }

    fn create_enumerator(&mut self) -> Result<Self::Enumerator, ()> {
        let enumerator = create_enumerator().map_err(|err| {
            crate::app_log::log_line(&format!("audio watcher enumerator creation failed: {err}"));
        })?;
        // SAFETY: `self.device_client` is a valid COM object implementing `IMMNotificationClient`
        // registered on the watcher's MTA thread.
        unsafe {
            enumerator
                .RegisterEndpointNotificationCallback(&self.device_client)
                .map_err(|err| {
                    crate::app_log::log_line(&format!(
                        "audio watcher RegisterEndpointNotificationCallback failed: {err}"
                    ));
                })?;
        }
        Ok(enumerator)
    }

    fn destroy_enumerator(&mut self, enumerator: Self::Enumerator) {
        // SAFETY: Unregistering on the watcher thread outside any notification callback
        // prevents COM deadlocks and releases the enumerator's reference to `device_client`.
        unsafe {
            let _ = enumerator.UnregisterEndpointNotificationCallback(&self.device_client);
        }
    }

    fn default_device_id(
        &mut self,
        enumerator: &Self::Enumerator,
    ) -> Result<String, EndpointError> {
        // SAFETY: `enumerator` is an active `IMMDeviceEnumerator` initialized on this MTA thread.
        let device = unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eConsole) }
            .map_err(|e| EndpointError::from_hresult(e.code()))?;
        get_device_id(&device).ok_or(EndpointError::Other)
    }

    fn attach_default_endpoint(
        &mut self,
        enumerator: &Self::Enumerator,
    ) -> Result<Self::Endpoint, EndpointError> {
        // SAFETY: `enumerator` and `device` are active Core Audio COM objects on this MTA thread,
        // and `self.volume_cb` implements `IAudioEndpointVolumeCallback`.
        unsafe {
            let device = enumerator
                .GetDefaultAudioEndpoint(eRender, eConsole)
                .map_err(|e| EndpointError::from_hresult(e.code()))?;
            let device_id = get_device_id(&device).ok_or(EndpointError::Other)?;
            let volume = device
                .Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None)
                .map_err(|e| EndpointError::from_hresult(e.code()))?;
            volume
                .RegisterControlChangeNotify(&self.volume_cb)
                .map_err(|e| EndpointError::from_hresult(e.code()))?;

            Ok(ComAttachedEndpoint {
                device_id,
                volume,
                _device: device,
            })
        }
    }

    fn detach_endpoint(&mut self, endpoint: Self::Endpoint) {
        // SAFETY: Unregistering on the watcher thread outside any callback before dropping
        // `IAudioEndpointVolume` and `IMMDevice` avoids re-entrancy deadlocks.
        unsafe {
            let _ = endpoint
                .volume
                .UnregisterControlChangeNotify(&self.volume_cb);
        }
    }

    fn notify_state_refresh(&mut self) {
        let _ = self.app_tx.send(AudioWatchEvent::Volume);
    }
}

fn pcwstr_to_option(pwstr: &PCWSTR) -> Option<String> {
    if pwstr.is_null() {
        return None;
    }
    // SAFETY: Core Audio passes a valid NUL-terminated UTF-16 string for the duration of the callback.
    unsafe { pwstr.to_string().ok() }.filter(|s| !s.is_empty())
}

fn run_audio_watcher_loop(tx: tokio::sync::mpsc::UnboundedSender<AudioWatchEvent>) {
    let (cmd_tx, cmd_rx) = std::sync::mpsc::channel::<WatcherCommand>();
    let volume_cb: IAudioEndpointVolumeCallback =
        VolumeNotificationClient { tx: tx.clone() }.into();
    let device_client: IMMNotificationClient = DeviceNotificationClient {
        app_tx: tx.clone(),
        cmd_tx,
    }
    .into();

    let mut core = AudioWatcherCore::new(ComWatcherBackend {
        app_tx: tx.clone(),
        volume_cb,
        device_client,
    });
    core.reconcile(false);

    while !tx.is_closed() {
        let timeout = core.next_poll_interval();
        match cmd_rx.recv_timeout(timeout) {
            Ok(first) => {
                let mut batch = vec![first];
                while let Ok(next) = cmd_rx.try_recv() {
                    batch.push(next);
                }
                core.handle_commands(batch);
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                if !tx.is_closed() {
                    core.reconcile(false);
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }

    core.shutdown();
}

/// Watches the default render endpoint and pushes an event whenever anything
/// relevant changes. Runs until the channel receiver is dropped.
pub fn run_audio_watcher(tx: tokio::sync::mpsc::UnboundedSender<AudioWatchEvent>) {
    let Ok(_com) = ComGuard::new() else {
        return;
    };
    // Run the watcher in an inner function so every COM interface is unregistered
    // and dropped before `ComGuard::drop` calls `CoUninitialize`.
    run_audio_watcher_loop(tx);
}

#[implement(IAudioEndpointVolumeCallback)]
struct VolumeNotificationClient {
    tx: tokio::sync::mpsc::UnboundedSender<AudioWatchEvent>,
}

impl IAudioEndpointVolumeCallback_Impl for VolumeNotificationClient_Impl {
    fn OnNotify(&self, _pnotify: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> windows_core::Result<()> {
        // Notifications arrive on audio threads; just signal, no COM work or locks here.
        let _ = self.tx.send(AudioWatchEvent::Volume);
        Ok(())
    }
}

#[implement(IMMNotificationClient)]
struct DeviceNotificationClient {
    app_tx: tokio::sync::mpsc::UnboundedSender<AudioWatchEvent>,
    cmd_tx: std::sync::mpsc::Sender<WatcherCommand>,
}

impl IMMNotificationClient_Impl for DeviceNotificationClient_Impl {
    fn OnDeviceStateChanged(
        &self,
        pwstrdeviceid: &windows_core::PCWSTR,
        _dwnewstate: DEVICE_STATE,
    ) -> windows_core::Result<()> {
        let _ = self
            .cmd_tx
            .send(WatcherCommand::DeviceChanged(pcwstr_to_option(
                pwstrdeviceid,
            )));
        let _ = self.app_tx.send(AudioWatchEvent::DeviceList);
        Ok(())
    }

    fn OnDeviceAdded(&self, _pwstrdeviceid: &windows_core::PCWSTR) -> windows_core::Result<()> {
        let _ = self.cmd_tx.send(WatcherCommand::Reconcile { force: false });
        let _ = self.app_tx.send(AudioWatchEvent::DeviceList);
        Ok(())
    }

    fn OnDeviceRemoved(&self, pwstrdeviceid: &windows_core::PCWSTR) -> windows_core::Result<()> {
        let _ = self
            .cmd_tx
            .send(WatcherCommand::DeviceChanged(pcwstr_to_option(
                pwstrdeviceid,
            )));
        let _ = self.app_tx.send(AudioWatchEvent::DeviceList);
        Ok(())
    }

    fn OnDefaultDeviceChanged(
        &self,
        flow: EDataFlow,
        role: ERole,
        _pwstrdefaultdeviceid: &windows_core::PCWSTR,
    ) -> windows_core::Result<()> {
        if flow == eRender {
            let _ = self.cmd_tx.send(WatcherCommand::Reconcile { force: false });
            if role == eConsole {
                let _ = self.app_tx.send(AudioWatchEvent::DefaultDevice);
            }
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    #[derive(Debug, PartialEq, Eq)]
    enum Op {
        CreateEnumerator,
        DestroyEnumerator(u32),
        Attach(String),
        Detach(String),
        Refresh,
    }

    #[derive(Default)]
    struct MockBackend {
        ops: Vec<Op>,
        next_enum_id: u32,
        create_enum_results: VecDeque<Result<(), ()>>,
        default_id_results: VecDeque<Result<String, EndpointError>>,
        attach_results: VecDeque<Result<String, EndpointError>>,
    }

    impl WatcherBackend for MockBackend {
        type Enumerator = u32;
        type Endpoint = String;

        fn device_id(endpoint: &Self::Endpoint) -> &str {
            endpoint.as_str()
        }

        fn create_enumerator(&mut self) -> Result<Self::Enumerator, ()> {
            self.ops.push(Op::CreateEnumerator);
            if let Some(res) = self.create_enum_results.pop_front() {
                res?;
            }
            self.next_enum_id += 1;
            Ok(self.next_enum_id)
        }

        fn destroy_enumerator(&mut self, enumerator: Self::Enumerator) {
            self.ops.push(Op::DestroyEnumerator(enumerator));
        }

        fn default_device_id(
            &mut self,
            _enumerator: &Self::Enumerator,
        ) -> Result<String, EndpointError> {
            self.default_id_results
                .pop_front()
                .unwrap_or_else(|| Ok("dev-1".to_string()))
        }

        fn attach_default_endpoint(
            &mut self,
            _enumerator: &Self::Enumerator,
        ) -> Result<Self::Endpoint, EndpointError> {
            let res = self
                .attach_results
                .pop_front()
                .unwrap_or_else(|| Ok("dev-1".to_string()));
            if let Ok(id) = &res {
                self.ops.push(Op::Attach(id.clone()));
            }
            res
        }

        fn detach_endpoint(&mut self, endpoint: Self::Endpoint) {
            self.ops.push(Op::Detach(endpoint));
        }

        fn notify_state_refresh(&mut self) {
            self.ops.push(Op::Refresh);
        }
    }

    #[test]
    fn watcher_reattaches_only_when_default_changes_or_attached_device_changes_state() {
        let mut backend = MockBackend::default();
        backend.attach_results.push_back(Ok("dev-1".to_string()));
        backend
            .default_id_results
            .push_back(Ok("dev-1".to_string()));
        backend
            .default_id_results
            .push_back(Ok("dev-2".to_string()));
        backend.attach_results.push_back(Ok("dev-2".to_string()));
        backend.attach_results.push_back(Ok("dev-2".to_string()));

        let mut core = AudioWatcherCore::new(backend);
        core.reconcile(false);
        assert_eq!(core.next_poll_interval(), WATCHER_HEALTHY_INTERVAL);

        // Unrelated device state change and unchanged default check must not churn registration.
        core.handle_commands([
            WatcherCommand::DeviceChanged(Some("other-mic".to_string())),
            WatcherCommand::Reconcile { force: false },
        ]);

        // Switching default to dev-2 detaches dev-1 and attaches dev-2.
        core.handle_commands([
            WatcherCommand::Reconcile { force: false },
            WatcherCommand::Reconcile { force: false },
        ]);

        // State change on the currently attached device forces re-attachment even with same ID.
        core.handle_commands([WatcherCommand::DeviceChanged(Some("dev-2".to_string()))]);

        core.shutdown();

        assert_eq!(
            core.backend.ops,
            vec![
                Op::CreateEnumerator,
                Op::Attach("dev-1".to_string()),
                Op::Refresh,
                Op::Detach("dev-1".to_string()),
                Op::Attach("dev-2".to_string()),
                Op::Refresh,
                Op::Detach("dev-2".to_string()),
                Op::Attach("dev-2".to_string()),
                Op::Refresh,
                Op::Detach("dev-2".to_string()),
                Op::DestroyEnumerator(1),
            ]
        );
    }

    #[test]
    fn watcher_retries_transient_no_device_then_backs_off_until_event() {
        let mut backend = MockBackend::default();
        backend
            .attach_results
            .push_back(Err(EndpointError::NoDevice));
        backend
            .attach_results
            .push_back(Err(EndpointError::NoDevice));
        backend
            .attach_results
            .push_back(Err(EndpointError::NoDevice));
        backend.attach_results.push_back(Ok("dev-1".to_string()));

        let mut core = AudioWatcherCore::new(backend);
        core.reconcile(false);
        assert_eq!(core.next_poll_interval(), WATCHER_RETRY_INTERVAL);

        core.reconcile(false);
        assert_eq!(core.next_poll_interval(), WATCHER_RETRY_INTERVAL);

        // After MAX_NO_DEVICE_RETRIES consecutive misses, back off to healthy interval.
        core.reconcile(false);
        assert_eq!(core.next_poll_interval(), WATCHER_HEALTHY_INTERVAL);

        // Device arrival command clears retry state and attaches immediately.
        core.handle_commands([WatcherCommand::Reconcile { force: false }]);
        assert_eq!(core.next_poll_interval(), WATCHER_HEALTHY_INTERVAL);
        assert_eq!(core.endpoint.as_deref(), Some("dev-1"));
    }

    #[test]
    fn watcher_recreates_enumerator_after_com_error() {
        let mut backend = MockBackend::default();
        backend.attach_results.push_back(Ok("dev-1".to_string()));
        backend
            .default_id_results
            .push_back(Err(EndpointError::Other));
        backend.attach_results.push_back(Ok("dev-2".to_string()));

        let mut core = AudioWatcherCore::new(backend);
        core.reconcile(false);
        core.reconcile(false);
        core.shutdown();

        assert_eq!(
            core.backend.ops,
            vec![
                Op::CreateEnumerator,
                Op::Attach("dev-1".to_string()),
                Op::Refresh,
                Op::Detach("dev-1".to_string()),
                Op::DestroyEnumerator(1),
                Op::CreateEnumerator,
                Op::Attach("dev-2".to_string()),
                Op::Refresh,
                Op::Detach("dev-2".to_string()),
                Op::DestroyEnumerator(2),
            ]
        );
    }

    #[test]
    fn com_watcher_registers_and_unregisters_cleanly_on_mta_thread() {
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let handle = std::thread::spawn(move || {
            let _com = ComGuard::new().expect("MTA COM init should succeed");
            let (cmd_tx, _cmd_rx) = std::sync::mpsc::channel();
            let volume_cb: IAudioEndpointVolumeCallback =
                VolumeNotificationClient { tx: tx.clone() }.into();
            let device_client: IMMNotificationClient = DeviceNotificationClient {
                app_tx: tx.clone(),
                cmd_tx,
            }
            .into();

            let mut core = AudioWatcherCore::new(ComWatcherBackend {
                app_tx: tx,
                volume_cb,
                device_client,
            });
            core.reconcile(false);
            core.reconcile(true);
            core.shutdown();
        });
        handle.join().expect("COM watcher thread should not panic");
    }
}
