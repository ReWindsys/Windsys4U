use super::{LegacyTisBlockedItem, LegacyTisImportItem, LegacyTisImportReport};
use crate::encoding::decode_text_auto;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

fn decode_legacy_ini_bytes(bytes: &[u8]) -> String {
    if bytes.starts_with(&[0xFF, 0xFE]) {
        let (decoded, _, _) = encoding_rs::UTF_16LE.decode(&bytes[2..]);
        return decoded.into_owned();
    }
    if bytes.starts_with(&[0xFE, 0xFF]) {
        let (decoded, _, _) = encoding_rs::UTF_16BE.decode(&bytes[2..]);
        return decoded.into_owned();
    }
    decode_text_auto(bytes)
}

fn legacy_tis_unsafe_reason(key_lower: &str) -> Option<&'static str> {
    match key_lower {
        "optimize/deletescheduleddefrag" => {
            Some("安全红线拦截：禁用 ScheduledDefrag 会破坏 SSD TRIM 优化，永久禁止迁移。")
        }
        "security/disablespectremeltdownpatch" => {
            Some("安全红线拦截：关闭 Spectre/Meltdown 缓解会暴露 CPU 侧信道漏洞，永久禁止迁移。")
        }
        "security/enableinteltsx" => {
            Some("安全风险拦截：重新启用 Intel TSX 会暴露 CVE-2019-11135，永久禁止迁移。")
        }
        "security/network_enableoldsecureprotocols" => {
            Some("安全红线拦截：启用 TLS 1.0/1.1 违反 RFC 8996，永久禁止迁移。")
        }
        "optimize/less_autoendtasks_apptimeout" => {
            Some("数据安全拦截：强杀未响应进程与极短超时可能导致文档丢失与关机竞态，永久禁止迁移。")
        }
        "optimize/clearpagefileatshutdown" => {
            Some("性能/寿命拦截：关机清空页面文件会显著拖慢关机并加剧 SSD 写入磨损，不予迁移。")
        }
        "security/disablecomputerrestore" | "security/disbalesystemrestore" => {
            Some("安全风险拦截：禁用系统还原会移除系统回滚保护，不默认迁移。")
        }
        "security/disablesecuritycenternotifications" => {
            Some("安全基线拦截：Windows Defender 由系统安全策略与篡改防护保护，Windsys4U 不再支持通过规则或旧配置关闭 Defender 或其通知。")
        }
        _ => None,
    }
}

fn legacy_tis_obsolete_reason(key_lower: &str) -> Option<&'static str> {
    if key_lower.starts_with("ie/") {
        return Some("已过时：Windows 11 已退役 IE11 桌面浏览器，旧规则无效。");
    }
    match key_lower {
        "service/disablehomegroupservice" | "shell/explorer/dismpp_attributes_2962489612" => {
            Some("已过时：家庭组 (HomeGroup) 已自 Windows 10 1803 起移除。")
        }
        "shell/dismpp_hidepeoplebar" | "shell/dismpp_hidetaskbarcortana" => {
            Some("已过时：人脉栏与旧版任务栏 Cortana 在 Windows 11 中已移除。")
        }
        "shell/taskbar/chat_win11/hide" | "shell/taskbar/chat_win11/show" => {
            Some("已过时：Win11 21H2-22H2 Teams Chat 图标已在 23H2/24H2+ 移除。")
        }
        "oobe/setpersonaldataexportisshow" => {
            Some("已过时：已被 KB5028723 之后的 PDEShown=2（disablePersonalDataExportNotice）取代。")
        }
        "shell/explorer/dismpp_attributes_2696937728" => {
            Some("已过时：仅适用于旧版 Windows 7/8 收藏夹节点。")
        }
        "settings/enablehttp1_1_http_2" => {
            Some("已过时：现代 Windows 11 默认启用 HTTP/1.1 与 HTTP/2。")
        }
        "shell/explorer/dismpp_showbasedonvelocityid_6527944" => {
            Some("已过时：Windows 11 已统一使用 Windows Terminal 替代经典 CMD 菜单项。")
        }
        _ => None,
    }
}

