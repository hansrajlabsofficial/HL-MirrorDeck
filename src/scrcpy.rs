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

#[derive(Default)]
pub struct ScrcpyManager {
    next_id: u64,
    pub sessions: Vec<ScrcpySession>,
    pub global_logs: VecDeque<String>,
}

impl ScrcpyManager {
    pub fn push_log(&mut self, msg: impl Into<String>) {
        if self.global_logs.len() >= 300 {
            self.global_logs.pop_front();
        }
        let now = chrono::Local::now().format("%H:%M:%S");
        self.global_logs.push_back(format!("[{now}] {}", msg.into()));
    }

    pub fn poll_sessions(&mut self) {
        let mut finished = Vec::new();
        self.sessions.retain_mut(|sess| match sess.child.try_wait() {
            Ok(Some(status)) => {
                finished.push((
                    sess.id,
                    sess.device_name.clone(),
                    sess.mode.label(),
                    status.code(),
                ));
                false
            }
            Ok(None) => true,
            Err(e) => {
                finished.push((sess.id, sess.device_name.clone(), sess.mode.label(), None));
                let _ = e;
                false
            }
        });

        for (id, name, mode, code) in finished {
            self.push_log(format!(
                "Session #{id} ({mode} on {name}) exited (code: {:?}).",
                code
            ));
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

        let logs = Arc::new(Mutex::new(VecDeque::with_capacity(200)));
        if let Some(stdout) = child.stdout.take() {
            spawn_log_reader(stdout, logs.clone(), "OUT");
        }
        if let Some(stderr) = child.stderr.take() {
            spawn_log_reader(stderr, logs.clone(), "ERR");
        }

        self.push_log(format!("Started #{id}: {cmd_preview}"));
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
            self.push_log(format!(
                "Stopped session #{} ({} on {}).",
                sess.id,
                sess.mode.label(),
                sess.device_name
            ));
        }
    }

    pub fn stop_all(&mut self) {
        let count = self.sessions.len();
        for mut sess in self.sessions.drain(..) {
            let _ = sess.child.kill();
            let _ = sess.child.wait();
        }
        if count > 0 {
            self.push_log(format!("Stopped all {count} active Scrcpy stream(s)."));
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

