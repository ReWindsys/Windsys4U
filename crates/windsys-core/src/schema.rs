use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct EeaCountrySpec {
    pub code: &'static str,
    pub geo_id: u32,
    pub zh_name: &'static str,
    pub en_name: &'static str,
    pub group: &'static str,
}

pub const EEA_COUNTRY_SPECS: &[EeaCountrySpec] = &[
    // EU 27 (sorted by ISO code)
    EeaCountrySpec { code: "AT", geo_id: 14, zh_name: "奥地利", en_name: "Austria", group: "eu" },
    EeaCountrySpec { code: "BE", geo_id: 21, zh_name: "比利时", en_name: "Belgium", group: "eu" },
    EeaCountrySpec { code: "BG", geo_id: 35, zh_name: "保加利亚", en_name: "Bulgaria", group: "eu" },
    EeaCountrySpec { code: "CY", geo_id: 59, zh_name: "塞浦路斯", en_name: "Cyprus", group: "eu" },
    EeaCountrySpec { code: "CZ", geo_id: 75, zh_name: "捷克", en_name: "Czechia", group: "eu" },
    EeaCountrySpec { code: "DE", geo_id: 94, zh_name: "德国", en_name: "Germany", group: "eu" },
    EeaCountrySpec { code: "DK", geo_id: 61, zh_name: "丹麦", en_name: "Denmark", group: "eu" },
    EeaCountrySpec { code: "EE", geo_id: 70, zh_name: "爱沙尼亚", en_name: "Estonia", group: "eu" },
    EeaCountrySpec { code: "ES", geo_id: 217, zh_name: "西班牙", en_name: "Spain", group: "eu" },
    EeaCountrySpec { code: "FI", geo_id: 77, zh_name: "芬兰", en_name: "Finland", group: "eu" },
    EeaCountrySpec { code: "FR", geo_id: 84, zh_name: "法国", en_name: "France", group: "eu" },
    EeaCountrySpec { code: "GR", geo_id: 98, zh_name: "希腊", en_name: "Greece", group: "eu" },
    EeaCountrySpec { code: "HR", geo_id: 108, zh_name: "克罗地亚", en_name: "Croatia", group: "eu" },
    EeaCountrySpec { code: "HU", geo_id: 109, zh_name: "匈牙利", en_name: "Hungary", group: "eu" },
    EeaCountrySpec { code: "IE", geo_id: 68, zh_name: "爱尔兰", en_name: "Ireland", group: "eu" },
    EeaCountrySpec { code: "IT", geo_id: 118, zh_name: "意大利", en_name: "Italy", group: "eu" },
    EeaCountrySpec { code: "LT", geo_id: 141, zh_name: "立陶宛", en_name: "Lithuania", group: "eu" },
    EeaCountrySpec { code: "LU", geo_id: 147, zh_name: "卢森堡", en_name: "Luxembourg", group: "eu" },
    EeaCountrySpec { code: "LV", geo_id: 140, zh_name: "拉脱维亚", en_name: "Latvia", group: "eu" },
    EeaCountrySpec { code: "MT", geo_id: 163, zh_name: "马耳他", en_name: "Malta", group: "eu" },
    EeaCountrySpec { code: "NL", geo_id: 176, zh_name: "荷兰", en_name: "Netherlands", group: "eu" },
    EeaCountrySpec { code: "PL", geo_id: 191, zh_name: "波兰", en_name: "Poland", group: "eu" },
    EeaCountrySpec { code: "PT", geo_id: 193, zh_name: "葡萄牙", en_name: "Portugal", group: "eu" },
    EeaCountrySpec { code: "RO", geo_id: 200, zh_name: "罗马尼亚", en_name: "Romania", group: "eu" },
    EeaCountrySpec { code: "SE", geo_id: 221, zh_name: "瑞典", en_name: "Sweden", group: "eu" },
    EeaCountrySpec { code: "SI", geo_id: 212, zh_name: "斯洛文尼亚", en_name: "Slovenia", group: "eu" },
    EeaCountrySpec { code: "SK", geo_id: 143, zh_name: "斯洛伐克", en_name: "Slovakia", group: "eu" },
    // EFTA-EEA 3
    EeaCountrySpec { code: "IS", geo_id: 110, zh_name: "冰岛", en_name: "Iceland", group: "efta" },
    EeaCountrySpec { code: "LI", geo_id: 145, zh_name: "列支敦士登", en_name: "Liechtenstein", group: "efta" },
    EeaCountrySpec { code: "NO", geo_id: 177, zh_name: "挪威", en_name: "Norway", group: "efta" },
];

