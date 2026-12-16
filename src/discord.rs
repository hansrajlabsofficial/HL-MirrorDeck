use crate::adb::AdbDevice;
use crate::scrcpy::{StreamLifecycleEvent, StreamLifecycleKind};
use serde::Serialize;
use std::sync::mpsc::Sender;
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct FeedbackReport {
    pub user_name: String,
    pub device_model: String,
    pub category: String,
    pub issue_details: String,
    pub include_diagnostics: bool,
    pub scrcpy_version: String,
    pub adb_version: String,
}

#[derive(Debug, Clone)]
pub enum DiscordEvent {
    FeedbackSent(Result<String, String>),
    TestSent(Result<String, String>),
    AlertLogged {
        summary: String,
        ok: bool,
    },
}

#[derive(Serialize)]
struct WebhookPayload<'a> {
    username: &'a str,
    embeds: Vec<WebhookEmbed<'a>>,
}

#[derive(Serialize)]
struct WebhookEmbed<'a> {
    title: String,
    description: String,
    color: u32,
    fields: Vec<EmbedField<'a>>,
    footer: EmbedFooter<'a>,
    timestamp: String,
}

#[derive(Serialize)]
struct EmbedField<'a> {
    name: &'a str,
    value: String,
    inline: bool,
}

#[derive(Serialize)]
struct EmbedFooter<'a> {
    text: &'a str,
}

pub fn is_valid_discord_webhook_url(url: &str) -> bool {
    let trimmed = url.trim();
    trimmed.starts_with("https://discord.com/api/webhooks/")
        || trimmed.starts_with("https://ptb.discord.com/api/webhooks/")
        || trimmed.starts_with("https://canary.discord.com/api/webhooks/")
        || trimmed.starts_with("https://discordapp.com/api/webhooks/")
}

fn post_webhook_json<T: Serialize>(url: &str, payload: &T) -> Result<(), String> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return Err("No Discord webhook URL configured.".to_string());
    }
    if !is_valid_discord_webhook_url(trimmed) {
        return Err("Invalid Discord webhook URL format.".to_string());
    }

    let client = reqwest::blocking::Client::builder()
        .user_agent("HL-MirrorDeck/1.0")
        .timeout(Duration::from_secs(12))
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))?;

    let resp = client
        .post(trimmed)
        .json(payload)
        .send()
        .map_err(|e| format!("Failed to reach Discord (offline?): {e}"))?;

    if resp.status().is_success() {
        Ok(())
    } else {
        let status = resp.status();
        let body = resp.text().unwrap_or_default();
        Err(format!("Discord webhook HTTP {status}: {body}"))
    }
}

pub fn send_feedback_async(webhook_url: String, report: FeedbackReport, tx: Sender<DiscordEvent>) {
    std::thread::spawn(move || {
        let mut fields = vec![
            EmbedField {
                name: "User Name",
                value: report.user_name.clone(),
                inline: true,
            },
            EmbedField {
                name: "Device Model",
                value: if report.device_model.trim().is_empty() {
                    "Not Specified".to_string()
                } else {
                    report.device_model.clone()
                },
                inline: true,
            },
            EmbedField {
                name: "Category",
                value: report.category.clone(),
                inline: true,
            },
        ];

        if report.include_diagnostics {
            fields.push(EmbedField {
                name: "Environment",
                value: format!(
                    "App: v{}\nOS: {}\nScrcpy: {}\nADB: {}",
                    env!("CARGO_PKG_VERSION"),
                    std::env::consts::OS,
                    if report.scrcpy_version.is_empty() {
                        "N/A"
                    } else {
                        &report.scrcpy_version
                    },
                    if report.adb_version.is_empty() {
                        "N/A"
                    } else {
                        &report.adb_version
                    }
                ),
                inline: false,
            });
        }

        let payload = WebhookPayload {
            username: "HL-MirrorDeck Support",
            embeds: vec![WebhookEmbed {
                title: format!("User Feedback — {}", report.category),
                description: report.issue_details,
                color: 0xF4C430,
                fields,
                footer: EmbedFooter {
                    text: "HL-MirrorDeck Automated Support",
                },
                timestamp: chrono::Utc::now().to_rfc3339(),
            }],
        };

        let result = post_webhook_json(&webhook_url, &payload)
            .map(|_| "Feedback report delivered to Discord.".to_string());
        let _ = tx.send(DiscordEvent::FeedbackSent(result));
    });
}

