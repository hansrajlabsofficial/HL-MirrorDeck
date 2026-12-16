use crate::config::{AudioSettings, CameraSettings, MirrorSettings};
use crate::runtime::hidden_command;
use std::collections::VecDeque;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Child, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Instant;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamMode {
    ScreenMirror,
    AudioOnly,
    CameraStream,
    GamingMirror,
}

impl StreamMode {
    pub fn label(&self) -> &'static str {
        match self {
            Self::ScreenMirror => "Screen Mirror",
            Self::AudioOnly => "Audio Forward",
            Self::CameraStream => "Camera Stream",
            Self::GamingMirror => "Gaming Deck",
        }
    }
}

pub struct ScrcpySession {
    pub id: u64,
    pub serial: String,
    pub device_name: String,
    pub mode: StreamMode,
    pub window_title: String,
    pub started_at: Instant,
    pub child: Child,
    pub logs: Arc<Mutex<VecDeque<String>>>,
}

#[derive(Debug, Clone)]
pub enum StreamLifecycleKind {
    Started,
    Stopped,
    Exited(Option<i32>),
}

#[derive(Debug, Clone)]
pub struct StreamLifecycleEvent {
    pub id: u64,
    pub serial: String,
    pub device_name: String,
    pub mode_label: &'static str,
    pub kind: StreamLifecycleKind,
    pub duration_secs: u64,
    pub detail: String,
}

#[derive(Default)]
pub struct ScrcpyManager {
    next_id: u64,
    pub sessions: Vec<ScrcpySession>,
    pub global_logs: VecDeque<String>,
    pending_events: Vec<StreamLifecycleEvent>,
    #[cfg(windows)]
    job_handle: Option<isize>,
}

impl Drop for ScrcpyManager {
    fn drop(&mut self) {
        self.stop_all();
        #[cfg(windows)]
        if let Some(raw) = self.job_handle.take() {
            unsafe {
                windows_sys::Win32::Foundation::CloseHandle(
                    raw as windows_sys::Win32::Foundation::HANDLE,
                );
            }
        }
    }
}

impl ScrcpyManager {
    pub fn push_log(&mut self, msg: impl Into<String>) {
        if self.global_logs.len() >= 300 {
            self.global_logs.pop_front();
        }
        let now = chrono::Local::now().format("%H:%M:%S");
        self.global_logs.push_back(format!("[{now}] {}", msg.into()));
    }

    pub fn drain_events(&mut self) -> Vec<StreamLifecycleEvent> {
        std::mem::take(&mut self.pending_events)
    }

    fn collect_log_tail(logs: &Arc<Mutex<VecDeque<String>>>, max_lines: usize) -> String {
        let Ok(guard) = logs.lock() else {
            return String::new();
        };
        let len = guard.len();
        let skip = len.saturating_sub(max_lines);
        guard.iter().skip(skip).cloned().collect::<Vec<_>>().join("\n")
    }

    pub fn poll_sessions(&mut self) {
        let mut finished = Vec::new();
        self.sessions.retain_mut(|sess| match sess.child.try_wait() {
            Ok(Some(status)) => {
                finished.push((
                    sess.id,
                    sess.serial.clone(),
                    sess.device_name.clone(),
                    sess.mode.label(),
                    status.code(),
                    sess.started_at.elapsed().as_secs(),
                    Self::collect_log_tail(&sess.logs, 12),
                ));
                false
            }
            Ok(None) => true,
            Err(_) => {
                finished.push((
                    sess.id,
                    sess.serial.clone(),
                    sess.device_name.clone(),
                    sess.mode.label(),
                    None,
                    sess.started_at.elapsed().as_secs(),
                    Self::collect_log_tail(&sess.logs, 12),
                ));
                false
            }
        });

        for (id, serial, name, mode, code, duration_secs, detail) in finished {
            self.push_log(format!(
                "Session #{id} ({mode} on {name}) exited (code: {:?}).",
                code
            ));
            self.pending_events.push(StreamLifecycleEvent {
                id,
                serial,
                device_name: name,
                mode_label: mode,
                kind: StreamLifecycleKind::Exited(code),
                duration_secs,
                detail,
            });
        }
    }

