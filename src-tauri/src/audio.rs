use crate::state::{AppState, AudioAppSession, AudioTelemetry};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, StreamConfig};
use parking_lot::Mutex;
use rustfft::{num_complex::Complex, FftPlanner};
use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tracing::{error, info, warn};
use windows::core::{implement, Interface, PROPVARIANT, PWSTR};
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Media::Audio::{
    eConsole, eRender, ActivateAudioInterfaceAsync, IActivateAudioInterfaceAsyncOperation,
    IActivateAudioInterfaceCompletionHandler, IActivateAudioInterfaceCompletionHandler_Impl,
    IAudioCaptureClient, IAudioClient, IAudioSessionControl2, IAudioSessionManager2,
    IMMDeviceEnumerator, MMDeviceEnumerator, AUDCLNT_SHAREMODE_SHARED,
    AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM, AUDCLNT_STREAMFLAGS_LOOPBACK,
    AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, AUDIOCLIENT_ACTIVATION_PARAMS,
    AUDIOCLIENT_ACTIVATION_PARAMS_0, AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
    AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS, PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE,
    VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK, WAVEFORMATEX,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, BLOB, CLSCTX_ALL, COINIT_MULTITHREADED,
};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::System::Variant::VT_BLOB;

const FFT_SIZE: usize = 2048;
const SPECTRUM_BINS: usize = 64;
const TARGET_FRAME_TIME: Duration = Duration::from_micros(16_667); // ~60 Hz
const ENERGY_HISTORY_LEN: usize = 43; // ~0.72s rolling window at 60 Hz
const WAVE_FORMAT_IEEE_FLOAT_TAG: u16 = 3;

/// Lists available Windows WASAPI output devices usable for system audio loopback capture.
pub fn list_loopback_devices() -> Vec<String> {
    let host = cpal::default_host();
    match host.output_devices() {
        Ok(devices) => devices.filter_map(|d| d.name().ok()).collect(),
        Err(e) => {
            warn!("Failed to enumerate WASAPI output devices: {e}");
            Vec::new()
        }
    }
}

/// Lists running Windows applications that currently have an active audio session
/// via `IAudioSessionManager2` (e.g., `Spotify.exe`, browsers, players) for Process Loopback.
pub fn list_audio_apps() -> Vec<AudioAppSession> {
    let mut found: BTreeMap<String, AudioAppSession> = BTreeMap::new();
    let self_pid = std::process::id();

    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);

        let enumerator_res: windows::core::Result<IMMDeviceEnumerator> =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL);
        if let Ok(enumerator) = enumerator_res {
            if let Ok(device) = enumerator.GetDefaultAudioEndpoint(eRender, eConsole) {
                if let Ok(mgr) = device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) {
                    if let Ok(session_enum) = mgr.GetSessionEnumerator() {
                        let count = session_enum.GetCount().unwrap_or(0);
                        for idx in 0..count {
                            let Ok(ctrl) = session_enum.GetSession(idx) else {
                                continue;
                            };
                            let Ok(ctrl2) = ctrl.cast::<IAudioSessionControl2>() else {
                                continue;
                            };
                            let pid = ctrl2.GetProcessId().unwrap_or(0);
                            if pid == 0 || pid == self_pid {
                                continue;
                            }
                            if let Some(exe_name) = resolve_process_exe_name(pid) {
                                let key = exe_name.to_lowercase();
                                let display_name = prettify_exe_name(&exe_name);
                                found.entry(key).or_insert(AudioAppSession {
                                    pid,
                                    exe_name,
                                    display_name,
                                });
                            }
                        }
                    }
                }
            }
        }

        CoUninitialize();
    }

    found.into_values().collect()
}

fn resolve_process_exe_name(pid: u32) -> Option<String> {
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 512];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        );
        let _ = CloseHandle(handle);
        if ok.is_err() || len == 0 {
            return None;
        }
        let full = String::from_utf16_lossy(&buf[..len as usize]);
        let exe = std::path::Path::new(&full)
            .file_name()?
            .to_string_lossy()
            .to_string();
        if exe.is_empty() {
            None
        } else {
            Some(exe)
        }
    }
}