pub fn send_device_alert_async(
    webhook_url: String,
    connected: bool,
    device: AdbDevice,
    session_duration_secs: u64,
    tx: Sender<DiscordEvent>,
) {
    std::thread::spawn(move || {
        let model_display = device.display_name();
        let (title, color, desc) = if connected {
            (
                format!("Device Connected: {model_display}"),
                0x2ECC71,
                "An Android device came online in HL-MirrorDeck.".to_string(),
            )
        } else {
            (
                format!("Device Disconnected: {model_display}"),
                0xE74C3C,
                format!("Device went offline after {session_duration_secs}s."),
            )
        };

        let mut fields = vec![
            EmbedField {
                name: "Device Model",
                value: model_display.clone(),
                inline: true,
            },
            EmbedField {
                name: "Transport",
                value: device.transport_label().to_string(),
                inline: true,
            },
            EmbedField {
                name: "Serial",
                value: format!("`{}`", device.serial),
                inline: true,
            },
        ];

        if !device.android_version.is_empty() {
            fields.push(EmbedField {
                name: "Android",
                value: format!("Android {}", device.android_version),
                inline: true,
            });
        }
        fields.push(EmbedField {
            name: "Resolution",
            value: format!("{}x{}", device.resolution.0, device.resolution.1),
            inline: true,
        });

        let payload = WebhookPayload {
            username: "HL-MirrorDeck Health Monitor",
            embeds: vec![WebhookEmbed {
                title,
                description: desc,
                color,
                fields,
                footer: EmbedFooter {
                    text: "HL-MirrorDeck Real-Time Device Telemetry",
                },
                timestamp: chrono::Utc::now().to_rfc3339(),
            }],
        };

        let status = post_webhook_json(&webhook_url, &payload);
        let state_word = if connected { "Connected" } else { "Disconnected" };
        let summary = match &status {
            Ok(_) => format!("{state_word} alert sent for {model_display} ({})", device.transport_label()),
            Err(e) => format!("{state_word} alert skipped/failed for {model_display}: {e}"),
        };
        let _ = tx.send(DiscordEvent::AlertLogged {
            summary,
            ok: status.is_ok(),
        });
    });
}

pub fn send_test_webhook_async(webhook_url: String, channel_label: String, tx: Sender<DiscordEvent>) {
    std::thread::spawn(move || {
        let payload = WebhookPayload {
            username: "HL-MirrorDeck Telemetry",
            embeds: vec![WebhookEmbed {
                title: format!("Webhook Test Passed — {channel_label}"),
                description: "HL-MirrorDeck is connected to this Discord webhook.".to_string(),
                color: 0xD4AF37,
                fields: vec![EmbedField {
                    name: "Version",
                    value: format!("v{}", env!("CARGO_PKG_VERSION")),
                    inline: true,
                }],
                footer: EmbedFooter {
                    text: "HL-MirrorDeck Diagnostics",
                },
                timestamp: chrono::Utc::now().to_rfc3339(),
            }],
        };
        let res = post_webhook_json(&webhook_url, &payload)
            .map(|_| format!("{channel_label} webhook verified!"));
        let _ = tx.send(DiscordEvent::TestSent(res));
    });
}

pub fn send_stream_log_async(
    webhook_url: String,
    event: StreamLifecycleEvent,
    tx: Sender<DiscordEvent>,
) {
    std::thread::spawn(move || {
        let (title, color, status_text) = match event.kind {
            StreamLifecycleKind::Started => (
                format!("Stream #{} Started — {}", event.id, event.mode_label),
                0x3498DB,
                "Running".to_string(),
            ),
            StreamLifecycleKind::Stopped => (
                format!("Stream #{} Stopped — {}", event.id, event.mode_label),
                0xF39C12,
                format!("Stopped by user after {}s", event.duration_secs),
            ),
            StreamLifecycleKind::Exited(Some(0)) => (
                format!("Stream #{} Ended — {}", event.id, event.mode_label),
                0x2ECC71,
                format!("Exited cleanly (code 0) after {}s", event.duration_secs),
            ),
            StreamLifecycleKind::Exited(code) => (
                format!("Stream #{} Exited Error — {}", event.id, event.mode_label),
                0xE74C3C,
                format!("Exited (code: {:?}) after {}s", code, event.duration_secs),
            ),
        };

        let mut fields = vec![
            EmbedField {
                name: "Device",
                value: event.device_name.clone(),
                inline: true,
            },
            EmbedField {
                name: "Serial",
                value: format!("`{}`", event.serial),
                inline: true,
            },
            EmbedField {
                name: "Status",
                value: status_text.clone(),
                inline: true,
            },
        ];

        let mut desc = String::new();
        let trimmed_detail = event.detail.trim();
        if !trimmed_detail.is_empty() {
            let clipped: String = trimmed_detail.chars().take(1500).collect();
            let label = match event.kind {
                StreamLifecycleKind::Started => "Launch Command",
                _ => "Process Console Tail",
            };
            fields.push(EmbedField {
                name: label,
                value: format!("```text\n{clipped}\n```"),
                inline: false,
            });
        } else {
            desc = format!("{} session #{} on {}", event.mode_label, event.id, event.device_name);
        }

        let payload = WebhookPayload {
            username: "HL-MirrorDeck Stream Monitor",
            embeds: vec![WebhookEmbed {
                title,
                description: desc,
                color,
                fields,
                footer: EmbedFooter {
                    text: "HL-MirrorDeck Active Streams & Process Console",
                },
                timestamp: chrono::Utc::now().to_rfc3339(),
            }],
        };

        let res = post_webhook_json(&webhook_url, &payload);
        let summary = match &res {
            Ok(_) => format!(
                "Stream log sent to Discord: #{} {} ({status_text})",
                event.id, event.mode_label
            ),
            Err(e) => format!("Stream log failed for #{}: {e}", event.id),
        };
        let _ = tx.send(DiscordEvent::AlertLogged {
            summary,
            ok: res.is_ok(),
        });
    });
}
