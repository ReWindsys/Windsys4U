use super::wtdr::{
    normalize_desktop_wallpaper_name, persistent_lockscreen_file_name, resolve_outdate_config,
};
use crate::encoding::expand_workflow_template;
use crate::schema::{
    get_bool, get_str, is_eea_edge_uninstall, is_eea_full_enabled, is_eea_sync_geo,
    is_tweak_forced_by_eea, resolve_eea_mode, resolve_tweak_bool, resolve_tweak_str,
    validate_target_release_version, EEA_LINKED_TWEAK_IDS,
};
use chrono::Local;
use serde_json::{json, Value};
use std::collections::HashMap;

pub fn render_modernopt_config_json(
    profile: &Value,
    tweaks_catalog: &Value,
    target_release_version: &str,
    resolved_code: &str,
    resolved_version: &str,
) -> Result<String, String> {
    render_modernopt_config_json_with_media(
        profile,
        tweaks_catalog,
        target_release_version,
        resolved_code,
        resolved_version,
        None,
        None,
    )
}

pub fn render_modernopt_config_json_with_media(
    profile: &Value,
    tweaks_catalog: &Value,
    target_release_version: &str,
    resolved_code: &str,
    resolved_version: &str,
    wallpaper_override: Option<&str>,
    lockscreen_override: Option<&str>,
) -> Result<String, String> {
    let st = profile.get("securityAndTweaks").unwrap_or(&Value::Null);
    let pause_fu = get_bool(profile, &["likeLtsc", "pauseFeatureUpdates"], false);
    let trv_prof = validate_target_release_version(
        pause_fu,
        get_str(profile, &["likeLtsc", "targetReleaseVersion"]),
    )?;
    let trv = if trv_prof.is_empty() {
        target_release_version.trim().to_ascii_uppercase()
    } else {
        trv_prof
    };
    let eea_mode = resolve_eea_mode(profile);
    let eea_full = is_eea_full_enabled(profile);
    let eea_sync_geo = is_eea_sync_geo(profile);
    let eea_uninstall_edge = is_eea_edge_uninstall(profile);
    let (eea_geo_id, eea_country_code) = if eea_mode == "edge_only" {
        (68, "IE")
    } else {
        crate::schema::get_eea_geo_info(get_str(profile, &["eeaRegion", "country"]))
    };
    let eea_country = eea_country_code.to_string();
    let sudo_mode_raw = get_str(profile, &["features", "builtinSudoMode"]).trim();
    let sudo_mode = match sudo_mode_raw.to_ascii_lowercase().as_str() {
        "off" => "off",
        "newwindow" => "newWindow",
        "disableinput" => "disableInput",
        "inline" => "inline",
        "" => "inline",
        _ => sudo_mode_raw,
    };
    let empty_vars = HashMap::new();
    let meta_code = if resolved_code.trim().is_empty() {
        expand_workflow_template(get_str(profile, &["meta", "code"]), &empty_vars)
    } else {
        resolved_code.to_string()
    };
    let meta_ver = if resolved_version.trim().is_empty() {
        expand_workflow_template(get_str(profile, &["meta", "version"]), &empty_vars)
    } else {
        resolved_version.to_string()
    };
    let build_date = Local::now().format("%Y-%m-%d").to_string();

    let mut tweaks_map = serde_json::Map::new();
    let catalog_tweaks = tweaks_catalog
        .get("tweaks")
        .and_then(Value::as_array)
        .filter(|arr| !arr.is_empty());
    if let Some(entries) = catalog_tweaks {
        for t in entries {
            let id = get_str(t, &["id"]);
            if id.is_empty() {
                continue;
            }
            if get_str(t, &["type"]) == "enum" {
                let def = get_str(t, &["defaultValue"]);
                tweaks_map.insert(
                    id.to_string(),
                    Value::String(resolve_tweak_str(st, tweaks_catalog, id, def).to_string()),
                );
            } else {
                let val = if eea_full && is_tweak_forced_by_eea(Some(t), id) {
                    true
                } else {
                    resolve_tweak_bool(st, tweaks_catalog, id, get_bool(t, &["defaultValue"], false))
                };
                tweaks_map.insert(id.to_string(), Value::Bool(val));
            }
        }
    } else {
        // Minimal synthetic catalog fallback: preserve explicit profile keys & EEA-linked overrides (ignore retired defender)
        if let Some(obj) = st.as_object() {
            for (k, v) in obj {
                if k == "defender" {
                    continue;
                }
                tweaks_map.insert(k.clone(), v.clone());
            }
        }
        if eea_full {
            for id in EEA_LINKED_TWEAK_IDS {
                tweaks_map.insert((*id).to_string(), Value::Bool(true));
            }
        }
    }

    let wallpaper_file = match wallpaper_override {
        Some(ov) => ov,
        None => normalize_desktop_wallpaper_name(get_str(profile, &["deployUi", "wallpaper"]))
            .unwrap_or(""),
    };
    let lockscreen_file = match lockscreen_override {
        Some(ov) => ov,
        None => persistent_lockscreen_file_name(get_str(
            profile,
            &["deployUi", "lockScreenWallpaper"],
        ))
        .unwrap_or(""),
    };

    let obj = json!({
        "meta": {
            "code": meta_code,
            "version": meta_ver,
            "buildDate": build_date
        },
        "outDate": resolve_outdate_config(profile),
        "deployUi": {
            "wallpaperFile": wallpaper_file,
            "lockScreenFile": lockscreen_file
        },
        "bypass": {
            "hardwareChecks": get_bool(profile, &["bypass", "hardwareChecks"], false),
            "oobeBypassNro": get_bool(profile, &["bypass", "oobeBypassNro"], false),
            "preventBitLockerAutoEncrypt": get_bool(profile, &["bypass", "preventBitLockerAutoEncrypt"], false),
            "hideUnsupportedHardwareWatermark": get_bool(profile, &["bypass", "hideUnsupportedHardwareWatermark"], false)
        },
        "features": {
            "removeRecall": get_bool(profile, &["features", "removeRecall"], false),
            "builtinSudoMode": sudo_mode
        },
        "eeaRegion": {
            "mode": eea_mode,
            "enabled": eea_full,
            "country": eea_country,
            "geoId": eea_geo_id,
            "syncUserGeo": eea_sync_geo,
            "uninstallEdge": eea_uninstall_edge
        },
        "likeLtsc": {
            "pauseFeatureUpdates": get_bool(profile, &["likeLtsc", "pauseFeatureUpdates"], false),
            "targetReleaseVersion": trv
        },
        "tweaks": Value::Object(tweaks_map)
    });
    serde_json::to_string_pretty(&obj)
        .map(|s| format!("{s}\r\n"))
        .map_err(|e| format!("Failed serializing ModernOpt config.json: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn real_catalog_fills_partial_snapshot_defaults_and_eea_overrides() {
        let repo_root = Path::new(env!("CARGO_MANIFEST_DIR")).join(r"..\..");
        let real_tcat = crate::profiles::read_yaml_as_json(
            &repo_root.join(r"catalog\tweaks-catalog.yaml"),
        )
        .unwrap();
        let empty_prof = json!({
            "meta": { "code": "Min", "version": "261229" },
            "likeLtsc": { "pauseFeatureUpdates": true, "targetReleaseVersion": "26h2" },
            "eeaRegion": { "enabled": true, "country": "de" },
            "securityAndTweaks": {}
        });
        let mo_raw =
            render_modernopt_config_json(&empty_prof, &real_tcat, "25h2", "Min", "261229")
                .unwrap();
        let mo: Value = serde_json::from_str(&mo_raw).unwrap();
        assert_eq!(mo["likeLtsc"]["targetReleaseVersion"], "26H2");
        assert_eq!(mo["eeaRegion"]["mode"], "eea");
        assert_eq!(mo["eeaRegion"]["enabled"], true);
        assert_eq!(mo["eeaRegion"]["country"], "DE");
        assert_eq!(mo["eeaRegion"]["geoId"], 94);
        assert_eq!(mo["tweaks"]["showFileExt"], true);
        assert_eq!(mo["features"]["builtinSudoMode"], "inline");

        let mut bad_trv = empty_prof.clone();
        bad_trv["likeLtsc"] = json!({ "pauseFeatureUpdates": true, "targetReleaseVersion": "24H3" });
        assert!(render_modernopt_config_json(&bad_trv, &real_tcat, "25h2", "Min", "261229").is_err());
        assert!(mo["tweaks"].get("defender").is_none());
        assert_eq!(mo["tweaks"]["firewall"], "disabled_profiles");
        assert_eq!(mo["tweaks"]["smartScreen"], "disabled");
        assert_eq!(mo["tweaks"]["disableExecuteRiskWarn"], true);
        assert_eq!(mo["tweaks"]["disableAutoRun"], true);
        assert_eq!(mo["tweaks"]["disableHibernate"], false);
        assert_eq!(mo["tweaks"]["disableOneDriveAutoInstall"], true);
        assert_eq!(mo["tweaks"]["disableSearchBoxSuggestions"], true);
        assert_eq!(mo["tweaks"]["newShortcutNoSuffix"], true);
        assert_eq!(mo["tweaks"]["highQualityWallpaper"], true);
        assert_eq!(mo["tweaks"]["numLockOnLogin"], true);
        assert_eq!(mo["tweaks"]["disableAdsAndTips"], true);
        assert_eq!(mo["tweaks"]["disableCommDucking"], true);
        assert_eq!(mo["tweaks"]["disableReservedStorage"], false);
        assert_eq!(mo["tweaks"]["disableStartupDelay"], true);
        assert_eq!(mo["tweaks"]["disableWer"], true);
        assert_eq!(mo["tweaks"]["taskbarCombine"], "default");
        assert_eq!(mo["tweaks"]["enableTaskbarEndTask"], true);
        assert_eq!(mo["tweaks"]["disableAppAiFeatures"], false);
        assert_eq!(mo["tweaks"]["disablePhoneLinkInStart"], false);
        assert_eq!(mo["tweaks"]["disableSettingsHomeAndAds"], false);
        assert_eq!(mo["tweaks"]["disableLockScreenWidgets"], true);
        assert_eq!(mo["tweaks"]["disableSearchHighlights"], true);
        assert_eq!(mo["tweaks"]["disableWindowsBackup"], true);
        assert_eq!(mo["tweaks"]["disableScoobe"], true);
        assert_eq!(mo["tweaks"]["disableStartAccountNotifications"], true);
        assert_eq!(mo["tweaks"]["hideExplorerCloudRecommendations"], true);
        assert_eq!(mo["tweaks"]["disableGameDvr"], false);
        assert_eq!(mo["tweaks"]["disableFastStartup"], false);
        assert_eq!(mo["tweaks"]["disableModernStandbyNet"], false);
        assert_eq!(mo["tweaks"]["disablePca"], false);
        assert_eq!(mo["tweaks"]["enableLongPaths"], true);
        assert_eq!(mo["tweaks"]["disableStickyKeys"], true);
        assert_eq!(mo["tweaks"]["disableMouseAcceleration"], false);
        assert_eq!(mo["tweaks"]["hideExplorerGallery"], false);
        assert_eq!(mo["tweaks"]["hideDuplicateRemovableDrives"], true);
        assert_eq!(mo["tweaks"]["enableClipboardHistory"], false);
        assert_eq!(mo["tweaks"]["disableDeliveryOptimization"], true);
        assert_eq!(mo["tweaks"]["excludeDriverUpdates"], false);
        assert!(mo["tweaks"].get("disableBackgroundApps").is_none());

        // Explicit false overrides must stay forced true when EEA is enabled
        let eea_override_prof = json!({
            "meta": { "code": "Eea", "version": "261230" },
            "eeaRegion": { "enabled": true, "country": "de" },
            "securityAndTweaks": {
                "disableLockScreenWidgets": false,
                "disableSearchHighlights": false,
                "disableWindowsBackup": false,
                "disableScoobe": false,
                "disableStartAccountNotifications": false,
                "hideExplorerCloudRecommendations": false
            }
        });
        let mo_eea_raw =
            render_modernopt_config_json(&eea_override_prof, &real_tcat, "26H2", "Eea", "261230")
                .unwrap();
        let mo_eea: Value = serde_json::from_str(&mo_eea_raw).unwrap();
        for id in EEA_LINKED_TWEAK_IDS {
            assert_eq!(
                mo_eea["tweaks"][*id], true,
                "Expected EEA-linked tweak {id} forced true when EEA enabled"
            );
        }

        // When EEA is disabled, defaults and explicit user overrides are respected freely
        let non_eea_def_prof = json!({
            "meta": { "code": "NoEea", "version": "261230" },
            "eeaRegion": { "enabled": false, "country": "de" },
            "securityAndTweaks": {}
        });
        let mo_off_def: Value = serde_json::from_str(
            &render_modernopt_config_json(&non_eea_def_prof, &real_tcat, "26H2", "NoEea", "261230")
                .unwrap(),
        )
        .unwrap();
        assert_eq!(mo_off_def["tweaks"]["disableLockScreenWidgets"], true);
        assert_eq!(mo_off_def["tweaks"]["disableSearchHighlights"], true);
        assert_eq!(mo_off_def["tweaks"]["disableWindowsBackup"], false);
        assert_eq!(mo_off_def["tweaks"]["disableScoobe"], true);
        assert_eq!(mo_off_def["tweaks"]["disableStartAccountNotifications"], true);
        assert_eq!(mo_off_def["tweaks"]["hideExplorerCloudRecommendations"], true);

        let non_eea_ovr_prof = json!({
            "meta": { "code": "NoEeaOvr", "version": "261230" },
            "eeaRegion": { "enabled": false, "country": "de" },
            "securityAndTweaks": { "disableScoobe": false, "disableWindowsBackup": true }
        });
        let mo_off_ovr: Value = serde_json::from_str(
            &render_modernopt_config_json(
                &non_eea_ovr_prof,
                &real_tcat,
                "26H2",
                "NoEeaOvr",
                "261230",
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(mo_off_ovr["tweaks"]["disableScoobe"], false);
        assert_eq!(mo_off_ovr["tweaks"]["disableWindowsBackup"], true);

        // edge_only mode: enabled=false, geoId=68/IE, syncUserGeo=false, uninstallEdge=true,
        // does NOT lock the 6 eea_benefits tweaks, and ignores legacy defender="disabled"
        let edge_only_prof = json!({
            "meta": { "code": "EdgeOnly", "version": "261231" },
            "eeaRegion": { "mode": "edge_only", "enabled": false, "country": "DE", "syncUserGeo": true, "uninstallEdge": false },
            "securityAndTweaks": {
                "defender": "disabled",
                "disableLockScreenWidgets": false,
                "disableSearchHighlights": false,
                "disableWindowsBackup": false
            }
        });
        let mo_eo: Value = serde_json::from_str(
            &render_modernopt_config_json(&edge_only_prof, &real_tcat, "26H2", "EdgeOnly", "261231")
                .unwrap(),
        )
        .unwrap();
        assert_eq!(mo_eo["eeaRegion"]["mode"], "edge_only");
        assert_eq!(mo_eo["eeaRegion"]["enabled"], false);
        assert_eq!(mo_eo["eeaRegion"]["country"], "IE");
        assert_eq!(mo_eo["eeaRegion"]["geoId"], 68);
        assert_eq!(mo_eo["eeaRegion"]["syncUserGeo"], false);
        assert_eq!(mo_eo["eeaRegion"]["uninstallEdge"], true);
        assert!(mo_eo["tweaks"].get("defender").is_none());
        assert_eq!(mo_eo["tweaks"]["disableLockScreenWidgets"], false);
        assert_eq!(mo_eo["tweaks"]["disableSearchHighlights"], false);
        assert_eq!(mo_eo["tweaks"]["disableWindowsBackup"], false);
    }
}
