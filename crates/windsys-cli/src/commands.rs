use crate::cli::{parse_update_target, Cli, Commands, ImportAction};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use windsys_core::encoding::{quote_win32_arg, strip_win_verbatim_prefix};
use windsys_core::importer::{
    get_custom_software_inventory, import_custom_software, import_legacy_tis_ini,
    inspect_software_import_source, remove_custom_software, ImportRequest,
};
use windsys_core::ipc::launch_elevated_executable;
use windsys_core::offline_reg::read_hklm_reg_dword;
use windsys_core::pack_manager::{
    check_updates_async, replace_core_pack_from_file, replace_toolbox_tool_from_file,
    run_update_packs_async, UpdatePacksOptions,
};
use windsys_core::profiles::{auto_detect_workspace, is_valid_workspace, read_yaml_as_json};
use windsys_core::progress::BuildEvent;
use windsys_core::scanner::scan_source_image_appx;
use windsys_core::tools::{find_workflow_tools, is_current_process_admin, WorkflowTools};
use windsys_core::wim_engine::{run_build_pipeline, run_elevated_self_test, BuildRequest};

fn resolve_root(opt: Option<&str>) -> Result<PathBuf, String> {
    if let Some(raw) = opt.map(str::trim).filter(|s| !s.is_empty()) {
        let p = PathBuf::from(raw);
        if is_valid_workspace(&p) {
            return Ok(PathBuf::from(strip_win_verbatim_prefix(&p)));
        }
        return Err(format!("Invalid workflow root: {}", p.display()));
    }
    auto_detect_workspace()
        .ok_or_else(|| "Unable to locate Windsys workflow root (pass --repo-root <path>).".into())
}