fn legacy_tis_special_mapping(
    key_lower: &str,
) -> Option<(&'static str, &'static str, Value, &'static str)> {
    match key_lower {
        "oobe/bypassnro" => Some((
            "bypass",
            "oobeBypassNro",
            Value::Bool(true),
            "由离线注册表与部署期原生写入 OOBE\\BypassNRO=1。",
        )),
        "shell/unsupportedhardwarenotification" => Some((
            "bypass",
            "hideUnsupportedHardwareWatermark",
            Value::Bool(true),
            "由离线注册表与桌面脚本双写 UnsupportedHardwareNotificationCache\\SV2=0。",
        )),
        "security/network_disablefirewall" => Some((
            "securityAndTweaks",
            "firewall",
            Value::String("disabled_profiles".into()),
            "已安全迁移：仅关闭域/专用/公用防火墙配置档，始终保持 mpssvc 服务运行。",
        )),
        "security/disablesmartscreen" => Some((
            "securityAndTweaks",
            "smartScreen",
            Value::String("disabled".into()),
            "由原生离线策略与部署期脚本以正确类型写入。",
        )),
        "optimize/enableultimateperformancepowerplan" => Some((
            "securityAndTweaks",
            "powerPlan",
            Value::String("auto".into()),
            "安全降级为 auto：保护现代待机 (S0ix)、笔记本续航与 AMD 双 CCD X3D 调度。",
        )),
        "shell/taskbar/align_win11/left" => Some((
            "securityAndTweaks",
            "taskbarAlign",
            Value::String("left".into()),
            "映射为原生任务栏对齐设置。",
        )),
        "shell/taskbar/align_win11/center" => Some((
            "securityAndTweaks",
            "taskbarAlign",
            Value::String("center".into()),
            "映射为原生任务栏对齐设置。",
        )),
        "shell/taskbar/searchbox_win11/hide" => Some((
            "securityAndTweaks",
            "taskbarSearchMode",
            Value::String("hide".into()),
            "映射为原生任务栏搜索样式。",
        )),
        "shell/taskbar/searchbox_win11/icononly" => Some((
            "securityAndTweaks",
            "taskbarSearchMode",
            Value::String("iconOnly".into()),
            "映射为原生任务栏搜索样式。",
        )),
        "shell/taskbar/searchbox_win11/bar" => Some((
            "securityAndTweaks",
            "taskbarSearchMode",
            Value::String("bar".into()),
            "映射为原生任务栏搜索样式。",
        )),
        "shell/taskbar/searchbox_win11/iconandlable" => Some((
            "securityAndTweaks",
            "taskbarSearchMode",
            Value::String("iconAndLabel".into()),
            "映射为原生任务栏搜索样式。",
        )),
        "shell/taskbar/taskview_win11/hide" => Some((
            "securityAndTweaks",
            "hideTaskView",
            Value::Bool(true),
            "映射为原生任务视图按钮开关。",
        )),
        "shell/taskbar/taskview_win11/show" => Some((
            "securityAndTweaks",
            "hideTaskView",
            Value::Bool(false),
            "映射为原生任务视图按钮开关。",
        )),
        "shell/taskbar/widgets_win11/hide" => Some((
            "securityAndTweaks",
            "disableWidgetsPolicy",
            Value::Bool(true),
            "映射为原生小组件禁用策略（离线预置以兼容 UCPD.sys）。",
        )),
        "shell/taskbar/widgets_win11/show" => Some((
            "securityAndTweaks",
            "disableWidgetsPolicy",
            Value::Bool(false),
            "映射为原生小组件开关。",
        )),
        "settings/enableshowfileext" => Some((
            "securityAndTweaks",
            "showFileExt",
            Value::Bool(true),
            "同义旧规则映射至 showFileExt。",
        )),
        "shell/explorer/dismpp_disableautoplay" => Some((
            "securityAndTweaks",
            "disableAutoRun",
            Value::Bool(true),
            "同义旧规则映射至 disableAutoRun。",
        )),
        "shell/disablefeed" => Some((
            "securityAndTweaks",
            "disableWidgetsPolicy",
            Value::Bool(true),
            "已统一映射至 disableWidgetsPolicy（同步覆盖 Win10 资讯和兴趣与 Win11 小组件）。",
        )),
        "service/dismpp_disablepcasvcservice" => Some((
            "securityAndTweaks",
            "disablePca",
            Value::Bool(true),
            "已安全迁移为官方组策略 DisablePCA=1（保持 PcaSvc 服务运行，避免破坏兼容层与反作弊）。",
        )),
        _ => None,
    }
}

