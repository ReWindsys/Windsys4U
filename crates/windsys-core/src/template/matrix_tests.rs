use super::*;
use crate::profiles::read_yaml_as_json;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::path::Path;

fn load_real_catalogs() -> (Value, Value) {
    let repo_root = Path::new(env!("CARGO_MANIFEST_DIR")).join(r"..\..");
    let tcat = read_yaml_as_json(&repo_root.join(r"catalog\tweaks-catalog.yaml")).unwrap();
    let pcat = read_yaml_as_json(&repo_root.join(r"catalog\packs-catalog.yaml")).unwrap();
    (tcat, pcat)
}

fn build_tweaks_map(tcat: &Value, bool_val: bool, enum_overrides: &[(&str, &str)]) -> Map<String, Value> {
    let mut map = Map::new();
    let overrides: HashMap<&str, &str> = enum_overrides.iter().copied().collect();
    for entry in tcat["tweaks"].as_array().unwrap() {
        let id = entry["id"].as_str().unwrap();
        let typ = entry["type"].as_str().unwrap();
        if typ == "bool" {
            map.insert(id.to_string(), Value::Bool(bool_val));
        } else if typ == "enum" {
            let val = overrides
                .get(id)
                .copied()
                .unwrap_or_else(|| entry["defaultValue"].as_str().unwrap());
            map.insert(id.to_string(), Value::String(val.to_string()));
        } else {
            panic!("unexpected tweak type '{typ}' for '{id}'");
        }
    }
    map
}

