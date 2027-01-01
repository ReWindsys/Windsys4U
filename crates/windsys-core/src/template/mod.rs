mod modernopt;
mod pack_config;
mod unattend;
mod wtdr;
#[cfg(test)]
mod matrix_tests;

pub use crate::schema::{
    get_bool, get_i64, get_str, is_tweak_forced_by_eea, resolve_tweak_bool, resolve_tweak_str,
    validate_target_release_version, validate_workflow_hostname, EEA_LINKED_TWEAK_IDS,
};
pub use modernopt::{render_modernopt_config_json, render_modernopt_config_json_with_media};
pub use pack_config::{
    extract_pack_names_from_config_text, render_pack_config, resolve_pack_archive_file,
    PackConfigOutput,
};
pub use unattend::{render_oobe_xml, render_unattend_xml, render_unattend_xml_for_arch, validate_volume_key};
pub use wtdr::{
    normalize_desktop_wallpaper_name, normalize_lockscreen_wallpaper_name,
    persistent_lockscreen_file_name, render_wtdr_config, render_wtdr_config_with_vars,
    render_wtdr_sysopt_with_catalog, render_wtdr_sysopt_with_overrides, resolve_outdate_config,
};

use crate::encoding::{
    expand_workflow_template, sanitize_ini_value, write_text_gbk, write_text_utf8_nobom,
};
use chrono::Local;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RenderedVolume {
    pub key: String,
    pub inherit: bool,
    pub name: String,
    pub description: String,
    pub dir: PathBuf,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RenderedArtifacts {
    pub stage_dir: PathBuf,
    pub common_dir: PathBuf,
    pub volumes: Vec<RenderedVolume>,
    pub missing_packs: Vec<String>,
    pub pack_count: usize,
    pub code: String,
    pub version: String,
    pub iso_label: String,
}

#[allow(clippy::too_many_arguments)]
pub fn render_workflow_artifacts(
    stage_dir: &Path,
    profile: &Value,
    tweaks_catalog: &Value,
    packs_catalog: &Value,
    packs_dir: &Path,
    template_vars: &HashMap<String, String>,
    target_release_version: &str,
    strict_pack_check: bool,
) -> Result<RenderedArtifacts, String> {
    if stage_dir.exists() {
        fs::remove_dir_all(stage_dir)
            .map_err(|e| format!("Failed cleaning stage dir '{}': {e}", stage_dir.display()))?;
    }
    fs::create_dir_all(stage_dir)
        .map_err(|e| format!("Failed creating stage dir '{}': {e}", stage_dir.display()))?;

    let code = sanitize_ini_value(&expand_workflow_template(
        get_str(profile, &["meta", "code"]),
        template_vars,
    ));
    let ver = sanitize_ini_value(&expand_workflow_template(
        get_str(profile, &["meta", "version"]),
        template_vars,
    ));
    let mut effective_vars =
        crate::schema::resolve_source_os_template_vars("", "X64", "Professional");
    effective_vars.extend(template_vars.clone());
    effective_vars.insert("code".into(), code.clone());
    effective_vars.insert("version".into(), ver.clone());
    let target_arch = effective_vars
        .get("arch")
        .map(String::as_str)
        .unwrap_or("X64");
    let website = sanitize_ini_value(get_str(profile, &["meta", "website"]));
    let build_time = Local::now().format("%Y/%m/%d %H:%M:%S").to_string();

    let common_dir = stage_dir.join("common");

    // 1. Windows\Windsys.ini (UTF-8 NoBOM)
    let windsys_ini = format!(
        "[Windsys]\r\nCode={code}\r\nVer={ver}\r\nBuildTime={build_time}\r\nWebsite={website}\r\n"
    );
    write_text_utf8_nobom(&common_dir.join(r"Windows\Windsys.ini"), &windsys_ini)?;

    // 2. WTDR_SysOpt.ini (UTF-8 NoBOM)
    write_text_utf8_nobom(
        &common_dir.join(r"Windsys_Setup\WTDR\WTDR_SysOpt.ini"),
        &render_wtdr_sysopt_with_overrides(profile, tweaks_catalog, None, None),
    )?;

    // 3. WTDR.Pack\Pack_Config.ini (GBK / CP936!)
    let pack_res = render_pack_config(profile, packs_catalog, packs_dir, strict_pack_check)?;
    write_text_gbk(
        &common_dir.join(r"Windsys_Setup\WTDR\WTDR.Pack\Pack_Config.ini"),
        &pack_res.content,
    )?;

    // 4. ModernOpt\config.json (UTF-8 NoBOM)
    let modern_json = render_modernopt_config_json(
        profile,
        tweaks_catalog,
        target_release_version,
        &code,
        &ver,
    )?;
    write_text_utf8_nobom(
        &common_dir.join(r"Windsys_Setup\ModernOpt\config.json"),
        &modern_json,
    )?;

    // 4b. Oobe.xml pre-selected location whenever full EEA mode is enabled (UTF-8 NoBOM)
    if crate::schema::is_eea_sync_geo(profile) {
        let (geo_id, _) =
            crate::schema::get_eea_geo_info(get_str(profile, &["eeaRegion", "country"]));
        let oobe_xml = render_oobe_xml(geo_id)?;
        write_text_utf8_nobom(
            &common_dir.join(r"Windows\System32\Oobe\Info\Oobe.xml"),
            &oobe_xml,
        )?;
        write_text_utf8_nobom(
            &common_dir.join(r"Windows\System32\Oobe\Info\default\Oobe.xml"),
            &oobe_xml,
        )?;
    }

    // 5. Per-volume unattend.xml & WTDR_Config.ini (UTF-8 NoBOM)
    let mut vol_results = Vec::new();
    let mut seen_keys: HashSet<String> = HashSet::new();
    let vols = profile
        .get("volumes")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    for vol in vols {
        let vol_key = get_str(vol, &["key"]).trim().to_string();
        validate_volume_key(&vol_key)?;
        if !seen_keys.insert(vol_key.to_ascii_lowercase()) {
            return Err(format!("Duplicate volume key in profile: '{vol_key}'"));
        }
        let vol_dir = stage_dir.join("volumes").join(&vol_key);
        let unattend = render_unattend_xml_for_arch(profile, vol, target_arch)?;
        let wtdr_cfg = render_wtdr_config_with_vars(profile, vol, &effective_vars)?;

        write_text_utf8_nobom(&vol_dir.join(r"Windows\Panther\unattend.xml"), &unattend)?;
        write_text_utf8_nobom(
            &vol_dir.join(r"Windsys_Setup\WTDR\WTDR_Config.ini"),
            &wtdr_cfg,
        )?;

        let vol_name = expand_workflow_template(get_str(vol, &["nameTemplate"]), &effective_vars);
        let vol_desc = expand_workflow_template(get_str(vol, &["descTemplate"]), &effective_vars);
        vol_results.push(RenderedVolume {
            key: vol_key,
            inherit: get_bool(vol, &["inherit"], false),
            name: vol_name,
            description: vol_desc,
            dir: vol_dir,
        });
    }

    let iso_label =
        expand_workflow_template(get_str(profile, &["output", "isoLabel"]), &effective_vars);

    Ok(RenderedArtifacts {
        stage_dir: stage_dir.to_path_buf(),
        common_dir,
        volumes: vol_results,
        missing_packs: pack_res.missing_packs,
        pack_count: pack_res.pack_count,
        code,
        version: ver,
        iso_label,
    })
}

pub fn new_profile_snapshot_yaml(
    profile: &Value,
    profile_name: &str,
    build_ver: &str,
    edition_id: &str,
    arch: &str,
) -> Result<String, String> {
    let stamp = Local::now().to_rfc3339();
    let header = format!(
        "# Windsys-Profile-Snapshot\r\n\
# GeneratedAt: {stamp}\r\n\
# SourceProfile: {profile_name}\r\n\
# SourceBuild: {build_ver}\r\n\
# SourceEdition: {edition_id}\r\n\
# SourceArch: {arch}\r\n\
# Note: Load this file at Step 1 in Windsys Studio or pass via Build.ps1 -Profile <path>\r\n"
    );
    let body = serde_yaml_ng::to_string(profile)
        .map_err(|e| format!("Failed serializing snapshot YAML: {e}"))?;
    Ok(format!("{header}{}\r\n", body.trim_end()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn validates_volume_keys_and_expands_meta_code_templates() {
        for bad in ["", ".", "..", r"..\evil", "a/b", "CON", "NUL", "bad name"] {
            assert!(validate_volume_key(bad).is_err(), "should reject '{bad}'");
        }
        assert!(validate_volume_key("Admin").is_ok());
        assert!(validate_volume_key("New_Account-2").is_ok());

        let stage = std::env::temp_dir().join(format!("ws_tmpl_test_{}", std::process::id()));
        let prof = json!({
            "meta": { "code": "Std_${date(YYYY)}", "version": "${date(YYMMDD)}", "website": "", "registeredOrganization": "W", "registeredOwner": "U", "timeZone": "China Standard Time", "workgroup": "WORKGROUP" },
            "bypass": {},
            "features": { "builtinSudoMode": "inline" },
            "eeaRegion": {},
            "likeLtsc": {},
            "deployUi": { "hostname": { "enabled": false, "mode": 3, "name": "W11" } },
            "securityAndTweaks": { "disableWer": true, "hideQuickAccessRecent": false },
            "packs": {},
            "volumes": [
                { "key": "Admin", "inherit": false, "enableAdminUser": true, "skipOobe": true, "nameTemplate": "Vol_${code}", "descTemplate": "Desc_${code}" }
            ],
            "output": { "isoLabel": "W11_${code}" }
        });
        let vars = HashMap::new();
        let res = render_workflow_artifacts(&stage, &prof, &json!({}), &json!({}), Path::new("nonexistent"), &vars, "", false).unwrap();
        assert!(!res.code.contains("${date("));
        assert_eq!(res.volumes[0].name, format!("Vol_{}", res.code));
        assert_eq!(res.iso_label, format!("W11_{}", res.code));

        // Duplicate volume keys (case-insensitive) must be rejected
        let mut dup_prof = prof.clone();
        dup_prof["volumes"] = json!([
            { "key": "Admin", "inherit": false, "nameTemplate": "A", "descTemplate": "A" },
            { "key": "admin", "inherit": true, "nameTemplate": "B", "descTemplate": "B" }
        ]);
        assert!(render_workflow_artifacts(&stage, &dup_prof, &json!({}), &json!({}), Path::new("nonexistent"), &vars, "", false).is_err());
        let _ = fs::remove_dir_all(&stage);
    }

    #[test]
    fn renders_oobe_xml_only_when_eea_sync_geo_enabled() {
        let pcat = json!({ "packs": [] });
        let tcat = json!({ "forcedDisabledTisKeys": [], "tweaks": [] });
        let base_dir = std::env::temp_dir().join(format!("ws_oobe_xml_{}", std::process::id()));
        let vars = HashMap::new();

        let make_prof = |enabled: bool, sync: bool, country: &str| {
            json!({
                "meta": { "code": "T", "version": "261230", "website": "", "registeredOrganization": "W", "registeredOwner": "U", "timeZone": "China Standard Time", "workgroup": "WORKGROUP" },
                "eeaRegion": { "enabled": enabled, "country": country, "syncUserGeo": sync, "uninstallEdge": false },
                "deployUi": { "hostname": { "enabled": false, "mode": 3, "name": "W11" } },
                "packs": {},
                "volumes": [{ "key": "NewAccount", "inherit": false, "enableAdminUser": false, "skipOobe": false, "nameTemplate": "N", "descTemplate": "N" }]
            })
        };

        let s_on = base_dir.join("on");
        let prof_on = make_prof(true, true, "se");
        render_workflow_artifacts(&s_on, &prof_on, &tcat, &pcat, Path::new("nonexistent"), &vars, "26H2", false).unwrap();
        let o1 = s_on.join(r"common\Windows\System32\Oobe\Info\Oobe.xml");
        let o2 = s_on.join(r"common\Windows\System32\Oobe\Info\default\Oobe.xml");
        assert!(o1.is_file());
        assert!(o2.is_file());
        let txt = fs::read_to_string(&o1).unwrap();
        assert!(!txt.starts_with('\u{feff}'));
        assert!(unattend::validate_xml_well_formed(&txt).is_ok());
        assert!(txt.contains("<location>221</location>"));
        assert_eq!(fs::read_to_string(&o2).unwrap(), txt);

        let s_off_en = base_dir.join("off_en");
        render_workflow_artifacts(&s_off_en, &make_prof(false, true, "se"), &tcat, &pcat, Path::new("nonexistent"), &vars, "26H2", false).unwrap();
        assert!(!s_off_en.join(r"common\Windows\System32\Oobe\Info\Oobe.xml").exists());

        let s_off_sync = base_dir.join("off_sync");
        render_workflow_artifacts(&s_off_sync, &make_prof(true, false, "se"), &tcat, &pcat, Path::new("nonexistent"), &vars, "26H2", false).unwrap();
        // Full EEA mode always enforces Oobe.xml Geo sync even if legacy syncUserGeo=false
        assert!(s_off_sync.join(r"common\Windows\System32\Oobe\Info\Oobe.xml").is_file());

        let s_edge_only = base_dir.join("edge_only");
        let mut prof_edge_only = make_prof(false, true, "se");
        prof_edge_only["eeaRegion"]["mode"] = json!("edge_only");
        render_workflow_artifacts(&s_edge_only, &prof_edge_only, &tcat, &pcat, Path::new("nonexistent"), &vars, "26H2", false).unwrap();
        assert!(!s_edge_only.join(r"common\Windows\System32\Oobe\Info\Oobe.xml").exists());

        let _ = fs::remove_dir_all(&base_dir);
    }

    #[test]
    fn rendered_artifacts_enforce_byte_level_encodings_and_minimal_profile_defaults() {
        let pcat = json!({
            "packs": [
                { "id": "7zip", "name": "7-Zip", "packFilePattern": "7Zip*_X64_Pack.7z", "defaultPackFile": "7Zip_X64_Pack.7z", "firstDesktop": false, "osUpdate": true }
            ]
        });
        let tcat = json!({
            "forcedDisabledTisKeys": ["Optimize/DeleteScheduledDefrag"],
            "tweaks": [
                { "id": "showFileExt", "target": "tis", "tisKey": "Shell/Explorer/DismPP_ShowFileExtName", "defaultValue": true }
            ]
        });
        // Minimal partial legacy profile missing optional sections
        let minimal_prof = json!({
            "meta": { "code": "MIN", "version": "261230" },
            "packs": {
                "7zip": { "enabled": true },
                "customPacks": [
                    { "id": "legacy-only", "file": "Legacy_中文_Pack.7z", "title": "旧版测试包", "firstDesktop": true }
                ]
            },
            "volumes": [
                { "key": "Admin", "enableAdminUser": true, "skipOobe": true, "nameTemplate": "Win11" }
            ]
        });
        let stage = std::env::temp_dir().join(format!("ws_enc_stage_{}", std::process::id()));
        let _ = fs::remove_dir_all(&stage);
        let vars = HashMap::new();
        render_workflow_artifacts(&stage, &minimal_prof, &tcat, &pcat, Path::new("nonexistent"), &vars, "25H2", false).unwrap();

        let nobom_files = [
            r"common\Windows\Windsys.ini",
            r"common\Windsys_Setup\WTDR\WTDR_SysOpt.ini",
            r"common\Windsys_Setup\ModernOpt\config.json",
            r"volumes\Admin\Windows\Panther\unattend.xml",
            r"volumes\Admin\Windsys_Setup\WTDR\WTDR_Config.ini",
        ];
        assert!(!stage.join(r"common\Windsys_Setup\tis").exists());
        for rel in nobom_files {
            let bytes = fs::read(stage.join(rel)).unwrap();
            assert!(
                !(bytes.len() >= 3 && bytes[0] == 0xEF && bytes[1] == 0xBB && bytes[2] == 0xBF),
                "{rel} must NOT contain UTF-8 BOM"
            );
            let txt = std::str::from_utf8(&bytes).unwrap();
            assert!(txt.contains("\r\n"), "{rel} must use CRLF line endings");
        }

        let pk_bytes = fs::read(stage.join(r"common\Windsys_Setup\WTDR\WTDR.Pack\Pack_Config.ini")).unwrap();
        let (decoded, _, had_err) = encoding_rs::GBK.decode(&pk_bytes);
        assert!(!had_err, "Pack_Config.ini must be valid GBK/CP936");
        assert!(decoded.contains("\r\n"), "Pack_Config.ini must use CRLF");
        assert!(decoded.contains("旧版测试包"));
        assert!(decoded.contains("FirstDesktop=1"));

        let _ = fs::remove_dir_all(&stage);
    }

    #[test]
    fn expands_dynamic_os_arch_and_edition_vars_for_win10_win11_and_arm64() {
        let base = std::env::temp_dir().join(format!("ws_dyn_vars_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let prof = json!({
            "meta": { "code": "Standard", "version": "270101", "website": "", "registeredOrganization": "W", "registeredOwner": "U", "timeZone": "China Standard Time", "workgroup": "WORKGROUP" },
            "deployUi": { "hostname": { "enabled": true, "mode": 3, "name": "${osShort}" } },
            "volumes": [{ "key": "Admin", "inherit": false, "enableAdminUser": true, "skipOobe": true, "nameTemplate": "Admin|Windsys ${os} ${editionShort} ${arch} (${code}_${buildver})", "descTemplate": "Admin|Windsys ${os} ${editionShort} ${arch}" }],
            "output": { "isoLabel": "${osShort}_${arch}_${buildver}_${code}" }
        });

        let mut vars_w10 = crate::schema::resolve_source_os_template_vars("19045.7943", "X64", "Professional");
        vars_w10.insert("buildver".into(), "19045.7943".into());
        let r10 = render_workflow_artifacts(&base.join("w10"), &prof, &json!({}), &json!({}), Path::new("nonexistent"), &vars_w10, "22H2", false).unwrap();
        assert_eq!(r10.iso_label, "W10_X64_19045.7943_Standard");
        assert_eq!(r10.volumes[0].name, "Admin|Windsys Win10 Pro X64 (Standard_19045.7943)");
        let wtdr10 = fs::read_to_string(base.join(r"w10\volumes\Admin\Windsys_Setup\WTDR\WTDR_Config.ini")).unwrap();
        assert!(wtdr10.contains("Name=W10\r\n"));

        let mut prof_ltsc = prof.clone();
        prof_ltsc["deployUi"]["hostname"]["name"] = json!("${osShort}L");
        let _ = render_workflow_artifacts(&base.join("w10l"), &prof_ltsc, &json!({}), &json!({}), Path::new("nonexistent"), &vars_w10, "22H2", false).unwrap();
        let wtdr10l = fs::read_to_string(base.join(r"w10l\volumes\Admin\Windsys_Setup\WTDR\WTDR_Config.ini")).unwrap();
        assert!(wtdr10l.contains("Name=W10L\r\n"));

        let mut vars_w11 = crate::schema::resolve_source_os_template_vars("26300.10253", "X64", "Professional");
        vars_w11.insert("buildver".into(), "26300.10253".into());
        let r11 = render_workflow_artifacts(&base.join("w11"), &prof, &json!({}), &json!({}), Path::new("nonexistent"), &vars_w11, "26H2", false).unwrap();
        assert_eq!(r11.iso_label, "W11_X64_26300.10253_Standard");
        assert_eq!(r11.volumes[0].name, "Admin|Windsys Win11 Pro X64 (Standard_26300.10253)");
        let wtdr11 = fs::read_to_string(base.join(r"w11\volumes\Admin\Windsys_Setup\WTDR\WTDR_Config.ini")).unwrap();
        assert!(wtdr11.contains("Name=W11\r\n"));

        let mut vars_arm = crate::schema::resolve_source_os_template_vars("26100.1", "ARM64", "Core");
        vars_arm.insert("buildver".into(), "26100.1".into());
        let rarm = render_workflow_artifacts(&base.join("arm"), &prof, &json!({}), &json!({}), Path::new("nonexistent"), &vars_arm, "24H2", false).unwrap();
        assert_eq!(rarm.volumes[0].name, "Admin|Windsys Win11 Home ARM64 (Standard_26100.1)");
        let unattend_arm = fs::read_to_string(base.join(r"arm\volumes\Admin\Windows\Panther\unattend.xml")).unwrap();
        assert!(unattend_arm.contains(r#"processorArchitecture="arm64""#));
        assert!(!unattend_arm.contains(r#"processorArchitecture="amd64""#));

        // Legacy literal Win11/W11 profile stays untouched
        let mut legacy = prof.clone();
        legacy["deployUi"]["hostname"]["name"] = json!("W11");
        legacy["output"]["isoLabel"] = json!("W11_X64_${buildver}");
        let rleg = render_workflow_artifacts(&base.join("leg"), &legacy, &json!({}), &json!({}), Path::new("nonexistent"), &vars_w10, "22H2", false).unwrap();
        assert_eq!(rleg.iso_label, "W11_X64_19045.7943");
        let wtdr_leg = fs::read_to_string(base.join(r"leg\volumes\Admin\Windsys_Setup\WTDR\WTDR_Config.ini")).unwrap();
        assert!(wtdr_leg.contains("Name=W11\r\n"));

        let _ = fs::remove_dir_all(&base);
    }
}
