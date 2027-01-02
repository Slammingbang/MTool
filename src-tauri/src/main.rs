#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod cmds;
mod state;

use state::{cleanup_logs, AppState};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::Manager;

fn build_tray(app: &tauri::App) -> tauri::Result<()> {
    let show = MenuItem::with_id(app, "show", "显示主窗口", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "退出", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &quit])?;

    let mut builder = TrayIconBuilder::with_id("main-tray")
        .tooltip("个人工具箱")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "show" => {
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.show();
                    let _ = window.unminimize();
                    let _ = window.set_focus();
                }
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                let app = tray.app_handle();
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.show();
                    let _ = window.unminimize();
                    let _ = window.set_focus();
                }
            }
        });

    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    Ok(())
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.show();
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            None,
        ))
        .setup(|app| {
            let state = AppState::new();
            cleanup_logs(&state.paths().log_dir, state.log_retention_days());
            app.manage(state);
            build_tray(app)?;
            cmds::ocr::init(app.handle());
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.show();
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                let app = window.app_handle();
                let state = app.state::<AppState>();
                if state.close_to_tray() {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            cmds::app::app_get_config,
            cmds::app::app_set_config,
            cmds::app::app_get_paths,
            cmds::app::app_set_data_dir,
            cmds::app::app_cleanup_logs,
            cmds::app::app_clear_logs,
            cmds::app::app_open_path,
            cmds::app::app_open_url,
            cmds::app::app_open_file,
            cmds::app::app_is_dir,
            cmds::app::app_delete_files,
            cmds::app::app_log,
            cmds::app::app_get_autostart,
            cmds::app::app_set_autostart,
            cmds::print::print_list_printers,
            cmds::print::print_scan_pdfs,
            cmds::print::print_scan_details,
            cmds::print::print_files,
            cmds::print::print_engine_status,
            cmds::print::print_get_history,
            cmds::print::print_clear_history,
            cmds::print::print_list_queue,
            cmds::print::print_clear_queue,
            cmds::rename::rename_scan,
            cmds::rename::rename_apply,
            cmds::rename::rename_suggest,
            cmds::rename::rename_check,
            cmds::rename::preview_file,
            cmds::convert::convert_engine_status,
            cmds::convert::convert_probe,
            cmds::convert::convert_ensure_dir,
            cmds::convert::convert_run,
        ])
        .run(tauri::generate_context!())
        .expect("启动个人工具箱失败");
}
