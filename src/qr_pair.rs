use crate::adb;
use egui::ColorImage;
use mdns_sd::{ServiceDaemon, ServiceEvent};
use qrcode::{Color as QrColor, QrCode};
use rand::distributions::Alphanumeric;
use rand::{thread_rng, Rng};
use std::collections::HashSet;
use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::time::Duration;

#[derive(Debug, Clone)]
pub enum QrPairEvent {
    Status(String),
    Paired { ip_port: String },
    Connected { ip_port: String },
    Error(String),
}

pub struct QrPairSession {
    pub service_name: String,
    pub password: String,
    pub payload: String,
    pub qr_image: ColorImage,
    stop_flag: Arc<AtomicBool>,
    pub events: Receiver<QrPairEvent>,
}

impl QrPairSession {
    pub fn start(adb_path: Option<PathBuf>) -> Self {
        let mut rng = thread_rng();
        let suffix: String = (0..8)
            .map(|_| rng.sample(Alphanumeric) as char)
            .collect();
        let service_name = format!("studio-{suffix}");
        let password: String = (0..10)
            .map(|_| rng.sample(Alphanumeric) as char)
            .collect();

        // Android 11+ Wireless Debugging QR code format
        let payload = format!("WIFI:T:ADB;S:{service_name};P:{password};;");
        let qr_image = build_qr_image(&payload, 6, 3);

        let stop_flag = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel();

        if let Some(adb) = adb_path {
            spawn_mdns_pair_listener(
                adb,
                service_name.clone(),
                password.clone(),
                stop_flag.clone(),
                tx,
            );
        } else {
            let _ = tx.send(QrPairEvent::Error(
                "ADB binary not found. Install runtime first to enable QR pairing.".to_string(),
            ));
        }

        Self {
            service_name,
            password,
            payload,
            qr_image,
            stop_flag,
            events: rx,
        }
    }

    pub fn stop(&self) {
        self.stop_flag.store(true, Ordering::Relaxed);
    }
}

impl Drop for QrPairSession {
    fn drop(&mut self) {
        self.stop();
    }
}

fn build_qr_image(payload: &str, scale: usize, quiet_zone: usize) -> ColorImage {
    let code = match QrCode::new(payload.as_bytes()) {
        Ok(c) => c,
        Err(_) => return ColorImage::new([64, 64], egui::Color32::WHITE),
    };
    let width = code.width();
    let total = (width + quiet_zone * 2) * scale;
    let mut pixels = vec![egui::Color32::WHITE; total * total];

    for y in 0..width {
        for x in 0..width {
            if code[(x, y)] == QrColor::Dark {
                let px0 = (x + quiet_zone) * scale;
                let py0 = (y + quiet_zone) * scale;
                for dy in 0..scale {
                    for dx in 0..scale {
                        let idx = (py0 + dy) * total + (px0 + dx);
                        pixels[idx] = egui::Color32::from_rgb(12, 12, 16);
                    }
                }
            }
        }
    }

    ColorImage {
        size: [total, total],
        pixels,
    }
}

fn spawn_mdns_pair_listener(
    adb_path: PathBuf,
    _service_name: String,
    password: String,
    stop_flag: Arc<AtomicBool>,
    tx: Sender<QrPairEvent>,
) {
    std::thread::spawn(move || {
        let mdns = match ServiceDaemon::new() {
            Ok(d) => d,
            Err(e) => {
                let _ = tx.send(QrPairEvent::Error(format!(
                    "mDNS listener failed to start: {e}. Use Manual Pair Code below."
                )));
                return;
            }
        };

        let pair_rx = match mdns.browse("_adb-tls-pairing._tcp.local.") {
            Ok(r) => r,
            Err(e) => {
                let _ = tx.send(QrPairEvent::Error(format!(
                    "Failed browsing _adb-tls-pairing._tcp.local.: {e}"
                )));
                let _ = mdns.shutdown();
                return;
            }
        };

        let connect_rx = match mdns.browse("_adb-tls-connect._tcp.local.") {
            Ok(r) => r,
            Err(_) => {
                let _ = mdns.shutdown();
                return;
            }
        };

        let _ = tx.send(QrPairEvent::Status(
            "Listening on local Wi-Fi (mDNS)... Scan QR code on your Android device.".to_string(),
        ));

        let mut attempted_pair: HashSet<String> = HashSet::new();
        let mut paired_ips: HashSet<String> = HashSet::new();
        let mut connected_targets: HashSet<String> = HashSet::new();

        while !stop_flag.load(Ordering::Relaxed) {
            while let Ok(event) = pair_rx.try_recv() {
                if let ServiceEvent::ServiceResolved(info) = event {
                    if let Some(ip) = pick_preferred_ip(info.get_addresses()) {
                        let target = format!("{ip}:{}", info.get_port());
                        if attempted_pair.insert(target.clone()) {
                            let _ = tx.send(QrPairEvent::Status(format!(
                                "Discovered pairing endpoint {target}. Authenticating..."
                            )));
                            match adb::pair_device(&adb_path, &target, &password) {
                                Ok(_) => {
                                    paired_ips.insert(ip.to_string());
                                    let _ = tx.send(QrPairEvent::Paired {
                                        ip_port: target.clone(),
                                    });
                                    let _ = tx.send(QrPairEvent::Status(format!(
                                        "Paired with {target}! Waiting for wireless ADB connect port..."
                                    )));
                                }
                                Err(err) => {
                                    let _ = tx.send(QrPairEvent::Error(format!(
                                        "Pairing attempt with {target} failed: {err}"
                                    )));
                                }
                            }
                        }
                    }
                }
            }

            while let Ok(event) = connect_rx.try_recv() {
                if let ServiceEvent::ServiceResolved(info) = event {
                    if let Some(ip) = pick_preferred_ip(info.get_addresses()) {
                        let ip_str = ip.to_string();
                        if paired_ips.contains(&ip_str) {
                            let target = format!("{ip_str}:{}", info.get_port());
                            if connected_targets.insert(target.clone()) {
                                match adb::connect_device(&adb_path, &target) {
                                    Ok(_) => {
                                        let _ = tx.send(QrPairEvent::Connected {
                                            ip_port: target.clone(),
                                        });
                                        let _ = tx.send(QrPairEvent::Status(format!(
                                            "Connected wirelessly to {target}!"
                                        )));
                                    }
                                    Err(err) => {
                                        let _ = tx.send(QrPairEvent::Error(format!(
                                            "Paired, but auto-connect to {target} failed: {err}"
                                        )));
                                    }
                                }
                            }
                        }
                    }
                }
            }

            std::thread::sleep(Duration::from_millis(120));
        }

        let _ = mdns.shutdown();
    });
}

fn pick_preferred_ip(addrs: &HashSet<IpAddr>) -> Option<IpAddr> {
    addrs
        .iter()
        .find(|ip| ip.is_ipv4())
        .copied()
        .or_else(|| addrs.iter().next().copied())
}