    pub fn launch_session(
        &mut self,
        scrcpy_path: &Path,
        serial: &str,
        device_name: &str,
        mode: StreamMode,
        mirror: &MirrorSettings,
        audio: &AudioSettings,
        camera: &CameraSettings,
    ) -> Result<u64, String> {
        self.next_id += 1;
        let id = self.next_id;
        let window_title = format!("HL-MirrorDeck | {} | {}", device_name, mode.label());

        let args = build_scrcpy_args(serial, &window_title, mode, mirror, audio, camera);
        let cmd_preview = format!("scrcpy {}", args.join(" "));

        let mut cmd = hidden_command(scrcpy_path);
        cmd.args(&args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        let mut child = cmd
            .spawn()
            .map_err(|e| format!("Failed to start scrcpy: {e}"))?;

        #[cfg(windows)]
        self.assign_child_to_kill_job(&child);

        let logs = Arc::new(Mutex::new(VecDeque::with_capacity(200)));
        if let Some(stdout) = child.stdout.take() {
            spawn_log_reader(stdout, logs.clone(), "OUT");
        }
        if let Some(stderr) = child.stderr.take() {
            spawn_log_reader(stderr, logs.clone(), "ERR");
        }

        self.push_log(format!("Started #{id}: {cmd_preview}"));
        self.pending_events.push(StreamLifecycleEvent {
            id,
            serial: serial.to_string(),
            device_name: device_name.to_string(),
            mode_label: mode.label(),
            kind: StreamLifecycleKind::Started,
            duration_secs: 0,
            detail: cmd_preview,
        });
        self.sessions.push(ScrcpySession {
            id,
            serial: serial.to_string(),
            device_name: device_name.to_string(),
            mode,
            window_title,
            started_at: Instant::now(),
            child,
            logs,
        });

        Ok(id)
    }

    pub fn stop_session(&mut self, id: u64) {
        if let Some(pos) = self.sessions.iter().position(|s| s.id == id) {
            let mut sess = self.sessions.remove(pos);
            let _ = sess.child.kill();
            let _ = sess.child.wait();
            let duration_secs = sess.started_at.elapsed().as_secs();
            let detail = Self::collect_log_tail(&sess.logs, 8);
            self.push_log(format!(
                "Stopped session #{} ({} on {}).",
                sess.id,
                sess.mode.label(),
                sess.device_name
            ));
            self.pending_events.push(StreamLifecycleEvent {
                id: sess.id,
                serial: sess.serial,
                device_name: sess.device_name,
                mode_label: sess.mode.label(),
                kind: StreamLifecycleKind::Stopped,
                duration_secs,
                detail,
            });
        }
    }

    pub fn stop_all(&mut self) {
        let count = self.sessions.len();
        for mut sess in self.sessions.drain(..) {
            let _ = sess.child.kill();
            let _ = sess.child.wait();
            let duration_secs = sess.started_at.elapsed().as_secs();
            let detail = Self::collect_log_tail(&sess.logs, 8);
            self.pending_events.push(StreamLifecycleEvent {
                id: sess.id,
                serial: sess.serial,
                device_name: sess.device_name,
                mode_label: sess.mode.label(),
                kind: StreamLifecycleKind::Stopped,
                duration_secs,
                detail,
            });
        }
        if count > 0 {
            self.push_log(format!("Stopped all {count} active Scrcpy stream(s)."));
        }
    }

    #[cfg(windows)]
    fn assign_child_to_kill_job(&mut self, child: &Child) {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Foundation::HANDLE;
        use windows_sys::Win32::System::JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
            SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
            JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        };

        unsafe {
            if self.job_handle.is_none() {
                let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
                if !job.is_null() {
                    let mut info = std::mem::zeroed::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>();
                    info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                    SetInformationJobObject(
                        job,
                        JobObjectExtendedLimitInformation,
                        &info as *const _ as *const core::ffi::c_void,
                        std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                    );
                    self.job_handle = Some(job as isize);
                }
            }
            if let Some(raw_job) = self.job_handle {
                let proc_handle = child.as_raw_handle() as HANDLE;
                AssignProcessToJobObject(raw_job as HANDLE, proc_handle);
            }
        }
    }
}

/// Closes any lingering `"HL-MirrorDeck | "` Scrcpy mirror windows on full launcher exit.
pub fn close_orphaned_mirrordeck_scrcpy_windows() {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::{CloseHandle, HWND, LPARAM};
        use windows_sys::Win32::System::Threading::{OpenProcess, TerminateProcess, PROCESS_TERMINATE};
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            EnumWindows, GetWindowTextW, GetWindowThreadProcessId, PostMessageW, WM_CLOSE,
        };

        unsafe extern "system" fn cb(hwnd: HWND, _lparam: LPARAM) -> i32 {
            let mut buf = [0u16; 256];
            let len = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
            if len > 0 {
                let title = String::from_utf16_lossy(&buf[..len as usize]);
                if title.starts_with("HL-MirrorDeck |") {
                    PostMessageW(hwnd, WM_CLOSE, 0, 0);
                    let mut pid: u32 = 0;
                    GetWindowThreadProcessId(hwnd, &mut pid);
                    if pid != 0 && pid != std::process::id() {
                        let proc = OpenProcess(PROCESS_TERMINATE, 0, pid);
                        if !proc.is_null() {
                            TerminateProcess(proc, 0);
                            CloseHandle(proc);
                        }
                    }
                }
            }
            1
        }

        unsafe {
            EnumWindows(Some(cb), 0);
        }
    }
}

fn spawn_log_reader<R: std::io::Read + Send + 'static>(
    reader: R,
    logs: Arc<Mutex<VecDeque<String>>>,
    tag: &'static str,
) {
    std::thread::spawn(move || {
        let buf = BufReader::new(reader);
        for line in buf.lines().map_while(Result::ok) {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Ok(mut guard) = logs.lock() {
                if guard.len() >= 200 {
                    guard.pop_front();
                }
                guard.push_back(format!("[{tag}] {trimmed}"));
            }
        }
    });
}