fn prettify_exe_name(exe: &str) -> String {
    let stem = exe
        .strip_suffix(".exe")
        .or_else(|| exe.strip_suffix(".EXE"))
        .unwrap_or(exe);
    match stem.to_lowercase().as_str() {
        "spotify" => "Spotify".to_string(),
        "chrome" => "Google Chrome".to_string(),
        "msedge" => "Microsoft Edge".to_string(),
        "firefox" => "Mozilla Firefox".to_string(),
        "brave" => "Brave Browser".to_string(),
        "opera" => "Opera".to_string(),
        "discord" => "Discord".to_string(),
        "tidal" => "TIDAL".to_string(),
        "applemusic" => "Apple Music".to_string(),
        "vlc" => "VLC Media Player".to_string(),
        "foobar2000" => "foobar2000".to_string(),
        _ => {
            let mut chars = stem.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => exe.to_string(),
            }
        }
    }
}

fn select_output_device(preferred_name: Option<&str>) -> Option<cpal::Device> {
    let host = cpal::default_host();
    if let Some(wanted) = preferred_name {
        if !wanted.trim().is_empty() {
            if let Ok(mut devices) = host.output_devices() {
                if let Some(found) = devices.find(|d| d.name().ok().as_deref() == Some(wanted)) {
                    return Some(found);
                }
            }
        }
    }
    host.default_output_device()
}

struct SampleRing {
    samples: VecDeque<f32>,
    max_len: usize,
}

impl SampleRing {
    fn new(max_len: usize) -> Self {
        Self {
            samples: VecDeque::with_capacity(max_len),
            max_len,
        }
    }

    fn push_mono(&mut self, value: f32) {
        if self.samples.len() >= self.max_len {
            self.samples.pop_front();
        }
        self.samples.push_back(value);
    }

    fn copy_latest(&self, out: &mut [f32]) -> usize {
        let available = self.samples.len();
        if available == 0 {
            out.fill(0.0);
            return 0;
        }
        let out_len = out.len();
        let n = out_len.min(available);
        let skip = available - n;
        for (dst, src) in out[out_len - n..]
            .iter_mut()
            .zip(self.samples.iter().skip(skip))
        {
            *dst = *src;
        }
        if n < out_len {
            out[..out_len - n].fill(0.0);
        }
        n
    }
}

/// COM completion handler for Windows 10/11 `ActivateAudioInterfaceAsync` Process Loopback.
#[implement(IActivateAudioInterfaceCompletionHandler)]
struct ProcessLoopbackHandler {
    tx: Mutex<Option<mpsc::Sender<windows::core::Result<IAudioClient>>>>,
}

impl IActivateAudioInterfaceCompletionHandler_Impl for ProcessLoopbackHandler_Impl {
    fn ActivateCompleted(
        &self,
        activateoperation: Option<&IActivateAudioInterfaceAsyncOperation>,
    ) -> windows::core::Result<()> {
        let result = (|| -> windows::core::Result<IAudioClient> {
            let op = activateoperation
                .ok_or_else(|| windows::core::Error::from(windows::Win32::Foundation::E_POINTER))?;
            let mut hr = windows::core::HRESULT(0);
            let mut iface = None;
            unsafe {
                op.GetActivateResult(&mut hr, &mut iface)?;
            }
            hr.ok()?;
            let unk = iface.ok_or_else(|| {
                windows::core::Error::from(windows::Win32::Foundation::E_NOINTERFACE)
            })?;
            unk.cast::<IAudioClient>()
        })();

        if let Some(tx) = self.tx.lock().take() {
            let _ = tx.send(result);
        }
        Ok(())
    }
}

