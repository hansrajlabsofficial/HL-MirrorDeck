use std::sync::mpsc::{self, Receiver};
use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    ShowWindow,
    QuickMirror,
    StopAllStreams,
    Quit,
}

pub struct TrayManager {
    _tray_icon: TrayIcon,
    pub actions: Receiver<TrayAction>,
}

impl TrayManager {
    pub fn new(ctx: egui::Context) -> Result<Self, String> {
        let icon_bytes = include_bytes!("../assets/tray_icon.png");
        let img = image::load_from_memory(icon_bytes)
            .map_err(|e| format!("Failed to decode tray icon: {e}"))?
            .into_rgba8();
        let (w, h) = img.dimensions();
        let icon = Icon::from_rgba(img.into_raw(), w, h)
            .map_err(|e| format!("Failed to create tray icon: {e}"))?;

        let show_item = MenuItem::new("Show HL-MirrorDeck", true, None);
        let mirror_item = MenuItem::new("Quick Mirror (Active Device)", true, None);
        let stop_item = MenuItem::new("Stop All Streams", true, None);
        let quit_item = MenuItem::new("Quit HL-MirrorDeck", true, None);

        let show_id = show_item.id().clone();
        let mirror_id = mirror_item.id().clone();
        let stop_id = stop_item.id().clone();
        let quit_id = quit_item.id().clone();

        let menu = Menu::new();
        let _ = menu.append(&show_item);
        let _ = menu.append(&mirror_item);
        let _ = menu.append(&stop_item);
        let _ = menu.append(&PredefinedMenuItem::separator());
        let _ = menu.append(&quit_item);

        let tray_icon = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip("HL-MirrorDeck — Running in Background")
            .with_icon(icon)
            .build()
            .map_err(|e| format!("Failed to build system tray icon: {e}"))?;

        let (tx, rx) = mpsc::channel();

        let tx_menu = tx.clone();
        let ctx_menu = ctx.clone();
        MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
            let id: &MenuId = event.id();
            if *id == show_id {
                let _ = tx_menu.send(TrayAction::ShowWindow);
            } else if *id == mirror_id {
                let _ = tx_menu.send(TrayAction::QuickMirror);
            } else if *id == stop_id {
                let _ = tx_menu.send(TrayAction::StopAllStreams);
            } else if *id == quit_id {
                let _ = tx_menu.send(TrayAction::Quit);
            }
            ctx_menu.request_repaint();
        }));

        TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                let _ = tx.send(TrayAction::ShowWindow);
                ctx.request_repaint();
            } else if let TrayIconEvent::DoubleClick {
                button: MouseButton::Left,
                ..
            } = event
            {
                let _ = tx.send(TrayAction::ShowWindow);
                ctx.request_repaint();
            }
        }));

        Ok(Self {
            _tray_icon: tray_icon,
            actions: rx,
        })
    }
}
