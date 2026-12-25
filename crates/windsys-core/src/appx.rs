use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashSet;
use std::sync::OnceLock;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppxSelectionSummary {
    pub mode: String,
    pub total_known: usize,
    pub keep_count: usize,
    pub remove_count: usize,
    pub keep_list: Vec<String>,
    pub remove_list: Vec<String>,
}

pub fn is_appx_framework_package(package_id: &str) -> bool {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        Regex::new(
            r"^(?i)(Microsoft\.(VCLibs|NET\.Native|UI\.Xaml|WindowsAppRuntime|Services\.Store\.Engagement|Advertising\.Xaml|DirectX|WinJS|LanguageExperiencePack)(\.|$)|Windows\.CBSPreview$)",
        )
        .unwrap()
    });
    re.is_match(package_id)
}

fn uses_keep_mode(appx_cfg: &Value) -> bool {
    appx_cfg.get("mode").and_then(Value::as_str) == Some("keep_selected")
        || appx_cfg.get("keepList").is_some()
}

pub fn resolve_appx_removal_list(profile: &Value, appx_catalog: &Value) -> Vec<String> {
    let Some(appx_cfg) = profile.get("appx") else {
        return Vec::new();
    };
    let mut result = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    if uses_keep_mode(appx_cfg) {
        let mut keep_set: HashSet<String> = HashSet::new();
        if let Some(arr) = appx_cfg.get("keepList").and_then(Value::as_array) {
            for k in arr {
                if let Some(s) = k.as_str().map(str::trim).filter(|s| !s.is_empty()) {
                    keep_set.insert(s.to_ascii_lowercase());
                }
            }
        }
        if let Some(apps) = appx_catalog.get("apps").and_then(Value::as_array) {
            for app in apps {
                if let Some(id) = app.get("id").and_then(Value::as_str).map(str::trim) {
                    if !id.is_empty() {
                        let lk = id.to_ascii_lowercase();
                        if !keep_set.contains(&lk) && seen.insert(lk) {
                            result.push(id.to_string());
                        }
                    }
                }
            }
        }
        if let Some(extra) = appx_cfg.get("extraRemoveList").and_then(Value::as_array) {
            for ex in extra {
                if let Some(s) = ex.as_str().map(str::trim).filter(|s| !s.is_empty()) {
                    let lk = s.to_ascii_lowercase();
                    if !keep_set.contains(&lk) && seen.insert(lk) {
                        result.push(s.to_string());
                    }
                }
            }
        }
    } else if let Some(rm_arr) = appx_cfg.get("removeList").and_then(Value::as_array) {
        for rm in rm_arr {
            if let Some(s) = rm.as_str().map(str::trim).filter(|s| !s.is_empty()) {
                let lk = s.to_ascii_lowercase();
                if seen.insert(lk) {
                    result.push(s.to_string());
                }
            }
        }
    }
    result
}

pub fn get_appx_selection_summary(profile: &Value, appx_catalog: &Value) -> AppxSelectionSummary {
    let remove_list = resolve_appx_removal_list(profile, appx_catalog);
    let remove_set: HashSet<String> = remove_list.iter().map(|s| s.to_ascii_lowercase()).collect();

    let mut keep_list = Vec::new();
    let apps = appx_catalog
        .get("apps")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    for app in apps {
        if let Some(id) = app.get("id").and_then(Value::as_str).map(str::trim) {
            if !id.is_empty() && !remove_set.contains(&id.to_ascii_lowercase()) {
                keep_list.push(id.to_string());
            }
        }
    }

    let mode = profile
        .get("appx")
        .filter(|c| uses_keep_mode(c))
        .map(|_| "keep_selected")
        .unwrap_or("remove_list")
        .to_string();

    AppxSelectionSummary {
        mode,
        total_known: apps.len(),
        keep_count: keep_list.len(),
        remove_count: remove_list.len(),
        keep_list,
        remove_list,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn keep_selected_inverse_diff_and_frameworks() {
        let cat = json!({
            "apps": [
                { "id": "Microsoft.WindowsStore" },
                { "id": "Microsoft.Copilot" },
                { "id": "Clipchamp.Clipchamp" }
            ]
        });
        let prof = json!({
            "appx": {
                "mode": "keep_selected",
                "keepList": ["microsoft.windowsstore"],
                "extraRemoveList": ["Microsoft.FutureExtraBloat"]
            }
        });
        let rm = resolve_appx_removal_list(&prof, &cat);
        assert_eq!(
            rm,
            vec!["Microsoft.Copilot", "Clipchamp.Clipchamp", "Microsoft.FutureExtraBloat"]
        );
        let summary = get_appx_selection_summary(&prof, &cat);
        assert_eq!(summary.keep_count, 1);
        assert_eq!(summary.remove_count, 3);

        assert!(is_appx_framework_package("Microsoft.VCLibs.140.00"));
        assert!(is_appx_framework_package("Microsoft.UI.Xaml.2.8"));
        assert!(is_appx_framework_package("Microsoft.NET.Native.Runtime.2.2"));
        assert!(is_appx_framework_package("Microsoft.WindowsAppRuntime.1.5"));
        assert!(!is_appx_framework_package("Microsoft.WindowsStore"));
        assert!(!is_appx_framework_package("Microsoft.FutureUnknownApp"));
    }
}
