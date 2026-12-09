// 发布版不弹控制台窗口
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
// 指纹模板是一个很大的 json! 字面量
#![recursion_limit = "256"]

mod commands;
mod fingerprint;
mod gate;
mod kernels;
mod lumi;
mod manager;
mod proxychain;
mod session;
mod util;
mod xray;

#[cfg(test)]
mod compat_tests;

use tauri::Manager;

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            if let Ok(dir) = app.path().resource_dir() {
                let _ = manager::RES_DIR.set(util::plain_path(dir));
            }
            // 156+ 内核启动前要访问 gate.roxybrowser.net，提前把本地网关拉起来
            gate::ensure_started();
            // 先接管工具重启前仍在运行的内核窗口，避免状态显示错乱
            manager::restore_running();
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::state,
            commands::profile_create,
            commands::profile_update,
            commands::profile_fingerprint,
            commands::profile_regenerate,
            commands::profile_align,
            commands::profile_trash,
            commands::profile_restore,
            commands::profile_delete,
            commands::profile_duplicate,
            commands::profile_launch,
            commands::profile_launch_batch,
            commands::profile_close,
            commands::profile_close_all,
            commands::profile_assign_proxies,
            commands::template_save,
            commands::template_delete,
            commands::proxy_check_profiles,
            commands::proxy_probe,
            commands::proxy_parse,
            commands::open_data_dir,
            commands::open_external,
            commands::export_profiles,
            commands::import_profiles,
        ])
        .build(tauri::generate_context!())
        .expect("RoxyMulti 启动失败")
        .run(|_app, event| {
            if let tauri::RunEvent::Exit = event {
                manager::stop_all_relays();
            }
        });
}