pub async fn dispatch(cli: Cli) -> Result<(), String> {
    let root = resolve_root(cli.repo_root.as_deref())?;
    let tools = find_workflow_tools(&root);

    match cli.command {
        Commands::Build {
            profile,
            iso_path,
            mounted_drive,
            wim_path,
            output_dir,
            work_dir,
            dry_run,
            keep_work_dir,
            auto_elevate,
            no_profile_sidecar,
            no_embed_profile,
        } => handle_build(
            &root,
            profile,
            iso_path,
            mounted_drive,
            wim_path,
            output_dir,
            work_dir,
            dry_run,
            keep_work_dir,
            auto_elevate,
            no_profile_sidecar,
            no_embed_profile,
        ),
        Commands::Scan {
            source,
            image_index,
            edition,
            json,
        } => handle_scan(&root, &tools, &source, image_index, &edition, json),
        Commands::CheckUpdates {
            scope,
            only,
            proxy,
            stream,
            json,
        } => handle_check_updates(&root, &scope, &only, &proxy, stream, json).await,
        Commands::Update {
            target,
            only,
            proxy,
            force,
            skip_download,
        } => handle_update(&root, &target, only, proxy, force, skip_download).await,
        Commands::ReplacePack {
            pack_id,
            source,
            silent_args,
            json,
        } => {
            let res = replace_core_pack_from_file(
                &root,
                &pack_id,
                Path::new(&source),
                (!silent_args.trim().is_empty()).then_some(silent_args.as_str()),
                tools.seven_zip_path.as_deref(),
            )?;
            if json {
                println!("{}", serde_json::to_string(&res).map_err(|e| e.to_string())?);
            } else {
                println!("Replaced core pack {} -> {}", res["id"], res["file"]);
            }
            Ok(())
        }
        Commands::ReplaceToolbox {
            tool_id,
            source,
            json,
        } => {
            let res = replace_toolbox_tool_from_file(
                &root,
                &tool_id,
                Path::new(&source),
                tools.seven_zip_path.as_deref(),
            )?;
            if json {
                println!("{}", serde_json::to_string(&res).map_err(|e| e.to_string())?);
            } else {
                println!("Replaced toolbox item {} <- {}", res["id"], res["file"]);
            }
            Ok(())
        }
        Commands::Import { action } => handle_import(&root, &tools, action),
        Commands::Tools { json } => handle_tools(&root, &tools, json),
        Commands::ToolsPlusManifest { offline_only, json } => {
            let packs_cat = read_yaml_as_json(&root.join(r"catalog\packs-catalog.yaml"))?;
            let tb_cat = windsys_core::toolbox_builder::load_effective_toolbox_catalog(&root)?;
            let manifest = windsys_core::toolbox_builder::build_windsys_tools_plus_manifest(
                &packs_cat,
                &tb_cat,
                &root,
                offline_only,
            );
            if json {
                println!(
                    "{}",
                    serde_json::to_string(&manifest).map_err(|e| e.to_string())?
                );
            } else {
                for p in &manifest.all_paths {
                    println!("{p}");
                }
            }
            Ok(())
        }
        Commands::TestElevated {
            log_path,
            done_marker,
        } => run_elevated_self_test(
            &root,
            log_path.as_deref().map(Path::new),
            done_marker.as_deref().map(Path::new),
        ),
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_build(
    root: &Path,
    profile: String,
    iso_path: String,
    mounted_drive: String,
    wim_path: String,
    output_dir: String,
    work_dir: String,
    dry_run: bool,
    keep_work_dir: bool,
    auto_elevate: bool,
    no_profile_sidecar: bool,
    no_embed_profile: bool,
) -> Result<(), String> {
    if !dry_run && !is_current_process_admin() && auto_elevate {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let root_str = strip_win_verbatim_prefix(root);
        let mut raw_args = vec![
            "--repo-root".to_string(),
            root_str,
            "build".to_string(),
            "--profile".to_string(),
            profile.clone(),
            "--output-dir".to_string(),
            output_dir.clone(),
        ];
        if !iso_path.trim().is_empty() {
            raw_args.extend(["--iso-path".into(), iso_path.clone()]);
        }
        if !mounted_drive.trim().is_empty() {
            raw_args.extend(["--mounted-drive".into(), mounted_drive.clone()]);
        }
        if !wim_path.trim().is_empty() {
            raw_args.extend(["--wim-path".into(), wim_path.clone()]);
        }
        if !work_dir.trim().is_empty() {
            raw_args.extend(["--work-dir".into(), work_dir.clone()]);
        }
        if keep_work_dir {
            raw_args.push("--keep-work-dir".into());
        }
        if no_profile_sidecar {
            raw_args.push("--no-profile-sidecar".into());
        }
        if no_embed_profile {
            raw_args.push("--no-embed-profile".into());
        }
        #[cfg(windows)]
        {
            let sudo_policy =
                read_hklm_reg_dword(r"SOFTWARE\Policies\Microsoft\Windows\Sudo", "Enabled");
            let sudo_setting = read_hklm_reg_dword(
                r"SOFTWARE\Microsoft\Windows\CurrentVersion\Sudo",
                "Enabled",
            )
            .unwrap_or(0);
            let sudo_enabled = sudo_policy.unwrap_or(1) != 0 && sudo_setting != 0;
            if sudo_enabled {
                if let Some(sudo_exe) = windsys_core::tools::system32_or_path_exe("sudo.exe") {
                    if let Ok(status) = std::process::Command::new(&sudo_exe)
                        .arg(&exe)
                        .args(&raw_args)
                        .current_dir(root)
                        .status()
                    {
                        std::process::exit(status.code().unwrap_or(1));
                    }
                }
            }
            let quoted_args = raw_args
                .iter()
                .map(|a| quote_win32_arg(a))
                .collect::<Vec<_>>()
                .join(" ");
            launch_elevated_executable(&exe, &quoted_args, root, false)?;
        }
        return Ok(());
    }

    let req = BuildRequest {
        repo_root: strip_win_verbatim_prefix(root),
        profile,
        iso_path,
        mounted_drive,
        wim_path,
        output_dir,
        work_dir,
        dry_run,
        keep_work_dir,
        no_profile_sidecar,
        no_embed_profile,
        run_id: None,
    };
    let cancel = Arc::new(AtomicBool::new(false));
    let mut last_pct_printed = -10i32;
    run_build_pipeline(&req, &cancel, |ev| match ev {
        BuildEvent::Log { stream, line } => {
            if stream == "stderr" {
                eprintln!("{line}");
            } else {
                println!("{line}");
            }
        }
        BuildEvent::Progress { snapshot } => {
            let p_int = snapshot.overall_percent.floor() as i32;
            if snapshot.state == "running" && (p_int - last_pct_printed).abs() >= 5 {
                last_pct_printed = p_int;
                println!(
                    "  [{}/{}] {} ({:.1}%)",
                    snapshot.stage_index,
                    snapshot.stage_total,
                    snapshot.stage_name,
                    snapshot.overall_percent
                );
            }
        }
        BuildEvent::Done { .. } => {}
    })?;
    Ok(())
}

fn handle_scan(
    root: &Path,
    tools: &WorkflowTools,
    source: &str,
    image_index: u32,
    edition: &str,
    json: bool,
) -> Result<(), String> {
    let appx_cat = read_yaml_as_json(&root.join(r"catalog\appx-catalog.yaml"))?;
    let res = scan_source_image_appx(source, &appx_cat, tools, image_index, edition)?;
    if json {
        println!("{}", serde_json::to_string(&res).map_err(|e| e.to_string())?);
    } else {
        println!(
            "Build {} | {} | {} | {} UWP apps ({} unknown, {} frameworks filtered) | {} ms [{}]",
            res.build_ver,
            res.arch,
            res.selected_edition,
            res.total_found,
            res.unknown_packages.len(),
            res.framework_count,
            res.elapsed_ms,
            res.scanner
        );
        for ed in &res.editions {
            println!("  [{}] {} ({}, {})", ed.index, ed.name, ed.edition_id, ed.build_ver);
        }
    }
    Ok(())
}

async fn handle_check_updates(
    root: &Path,
    scope: &str,
    only: &[String],
    proxy: &str,
    stream: bool,
    json: bool,
) -> Result<(), String> {
    let cancel = Arc::new(AtomicBool::new(false));
    let res = check_updates_async(
        root,
        scope,
        only,
        None,
        (!proxy.trim().is_empty()).then_some(proxy),
        stream,
        cancel,
        |st, line| {
            if st == "stderr" {
                eprintln!("{line}");
            } else {
                println!("{line}");
            }
        },
    )
    .await?;
    if json && !stream {
        println!("{}", serde_json::to_string(&res).map_err(|e| e.to_string())?);
    }
    Ok(())
}

async fn handle_update(
    root: &Path,
    target: &str,
    only: Vec<String>,
    proxy: String,
    force: bool,
    skip_download: bool,
) -> Result<(), String> {
    let opts = UpdatePacksOptions {
        target: parse_update_target(target)?,
        only,
        proxy: (!proxy.trim().is_empty()).then_some(proxy),
        force,
        skip_download,
    };
    let cancel = Arc::new(AtomicBool::new(false));
    run_update_packs_async(root, &opts, cancel, |st, line| {
        if st == "stderr" {
            eprintln!("{line}");
        } else {
            println!("{line}");
        }
    })
    .await
}

fn handle_import(root: &Path, tools: &WorkflowTools, action: ImportAction) -> Result<(), String> {
    match action {
        ImportAction::Inspect { source, json } => {
            let res = inspect_software_import_source(
                Path::new(&source),
                tools.seven_zip_path.as_deref(),
            )?;
            if json {
                println!("{}", serde_json::to_string(&res).map_err(|e| e.to_string())?);
            } else {
                println!(
                    "{} -> mode={} args='{}'",
                    res.SignatureNote, res.SuggestedMode, res.SuggestedSilentArgs
                );
            }
            Ok(())
        }
        ImportAction::Add {
            source,
            mode,
            name,
            id,
            category,
            target_exe,
            shortcut_name,
            silent_args,
            first_desktop,
            os_update,
            run_timing,
            hide_window,
            no_wait,
            profile,
            description,
            json,
        } => {
            let req = ImportRequest {
                source_path: source,
                mode,
                name,
                id,
                category,
                target_exe,
                shortcut_name,
                silent_args,
                first_desktop: Some(first_desktop),
                os_update: Some(os_update),
                run_timing,
                hide_window,
                no_wait,
                profile_name: profile,
                description,
            };
            let res = import_custom_software(root, &req, tools.seven_zip_path.as_deref())?;
            if json {
                println!("{}", serde_json::to_string(&res).map_err(|e| e.to_string())?);
            } else {
                println!("Imported {} ({})", res["Id"], res["Kind"]);
            }
            Ok(())
        }
        ImportAction::Remove {
            id,
            kind,
            profile,
            json,
        } => {
            let res = remove_custom_software(root, &id, &kind, profile.as_deref())?;
            if json {
                println!("{}", serde_json::to_string(&res).map_err(|e| e.to_string())?);
            } else {
                println!("Removed {} ({})", res["Id"], res["Kind"]);
            }
            Ok(())
        }
        ImportAction::List { json } => {
            let res = get_custom_software_inventory(root)?;
            if json {
                println!("{}", serde_json::to_string(&res).map_err(|e| e.to_string())?);
            } else {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&res).map_err(|e| e.to_string())?
                );
            }
            Ok(())
        }
        ImportAction::TisIni { source, json } => {
            let tweaks_cat = read_yaml_as_json(&root.join(r"catalog\tweaks-catalog.yaml"))?;
            let res = import_legacy_tis_ini(Path::new(&source), &tweaks_cat)?;
            if json {
                println!("{}", serde_json::to_string(&res).map_err(|e| e.to_string())?);
            } else {
                println!(
                    "Legacy TIS INI: {} (sections={}, active={}, mapped={}, blocked={})",
                    res.source_path,
                    res.total_sections,
                    res.active_sections,
                    res.mapped.len(),
                    res.blocked.len()
                );
                for m in &res.mapped {
                    println!("  [MAP] {} -> {} = {}", m.tis_key, m.target_path, m.value);
                }
                for b in &res.blocked {
                    println!("  [BLOCK/{}] {} ({})", b.category, b.tis_key, b.reason);
                }
            }
            Ok(())
        }
    }
}

fn handle_tools(root: &Path, tools: &WorkflowTools, json: bool) -> Result<(), String> {
    if json {
        let out = json!({
            "repoRoot": strip_win_verbatim_prefix(root),
            "rustEngine": true,
            "tools": tools
        });
        println!("{}", serde_json::to_string(&out).map_err(|e| e.to_string())?);
    } else {
        println!("RepoRoot : {}", strip_win_verbatim_prefix(root));
        println!("Engine   : windsys-core (Rust)");
        println!(
            "7-Zip    : {}",
            tools
                .seven_zip_path
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "MISSING".into())
        );
        println!(
            "oscdimg  : {}",
            tools
                .oscdimg_path
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "MISSING".into())
        );
        println!(
            "wimlib   : {}",
            tools
                .wimlib_path
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "MISSING".into())
        );
        println!(
            "DISM     : {}",
            tools
                .dism_path
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "MISSING".into())
        );
        println!("WSHub    : {}", if tools.wshub_built { "READY" } else { "MISSING" });
        println!("Admin    : {}", tools.is_admin);
    }
    Ok(())
}