#[test]
fn matrix_all_on_renders_complete_artifacts_and_gbk_pack_order() {
    let (tcat, pcat) = load_real_catalogs();
    let mut tweaks = build_tweaks_map(
        &tcat,
        true,
        &[
            ("firewall", "enabled"),
            ("smartScreen", "enabled"),
            ("powerPlan", "ultimate"),
            ("taskbarAlign", "left"),
            ("taskbarSearchMode", "bar"),
            ("taskbarCombine", "never"),
        ],
    );
    assert_eq!(tweaks.len(), 74);
    tweaks.insert("defender".into(), Value::String("disabled".into()));
    tweaks.insert("runOOSU10".into(), Value::Bool(true));

    let prof = json!({
        "meta": {
            "code": "AllOn",
            "version": "${date(YYMMDD)}",
            "website": "https://example.invalid/all-on",
            "registeredOrganization": "OrgOn",
            "registeredOwner": "OwnerOn",
            "timeZone": "Tokyo Standard Time",
            "workgroup": "ALLONGRP"
        },
        "bypass": {
            "hardwareChecks": true,
            "oobeBypassNro": true,
            "preventBitLockerAutoEncrypt": true,
            "hideUnsupportedHardwareWatermark": true
        },
        "features": {
            "removeRecall": true,
            "builtinSudoMode": "newWindow"
        },
        "eeaRegion": {
            "enabled": true,
            "country": "de",
            "syncUserGeo": true,
            "uninstallEdge": true
        },
        "likeLtsc": {
            "pauseFeatureUpdates": true,
            "targetReleaseVersion": "26h2"
        },
        "deployUi": {
            "wtdrTakeover": true,
            "wshub": true,
            "outDateWarning": true,
            "outDate": {
                "mode": "fixed_date",
                "expireDays": 90,
                "fixedDate": "2020-01-01",
                "title": "矩阵提醒",
                "message": "构建于 ${buildDate}",
                "actionUrl": "https://example.invalid/dl",
                "actionButtonText": "更新",
                "countdownSeconds": 5
            },
            "oobeBlackTheme": true,
            "wallpaper": "runtime/wtdr/Wallpaper.jpg",
            "hostname": { "enabled": true, "mode": 1, "name": "WIN11-ALLON" },
            "uacLevel": 3,
            "driveLetterRestore": true,
            "osUpdateHook": true,
            "cleanupSetupDir": true
        },
        "securityAndTweaks": Value::Object(tweaks),
        "packs": {
            "vcredist": { "enabled": true, "mode": "full_aio" },
            "7zip": { "enabled": true },
            "chrome": { "enabled": true },
            "deployOrderCustomize": "BeforeTask",
            "desktopOrderCustomize": "AfterTask",
            "packOrder": ["custom:pk-def", "7zip", "custom:pk-dep", "vcredist", "chrome", "custom:pk-dsk"],
            "customPacks": [
                { "id": "pk-def", "file": "Def_Pack.7z", "title": "默认时机", "runTiming": "pack_default", "osUpdate": true },
                { "id": "pk-dep", "file": "Dep_Pack.7z", "title": "部署时机", "runTiming": "deploy", "osUpdate": false },
                { "id": "pk-dsk", "file": "Dsk_Pack.7z", "title": "桌面时机", "runTiming": "desktop", "osUpdate": true }
            ]
        },
        "volumes": [
            { "key": "Admin", "inherit": false, "enableAdminUser": true, "skipOobe": true, "customUser": "", "adminGroup": false, "nameTemplate": "Admin_${code}", "descTemplate": "DescA" },
            { "key": "NewAccount", "inherit": true, "enableAdminUser": false, "skipOobe": false, "customUser": "", "adminGroup": false, "nameTemplate": "New_${code}", "descTemplate": "DescB" },
            { "key": "Independent", "inherit": false, "enableAdminUser": false, "skipOobe": true, "customUser": "Ops", "adminGroup": true, "nameTemplate": "Ind_${code}", "descTemplate": "DescC" }
        ],
        "output": { "isoLabel": "W11_${code}" }
    });

    let stage = std::env::temp_dir().join(format!("ws_matrix_allon_{}", std::process::id()));
    let _ = fs::remove_dir_all(&stage);
    let mut vars = HashMap::new();
    vars.insert("buildver".into(), "26300.10253".into());
    let rendered = render_workflow_artifacts(
        &stage,
        &prof,
        &tcat,
        &pcat,
        Path::new("nonexistent"),
        &vars,
        "26H2",
        false,
    )
    .unwrap();

    assert_eq!(rendered.volumes.len(), 3);
    assert!(!rendered.volumes[0].inherit);
    assert!(rendered.volumes[1].inherit);
    assert!(!rendered.volumes[2].inherit);
    assert!(!stage.join(r"common\Windsys_Setup\tis").exists());

    // ModernOpt config.json
    let mo_raw =
        fs::read_to_string(stage.join(r"common\Windsys_Setup\ModernOpt\config.json")).unwrap();
    let mo: Value = serde_json::from_str(&mo_raw).unwrap();
    assert_eq!(mo["features"]["removeRecall"], true);
    assert_eq!(mo["features"]["builtinSudoMode"], "newWindow");
    assert_eq!(mo["eeaRegion"]["enabled"], true);
    assert_eq!(mo["eeaRegion"]["country"], "DE");
    assert_eq!(mo["eeaRegion"]["geoId"], 94);
    assert_eq!(mo["eeaRegion"]["syncUserGeo"], true);
    assert_eq!(mo["eeaRegion"]["uninstallEdge"], true);
    assert_eq!(mo["likeLtsc"]["pauseFeatureUpdates"], true);
    assert_eq!(mo["likeLtsc"]["targetReleaseVersion"], "26H2");
    assert_eq!(mo["outDate"]["enabled"], true);
    assert_eq!(mo["outDate"]["mode"], "fixed_date");
    assert_eq!(mo["outDate"]["fixedDate"], "2020-01-01");
    assert_eq!(mo["outDate"]["countdownSeconds"], 5);
    assert_eq!(mo["tweaks"].as_object().unwrap().len(), 74);
    assert!(mo["tweaks"].get("defender").is_none());
    assert_eq!(mo["deployUi"]["wallpaperFile"], "Wallpaper.jpg");
    assert_eq!(mo["deployUi"]["lockScreenFile"], "");
    for entry in tcat["tweaks"].as_array().unwrap() {
        let id = entry["id"].as_str().unwrap();
        if entry["type"] == "bool" {
            assert_eq!(mo["tweaks"][id], true, "M-ALL-ON expected {id}=true");
        }
    }
    assert_eq!(mo["eeaRegion"]["mode"], "eea");
    assert_eq!(mo["tweaks"]["firewall"], "enabled");
    assert_eq!(mo["tweaks"]["smartScreen"], "enabled");
    assert_eq!(mo["tweaks"]["powerPlan"], "ultimate");
    assert_eq!(mo["tweaks"]["taskbarAlign"], "left");
    assert_eq!(mo["tweaks"]["taskbarSearchMode"], "bar");
    assert_eq!(mo["tweaks"]["taskbarCombine"], "never");

    // Oobe.xml generated with DE GeoID 94
    let oobe_xml =
        fs::read_to_string(stage.join(r"common\Windows\System32\Oobe\Info\Oobe.xml")).unwrap();
    assert!(oobe_xml.contains("<location>94</location>"));
    assert!(unattend::validate_xml_well_formed(&oobe_xml).is_ok());

    // WTDR_SysOpt.ini leaves DisableWD empty even when legacy defender=disabled is present
    let sysopt =
        fs::read_to_string(stage.join(r"common\Windsys_Setup\WTDR\WTDR_SysOpt.ini")).unwrap();
    assert!(sysopt.contains("DisableWD=\r\n"));
    assert!(sysopt.contains("ClearIconCache=\r\n"));
    assert!(sysopt.contains("Wallpaper=Wallpaper.jpg\r\n"));
    assert!(sysopt.contains("LockScreen=\r\n"));

    // WTDR_Config.ini per volume
    let w1 = fs::read_to_string(
        stage.join(r"volumes\Admin\Windsys_Setup\WTDR\WTDR_Config.ini"),
    )
    .unwrap();
    assert!(w1.contains("Show-OutDateWarning.ps1"));
    assert!(w1.contains(r"WSHub.exe|-deploying||1"));
    assert!(w1.contains("BlackTheme=1\r\n"));
    assert!(w1.contains("Changer=1\r\nMode=1\r\nName=WIN11-ALLON\r\n"));
    assert!(w1.contains("Level=3\r\n"));
    assert!(w1.contains("Deploy_OrderCustomize=BeforeTask\r\nDesktop_OrderCustomize=AfterTask\r\n"));
    assert!(w1.contains("DelMe=Y\r\nByeDel=%SystemDrive%\\Windsys_Setup\\\r\n"));
    assert!(w1.contains("AdminUser=1\r\n"));

    let w3 = fs::read_to_string(
        stage.join(r"volumes\Independent\Windsys_Setup\WTDR\WTDR_Config.ini"),
    )
    .unwrap();
    assert!(w3.contains("CustomUser=Ops\r\nAdminGroup=1\r\n"));

    // unattend.xml checks
    let u1 = fs::read_to_string(stage.join(r"volumes\Admin\Windows\Panther\unattend.xml")).unwrap();
    let u2 =
        fs::read_to_string(stage.join(r"volumes\NewAccount\Windows\Panther\unattend.xml")).unwrap();
    assert!(u1.contains("<SkipMachineOOBE>true</SkipMachineOOBE>"));
    assert!(u1.contains("<RegisteredOwner>OwnerOn</RegisteredOwner>"));
    assert!(u1.contains("<TimeZone>Tokyo Standard Time</TimeZone>"));
    assert!(u1.contains("<JoinWorkgroup>ALLONGRP</JoinWorkgroup>"));
    assert!(!u2.contains("<SkipMachineOOBE>true</SkipMachineOOBE>"));

    // Pack_Config.ini (GBK + CRLF + order + vcredist full_aio without /aiR)
    let pk_bytes =
        fs::read(stage.join(r"common\Windsys_Setup\WTDR\WTDR.Pack\Pack_Config.ini")).unwrap();
    let (pk_txt, _, had_err) = encoding_rs::GBK.decode(&pk_bytes);
    assert!(!had_err);
    assert!(pk_txt.contains("\r\n"));
    assert!(!pk_txt.contains("/aiR"));
    assert!(pk_txt.contains("/aiX239TE /gm2"));
    assert!(pk_txt.contains("/ai58 /gm2"));
    let i_def = pk_txt.find("Pack_Name=Def_Pack.7z").unwrap();
    let i_7z = pk_txt.find("Pack_Name=7Zip_X64_Pack.7z").unwrap();
    let i_dep = pk_txt.find("Pack_Name=Dep_Pack.7z").unwrap();
    let i_vc = pk_txt.find("Pack_Name=VisualCppRedist_AIO_abbodi1406_Pack.7z").unwrap();
    let i_ch = pk_txt.find("Pack_Name=Chrome_Standalone_X64_Pack.7z").unwrap();
    let i_dsk = pk_txt.find("Pack_Name=Dsk_Pack.7z").unwrap();
    assert!(i_def < i_7z && i_7z < i_dep && i_dep < i_vc && i_vc < i_ch && i_ch < i_dsk);
    assert!(pk_txt.contains("Pack_Name=Dep_Pack.7z\r\nPack_Title=部署时机\r\nFirstDesktop=0\r\n"));
    assert!(pk_txt.contains("Pack_Name=Dsk_Pack.7z\r\nPack_Title=桌面时机\r\nOSUpdate=1\r\nFirstDesktop=1\r\n"));

    let _ = fs::remove_dir_all(&stage);
}