pub fn parse_legacy_tis_ini_text(
    ini_text: &str,
    source_label: &str,
    tweaks_catalog: &Value,
) -> LegacyTisImportReport {
    // Parse [Section] entries preserving order and tracking apply=<0|1>
    let mut sections: Vec<(String, Option<String>)> = Vec::new();
    let mut current_idx: Option<usize> = None;
    for raw_line in ini_text.lines() {
        let line = raw_line.trim().trim_start_matches('\u{feff}');
        if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') && line.len() > 2 {
            let name = line[1..line.len() - 1].trim().to_string();
            if !name.is_empty() {
                sections.push((name, None));
                current_idx = Some(sections.len() - 1);
            }
            continue;
        }
        if let Some(idx) = current_idx {
            if let Some((k, v)) = line.split_once('=') {
                if k.trim().eq_ignore_ascii_case("apply") {
                    sections[idx].1 = Some(v.trim().to_string());
                }
            }
        }
    }

    // Build SSOT lookup map from tweaks-catalog.yaml legacyTisKey -> (id, type)
    let mut catalog_map: HashMap<String, (String, String)> = HashMap::new();
    if let Some(arr) = tweaks_catalog.get("tweaks").and_then(Value::as_array) {
        for t in arr {
            let legacy_key = t
                .get("legacyTisKey")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            let id = t.get("id").and_then(Value::as_str).unwrap_or("").trim();
            let ty = t
                .get("type")
                .and_then(Value::as_str)
                .unwrap_or("bool")
                .trim();
            if !legacy_key.is_empty() && !id.is_empty() {
                catalog_map.insert(
                    legacy_key.to_ascii_lowercase(),
                    (id.to_string(), ty.to_string()),
                );
            }
        }
    }
    let mut forced_disabled: HashSet<String> = HashSet::new();
    if let Some(arr) = tweaks_catalog
        .get("forcedDisabledTisKeys")
        .and_then(Value::as_array)
    {
        for fk in arr {
            if let Some(s) = fk.as_str() {
                let k = s.trim().to_ascii_lowercase();
                if !k.is_empty() {
                    forced_disabled.insert(k);
                }
            }
        }
    }

    let mut bypass_patch = serde_json::Map::new();
    let mut tweaks_patch = serde_json::Map::new();
    let mut mapped: Vec<LegacyTisImportItem> = Vec::new();
    let mut blocked: Vec<LegacyTisBlockedItem> = Vec::new();
    let mut active_sections = 0usize;

    for (sec_name, apply_val) in &sections {
        let is_active = apply_val
            .as_deref()
            .map(|s| s == "1" || s.eq_ignore_ascii_case("true"))
            .unwrap_or(false);
        if !is_active {
            continue;
        }
        active_sections += 1;
        let key_lower = sec_name.to_ascii_lowercase();

        // Priority 1: explicit unsafe denylist (always blocked)
        if let Some(reason) = legacy_tis_unsafe_reason(&key_lower) {
            blocked.push(LegacyTisBlockedItem {
                tis_key: sec_name.clone(),
                category: "unsafe".into(),
                reason: reason.into(),
            });
            continue;
        }

        // Priority 2: explicit obsolete rules (always blocked)
        if let Some(reason) = legacy_tis_obsolete_reason(&key_lower) {
            blocked.push(LegacyTisBlockedItem {
                tis_key: sec_name.clone(),
                category: "obsolete".into(),
                reason: reason.into(),
            });
            continue;
        }

        // Priority 3: safe cross-component, enum & alias mappings
        if let Some((section_key, field_key, val, note)) = legacy_tis_special_mapping(&key_lower) {
            let target_path = format!("{section_key}.{field_key}");
            if section_key == "bypass" {
                bypass_patch.insert(field_key.to_string(), val.clone());
            } else {
                tweaks_patch.insert(field_key.to_string(), val.clone());
            }
            mapped.push(LegacyTisImportItem {
                tis_key: sec_name.clone(),
                target_path,
                value: val,
                note: note.into(),
            });
            continue;
        }

        // Priority 3b: catalog-driven legacyTisKey mapping for boolean tweaks
        if let Some((id, ty)) = catalog_map.get(&key_lower) {
            if ty == "bool" {
                let target_path = format!("securityAndTweaks.{id}");
                tweaks_patch.insert(id.clone(), Value::Bool(true));
                mapped.push(LegacyTisImportItem {
                    tis_key: sec_name.clone(),
                    target_path,
                    value: Value::Bool(true),
                    note: "由 catalog/tweaks-catalog.yaml legacyTisKey 自动映射至原生实现。".into(),
                });
                continue;
            }
        }

        // Priority 4: remaining forcedDisabledTisKeys or unknown active keys
        if forced_disabled.contains(&key_lower) {
            blocked.push(LegacyTisBlockedItem {
                tis_key: sec_name.clone(),
                category: "unsafe".into(),
                reason: "位于 tweaks-catalog.yaml forcedDisabledTisKeys 拦截名单中，需人工复核。"
                    .into(),
            });
        } else {
            blocked.push(LegacyTisBlockedItem {
                tis_key: sec_name.clone(),
                category: "unmapped".into(),
                reason: "未收录至原生安全映射表，已跳过并等待人工评估。".into(),
            });
        }
    }

    let mut profile_patch = serde_json::Map::new();
    if !bypass_patch.is_empty() {
        profile_patch.insert("bypass".into(), Value::Object(bypass_patch));
    }
    if !tweaks_patch.is_empty() {
        profile_patch.insert("securityAndTweaks".into(), Value::Object(tweaks_patch));
    }

    LegacyTisImportReport {
        source_path: source_label.to_string(),
        total_sections: sections.len(),
        active_sections,
        mapped,
        blocked,
        profile_patch: Value::Object(profile_patch),
    }
}

