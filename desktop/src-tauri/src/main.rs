#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod installation;

#[tauri::command]
async fn inspect_installation(directory: std::path::PathBuf) -> Result<Vec<String>, &'static str> {
    tauri::async_runtime::spawn_blocking(move || installation::inspect(&directory))
        .await
        .map_err(|_| "unexpected")?
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![inspect_installation])
        .run(tauri::generate_context!())
        .expect("failed to start wow.export Preview");
}
