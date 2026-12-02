mod badge;
mod server;

use std::sync::Arc;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::image::Image;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder, WindowEvent};
use tauri_plugin_autostart::{MacosLauncher, ManagerExt};
use tauri_plugin_notification::NotificationExt;
use tauri_plugin_updater::UpdaterExt;

struct TauriHost(AppHandle);

impl server::Host for TauriHost {
    fn set_autostart(&self, enabled: bool) {
        // Versions de développement ou de test : ne jamais s'inscrire au démarrage de Windows.
        if cfg!(debug_assertions) || std::env::var_os("SIDMAIL_ENV").is_some() {
            return;
        }
        let launcher = self.0.autolaunch();
        let current = launcher.is_enabled().unwrap_or(false);
        let result = match (enabled, current) {
            (true, false) => launcher.enable(),
            (false, true) => launcher.disable(),
            _ => Ok(()),
        };
        if let Err(e) = result {
            eprintln!("[démarrage auto] {e}");
        }
    }

    fn check_update(&self) -> std::pin::Pin<Box<dyn std::future::Future<Output = anyhow::Result<Option<String>>> + Send + '_>> {
        Box::pin(async move { Ok(self.0.updater()?.check().await?.map(|u| u.version)) })
    }

    fn install_update(&self) -> std::pin::Pin<Box<dyn std::future::Future<Output = anyhow::Result<()>> + Send + '_>> {
        Box::pin(async move {
            let update = self.0.updater()?.check().await?.ok_or_else(|| anyhow::anyhow!(server::i18n::tr("SidMail est déjà à jour", "SidMail is already up to date")))?;
            update.download_and_install(|_, _| {}, || {}).await?;
            self.0.restart()
        })
    }
}

/// Taille et position de la fenêtre, retrouvées d'un lancement à l'autre.
fn window_file() -> std::path::PathBuf {
    server::config::data_dir().join("window.json")
}

fn save_window(w: &tauri::WebviewWindow) {
    let mut state: serde_json::Value = std::fs::read_to_string(window_file()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_else(|| serde_json::json!({}));
    let maximized = w.is_maximized().unwrap_or(false);
    state["maximized"] = maximized.into();
    // Fenêtre agrandie ou réduite : on garde la dernière taille "normale" connue.
    if !maximized && !w.is_minimized().unwrap_or(false) {
        if let (Ok(pos), Ok(size)) = (w.outer_position(), w.inner_size()) {
            state["x"] = pos.x.into();
            state["y"] = pos.y.into();
            state["width"] = size.width.into();
            state["height"] = size.height.into();
        }
    }
    let _ = std::fs::write(window_file(), state.to_string());
}

fn restore_window(w: &tauri::WebviewWindow) {
    let Some(state) = std::fs::read_to_string(window_file()).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()) else { return };
    let int = |k: &str| state[k].as_i64();
    if let (Some(width), Some(height)) = (int("width"), int("height")) {
        if width >= 600 && height >= 400 {
            let _ = w.set_size(tauri::PhysicalSize::new(width as u32, height as u32));
        }
    }
    if let (Some(x), Some(y)) = (int("x"), int("y")) {
        // La position n'est reprise que si elle tombe sur un écran encore branché.
        let visible = w.available_monitors().unwrap_or_default().iter().any(|m| {
            let (p, s) = (m.position(), m.size());
            x + 80 >= p.x as i64 && x + 80 < p.x as i64 + s.width as i64 && y >= p.y as i64 - 10 && y + 40 < p.y as i64 + s.height as i64
        });
        if visible {
            let _ = w.set_position(tauri::PhysicalPosition::new(x as i32, y as i32));
        }
    }
    if state["maximized"] == true {
        let _ = w.maximize();
    }
}

