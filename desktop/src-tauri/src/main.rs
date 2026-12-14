#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod casc;
mod installation;

#[tauri::command]
async fn inspect_installation(directory: std::path::PathBuf) -> Result<Vec<String>, &'static str> {
    tauri::async_runtime::spawn_blocking(move || installation::inspect(&directory))
        .await
        .map_err(|_| "unexpected")?
}

#[tauri::command]
async fn inspect_local_model(
    directory: std::path::PathBuf,
    file_data_id: u32,
    game_locale: String,
) -> Result<casc::ModelSummary, &'static str> {
    tauri::async_runtime::spawn_blocking(move || {
        casc::inspect_model(&directory, file_data_id, &game_locale)
    })
    .await
    .map_err(|_| "unexpected")?
}

#[tauri::command]
async fn preview_local_model(
    directory: std::path::PathBuf,
    file_data_id: u32,
    game_locale: String,
) -> Result<tauri::ipc::Response, &'static str> {
    tauri::async_runtime::spawn_blocking(move || {
        casc::preview_model(&directory, file_data_id, &game_locale)
    })
    .await
    .map_err(|_| "unexpected")?
    .map(tauri::ipc::Response::new)
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            inspect_installation,
            inspect_local_model,
            preview_local_model
        ])
        .run(tauri::generate_context!())
        .expect("failed to start wow.export Preview");
}