/// Stack-owned VT_BLOB PROPVARIANT layout (never passed to PropVariantClear so stack buffer is safe).
#[repr(C)]
struct RawBlobPropVariant {
    vt: u16,
    w_reserved1: u16,
    w_reserved2: u16,
    w_reserved3: u16,
    blob: BLOB,
}

/// Active capture handle keeping either a Process Loopback worker thread or a cpal System stream alive.
enum CaptureHandle {
    #[allow(dead_code)]
    System(cpal::Stream),
    Process {
        stop: Arc<AtomicBool>,
        thread: Option<std::thread::JoinHandle<()>>,
    },
}

impl Drop for CaptureHandle {
    fn drop(&mut self) {
        if let CaptureHandle::Process { stop, thread } = self {
            stop.store(true, Ordering::SeqCst);
            if let Some(handle) = thread.take() {
                let _ = handle.join();
            }
        }
    }
}

/// Attempts to start Windows 10/11 Process Loopback (`AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK`)
/// for a specific target PID. Returns an error on unsupported OS builds or closed processes so
/// the supervisor can cleanly fall back to System WASAPI Loopback without crashing.
fn start_process_loopback(
    pid: u32,
    ring: Arc<Mutex<SampleRing>>,
) -> Result<(CaptureHandle, u32), String> {
    let sample_rate: u32 = 48_000;
    let stop = Arc::new(AtomicBool::new(false));
    let stop_clone = Arc::clone(&stop);
    let (ready_tx, ready_rx) = mpsc::channel::<Result<(), String>>();

    let thread = std::thread::Builder::new()
        .name(format!("lumaflow-proc-loopback-{pid}"))
        .spawn(move || {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            }

            let init_res = (|| -> Result<(IAudioClient, IAudioCaptureClient), String> {
                let mut params = AUDIOCLIENT_ACTIVATION_PARAMS {
                    ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
                    Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
                        ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                            TargetProcessId: pid,
                            ProcessLoopbackMode: PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE,
                        },
                    },
                };

                let raw_pv = RawBlobPropVariant {
                    vt: VT_BLOB.0,
                    w_reserved1: 0,
                    w_reserved2: 0,
                    w_reserved3: 0,
                    blob: BLOB {
                        cbSize: std::mem::size_of::<AUDIOCLIENT_ACTIVATION_PARAMS>() as u32,
                        pBlobData: (&mut params as *mut AUDIOCLIENT_ACTIVATION_PARAMS) as *mut u8,
                    },
                };

                let (act_tx, act_rx) = mpsc::channel();
                let handler: IActivateAudioInterfaceCompletionHandler = ProcessLoopbackHandler {
                    tx: Mutex::new(Some(act_tx)),
                }
                .into();

                let _op = unsafe {
                    ActivateAudioInterfaceAsync(
                        VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
                        &IAudioClient::IID,
                        Some(&raw_pv as *const RawBlobPropVariant as *const PROPVARIANT),
                        &handler,
                    )
                }
                .map_err(|e| format!("ActivateAudioInterfaceAsync selhalo: {e}"))?;

                let client = act_rx
                    .recv_timeout(Duration::from_secs(3))
                    .map_err(|_| "Timeout při aktivaci Process Loopback".to_string())?
                    .map_err(|e| format!("Process Loopback zamítnut systémem: {e}"))?;

                let wfx = WAVEFORMATEX {
                    wFormatTag: WAVE_FORMAT_IEEE_FLOAT_TAG,
                    nChannels: 2,
                    nSamplesPerSec: sample_rate,
                    nAvgBytesPerSec: sample_rate * 8,
                    nBlockAlign: 8,
                    wBitsPerSample: 32,
                    cbSize: 0,
                };

                unsafe {
                    client
                        .Initialize(
                            AUDCLNT_SHAREMODE_SHARED,
                            AUDCLNT_STREAMFLAGS_LOOPBACK
                                | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
                                | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
                            200_000, // 20 ms buffer
                            0,
                            &wfx,
                            None,
                        )
                        .map_err(|e| format!("IAudioClient::Initialize selhalo: {e}"))?;

                    let capture: IAudioCaptureClient = client
                        .GetService()
                        .map_err(|e| format!("GetService(IAudioCaptureClient) selhalo: {e}"))?;

                    client
                        .Start()
                        .map_err(|e| format!("IAudioClient::Start selhalo: {e}"))?;

                    Ok((client, capture))
                }
            })();

            let (client, capture) = match init_res {
                Ok(pair) => {
                    let _ = ready_tx.send(Ok(()));
                    pair
                }
                Err(err) => {
                    let _ = ready_tx.send(Err(err));
                    unsafe {
                        CoUninitialize();
                    }
                    return;
                }
            };

            while !stop_clone.load(Ordering::Relaxed) {
                let mut drained = false;
                loop {
                    let next_len = unsafe { capture.GetNextPacketSize().unwrap_or(0) };
                    if next_len == 0 {
                        break;
                    }
                    drained = true;
                    let mut data_ptr = std::ptr::null_mut();
                    let mut frames_avail = 0u32;
                    let mut flags = 0u32;
                    let hr = unsafe {
                        capture.GetBuffer(
                            &mut data_ptr,
                            &mut frames_avail,
                            &mut flags,
                            None,
                            None,
                        )
                    };
                    if hr.is_err() {
                        break;
                    }

                    // AUDCLNT_BUFFERFLAGS_SILENT = 0x2
                    let is_silent_flag = (flags & 0x2) != 0 || data_ptr.is_null();
                    {
                        let mut guard = ring.lock();
                        if is_silent_flag {
                            for _ in 0..frames_avail {
                                guard.push_mono(0.0);
                            }
                        } else {
                            let samples = unsafe {
                                std::slice::from_raw_parts(
                                    data_ptr as *const f32,
                                    (frames_avail as usize) * 2,
                                )
                            };
                            for frame in samples.chunks_exact(2) {
                                guard.push_mono((frame[0] + frame[1]) * 0.5);
                            }
                        }
                    }

                    unsafe {
                        let _ = capture.ReleaseBuffer(frames_avail);
                    }
                }

                if !drained {
                    std::thread::sleep(Duration::from_millis(6));
                }
            }

            unsafe {
                let _ = client.Stop();
                CoUninitialize();
            }
        })
        .map_err(|e| format!("Nepodařilo se spustit Process Loopback vlákno: {e}"))?;

    match ready_rx.recv_timeout(Duration::from_secs(4)) {
        Ok(Ok(())) => Ok((
            CaptureHandle::Process {
                stop,
                thread: Some(thread),
            },
            sample_rate,
        )),
        Ok(Err(e)) => {
            stop.store(true, Ordering::SeqCst);
            let _ = thread.join();
            Err(e)
        }
        Err(_) => {
            stop.store(true, Ordering::SeqCst);
            let _ = thread.join();
            Err("Timeout při inicializaci Process Loopback".to_string())
        }
    }
}