pub const EEA_COUNTRIES: &[(&str, u32)] = &[
    // EU 27
    ("AT", 14),
    ("BE", 21),
    ("BG", 35),
    ("CY", 59),
    ("CZ", 75),
    ("DE", 94),
    ("DK", 61),
    ("EE", 70),
    ("ES", 217),
    ("FI", 77),
    ("FR", 84),
    ("GR", 98),
    ("HR", 108),
    ("HU", 109),
    ("IE", 68),
    ("IT", 118),
    ("LT", 141),
    ("LU", 147),
    ("LV", 140),
    ("MT", 163),
    ("NL", 176),
    ("PL", 191),
    ("PT", 193),
    ("RO", 200),
    ("SE", 221),
    ("SI", 212),
    ("SK", 143),
    // EFTA-EEA 3
    ("IS", 110),
    ("LI", 145),
    ("NO", 177),
];

pub fn get_eea_geo_info(country_code: &str) -> (u32, &'static str) {
    let norm = country_code.trim().to_ascii_uppercase();
    for spec in EEA_COUNTRY_SPECS {
        if spec.code == norm {
            return (spec.geo_id, spec.code);
        }
    }
    (68, "IE")
}

pub fn resolve_eea_mode(profile: &Value) -> &'static str {
    let raw = get_str(profile, &["eeaRegion", "mode"])
        .trim()
        .to_ascii_lowercase();
    match raw.as_str() {
        "off" => "off",
        "edge_only" => "edge_only",
        "eea" => "eea",
        _ => {
            if get_bool(profile, &["eeaRegion", "enabled"], false) {
                "eea"
            } else {
                "off"
            }
        }
    }
}

pub fn is_eea_full_enabled(profile: &Value) -> bool {
    resolve_eea_mode(profile) == "eea"
}

pub fn is_eea_edge_uninstall(profile: &Value) -> bool {
    match resolve_eea_mode(profile) {
        "edge_only" => true,
        "eea" => get_bool(profile, &["eeaRegion", "uninstallEdge"], false),
        _ => false,
    }
}

pub fn needs_offline_eea_device_region(profile: &Value) -> bool {
    resolve_eea_mode(profile) != "off"
}

pub fn is_eea_sync_geo(profile: &Value) -> bool {
    is_eea_full_enabled(profile)
}

pub const EEA_LINKED_TWEAK_IDS: &[&str] = &[
    "disableLockScreenWidgets",
    "disableSearchHighlights",
    "disableWindowsBackup",
    "disableScoobe",
    "disableStartAccountNotifications",
    "hideExplorerCloudRecommendations",
];

pub fn is_tweak_forced_by_eea(tweak_entry: Option<&Value>, id: &str) -> bool {
    if let Some(entry) = tweak_entry {
        if entry.get("forcedByEea").and_then(Value::as_bool) == Some(true) {
            return true;
        }
        if entry.get("group").and_then(Value::as_str) == Some("eea_benefits") {
            return true;
        }
    }
    EEA_LINKED_TWEAK_IDS.contains(&id)
}

pub fn get_str<'a>(v: &'a Value, path: &[&str]) -> &'a str {
    let mut cur = v;
    for p in path {
        let Some(next) = cur.get(*p) else {
            return "";
        };
        cur = next;
    }
    cur.as_str().unwrap_or("")
}

pub fn get_bool(v: &Value, path: &[&str], default: bool) -> bool {
    let mut cur = v;
    for p in path {
        let Some(next) = cur.get(*p) else {
            return default;
        };
        cur = next;
    }
    cur.as_bool().unwrap_or(default)
}

pub fn get_i64(v: &Value, path: &[&str], default: i64) -> i64 {
    let mut cur = v;
    for p in path {
        let Some(next) = cur.get(*p) else {
            return default;
        };
        cur = next;
    }
    if let Some(i) = cur.as_i64() {
        i
    } else if let Some(s) = cur.as_str() {
        s.trim().parse::<i64>().unwrap_or(default)
    } else {
        default
    }
}