#[test]
fn matrix_all_off_and_enum_alt_and_eea_isolation() {
    let (tcat, pcat) = load_real_catalogs();

    // 1. M-ALL-OFF
    let tweaks_off = build_tweaks_map(
        &tcat,
        false,
        &[
            ("firewall", "disabled_profiles"),
            ("smartScreen", "disabled"),
            ("powerPlan", "balanced"),
            ("taskbarAlign", "center"),
            ("taskbarSearchMode", "hide"),
            ("taskbarCombine", "whenFull"),
        ],
    );
    let prof_off = json!({
        "meta": { "code": "AllOff", "version": "261231", "website": "", "registeredOrganization": "S", "registeredOwner": "O", "timeZone": "UTC", "workgroup": "WORKGROUP" },
        "bypass": { "hardwareChecks": false, "oobeBypassNro": false, "preventBitLockerAutoEncrypt": false, "hideUnsupportedHardwareWatermark": false },
        "features": { "removeRecall": false, "builtinSudoMode": "off" },
        "eeaRegion": { "enabled": false, "country": "IE", "syncUserGeo": false, "uninstallEdge": false },
        "likeLtsc": { "pauseFeatureUpdates": false, "targetReleaseVersion": "" },
        "deployUi": {
            "wtdrTakeover": false,
            "wshub": false,
            "outDateWarning": false,
            "oobeBlackTheme": false,
            "wallpaper": "",
            "hostname": { "enabled": false, "mode": 3, "name": "W11" },
            "uacLevel": 4,
            "driveLetterRestore": false,
            "osUpdateHook": false,
            "cleanupSetupDir": false
        },
        "securityAndTweaks": Value::Object(tweaks_off),
        "packs": { "vcredist": { "enabled": true, "mode": "modern_only" } },
        "volumes": [{ "key": "Admin", "inherit": false, "enableAdminUser": true, "skipOobe": true, "nameTemplate": "A", "descTemplate": "A" }],
        "output": { "isoLabel": "OFF" }
    });
    let stage_off = std::env::temp_dir().join(format!("ws_matrix_alloff_{}", std::process::id()));
    let _ = fs::remove_dir_all(&stage_off);
    render_workflow_artifacts(
        &stage_off,
        &prof_off,
        &tcat,
        &pcat,
        Path::new("nonexistent"),
        &HashMap::new(),
        "26H2",
        false,
    )
    .unwrap();

    let mo_off: Value = serde_json::from_str(
        &fs::read_to_string(stage_off.join(r"common\Windsys_Setup\ModernOpt\config.json")).unwrap(),
    )
    .unwrap();
    for entry in tcat["tweaks"].as_array().unwrap() {
        let id = entry["id"].as_str().unwrap();
        if entry["type"] == "bool" {
            assert_eq!(mo_off["tweaks"][id], false, "M-ALL-OFF expected {id}=false");
        }
    }
    assert_eq!(mo_off["features"]["builtinSudoMode"], "off");
    assert_eq!(mo_off["tweaks"]["powerPlan"], "balanced");
    assert_eq!(mo_off["tweaks"]["taskbarAlign"], "center");
    assert_eq!(mo_off["tweaks"]["taskbarSearchMode"], "hide");
    assert_eq!(mo_off["tweaks"]["taskbarCombine"], "whenFull");
    assert!(!stage_off.join(r"common\Windows\System32\Oobe\Info\Oobe.xml").exists());

    let w_off = fs::read_to_string(
        stage_off.join(r"volumes\Admin\Windsys_Setup\WTDR\WTDR_Config.ini"),
    )
    .unwrap();
    assert!(!w_off.contains("Show-OutDateWarning.ps1"));
    assert!(!w_off.contains("WSHub.exe"));
    assert!(w_off.contains("BlackTheme=0\r\n"));
    assert!(w_off.contains("Changer=0\r\n"));
    assert!(w_off.contains("Level=4\r\n"));
    assert!(w_off.contains("Use=0\r\nNoteLetter=0\r\n"));
    assert!(w_off.contains("DelMe=N\r\nByeDel=\r\n"));
    assert!(w_off.contains("[OSUpdate]\r\nUse=0\r\n"));
    let sysopt_off =
        fs::read_to_string(stage_off.join(r"common\Windsys_Setup\WTDR\WTDR_SysOpt.ini")).unwrap();
    assert!(sysopt_off.contains("DisableWD=\r\n"));
    assert!(sysopt_off.contains("ClearIconCache=\r\n"));
    assert!(sysopt_off.contains("Wallpaper=\r\n"));
    let _ = fs::remove_dir_all(&stage_off);

    // 2. M-ENUM-ALT
    let tweaks_alt = build_tweaks_map(
        &tcat,
        false,
        &[
            ("firewall", "enabled"),
            ("smartScreen", "enabled"),
            ("powerPlan", "auto"),
            ("taskbarAlign", "default"),
            ("taskbarSearchMode", "iconAndLabel"),
            ("taskbarCombine", "always"),
        ],
    );
    let prof_alt = json!({
        "meta": { "code": "Alt", "version": "261231" },
        "features": { "removeRecall": false, "builtinSudoMode": "disableInput" },
        "eeaRegion": { "enabled": true, "country": "se", "syncUserGeo": false, "uninstallEdge": false },
        "appx": { "strict": true, "keepList": [] },
        "deployUi": { "outDateWarning": true, "outDate": { "mode": "days_after_build", "expireDays": 30 }, "hostname": { "enabled": true, "mode": 2, "name": "" } },
        "securityAndTweaks": Value::Object(tweaks_alt),
        "packs": {},
        "volumes": [{ "key": "Admin", "inherit": false, "enableAdminUser": true, "skipOobe": true, "nameTemplate": "A", "descTemplate": "A" }],
        "output": { "isoLabel": "ALT" }
    });
    let mo_alt: Value = serde_json::from_str(
        &render_modernopt_config_json(&prof_alt, &tcat, "26H2", "Alt", "261231").unwrap(),
    )
    .unwrap();
    assert_eq!(mo_alt["features"]["builtinSudoMode"], "disableInput");
    assert_eq!(mo_alt["eeaRegion"]["country"], "SE");
    assert_eq!(mo_alt["eeaRegion"]["geoId"], 221);
    assert_eq!(mo_alt["eeaRegion"]["syncUserGeo"], true);
    assert!(mo_alt["tweaks"].get("defender").is_none());
    assert_eq!(mo_alt["tweaks"]["firewall"], "enabled");
    assert_eq!(mo_alt["tweaks"]["smartScreen"], "enabled");
    assert_eq!(mo_alt["tweaks"]["powerPlan"], "auto");
    assert_eq!(mo_alt["tweaks"]["taskbarAlign"], "default");
    assert_eq!(mo_alt["tweaks"]["taskbarSearchMode"], "iconAndLabel");
    assert_eq!(mo_alt["tweaks"]["taskbarCombine"], "always");

    // 3. M-EEA-ISOLATION (3-ON / 3-OFF when EEA disabled; forced all-ON when EEA enabled)
    let prof_iso_off = json!({
        "meta": { "code": "IsoOff", "version": "261231" },
        "eeaRegion": { "enabled": false, "country": "DE", "syncUserGeo": false, "uninstallEdge": false },
        "securityAndTweaks": {
            "disableLockScreenWidgets": true,
            "disableSearchHighlights": false,
            "disableWindowsBackup": true,
            "disableScoobe": false,
            "disableStartAccountNotifications": true,
            "hideExplorerCloudRecommendations": false
        }
    });
    let mo_iso_off: Value = serde_json::from_str(
        &render_modernopt_config_json(&prof_iso_off, &tcat, "26H2", "IsoOff", "261231").unwrap(),
    )
    .unwrap();
    assert_eq!(mo_iso_off["tweaks"]["disableLockScreenWidgets"], true);
    assert_eq!(mo_iso_off["tweaks"]["disableSearchHighlights"], false);
    assert_eq!(mo_iso_off["tweaks"]["disableWindowsBackup"], true);
    assert_eq!(mo_iso_off["tweaks"]["disableScoobe"], false);
    assert_eq!(mo_iso_off["tweaks"]["disableStartAccountNotifications"], true);
    assert_eq!(mo_iso_off["tweaks"]["hideExplorerCloudRecommendations"], false);

    let mut prof_iso_on = prof_iso_off.clone();
    prof_iso_on["eeaRegion"]["enabled"] = json!(true);
    let mo_iso_on: Value = serde_json::from_str(
        &render_modernopt_config_json(&prof_iso_on, &tcat, "26H2", "IsoOn", "261231").unwrap(),
    )
    .unwrap();
    for id in EEA_LINKED_TWEAK_IDS {
        assert_eq!(mo_iso_on["tweaks"][*id], true, "EEA enabled must force {id}=true");
    }

    // 4. M-EDGE-ONLY (no Oobe.xml, DisableWD blank, 6 eea_benefits unlocked)
    let prof_eo = json!({
        "meta": { "code": "EdgeOnly", "version": "261231" },
        "eeaRegion": { "mode": "edge_only", "enabled": false, "country": "DE", "syncUserGeo": true, "uninstallEdge": false },
        "securityAndTweaks": {
            "defender": "disabled",
            "disableLockScreenWidgets": false,
            "disableSearchHighlights": false,
            "disableWindowsBackup": false
        },
        "volumes": [{ "key": "Admin", "inherit": false, "enableAdminUser": true, "skipOobe": true, "nameTemplate": "A", "descTemplate": "A" }]
    });
    let stage_eo = std::env::temp_dir().join(format!("ws_matrix_edgeonly_{}", std::process::id()));
    let _ = fs::remove_dir_all(&stage_eo);
    render_workflow_artifacts(&stage_eo, &prof_eo, &tcat, &pcat, Path::new("nonexistent"), &HashMap::new(), "26H2", false).unwrap();
    assert!(!stage_eo.join(r"common\Windows\System32\Oobe\Info\Oobe.xml").exists());
    let sysopt_eo = fs::read_to_string(stage_eo.join(r"common\Windsys_Setup\WTDR\WTDR_SysOpt.ini")).unwrap();
    assert!(sysopt_eo.contains("DisableWD=\r\n"));
    let mo_eo: Value = serde_json::from_str(&fs::read_to_string(stage_eo.join(r"common\Windsys_Setup\ModernOpt\config.json")).unwrap()).unwrap();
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
    let _ = fs::remove_dir_all(&stage_eo);
}