/// Resolves target PID for Process Loopback: prefers configured PID if still present,
/// or re-matches by executable name (`Spotify.exe`) if app was restarted.
fn resolve_target_pid(target_pid: Option<u32>, target_app: Option<&str>) -> Option<(u32, String)> {
    if let Some(pid) = target_pid {
        if let Some(exe) = resolve_process_exe_name(pid) {
            return Some((pid, prettify_exe_name(&exe)));
        }
    }
    if let Some(wanted_exe) = target_app {
        let wanted_low = wanted_exe.to_lowercase();
        let apps = list_audio_apps();
        if let Some(found) = apps
            .into_iter()
            .find(|a| a.exe_name.to_lowercase() == wanted_low)
        {
            return Some((found.pid, found.display_name));
        }
    }
    None
}

/// Spawns the dedicated WASAPI Loopback (System + Process Loopback) audio capture & 60 Hz FFT DSP thread.
pub fn spawn_audio_engine(state: Arc<AppState>) {
    std::thread::Builder::new()
        .name("lumaflow-audio-dsp".to_string())
        .spawn(move || {
            run_audio_supervisor(state);
        })
        .expect("failed to spawn audio DSP thread");
}

fn run_audio_supervisor(state: Arc<AppState>) {
    let mut planner = FftPlanner::<f32>::new();
    let fft = planner.plan_fft_forward(FFT_SIZE);

    let hann: Vec<f32> = (0..FFT_SIZE)
        .map(|i| {
            let phase = 2.0 * std::f32::consts::PI * i as f32 / (FFT_SIZE - 1) as f32;
            0.5 * (1.0 - phase.cos())
        })
        .collect();

    loop {
        let (preferred_device, target_pid, target_app) = {
            let cfg = state.config.read();
            (
                cfg.audio_device_name.clone(),
                cfg.audio_target_pid,
                cfg.audio_target_app.clone(),
            )
        };
        let active_revision = state.current_config_revision();

        let ring = Arc::new(Mutex::new(SampleRing::new(FFT_SIZE * 4)));
        let mut capture_mode = "system".to_string();
        let mut status_note: Option<String> = None;
        let mut display_source_name = String::new();
        let mut active_handle: Option<CaptureHandle> = None;
        let mut sample_rate: u32 = 48_000;

        // 1. If user chose a specific application, attempt Windows Process Loopback first
        if target_pid.is_some() || target_app.is_some() {
            if let Some((resolved_pid, app_label)) =
                resolve_target_pid(target_pid, target_app.as_deref())
            {
                match start_process_loopback(resolved_pid, Arc::clone(&ring)) {
                    Ok((handle, sr)) => {
                        info!("Windows Process Loopback active for '{app_label}' (PID {resolved_pid})");
                        active_handle = Some(handle);
                        sample_rate = sr;
                        capture_mode = "process".to_string();
                        display_source_name = format!("{app_label} (Process)");
                        status_note = None;
                    }
                    Err(err) => {
                        warn!("Process Loopback unavailable for {app_label}: {err}; falling back to system loopback");
                        capture_mode = "fallback".to_string();
                        status_note = Some(format!(
                            "Process Loopback pro {app_label} není dostupný — použit systémový loopback."
                        ));
                    }
                }
            } else {
                let label = target_app.as_deref().unwrap_or("vybraná aplikace");
                capture_mode = "fallback".to_string();
                status_note = Some(format!(
                    "Aplikace {label} neběží — dočasně použit systémový loopback."
                ));
            }
        }

        // 2. System WASAPI Loopback (default mode or graceful fallback)
        if active_handle.is_none() {
            let Some(device) = select_output_device(preferred_device.as_deref()) else {
                warn!("No WASAPI output device available for loopback; retrying in 2s");
                publish_inactive(&state, "Žádné výstupní zařízení");
                std::thread::sleep(Duration::from_secs(2));
                continue;
            };

            let device_name = device
                .name()
                .unwrap_or_else(|_| "Výchozí WASAPI Loopback".to_string());

            let supported_cfg = match device.default_output_config() {
                Ok(cfg) => cfg,
                Err(e) => {
                    error!("Failed to query WASAPI output config for {device_name}: {e}");
                    publish_inactive(&state, &device_name);
                    std::thread::sleep(Duration::from_secs(2));
                    continue;
                }
            };

            sample_rate = supported_cfg.sample_rate().0;
            let channels = supported_cfg.channels() as usize;
            let sample_format = supported_cfg.sample_format();
            let stream_config: StreamConfig = supported_cfg.into();
            let ring_cb = Arc::clone(&ring);

            let err_fn = |err| {
                warn!("WASAPI loopback stream error: {err}");
            };

            let stream_result = match sample_format {
                SampleFormat::F32 => device.build_input_stream(
                    &stream_config,
                    move |data: &[f32], _| {
                        let mut guard = ring_cb.lock();
                        for frame in data.chunks(channels.max(1)) {
                            let mono =
                                frame.iter().copied().sum::<f32>() / frame.len().max(1) as f32;
                            guard.push_mono(mono);
                        }
                    },
                    err_fn,
                    None,
                ),
                SampleFormat::I16 => device.build_input_stream(
                    &stream_config,
                    move |data: &[i16], _| {
                        let mut guard = ring_cb.lock();
                        for frame in data.chunks(channels.max(1)) {
                            let mono = frame
                                .iter()
                                .map(|&s| s as f32 / i16::MAX as f32)
                                .sum::<f32>()
                                / frame.len().max(1) as f32;
                            guard.push_mono(mono);
                        }
                    },
                    err_fn,
                    None,
                ),
                SampleFormat::U16 => device.build_input_stream(
                    &stream_config,
                    move |data: &[u16], _| {
                        let mut guard = ring_cb.lock();
                        for frame in data.chunks(channels.max(1)) {
                            let mono = frame
                                .iter()
                                .map(|&s| (s as f32 - 32768.0) / 32768.0)
                                .sum::<f32>()
                                / frame.len().max(1) as f32;
                            guard.push_mono(mono);
                        }
                    },
                    err_fn,
                    None,
                ),
                other => {
                    warn!("Unsupported WASAPI sample format: {other:?}");
                    publish_inactive(&state, &device_name);
                    std::thread::sleep(Duration::from_secs(2));
                    continue;
                }
            };

            let stream = match stream_result {
                Ok(s) => s,
                Err(e) => {
                    error!("Failed to open WASAPI loopback stream on {device_name}: {e}");
                    publish_inactive(&state, &device_name);
                    std::thread::sleep(Duration::from_secs(2));
                    continue;
                }
            };

            if let Err(e) = stream.play() {
                error!("Failed to start WASAPI loopback stream: {e}");
                publish_inactive(&state, &device_name);
                std::thread::sleep(Duration::from_secs(2));
                continue;
            }

            info!(
                "WASAPI system loopback active: '{device_name}' ({sample_rate} Hz, {channels} ch)"
            );
            display_source_name = device_name;
            active_handle = Some(CaptureHandle::System(stream));
        }

        let bin_hz = sample_rate as f32 / FFT_SIZE as f32;
        let log_edges = build_log_bin_edges(sample_rate, FFT_SIZE, SPECTRUM_BINS);

        let mut time_buf = vec![0.0f32; FFT_SIZE];
        let mut fft_buf = vec![Complex::new(0.0f32, 0.0f32); FFT_SIZE];
        let mut magnitudes = vec![0.0f32; FFT_SIZE / 2];
        let mut smooth_spectrum = vec![0.0f32; SPECTRUM_BINS];
        let mut smooth_bands = [0.0f32; 4];

        let mut energy_history: VecDeque<f32> = VecDeque::with_capacity(ENERGY_HISTORY_LEN);
        let mut last_beat_time = Instant::now() - Duration::from_secs(1);

        let mut agc_envelope = 0.12f32;
        let mut agc_gain = 1.0f32;
        let mut silence_frames: u32 = 60;

        let mut next_tick = Instant::now();

        loop {
            // Re-open capture if user changed output device or Process Loopback app target
            if state.current_config_revision() != active_revision {
                let (cur_dev, cur_pid, cur_app) = {
                    let cfg = state.config.read();
                    (
                        cfg.audio_device_name.clone(),
                        cfg.audio_target_pid,
                        cfg.audio_target_app.clone(),
                    )
                };
                if cur_dev != preferred_device || cur_pid != target_pid || cur_app != target_app {
                    info!("Audio source configuration changed; restarting loopback capture");
                    break;
                }
            }

            let sensitivity = state.config.read().audio_sensitivity.clamp(0.2, 3.0);

            {
                let guard = ring.lock();
                guard.copy_latest(&mut time_buf);
            }

            let mut sum_sq = 0.0f32;
            let mut peak = 0.0f32;
            for &s in &time_buf {
                sum_sq += s * s;
                let a = s.abs();
                if a > peak {
                    peak = a;
                }
            }
            let raw_rms = (sum_sq / FFT_SIZE as f32).sqrt().clamp(0.0, 1.0);

            const SILENCE_RMS_THRESHOLD: f32 = 0.0038;
            if raw_rms < SILENCE_RMS_THRESHOLD {
                silence_frames = silence_frames.saturating_add(1);
            } else {
                silence_frames = 0;
            }
            let is_silent = silence_frames >= 55;

            if raw_rms >= 0.015 {
                let env_alpha = if raw_rms > agc_envelope { 0.08 } else { 0.008 };
                agc_envelope += (raw_rms - agc_envelope) * env_alpha;
                let target_gain = (0.14 / agc_envelope.max(0.032)).clamp(0.75, 2.15);
                agc_gain += (target_gain - agc_gain) * 0.035;
            } else if is_silent {
                agc_gain += (1.0 - agc_gain) * 0.04;
            }

            let effective_gain = sensitivity * agc_gain;
            let rms = (raw_rms * 2.9 * effective_gain).clamp(0.0, 1.0);
            let peak_norm = (peak * effective_gain).clamp(0.0, 1.0);

            for i in 0..FFT_SIZE {
                fft_buf[i] = Complex::new(time_buf[i] * hann[i], 0.0);
            }
            fft.process(&mut fft_buf);

            let norm_factor = 2.0 / (FFT_SIZE as f32 * 0.5);
            for (i, c) in fft_buf.iter().take(FFT_SIZE / 2).enumerate() {
                magnitudes[i] = c.norm() * norm_factor;
            }

            let gate_scale = if raw_rms < SILENCE_RMS_THRESHOLD {
                0.0
            } else {
                1.0
            };
            let sub_bass_raw =
                band_energy(&magnitudes, bin_hz, 20.0, 60.0, 4.8 * effective_gain) * gate_scale;
            let bass_raw =
                band_energy(&magnitudes, bin_hz, 60.0, 150.0, 4.6 * effective_gain) * gate_scale;
            let mid_raw =
                band_energy(&magnitudes, bin_hz, 150.0, 2500.0, 6.2 * effective_gain) * gate_scale;
            let high_raw =
                band_energy(&magnitudes, bin_hz, 2500.0, 16000.0, 9.0 * effective_gain) * gate_scale;

            let raw_bands = [sub_bass_raw, bass_raw, mid_raw, high_raw];
            for i in 0..4 {
                let alpha = if raw_bands[i] > smooth_bands[i] {
                    0.58
                } else {
                    0.20
                };
                smooth_bands[i] += (raw_bands[i] - smooth_bands[i]) * alpha;
            }

            for (b, &(start_bin, end_bin)) in log_edges.iter().enumerate() {
                let mut max_m = 0.0f32;
                for &m in &magnitudes[start_bin..=end_bin] {
                    if m > max_m {
                        max_m = m;
                    }
                }
                let tilt = 1.0 + (b as f32 / SPECTRUM_BINS as f32) * 2.4;
                let db_scaled =
                    (((max_m * 18.5 * tilt * effective_gain).ln_1p() / 3.3) * gate_scale)
                        .clamp(0.0, 1.0);
                let alpha = if db_scaled > smooth_spectrum[b] {
                    0.62
                } else {
                    0.18
                };
                smooth_spectrum[b] += (db_scaled - smooth_spectrum[b]) * alpha;
            }

            let mut weighted_freq = 0.0f32;
            let mut total_mag = 0.0f32;
            for (i, &m) in magnitudes.iter().enumerate().skip(1) {
                let f = i as f32 * bin_hz;
                if f > 16_000.0 {
                    break;
                }
                weighted_freq += f * m;
                total_mag += m;
            }
            let spectral_centroid_hz = if total_mag > 1e-5 && !is_silent {
                weighted_freq / total_mag
            } else {
                0.0
            };

            let low_energy = sub_bass_raw * 0.55 + bass_raw * 0.35 + mid_raw * 0.10;
            let avg_energy = if energy_history.is_empty() {
                low_energy
            } else {
                energy_history.iter().sum::<f32>() / energy_history.len() as f32
            };
            let variance = if energy_history.is_empty() {
                0.0
            } else {
                energy_history
                    .iter()
                    .map(|e| (e - avg_energy).powi(2))
                    .sum::<f32>()
                    / energy_history.len() as f32
            };
            let std_dev = variance.sqrt();

            let now = Instant::now();
            let threshold = (avg_energy + std_dev * 1.02).max(0.095);
            let cooldown_ok = now.duration_since(last_beat_time) >= Duration::from_millis(130);
            let beat = !is_silent
                && raw_rms >= SILENCE_RMS_THRESHOLD * 1.35
                && cooldown_ok
                && low_energy > threshold
                && low_energy > avg_energy * 1.16;
            let beat_intensity = if beat {
                last_beat_time = now;
                ((low_energy - avg_energy) * 2.5).clamp(0.28, 1.0)
            } else {
                0.0
            };

            if energy_history.len() >= ENERGY_HISTORY_LEN {
                energy_history.pop_front();
            }
            energy_history.push_back(low_energy);

            let frame = AudioTelemetry {
                bands: smooth_bands,
                spectrum: smooth_spectrum.clone(),
                rms,
                raw_rms,
                peak: peak_norm,
                beat,
                beat_intensity,
                is_silent,
                spectral_centroid_hz,
                sample_rate,
                device_name: display_source_name.clone(),
                capture_mode: capture_mode.clone(),
                status_note: status_note.clone(),
                active: true,
            };

            *state.latest_audio.write() = frame.clone();
            let _ = state.audio_tx.send(frame);

            next_tick += TARGET_FRAME_TIME;
            let after = Instant::now();
            if next_tick > after {
                std::thread::sleep(next_tick - after);
            } else {
                next_tick = after;
            }
        }

        drop(active_handle);
    }
}