pub fn resolve_tweak_bool(st: &Value, tweaks_catalog: &Value, id: &str, fallback: bool) -> bool {
    if let Some(b) = st.get(id).and_then(Value::as_bool) {
        return b;
    }
    if let Some(tweaks) = tweaks_catalog.get("tweaks").and_then(Value::as_array) {
        if let Some(entry) = tweaks.iter().find(|t| get_str(t, &["id"]) == id) {
            return get_bool(entry, &["defaultValue"], fallback);
        }
    }
    fallback
}

pub fn resolve_tweak_str<'a>(
    st: &'a Value,
    tweaks_catalog: &'a Value,
    id: &str,
    fallback: &'a str,
) -> &'a str {
    if let Some(s) = st.get(id).and_then(Value::as_str) {
        let trimmed = s.trim();
        if !trimmed.is_empty() {
            return trimmed;
        }
    }
    if let Some(tweaks) = tweaks_catalog.get("tweaks").and_then(Value::as_array) {
        if let Some(entry) = tweaks.iter().find(|t| get_str(t, &["id"]) == id) {
            let def = get_str(entry, &["defaultValue"]).trim();
            if !def.is_empty() {
                return def;
            }
        }
    }
    fallback
}

pub fn validate_workflow_hostname(enabled: bool, mode: i64, name: &str) -> Result<(), String> {
    if !enabled || mode == 2 {
        return Ok(());
    }
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(
            "Invalid hostname: value cannot be empty when hostname mode 1 or 3 is enabled.".into(),
        );
    }
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-')
    {
        return Err(format!(
            "Invalid hostname '{trimmed}': only ASCII letters (A-Z, a-z), digits (0-9), and hyphen (-) are allowed."
        ));
    }
    if trimmed.starts_with('-') || trimmed.ends_with('-') {
        return Err(format!(
            "Invalid hostname '{trimmed}': cannot start or end with a hyphen (-)."
        ));
    }
    if mode == 1 {
        if trimmed.len() > 15 {
            return Err(format!(
                "Invalid hostname '{trimmed}': mode 1 allows at most 15 characters."
            ));
        }
        if trimmed.chars().all(|c| c.is_ascii_digit()) {
            return Err(format!(
                "Invalid hostname '{trimmed}': Windows NetBIOS hostname cannot be all digits."
            ));
        }
    } else if mode == 3 && trimmed.len() > 7 {
        return Err(format!(
            "Invalid hostname prefix '{trimmed}': mode 3 allows at most 7 characters (<prefix>-YYMMDD<rand> = 15 max)."
        ));
    }
    Ok(())
}

pub fn parse_windows_build_number(raw: &str) -> Option<u32> {
    let head = raw.trim().split('.').next()?.trim();
    if head.is_empty() {
        return None;
    }
    head.parse::<u32>().ok().filter(|&n| n >= 10240)
}

pub fn is_win10_build(build: u32) -> bool {
    (10240..22000).contains(&build)
}

pub fn resolve_edition_short(edition_id: &str) -> String {
    let trimmed = edition_id.trim();
    if trimmed.is_empty() {
        return "Pro".into();
    }
    match trimmed.to_ascii_lowercase().as_str() {
        "professional" => "Pro".into(),
        "professionalworkstation" => "ProWS".into(),
        "professionaleducation" => "ProEdu".into(),
        "core" => "Home".into(),
        "coresinglelanguage" => "HomeSL".into(),
        "corecountryspecific" => "HomeCN".into(),
        "enterprise" => "Ent".into(),
        "enterprises" => "LTSC".into(),
        "iotenterprise" => "IoTEnt".into(),
        "iotenterprises" => "IoTLTSC".into(),
        "education" => "Edu".into(),
        _ => trimmed.into(),
    }
}

pub fn resolve_source_os_template_vars(
    build_ver: &str,
    arch: &str,
    edition_id: &str,
) -> HashMap<String, String> {
    let is_win10 = parse_windows_build_number(build_ver).is_some_and(is_win10_build);
    let os = if is_win10 { "Win10" } else { "Win11" };
    let os_short = if is_win10 { "W10" } else { "W11" };
    let arch_norm = {
        let t = arch.trim().to_ascii_uppercase();
        if t.is_empty() { "X64".into() } else { t }
    };
    let ed_norm: String = {
        let t = edition_id.trim();
        if t.is_empty() { "Professional".to_string() } else { t.to_string() }
    };
    let ed_short = resolve_edition_short(&ed_norm);

    let mut vars = HashMap::new();
    vars.insert("os".into(), os.into());
    vars.insert("osShort".into(), os_short.into());
    vars.insert("arch".into(), arch_norm);
    vars.insert("edition".into(), ed_norm);
    vars.insert("editionShort".into(), ed_short);
    vars
}

