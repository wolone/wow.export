#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod casc;
mod export;
mod installation;
mod listfile;

use std::sync::Arc;
use tauri::Manager;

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

#[tauri::command]
async fn preview_local_texture(
    directory: std::path::PathBuf,
    file_data_id: u32,
    game_locale: String,
) -> Result<tauri::ipc::Response, &'static str> {
    tauri::async_runtime::spawn_blocking(move || {
        casc::preview_texture(&directory, file_data_id, &game_locale)
    })
    .await
    .map_err(|_| "unexpected")?
    .map(tauri::ipc::Response::new)
}

#[tauri::command]
async fn save_model_glb(
    window: tauri::WebviewWindow,
    request: tauri::ipc::Request<'_>,
) -> Result<Option<String>, &'static str> {
    use tauri::ipc::InvokeBody;
    use tauri_plugin_dialog::DialogExt;

    let InvokeBody::Raw(bytes) = request.body() else {
        return Err("export_invalid");
    };
    export::validate(bytes)?;
    let file_id = request
        .headers()
        .get("x-wow-file-data-id")
        .and_then(|id| id.to_str().ok())
        .and_then(|id| id.parse::<u32>().ok())
        .filter(|&id| id != 0)
        .ok_or("export_invalid")?;
    let bytes = bytes.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let choice = window
            .dialog()
            .file()
            .set_parent(&window)
            .set_file_name(format!("wow-model-{file_id}.glb"))
            .add_filter("glTF Binary", &["glb"])
            .blocking_save_file();
        let Some(path) = choice else { return Ok(None) };
        let path = path.into_path().map_err(|_| "export_path")?;
        let result = export::write_new(path, &bytes)?;
        Ok(Some(result.to_string_lossy().into_owned()))
    })
    .await
    .map_err(|_| "export_write")?
}

#[tauri::command]
async fn choose_model_listfile(
    window: tauri::WebviewWindow,
    dialog_title: String,
) -> Result<Option<listfile::ListSummary>, &'static str> {
    use tauri_plugin_dialog::DialogExt;
    tauri::async_runtime::spawn_blocking(move || {
        let selection = window
            .dialog()
            .file()
            .set_parent(&window)
            .set_title(dialog_title)
            .add_filter("WoW listfile", &["csv", "txt"])
            .blocking_pick_file();
        let Some(path) = selection else {
            return Ok(None);
        };
        let list = listfile::ModelList::open(&path.into_path().map_err(|_| "listfile_read")?)?;
        let summary = list.summary();
        *window
            .state::<listfile::Store>()
            .lock()
            .map_err(|_| "unexpected")? = Some(Arc::new(list));
        Ok(Some(summary))
    })
    .await
    .map_err(|_| "unexpected")?
}

#[tauri::command]
async fn search_model_listfile(
    state: tauri::State<'_, listfile::Store>,
    query: String,
) -> Result<listfile::SearchPage, &'static str> {
    let list = state
        .lock()
        .map_err(|_| "unexpected")?
        .clone()
        .ok_or("listfile_missing")?;
    tauri::async_runtime::spawn_blocking(move || list.search(&query))
        .await
        .map_err(|_| "unexpected")?
}

#[tauri::command]
async fn check_model_availability(
    directory: std::path::PathBuf,
    file_data_ids: Vec<u32>,
    game_locale: String,
) -> Result<Vec<casc::ModelAvailability>, &'static str> {
    tauri::async_runtime::spawn_blocking(move || {
        casc::check_model_availability(&directory, &file_data_ids, &game_locale)
    })
    .await
    .map_err(|_| "unexpected")?
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(listfile::Store::default())
        .invoke_handler(tauri::generate_handler![
            inspect_installation,
            inspect_local_model,
            preview_local_model,
            preview_local_texture,
            save_model_glb,
            choose_model_listfile,
            search_model_listfile,
            check_model_availability
        ])
        .run(tauri::generate_context!())
        .expect("failed to start wow.export Preview");
}