fn publish_inactive(state: &AppState, device_name: &str) {
    let frame = AudioTelemetry {
        device_name: device_name.to_string(),
        active: false,
        ..Default::default()
    };
    *state.latest_audio.write() = frame.clone();
    let _ = state.audio_tx.send(frame);
}

fn band_energy(magnitudes: &[f32], bin_hz: f32, low_hz: f32, high_hz: f32, gain: f32) -> f32 {
    let start = ((low_hz / bin_hz).floor() as usize).max(1);
    let end = ((high_hz / bin_hz).ceil() as usize).min(magnitudes.len().saturating_sub(1));
    if end < start {
        return 0.0;
    }
    let mut sum_sq = 0.0f32;
    for &m in &magnitudes[start..=end] {
        sum_sq += m * m;
    }
    let rms = (sum_sq / (end - start + 1) as f32).sqrt();
    ((rms * gain * 6.0).ln_1p() / 2.2).clamp(0.0, 1.0)
}

fn build_log_bin_edges(sample_rate: u32, fft_size: usize, bars: usize) -> Vec<(usize, usize)> {
    let min_hz = 24.0f32;
    let max_hz = (sample_rate as f32 * 0.48).min(16_000.0);
    let bin_hz = sample_rate as f32 / fft_size as f32;
    let max_bin = (fft_size / 2).saturating_sub(1);

    let log_min = min_hz.ln();
    let log_max = max_hz.ln();

    (0..bars)
        .map(|i| {
            let t0 = i as f32 / bars as f32;
            let t1 = (i + 1) as f32 / bars as f32;
            let f0 = (log_min + (log_max - log_min) * t0).exp();
            let f1 = (log_min + (log_max - log_min) * t1).exp();
            let b0 = ((f0 / bin_hz).floor() as usize).clamp(1, max_bin);
            let b1 = ((f1 / bin_hz).ceil() as usize).clamp(b0, max_bin);
            (b0, b1)
        })
        .collect()
}
