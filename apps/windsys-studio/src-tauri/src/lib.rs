mod commands;
mod runner;
mod workspace;

pub use commands::build::run_elevated_worker_entry;

use commands::system::map_theme;
use runner::TaskRegistry;
use tauri::{Manager, PhysicalPosition, PhysicalSize};
use workspace::AppState;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let app_state = AppState::new();
    let initial_prefs = app_state.get_prefs();

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(app_state)
        .manage(TaskRegistry::new())
        .setup(move |app| {
            if let Some(win) = app.get_webview_window("main") {
                let _ = win.set_theme(map_theme(&initial_prefs.theme));
                let monitors = win.available_monitors().unwrap_or_default();
                let saved_w = initial_prefs
                    .window_width
                    .filter(|&w| (960..=8192).contains(&w));
                let saved_h = initial_prefs
                    .window_height
                    .filter(|&h| (640..=4320).contains(&h));

                let mut applied_pos = false;
                if let (Some(x), Some(y)) = (initial_prefs.window_x, initial_prefs.window_y) {
                    let w_i = saved_w.unwrap_or(1280) as i32;
                    let matched = monitors.iter().find(|m| {
                        let mp = m.position();
                        let ms = m.size();
                        let mx = mp.x;
                        let my = mp.y;
                        let mw = ms.width as i32;
                        let mh = ms.height as i32;
                        // 标题栏区域必须落在有效显示器内（兼容左侧/上方负坐标多屏）
                        x + w_i > mx + 80
                            && x < mx + mw - 80
                            && y >= my - 16
                            && y < my + mh - 60
                    });
                    if let Some(mon) = matched {
                        let mp = mon.position();
                        let ms = mon.size();
                        let mw = ms.width.max(960);
                        let mh = ms.height.max(640);
                        let cw = saved_w.map(|w| w.min(mw).max(960.min(mw)));
                        let ch = saved_h.map(|h| h.min(mh).max(640.min(mh)));
                        if let (Some(w), Some(h)) = (cw, ch) {
                            let _ = win.set_size(PhysicalSize::new(w, h));
                        }
                        let eff_w = cw.unwrap_or(1280).min(mw) as i32;
                        let eff_h = ch.unwrap_or(820).min(mh) as i32;
                        let max_x = mp.x + (ms.width as i32 - eff_w).max(0);
                        let max_y = mp.y + (ms.height as i32 - eff_h).max(0);
                        let cx = x.clamp(mp.x, max_x);
                        let cy = y.clamp(mp.y, max_y);
                        let _ = win.set_position(PhysicalPosition::new(cx, cy));
                        applied_pos = true;
                    }
                }
                if !applied_pos {
                    if let (Some(w), Some(h)) = (saved_w, saved_h) {
                        if let Some(mon) = win
                            .primary_monitor()
                            .ok()
                            .flatten()
                            .or_else(|| monitors.first().cloned())
                        {
                            let ms = mon.size();
                            let cw = w.min(ms.width.max(960)).max(960.min(ms.width.max(960)));
                            let ch = h.min(ms.height.max(640)).max(640.min(ms.height.max(640)));
                            let _ = win.set_size(PhysicalSize::new(cw, ch));
                        } else {
                            let _ = win.set_size(PhysicalSize::new(w, h));
                        }
                    }
                    if initial_prefs.window_x.is_some() || initial_prefs.window_y.is_some() {
                        let _ = win.center();
                    }
                }
                if initial_prefs.window_maximized {
                    let _ = win.maximize();
                }
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::workspace::detect_workspace,
            commands::workspace::set_workspace,
            commands::workspace::load_studio_prefs,
            commands::workspace::save_studio_prefs,
            commands::system::set_window_theme,
            commands::system::reveal_in_explorer,
            commands::system::send_desktop_notification,
            commands::system::open_external_url,
            commands::system::check_app_update,
            commands::software::check_software_updates,
            commands::software::replace_core_pack,
            commands::software::replace_toolbox_tool,
            commands::software::import_local_tool,
            commands::system::preview_outdate_dialog,
            commands::workspace::get_catalog_bundle,
            commands::profile::list_profiles,
            commands::profile::read_profile,
            commands::profile::read_external_profile,
            commands::profile::parse_profile_yaml,
            commands::profile::save_profile,
            commands::profile::fork_profile_branch,
            commands::profile::rename_profile,
            commands::profile::delete_profile,
            commands::workspace::save_toolbox_selection,
            commands::software::inspect_import_file,
            commands::software::import_custom_software,
            commands::software::remove_custom_software,
            commands::build::generate_build_command,
            commands::build::run_workflow_task,
            commands::build::cancel_workflow_task,
            commands::build::scan_source_image_appx,
            commands::build::launch_elevated_build,
            commands::build::read_build_progress,
            commands::system::detect_proxy_status
        ])
        .run(tauri::generate_context!())
        .expect("error while running Windsys Studio");
}
