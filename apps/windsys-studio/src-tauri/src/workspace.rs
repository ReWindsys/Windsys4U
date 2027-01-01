use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Mutex;
pub use windsys_core::encoding::strip_win_verbatim_prefix;
pub use windsys_core::profiles::{
    auto_detect_workspace, delete_profile_in_dir, detect_workspace_from_env_or_exe,
    fork_profile_branch_in_dir, is_builtin_profile, is_valid_workspace, list_profiles_in_dir,
    parse_yaml_str_as_json, read_base_profile_header, read_yaml_as_json, rename_profile_in_dir,
    safe_profile_path, write_profile_yaml_guarded,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct StudioPrefs {
    pub theme: String, // "system" | "dark" | "light"
    pub last_workspace: Option<String>,
    pub sidebar_collapsed: bool,
    pub inspector_open: bool,
    pub notifications_enabled: bool,
    pub proxy_mode: String, // "auto" | "manual" | "direct"
    pub default_proxy: String,
    pub save_profile_sidecar: bool,
    pub embed_profile_in_image: bool,
    pub last_profile: Option<String>,
    pub window_width: Option<u32>,
    pub window_height: Option<u32>,
    pub window_x: Option<i32>,
    pub window_y: Option<i32>,
    pub window_maximized: bool,
    pub ignored_app_update_version: Option<String>,
    #[serde(flatten, default)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

impl Default for StudioPrefs {
    fn default() -> Self {
        Self {
            theme: "system".into(),
            last_workspace: None,
            sidebar_collapsed: false,
            inspector_open: true,
            notifications_enabled: true,
            proxy_mode: "auto".into(),
            default_proxy: String::new(),
            save_profile_sidecar: true,
            embed_profile_in_image: true,
            last_profile: None,
            window_width: None,
            window_height: None,
            window_x: None,
            window_y: None,
            window_maximized: false,
            ignored_app_update_version: None,
            extra: serde_json::Map::new(),
        }
    }
}

pub fn prefs_file_path() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .map(|base| base.join("WindsysStudio").join("studio-prefs.json"))
}

fn parse_prefs_json(raw: &str) -> StudioPrefs {
    let trimmed = raw.trim_start_matches('\u{feff}');
    let val = serde_json::from_str::<serde_json::Value>(trimmed).ok();
    let has_proxy_mode = val
        .as_ref()
        .and_then(|v| v.as_object())
        .is_some_and(|obj| obj.contains_key("proxyMode"));
    let mut prefs = val
        .and_then(|v| serde_json::from_value::<StudioPrefs>(v).ok())
        .unwrap_or_default();
    if !has_proxy_mode && !prefs.default_proxy.trim().is_empty() {
        prefs.proxy_mode = "manual".into();
    }
    if !matches!(prefs.proxy_mode.as_str(), "auto" | "manual" | "direct") {
        prefs.proxy_mode = "auto".into();
    }
    prefs
}

pub fn load_prefs_from_disk() -> StudioPrefs {
    let Some(path) = prefs_file_path() else {
        return StudioPrefs::default();
    };
    let Ok(raw) = std::fs::read_to_string(&path) else {
        return StudioPrefs::default();
    };
    parse_prefs_json(&raw)
}

pub fn save_prefs_to_disk(prefs: &StudioPrefs) -> Result<(), String> {
    let Some(path) = prefs_file_path() else {
        return Err("无法定位 LOCALAPPDATA 目录保存偏好设置。".into());
    };
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let json = serde_json::to_string_pretty(prefs).map_err(|e| e.to_string())?;
    std::fs::write(&path, json.as_bytes()).map_err(|e| e.to_string())
}

pub struct AppState {
    pub workspace_root: Mutex<Option<PathBuf>>,
    pub prefs: Mutex<StudioPrefs>,
}

impl AppState {
    pub fn new() -> Self {
        let mut prefs = load_prefs_from_disk();
        // 便携 Release 解压至新目录时优先绑定当前可执行文件所在（或环境变量指定的）有效工作区，
        // 避免误连旧路径的 last_workspace 导致改错配置/资产目录。
        let initial_ws = detect_workspace_from_env_or_exe()
            .or_else(|| {
                prefs
                    .last_workspace
                    .as_deref()
                    .map(PathBuf::from)
                    .filter(|p| is_valid_workspace(p))
            })
            .or_else(auto_detect_workspace);
        if let Some(ref ws) = initial_ws {
            let clean_str = strip_win_verbatim_prefix(ws);
            if prefs.last_workspace.as_deref() != Some(clean_str.as_str()) {
                prefs.last_workspace = Some(clean_str);
            }
        }
        Self {
            workspace_root: Mutex::new(initial_ws),
            prefs: Mutex::new(prefs),
        }
    }

    pub fn get_root(&self) -> Result<PathBuf, String> {
        let guard = self.workspace_root.lock().map_err(|e| e.to_string())?;
        guard.clone().ok_or_else(|| {
            "未检测到 Windsys 工作流根目录（需包含 catalog/appx-catalog.yaml 与 catalog/packs-catalog.yaml），请在「环境与设置」中手动选择。".into()
        })
    }

    pub fn set_root(&self, path: PathBuf) -> Result<PathBuf, String> {
        if !is_valid_workspace(&path) {
            return Err("所选目录不是有效的 Windsys 工作流根目录（缺少 catalog/appx-catalog.yaml 或 catalog/packs-catalog.yaml）。".into());
        }
        let canon = path.canonicalize().unwrap_or(path);
        let clean = PathBuf::from(strip_win_verbatim_prefix(&canon));
        let clean_str = strip_win_verbatim_prefix(&clean);
        {
            let mut guard = self.workspace_root.lock().map_err(|e| e.to_string())?;
            *guard = Some(clean.clone());
        }
        if let Ok(mut pg) = self.prefs.lock() {
            pg.last_workspace = Some(clean_str);
            let _ = save_prefs_to_disk(&pg);
        }
        Ok(clean)
    }

    pub fn get_prefs(&self) -> StudioPrefs {
        self.prefs.lock().map(|g| g.clone()).unwrap_or_default()
    }

    pub fn set_prefs(&self, next: StudioPrefs) -> Result<StudioPrefs, String> {
        let mut guard = self.prefs.lock().map_err(|e| e.to_string())?;
        *guard = next.clone();
        save_prefs_to_disk(&guard)?;
        Ok(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn make_temp_root(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("windsys_ws_test_{tag}_{nanos}"));
        std::fs::create_dir_all(dir.join("profiles")).unwrap();
        dir
    }

    #[test]
    fn builtin_detection_is_case_and_ext_insensitive() {
        assert!(is_builtin_profile("pro-standard"));
        assert!(is_builtin_profile("PRO-STANDARD.YAML"));
        assert!(is_builtin_profile(" pro-ltsc-like.yaml "));
        assert!(!is_builtin_profile("pro-standard-custom"));
        assert!(!is_builtin_profile("pro-ltsc-like-261225"));
    }

    #[test]
    fn guarded_write_rejects_builtins() {
        let root = make_temp_root("reject");
        let sample = json!({ "meta": { "code": "Standard" } });
        assert!(write_profile_yaml_guarded(&root, "pro-standard", &sample, None).is_err());
        assert!(write_profile_yaml_guarded(&root, "PRO-LTSC-LIKE.yaml", &sample, None).is_err());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn fork_creates_branch_with_header_and_handles_collision() {
        let root = make_temp_root("fork");
        let sample = json!({ "meta": { "code": "Standard" }, "appx": { "strict": false } });
        let (n1, p1, y1, b1) =
            fork_profile_branch_in_dir(&root, "pro-standard", &sample, None).unwrap();
        assert_eq!(b1, "pro-standard");
        assert!(n1.starts_with("pro-standard-"));
        assert!(y1.starts_with("# Windsys-Base-Profile: pro-standard\n"));
        assert_eq!(read_base_profile_header(&p1).as_deref(), Some("pro-standard"));

        let (n2, p2, _, b2) =
            fork_profile_branch_in_dir(&root, "pro-standard", &sample, None).unwrap();
        assert_eq!(b2, "pro-standard");
        assert_eq!(n2, format!("{n1}-2"));
        assert!(p2.is_file());

        let (n3, p3, _, b3) =
            fork_profile_branch_in_dir(&root, &n1, &sample, Some("my-desk")).unwrap();
        assert_eq!(n3, "my-desk");
        assert_eq!(b3, "pro-standard");
        assert_eq!(read_base_profile_header(&p3).as_deref(), Some("pro-standard"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn rename_and_delete_guard_builtins_and_preserve_lineage() {
        let root = make_temp_root("rendel");
        let sample = json!({ "meta": { "code": "LTSC" } });
        assert!(rename_profile_in_dir(&root, "pro-standard", "other").is_err());
        assert!(delete_profile_in_dir(&root, "pro-ltsc-like").is_err());

        let (branch, _, _, _) =
            fork_profile_branch_in_dir(&root, "pro-ltsc-like", &sample, Some("ltsc-work")).unwrap();
        assert!(rename_profile_in_dir(&root, &branch, "pro-standard").is_err());

        let (renamed, rpath, rbase) =
            rename_profile_in_dir(&root, &branch, "ltsc-office").unwrap();
        assert_eq!(renamed, "ltsc-office");
        assert_eq!(rbase.as_deref(), Some("pro-ltsc-like"));
        assert!(rpath.is_file());

        delete_profile_in_dir(&root, &renamed).unwrap();
        assert!(!rpath.exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn migrates_legacy_prefs_proxy_mode_cleanly() {
        let p_empty = parse_prefs_json(r#"{"defaultProxy":""}"#);
        assert_eq!(p_empty.proxy_mode, "auto");

        let p_legacy = parse_prefs_json(r#"{"defaultProxy":"http://127.0.0.1:7890"}"#);
        assert_eq!(p_legacy.proxy_mode, "manual");
        assert_eq!(p_legacy.default_proxy, "http://127.0.0.1:7890");

        let p_explicit =
            parse_prefs_json(r#"{"proxyMode":"auto","defaultProxy":"http://127.0.0.1:7890"}"#);
        assert_eq!(p_explicit.proxy_mode, "auto");

        let p_direct = parse_prefs_json(r#"{"proxyMode":"direct"}"#);
        assert_eq!(p_direct.proxy_mode, "direct");

        let p_invalid = parse_prefs_json(r#"{"proxyMode":"unknown"}"#);
        assert_eq!(p_invalid.proxy_mode, "auto");
    }

    #[test]
    fn preserves_ignored_app_update_version_and_defaults_none() {
        let p_default = parse_prefs_json(r#"{"theme":"dark"}"#);
        assert_eq!(p_default.ignored_app_update_version, None);

        let p_ignored = parse_prefs_json(r#"{"ignoredAppUpdateVersion":"1.2.0"}"#);
        assert_eq!(p_ignored.ignored_app_update_version.as_deref(), Some("1.2.0"));
        let serialized = serde_json::to_string(&p_ignored).unwrap();
        assert!(serialized.contains(r#""ignoredAppUpdateVersion":"1.2.0""#));
    }

    #[test]
    fn preserves_unknown_extra_fields_on_prefs_roundtrip() {
        let raw = r#"{"theme":"light","futureFlag":true,"nestedUnknown":{"a":1}}"#;
        let parsed = parse_prefs_json(raw);
        let value = serde_json::to_value(&parsed).unwrap();
        assert_eq!(value.get("theme").and_then(|v| v.as_str()), Some("light"));
        assert_eq!(value.get("futureFlag").and_then(|v| v.as_bool()), Some(true));
        assert_eq!(
            value
                .get("nestedUnknown")
                .and_then(|v| v.get("a"))
                .and_then(|v| v.as_i64()),
            Some(1)
        );
    }
}