pub fn import_legacy_tis_ini(
    ini_path: &Path,
    tweaks_catalog: &Value,
) -> Result<LegacyTisImportReport, String> {
    if !ini_path.is_file() {
        return Err(format!("未找到旧版 TIS 配置文件: '{}'", ini_path.display()));
    }
    let meta = fs::metadata(ini_path)
        .map_err(|e| format!("读取旧版 TIS 配置文件元数据失败: {e}"))?;
    if meta.len() > 4 * 1024 * 1024 {
        return Err(format!(
            "旧版 TIS 配置文件体积异常（{} bytes，上限 4 MB）",
            meta.len()
        ));
    }
    let bytes = fs::read(ini_path).map_err(|e| format!("读取旧版 TIS 配置文件失败: {e}"))?;
    let text = decode_legacy_ini_bytes(&bytes);
    Ok(parse_legacy_tis_ini_text(
        &text,
        &ini_path.to_string_lossy(),
        tweaks_catalog,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profiles::read_yaml_as_json;

    #[test]
    fn import_legacy_tis_ini_maps_safe_rules_and_blocks_unsafe_and_obsolete() {
        let repo_root = Path::new(env!("CARGO_MANIFEST_DIR")).join(r"..\..");
        let real_tcat =
            read_yaml_as_json(&repo_root.join(r"catalog\tweaks-catalog.yaml")).unwrap();

        let ini = r#"; Legacy TIS config fixture
[Optimize/DeleteScheduledDefrag]
apply=1

[Security/DisableSpectreMeltdownPatch]
apply=1

[Security/Network_EnableOldSecureProtocols]
apply=1

[Security/EnableIntelTSX]
apply=1

[Optimize/Less_AutoEndTasks_AppTimeout]
apply=1

[IE/SetStartPageBlank]
apply=1

[Service/DisableHomeGroupService]
apply=1

[Shell/Taskbar/Chat_Win11/Hide]
apply=1

[OOBE/BypassNRO]
apply=1

[Shell/UnsupportedHardwareNotification]
apply=1

[Security/Network_DisableFireWall]
apply=1

[Optimize/EnableUltimatePerformancePowerPlan]
apply=1

[Shell/Explorer/DismPP_OpenExplorerShowThisPC]
apply=1

[Shell/Explorer/DismPP_Delete_ContextMenuHandlers_OfflineFiles]
apply=1

[Shell/Taskbar/Searchbox_Win11/IconOnly]
apply=1

[Shell/Explorer/DismPP_ShowRecent_0]
apply=0

[Custom/UnknownExperimentalRule]
apply=1
"#;

        let report = parse_legacy_tis_ini_text(ini, "fixture.ini", &real_tcat);
        assert_eq!(report.total_sections, 17);
        assert_eq!(report.active_sections, 16);

        // Safe mappings verified
        assert_eq!(report.profile_patch["bypass"]["oobeBypassNro"], true);
        assert_eq!(
            report.profile_patch["bypass"]["hideUnsupportedHardwareWatermark"],
            true
        );
        assert_eq!(
            report.profile_patch["securityAndTweaks"]["firewall"],
            "disabled_profiles"
        );
        assert_eq!(
            report.profile_patch["securityAndTweaks"]["powerPlan"],
            "auto"
        );
        assert_eq!(
            report.profile_patch["securityAndTweaks"]["openExplorerThisPC"],
            true
        );
        assert_eq!(
            report.profile_patch["securityAndTweaks"]["disableOfflineFilesMenu"],
            true
        );
        assert_eq!(
            report.profile_patch["securityAndTweaks"]["taskbarSearchMode"],
            "iconOnly"
        );
        // apply=0 section must not be imported
        assert!(report.profile_patch["securityAndTweaks"]
            .get("hideQuickAccessRecent")
            .is_none());

        let find_blocked = |k: &str| {
            report
                .blocked
                .iter()
                .find(|b| b.tis_key.eq_ignore_ascii_case(k))
        };
        for unsafe_key in [
            "Optimize/DeleteScheduledDefrag",
            "Security/DisableSpectreMeltdownPatch",
            "Security/Network_EnableOldSecureProtocols",
            "Security/EnableIntelTSX",
            "Optimize/Less_AutoEndTasks_AppTimeout",
        ] {
            let item = find_blocked(unsafe_key).expect("expected unsafe rule blocked");
            assert_eq!(item.category, "unsafe", "{unsafe_key}");
        }
        for obs_key in [
            "IE/SetStartPageBlank",
            "Service/DisableHomeGroupService",
            "Shell/Taskbar/Chat_Win11/Hide",
        ] {
            let item = find_blocked(obs_key).expect("expected obsolete rule blocked");
            assert_eq!(item.category, "obsolete", "{obs_key}");
        }
        let unm = find_blocked("Custom/UnknownExperimentalRule").expect("expected unmapped");
        assert_eq!(unm.category, "unmapped");

        // Verify safe mappings for legacy Win10 Feed & PCA service disable rules
        let safe_ini = "[Shell/DisableFeed]\r\napply=1\r\n[Service/DismPP_DisablePcaSvcService]\r\napply=1\r\n";
        let safe_rep = parse_legacy_tis_ini_text(safe_ini, "safe_mig.ini", &real_tcat);
        assert_eq!(
            safe_rep.profile_patch["securityAndTweaks"]["disableWidgetsPolicy"],
            true
        );
        assert_eq!(safe_rep.profile_patch["securityAndTweaks"]["disablePca"], true);
        assert!(safe_rep.blocked.is_empty());
    }

    #[test]
    fn import_legacy_tis_ini_supports_utf16_utf8_and_gbk_files() {
        let repo_root = Path::new(env!("CARGO_MANIFEST_DIR")).join(r"..\..");
        let real_tcat =
            read_yaml_as_json(&repo_root.join(r"catalog\tweaks-catalog.yaml")).unwrap();
        let tmp = std::env::temp_dir().join(format!("ws_tis_enc_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        let body = "; 注释\r\n[Shell/Explorer/DismPP_ShowFileExtName]\r\napply=1\r\n[Optimize/DeleteScheduledDefrag]\r\napply=1\r\n";

        // UTF-8 BOM
        let f_utf8 = tmp.join("utf8_bom.ini");
        let mut b_utf8 = vec![0xEF, 0xBB, 0xBF];
        b_utf8.extend_from_slice(body.as_bytes());
        fs::write(&f_utf8, b_utf8).unwrap();

        // UTF-16 LE BOM
        let f_u16 = tmp.join("utf16_le.ini");
        let mut b_u16 = vec![0xFF, 0xFE];
        for unit in body.encode_utf16() {
            b_u16.extend_from_slice(&unit.to_le_bytes());
        }
        fs::write(&f_u16, b_u16).unwrap();

        // GBK
        let f_gbk = tmp.join("gbk.ini");
        let (gbk_cow, _, had_err) = encoding_rs::GBK.encode(body);
        assert!(!had_err);
        fs::write(&f_gbk, gbk_cow.as_ref()).unwrap();

        for path in [&f_utf8, &f_u16, &f_gbk] {
            let rep = import_legacy_tis_ini(path, &real_tcat).unwrap();
            assert_eq!(rep.active_sections, 2, "{}", path.display());
            assert_eq!(
                rep.profile_patch["securityAndTweaks"]["showFileExt"], true,
                "{}",
                path.display()
            );
            assert_eq!(rep.blocked.len(), 1, "{}", path.display());
            assert_eq!(rep.blocked[0].category, "unsafe", "{}", path.display());
        }

        let _ = fs::remove_dir_all(&tmp);
    }
}