pub fn validate_target_release_version(
    enabled: bool,
    raw_version: &str,
) -> Result<String, String> {
    let norm = raw_version.trim().to_ascii_uppercase();
    if !enabled || norm.is_empty() {
        return Ok(norm);
    }
    let b = norm.as_bytes();
    let valid = b.len() == 4
        && b[0].is_ascii_digit()
        && b[1].is_ascii_digit()
        && b[2] == b'H'
        && (b[3] == b'1' || b[3] == b'2');
    if !valid {
        return Err(format!(
            "Invalid targetReleaseVersion '{}': expected format like 24H2, 25H2, or 26H2 (or empty for auto-detect).",
            raw_version.trim()
        ));
    }
    Ok(norm)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::collections::HashSet;

    #[test]
    fn eea_country_specs_and_legacy_tuples_stay_in_parity() {
        assert_eq!(EEA_COUNTRY_SPECS.len(), 30);
        assert_eq!(EEA_COUNTRIES.len(), 30);
        let mut codes = HashSet::new();
        let mut geo_ids = HashSet::new();
        for (spec, &(code, geo_id)) in EEA_COUNTRY_SPECS.iter().zip(EEA_COUNTRIES.iter()) {
            assert_eq!(spec.code, code);
            assert_eq!(spec.geo_id, geo_id);
            assert!(codes.insert(spec.code), "duplicate EEA code: {}", spec.code);
            assert!(
                geo_ids.insert(spec.geo_id),
                "duplicate EEA geoId: {}",
                spec.geo_id
            );
            assert!(matches!(spec.group, "eu" | "efta"));
            assert!(!spec.zh_name.is_empty() && !spec.en_name.is_empty());
        }
        assert_eq!(get_eea_geo_info("se"), (221, "SE"));
        assert_eq!(get_eea_geo_info("XX"), (68, "IE"));
    }

    #[test]
    fn validates_hostname_and_target_release_version() {
        assert!(validate_workflow_hostname(false, 1, "").is_ok());
        assert!(validate_workflow_hostname(true, 2, "").is_ok());
        assert!(validate_workflow_hostname(true, 1, "WIN11-PC").is_ok());
        assert!(validate_workflow_hostname(true, 1, "12345").is_err());
        assert!(validate_workflow_hostname(true, 1, "-BAD").is_err());
        assert!(validate_workflow_hostname(true, 3, "W11").is_ok());
        assert!(validate_workflow_hostname(true, 3, "TOO_LONG").is_err());

        assert_eq!(validate_target_release_version(false, "invalid").unwrap(), "INVALID");
        assert_eq!(validate_target_release_version(true, "").unwrap(), "");
        assert_eq!(validate_target_release_version(true, " 26h2 ").unwrap(), "26H2");
        assert_eq!(validate_target_release_version(true, "24H1").unwrap(), "24H1");
        assert!(validate_target_release_version(true, "24H3").is_err());
        assert!(validate_target_release_version(true, "22631").is_err());
    }

    #[test]
    fn json_accessors_and_tweak_resolution_work_consistently() {
        let v = json!({
            "a": { "b": "hi", "c": true, "n": "42" },
            "st": { "k1": false, "k2": "left" },
            "cat": {
                "tweaks": [
                    { "id": "k1", "defaultValue": true },
                    { "id": "k3", "defaultValue": true, "forcedByEea": true },
                    { "id": "k4", "defaultValue": "center" }
                ]
            }
        });
        assert_eq!(get_str(&v, &["a", "b"]), "hi");
        assert_eq!(get_str(&v, &["a", "missing"]), "");
        assert!(get_bool(&v, &["a", "c"], false));
        assert_eq!(get_i64(&v, &["a", "n"], 0), 42);
        assert!(!resolve_tweak_bool(&v["st"], &v["cat"], "k1", true));
        assert!(resolve_tweak_bool(&v["st"], &v["cat"], "k3", false));
        assert_eq!(resolve_tweak_str(&v["st"], &v["cat"], "k2", "default"), "left");
        assert_eq!(resolve_tweak_str(&v["st"], &v["cat"], "k4", "default"), "center");
        assert!(is_tweak_forced_by_eea(Some(&v["cat"]["tweaks"][1]), "k3"));
        assert!(is_tweak_forced_by_eea(None, "disableScoobe"));
        assert!(!is_tweak_forced_by_eea(Some(&v["cat"]["tweaks"][0]), "k1"));
    }

    #[test]
    fn resolves_three_state_eea_mode_with_legacy_compatibility() {
        // Legacy without mode: enabled=false ignores stray uninstallEdge=true
        let leg_off = json!({ "eeaRegion": { "enabled": false, "uninstallEdge": true, "syncUserGeo": true } });
        assert_eq!(resolve_eea_mode(&leg_off), "off");
        assert!(!is_eea_full_enabled(&leg_off));
        assert!(!is_eea_edge_uninstall(&leg_off));
        assert!(!needs_offline_eea_device_region(&leg_off));
        assert!(!is_eea_sync_geo(&leg_off));

        // Legacy without mode: enabled=true -> eea (always enforces user Geo sync even if syncUserGeo=false)
        let leg_on = json!({ "eeaRegion": { "enabled": true, "uninstallEdge": true, "syncUserGeo": false } });
        assert_eq!(resolve_eea_mode(&leg_on), "eea");
        assert!(is_eea_full_enabled(&leg_on));
        assert!(is_eea_edge_uninstall(&leg_on));
        assert!(needs_offline_eea_device_region(&leg_on));
        assert!(is_eea_sync_geo(&leg_on));

        // Explicit mode=eea with syncUserGeo=false still enforces Geo sync
        let explicit_eea = json!({ "eeaRegion": { "mode": "eea", "syncUserGeo": false } });
        assert_eq!(resolve_eea_mode(&explicit_eea), "eea");
        assert!(is_eea_sync_geo(&explicit_eea));

        // Explicit edge_only overrides legacy enabled=false/true and never syncs geo
        let edge_only = json!({ "eeaRegion": { "mode": "edge_only", "enabled": false, "syncUserGeo": true, "uninstallEdge": false } });
        assert_eq!(resolve_eea_mode(&edge_only), "edge_only");
        assert!(!is_eea_full_enabled(&edge_only));
        assert!(is_eea_edge_uninstall(&edge_only));
        assert!(needs_offline_eea_device_region(&edge_only));
        assert!(!is_eea_sync_geo(&edge_only));

        // Explicit off overrides legacy enabled=true
        let force_off = json!({ "eeaRegion": { "mode": "off", "enabled": true, "syncUserGeo": true, "uninstallEdge": true } });
        assert_eq!(resolve_eea_mode(&force_off), "off");
        assert!(!is_eea_full_enabled(&force_off));
        assert!(!is_eea_edge_uninstall(&force_off));
        assert!(!needs_offline_eea_device_region(&force_off));
        assert!(!is_eea_sync_geo(&force_off));
    }

    #[test]
    fn resolves_source_os_edition_and_arch_template_vars() {
        let w10 = resolve_source_os_template_vars("19045.7943", "x64", "Professional");
        assert_eq!(w10.get("os").map(String::as_str), Some("Win10"));
        assert_eq!(w10.get("osShort").map(String::as_str), Some("W10"));
        assert_eq!(w10.get("arch").map(String::as_str), Some("X64"));
        assert_eq!(w10.get("edition").map(String::as_str), Some("Professional"));
        assert_eq!(w10.get("editionShort").map(String::as_str), Some("Pro"));

        let w11_arm = resolve_source_os_template_vars("26100.1", "arm64", "Core");
        assert_eq!(w11_arm.get("os").map(String::as_str), Some("Win11"));
        assert_eq!(w11_arm.get("osShort").map(String::as_str), Some("W11"));
        assert_eq!(w11_arm.get("arch").map(String::as_str), Some("ARM64"));
        assert_eq!(w11_arm.get("editionShort").map(String::as_str), Some("Home"));

        let fallback = resolve_source_os_template_vars("", "", "");
        assert_eq!(fallback.get("os").map(String::as_str), Some("Win11"));
        assert_eq!(fallback.get("osShort").map(String::as_str), Some("W11"));
        assert_eq!(fallback.get("arch").map(String::as_str), Some("X64"));
        assert_eq!(fallback.get("editionShort").map(String::as_str), Some("Pro"));

        assert_eq!(resolve_edition_short("EnterpriseS"), "LTSC");
        assert_eq!(resolve_edition_short("IoTEnterpriseS"), "IoTLTSC");
        assert_eq!(resolve_edition_short("ProfessionalWorkstation"), "ProWS");
    }
}