fn show(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let mut builder = tauri::Builder::default();
    // Une seule instance (sauf en développement, pour tester à côté de l'app installée).
    if !cfg!(debug_assertions) {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| show(app)));
    }
    builder
        .plugin(tauri_plugin_autostart::init(MacosLauncher::LaunchAgent, Some(vec!["--minimized"])))
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(|app| {
            let handle = app.handle().clone();
            let (url, shared) = tauri::async_runtime::block_on(server::start(Arc::new(TauriHost(handle.clone()))))?;

            // Lancé avec Windows : l'app démarre discrètement dans la zone de notification.
            let minimized = std::env::args().any(|a| a == "--minimized");
            let mut window_builder = WebviewWindowBuilder::new(app, "main", WebviewUrl::External(url.parse()?));
            if cfg!(debug_assertions) {
                // Version de test : profil de navigateur séparé de l'app installée.
                window_builder = window_builder.data_directory(server::config::data_dir().join("webview"));
            }
            let window = window_builder
                .title("SidMail")
                .inner_size(1320.0, 840.0)
                .min_inner_size(900.0, 600.0)
                .visible(false)
                // Liens externes (aide, contenu des mails) : navigateur du système.
                // Pages de l'app elle-même (aperçu d'une pièce jointe) : nouvelle fenêtre de l'app.
                .on_new_window(move |target, _features| {
                    if target.host_str() == Some("127.0.0.1") {
                        tauri::webview::NewWindowResponse::Allow
                    } else {
                        if matches!(target.scheme(), "http" | "https" | "mailto") {
                            let _ = tauri_plugin_opener::open_url(target.as_str(), None::<&str>);
                        }
                        tauri::webview::NewWindowResponse::Deny
                    }
                })
                .build()?;
            restore_window(&window);
            if !minimized {
                let _ = window.show();
            }
            // Logo haute définition pour la barre des tâches et Alt+Tab.
            window.set_icon(Image::from_bytes(include_bytes!("../icons/128x128@2x.png"))?)?;

            // Fermer la fenêtre la cache seulement : rappels et envois programmés continuent.
            let w = window.clone();
            window.on_window_event(move |e| {
                if let WindowEvent::CloseRequested { api, .. } = e {
                    api.prevent_close();
                    save_window(&w);
                    let _ = w.hide();
                }
            });

            let open = MenuItem::with_id(app, "open", crate::server::i18n::tr("Ouvrir SidMail", "Open SidMail"), true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", crate::server::i18n::tr("Quitter SidMail", "Quit SidMail"), true, None::<&str>)?;
            TrayIconBuilder::with_id("main")
                .icon(app.default_window_icon().cloned().expect("icône manquante"))
                .tooltip("SidMail")
                .menu(&Menu::with_items(app, &[&open, &quit])?)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, e| match e.id.as_ref() {
                    "open" => show(app),
                    "quit" => {
                        if let Some(w) = app.get_webview_window("main") {
                            if w.is_visible().unwrap_or(false) {
                                save_window(&w);
                            }
                        }
                        app.exit(0)
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, e| {
                    if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                        show(tray.app_handle());
                    }
                })
                .build(app)?;

            // Une notification Windows par nouveau message (regroupées au-delà de 5 d'un coup).
            let mut rx = shared.events.subscribe();
            let (notify_handle, notify_shared) = (handle.clone(), shared.clone());
            tauri::async_runtime::spawn(async move {
                while let Ok(ev) = rx.recv().await {
                    let notify = |title: &str, body: &str| {
                        let _ = notify_handle.notification().builder().title(title).body(body).show();
                    };
                    // Relance : un message envoyé est resté sans réponse.
                    if ev["type"] == "followup" {
                        if notify_shared.notifications_enabled().await {
                            notify(server::i18n::tr("Toujours pas de réponse", "Still no reply"), ev["subject"].as_str().unwrap_or(""));
                        }
                        continue;
                    }
                    if ev["type"] != "new" {
                        continue;
                    }
                    // Heures calmes : seuls les expéditeurs prioritaires sont annoncés.
                    let list = notify_shared.notifiable(ev["messages"].as_array().cloned().unwrap_or_default()).await;
                    if list.is_empty() {
                        continue;
                    }
                    if list.len() > 5 {
                        let senders: Vec<String> = list.iter().map(sender).collect::<std::collections::BTreeSet<_>>().into_iter().take(4).collect();
                        notify(&format!("{} {}", list.len(), crate::server::i18n::tr("nouveaux messages", "new messages")), &senders.join(", "));
                    } else {
                        for m in &list {
                            notify(&sender(m), m["subject"].as_str().unwrap_or(""));
                        }
                    }
                }
            });

            // Mises à jour : vérification au lancement puis toutes les 6 heures (jamais dans une version de test).
            if !cfg!(debug_assertions) {
                let (update_handle, update_shared) = (handle.clone(), shared.clone());
                tauri::async_runtime::spawn(async move {
                    loop {
                        match update_handle.updater() {
                            Ok(updater) => match updater.check().await {
                                Ok(Some(update)) => {
                                    *update_shared.update.lock().unwrap() = Some(update.version.clone());
                                    let _ = update_shared.events.send(serde_json::json!({ "type": "update", "version": update.version }));
                                }
                                Ok(None) => {}
                                Err(e) => eprintln!("[mise à jour] {e}"),
                            },
                            Err(e) => eprintln!("[mise à jour] {e}"),
                        }
                        tokio::time::sleep(std::time::Duration::from_secs(6 * 3600)).await;
                    }
                });
            }

            // Pastille du nombre de non lus : zone de notification (en haut à droite) et barre des tâches.
            let (badge_handle, badge_shared) = (handle.clone(), shared.clone());
            tauri::async_runtime::spawn(async move {
                let base = Image::from_bytes(include_bytes!("../icons/64x64.png")).ok();
                let mut rx = badge_shared.events.subscribe();
                let mut shown: Option<u32> = None;
                loop {
                    if let Some(count) = badge_shared.inbox_unseen().await {
                        if shown != Some(count) {
                            update_badge(&badge_handle, base.as_ref(), count);
                            shown = Some(count);
                        }
                    }
                    // Recalcul à chaque changement signalé par le serveur, sinon chaque minute.
                    tokio::select! {
                        _ = rx.recv() => tokio::time::sleep(std::time::Duration::from_millis(800)).await,
                        _ = tokio::time::sleep(std::time::Duration::from_secs(60)) => {}
                    }
                }
            });
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("SidMail n'a pas pu démarrer");
}

fn sender(m: &serde_json::Value) -> String {
    let from = &m["from"];
    from["name"].as_str().filter(|s| !s.is_empty()).or(from["address"].as_str()).unwrap_or(crate::server::i18n::tr("Nouveau message", "New message")).to_string()
}

fn update_badge(app: &AppHandle, base: Option<&Image>, count: u32) {
    if let (Some(tray), Some(base)) = (app.tray_by_id("main"), base) {
        let (w, h) = (base.width(), base.height());
        let rgba = badge::tray_icon(base.rgba(), w as usize, count);
        let _ = tray.set_icon(Some(Image::new_owned(rgba, w, h)));
        let tip = match count {
            0 => "SidMail".to_string(),
            1 => format!("SidMail : {}", crate::server::i18n::tr("1 message non lu", "1 unread message")),
            n => format!("SidMail : {n} {}", crate::server::i18n::tr("messages non lus", "unread messages")),
        };
        let _ = tray.set_tooltip(Some(tip));
    }
    if let Some(w) = app.get_webview_window("main") {
        // Windows : pastille dessinée sur l'icône de la barre des tâches ; macOS et Linux : badge natif.
        #[cfg(windows)]
        {
            let overlay = (count > 0).then(|| { let (rgba, s) = badge::overlay(count); Image::new_owned(rgba, s, s) });
            let _ = w.set_overlay_icon(overlay);
        }
        #[cfg(not(windows))]
        let _ = w.set_badge_count((count > 0).then_some(count as i64));
    }
}
