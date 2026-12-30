use crate::workspace::AppState;
use serde_json::Value;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use tauri::State;
use windsys_core::importer::{
    import_custom_software as core_import_custom, inspect_software_import_source,
    remove_custom_software as core_remove_custom, ImportRequest,
};
use windsys_core::pack_manager::{
    check_updates_async, import_local_tool_binary, replace_core_pack_from_file,
    replace_toolbox_tool_from_file,
};
use windsys_core::tools::find_workflow_tools;

#[tauri::command]
pub async fn check_software_updates(
    scope: String,
    only: Option<Vec<String>>,
    enabled_packs: Option<Vec<String>>,
    proxy: Option<String>,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let root = state.get_root()?;
    let only_vec = only.unwrap_or_default();
    let cancel = Arc::new(AtomicBool::new(false));
    check_updates_async(
        &root,
        &scope,
        &only_vec,
        enabled_packs.as_deref(),
        proxy.as_deref(),
        false,
        cancel,
        |_, _| {},
    )
    .await
}

#[tauri::command]
pub async fn replace_core_pack(
    pack_id: String,
    source_path: String,
    silent_args: Option<String>,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let root = state.get_root()?;
    tauri::async_runtime::spawn_blocking(move || {
        let tools = find_workflow_tools(&root);
        replace_core_pack_from_file(
            &root,
            &pack_id,
            Path::new(&source_path),
            silent_args.as_deref(),
            tools.seven_zip_path.as_deref(),
        )
    })
    .await
    .map_err(|e| format!("替换软件包线程异常: {e}"))?
}

#[tauri::command]
pub async fn replace_toolbox_tool(
    tool_id: String,
    source_path: String,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let root = state.get_root()?;
    tauri::async_runtime::spawn_blocking(move || {
        let tools = find_workflow_tools(&root);
        replace_toolbox_tool_from_file(
            &root,
            &tool_id,
            Path::new(&source_path),
            tools.seven_zip_path.as_deref(),
        )
    })
    .await
    .map_err(|e| format!("替换工具箱项线程异常: {e}"))?
}

#[tauri::command]
pub fn import_local_tool(
    tool_id: String,
    source_path: String,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let root = state.get_root()?;
    import_local_tool_binary(
        &root,
        &tool_id,
        Path::new(source_path.trim().trim_matches('"')),
    )
}

#[tauri::command]
pub async fn inspect_import_file(path: String, state: State<'_, AppState>) -> Result<Value, String> {
    let root = state.get_root()?;
    tauri::async_runtime::spawn_blocking(move || {
        let tools = find_workflow_tools(&root);
        let insp = inspect_software_import_source(Path::new(&path), tools.seven_zip_path.as_deref())?;
        serde_json::to_value(insp).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("识别导入项线程异常: {e}"))?
}

#[tauri::command]
pub async fn import_custom_software(
    req: ImportRequest,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let root = state.get_root()?;
    tauri::async_runtime::spawn_blocking(move || {
        let tools = find_workflow_tools(&root);
        core_import_custom(&root, &req, tools.seven_zip_path.as_deref())
    })
    .await
    .map_err(|e| format!("导入软件线程异常: {e}"))?
}

#[tauri::command]
pub async fn remove_custom_software(
    id: String,
    kind: String,
    profile_name: Option<String>,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let root = state.get_root()?;
    tauri::async_runtime::spawn_blocking(move || {
        core_remove_custom(&root, &id, &kind, profile_name.as_deref())
    })
    .await
    .map_err(|e| format!("移除自定义软件线程异常: {e}"))?
}
