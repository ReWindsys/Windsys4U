use crate::workspace::{
    is_valid_workspace, read_yaml_as_json, strip_win_verbatim_prefix, AppState, StudioPrefs,
};
use serde::Serialize;
use serde_json::{json, Value};
use std::path::PathBuf;
use tauri::State;
use windsys_core::toolbox_builder::{
    inspect_toolbox_availability, inspect_windsys_tools_plus_status,
    load_effective_toolbox_catalog, save_toolbox_selection_overlay,
};
use windsys_core::tools::find_workflow_tools;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceStatus {
    pub root: Option<String>,
    pub valid: bool,
}

#[tauri::command]
pub fn detect_workspace(state: State<'_, AppState>) -> WorkspaceStatus {
    match state.get_root() {
        Ok(root) => WorkspaceStatus {
            root: Some(strip_win_verbatim_prefix(&root)),
            valid: is_valid_workspace(&root),
        },
        Err(_) => WorkspaceStatus {
            root: None,
            valid: false,
        },
    }
}

#[tauri::command]
pub fn set_workspace(path: String, state: State<'_, AppState>) -> Result<WorkspaceStatus, String> {
    let root = state.set_root(PathBuf::from(path))?;
    Ok(WorkspaceStatus {
        root: Some(strip_win_verbatim_prefix(&root)),
        valid: true,
    })
}

#[tauri::command]
pub fn load_studio_prefs(state: State<'_, AppState>) -> StudioPrefs {
    state.get_prefs()
}

#[tauri::command]
pub fn save_studio_prefs(
    prefs: StudioPrefs,
    state: State<'_, AppState>,
) -> Result<StudioPrefs, String> {
    state.set_prefs(prefs)
}

#[tauri::command]
pub fn get_catalog_bundle(state: State<'_, AppState>) -> Result<Value, String> {
    let root = state.get_root()?;
    let appx = read_yaml_as_json(&root.join("catalog").join("appx-catalog.yaml"))?;
    let options_help = read_yaml_as_json(&root.join("catalog").join("options-help.yaml"))?;
    let tweaks = read_yaml_as_json(&root.join("catalog").join("tweaks-catalog.yaml"))?;
    let packs = read_yaml_as_json(&root.join("catalog").join("packs-catalog.yaml"))?;
    let toolbox = load_effective_toolbox_catalog(&root)?;
    let toolbox_availability = inspect_toolbox_availability(&toolbox, &root);
    let windsys_tools_plus = inspect_windsys_tools_plus_status(&packs, &toolbox, &root);

    let mut local_packs = Vec::new();
    let packs_dir = root.join("assets").join("packs");
    if let Ok(entries) = std::fs::read_dir(&packs_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_file()
                && p.extension()
                    .and_then(|e| e.to_str())
                    .map(|s| matches!(s.to_ascii_lowercase().as_str(), "7z" | "pack"))
                    .unwrap_or(false)
            {
                let size_mb = p
                    .metadata()
                    .map(|m| m.len() as f64 / 1_048_576.0)
                    .unwrap_or(0.0);
                local_packs.push(json!({
                    "name": p.file_name().unwrap_or_default().to_string_lossy(),
                    "sizeMb": (size_mb * 100.0).round() / 100.0
                }));
            }
        }
    }

    let custom_manifest_path = packs_dir.join("custom-packs-manifest.json");
    let custom_packs_manifest: Value = if custom_manifest_path.is_file() {
        let raw = std::fs::read_to_string(&custom_manifest_path).unwrap_or_else(|_| "[]".into());
        serde_json::from_str(raw.trim_start_matches('\u{feff}')).unwrap_or_else(|_| json!([]))
    } else {
        json!([])
    };

    let wt = find_workflow_tools(&root);
    let tools = json!({
        "sevenZip": wt.has_seven_zip(),
        "oscdimg": wt.has_oscdimg(),
        "wimlib": wt.has_wimlib(),
        "wshubBuilt": wt.wshub_built,
        "rustEngine": true
    });

    let default_profile = read_yaml_as_json(&root.join("profiles").join("pro-standard.yaml")).ok();

    Ok(json!({
        "repoRoot": strip_win_verbatim_prefix(&root),
        "appx": appx,
        "optionsHelp": options_help,
        "tweaks": tweaks,
        "packs": packs,
        "toolbox": toolbox,
        "toolboxAvailability": toolbox_availability,
        "windsysToolsPlus": windsys_tools_plus,
        "localPacks": local_packs,
        "customPacksManifest": custom_packs_manifest,
        "tools": tools,
        "eeaCountries": windsys_core::schema::EEA_COUNTRY_SPECS,
        "eeaLinkedTweakIds": windsys_core::schema::EEA_LINKED_TWEAK_IDS,
        "builtinProfiles": windsys_core::profiles::BUILTIN_PROFILES,
        "defaultProfile": default_profile
    }))
}

#[tauri::command]
pub fn save_toolbox_selection(
    enabled_ids: Vec<String>,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let root = state.get_root()?;
    save_toolbox_selection_overlay(&root, &enabled_ids)?;
    Ok(json!({ "ok": true, "count": enabled_ids.len() }))
}