pub fn build_scrcpy_args(
    serial: &str,
    window_title: &str,
    mode: StreamMode,
    mirror: &MirrorSettings,
    audio: &AudioSettings,
    camera: &CameraSettings,
) -> Vec<String> {
    let mut args = vec![
        "-s".to_string(),
        serial.to_string(),
        "--window-title".to_string(),
        window_title.to_string(),
    ];

    match mode {
        StreamMode::ScreenMirror | StreamMode::GamingMirror => {
            if mirror.otg_hid_only && !serial.contains(':') {
                args.push("--otg".to_string());
                return args;
            }
            args.push(format!("--video-bit-rate={}M", mirror.video_bitrate_mbps.max(1)));
            if mirror.max_size > 0 {
                args.push(format!("--max-size={}", mirror.max_size));
            }
            if mirror.max_fps > 0 {
                args.push(format!("--max-fps={}", mirror.max_fps));
            }
            args.push(format!("--video-codec={}", mirror.video_codec.as_arg()));
            if mirror.display_buffer_ms > 0 {
                args.push(format!("--video-buffer={}", mirror.display_buffer_ms));
            }
            if mirror.turn_screen_off {
                args.push("--turn-screen-off".to_string());
            }
            if mirror.stay_awake {
                args.push("--stay-awake".to_string());
            }
            if mirror.show_touches || mode == StreamMode::GamingMirror {
                if mirror.show_touches {
                    args.push("--show-touches".to_string());
                }
            }
            if mirror.always_on_top {
                args.push("--always-on-top".to_string());
            }
            if mirror.fullscreen {
                args.push("--fullscreen".to_string());
            }
            if mirror.borderless {
                args.push("--window-borderless".to_string());
            }
            if mirror.power_off_on_close {
                args.push("--power-off-on-close".to_string());
            }

            append_audio_args(&mut args, audio);
        }
        StreamMode::AudioOnly => {
            args.push("--no-video".to_string());
            let mut forced_audio = audio.clone();
            forced_audio.enabled = true;
            append_audio_args(&mut args, &forced_audio);
        }
        StreamMode::CameraStream => {
            args.push("--video-source=camera".to_string());
            args.push(format!("--camera-facing={}", camera.facing.as_arg()));
            let res = camera.resolution.trim();
            if !res.is_empty() && !res.eq_ignore_ascii_case("auto") {
                args.push(format!("--camera-size={res}"));
            }
            if camera.fps > 0 {
                args.push(format!("--camera-fps={}", camera.fps));
            }
            if camera.high_speed {
                args.push("--camera-high-speed".to_string());
            }
            if !camera.orientation_lock.eq_ignore_ascii_case("auto")
                && !camera.orientation_lock.trim().is_empty()
            {
                args.push(format!("--capture-orientation={}", camera.orientation_lock));
            }
            if mirror.always_on_top {
                args.push("--always-on-top".to_string());
            }
            if camera.with_audio {
                let mut cam_audio = audio.clone();
                cam_audio.enabled = true;
                append_audio_args(&mut args, &cam_audio);
            } else {
                args.push("--no-audio".to_string());
            }
        }
    }

    args
}

fn append_audio_args(args: &mut Vec<String>, audio: &AudioSettings) {
    if !audio.enabled {
        args.push("--no-audio".to_string());
        return;
    }
    args.push(format!("--audio-source={}", audio.source.as_arg()));
    args.push(format!("--audio-codec={}", audio.codec.as_arg()));
    args.push(format!("--audio-bit-rate={}K", audio.bitrate_kbps.max(32)));
    if audio.buffer_ms != 50 {
        args.push(format!("--audio-buffer={}", audio.buffer_ms));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_camera_stream_args() {
        let mirror = MirrorSettings::default();
        let audio = AudioSettings::default();
        let camera = CameraSettings::default();
        let args = build_scrcpy_args(
            "192.168.1.40:5555",
            "HL-MirrorDeck | Pixel | Camera",
            StreamMode::CameraStream,
            &mirror,
            &audio,
            &camera,
        );
        assert!(args.contains(&"--video-source=camera".to_string()));
        assert!(args.contains(&"--camera-facing=back".to_string()));
        assert!(args.contains(&"--camera-size=1920x1080".to_string()));
    }

    #[test]
    fn builds_audio_only_args() {
        let mirror = MirrorSettings::default();
        let mut audio = AudioSettings::default();
        audio.enabled = false; // AudioOnly mode should force audio enabled
        let camera = CameraSettings::default();
        let args = build_scrcpy_args(
            "ABC123",
            "HL-MirrorDeck | Audio",
            StreamMode::AudioOnly,
            &mirror,
            &audio,
            &camera,
        );
        assert!(args.contains(&"--no-video".to_string()));
        assert!(!args.contains(&"--no-audio".to_string()));
    }
}

