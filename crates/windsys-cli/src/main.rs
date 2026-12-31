use clap::{Parser, Subcommand};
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
    run_update_packs_async, UpdatePacksOptions, UpdateTarget,
};
use windsys_core::profiles::{auto_detect_workspace, is_valid_workspace, read_yaml_as_json};
use windsys_core::progress::BuildEvent;
use windsys_core::scanner::scan_source_image_appx;
use windsys_core::tools::{find_workflow_tools, is_current_process_admin};
use windsys_core::wim_engine::{run_build_pipeline, run_elevated_self_test, BuildRequest};

#[derive(Parser)]
#[command(name = "windsys-cli", version, about = "Windsys For You native Rust CLI")]
struct Cli {
    /// Override workflow repository root directory
    #[arg(long, global = true)]
    repo_root: Option<String>,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Build or dry-run a customized Windows 11 image
    Build {
        #[arg(long, default_value = "pro-standard")]
        profile: String,
        #[arg(long, default_value = "")]
        iso_path: String,
        #[arg(long, default_value = "")]
        mounted_drive: String,
        #[arg(long, default_value = "")]
        wim_path: String,
        #[arg(long, default_value = "output")]
        output_dir: String,
        #[arg(long, default_value = "")]
        work_dir: String,
        #[arg(long)]
        dry_run: bool,
        #[arg(long)]
        keep_work_dir: bool,
        #[arg(long)]
        auto_elevate: bool,
        #[arg(long)]
        no_profile_sidecar: bool,
        #[arg(long)]
        no_embed_profile: bool,
    },
    /// Non-admin zero-mount UWP/Appx pre-scanner
    Scan {
        #[arg(long)]
        source: String,
        #[arg(long, default_value_t = 0)]
        image_index: u32,
        #[arg(long, default_value = "")]
        edition: String,
        #[arg(long)]
        json: bool,
    },
    /// Check core packs and toolbox items for online updates (concurrent)
    CheckUpdates {
        #[arg(long, default_value = "all")]
        scope: String,
        #[arg(long)]
        only: Vec<String>,
        #[arg(long, default_value = "")]
        proxy: String,
        #[arg(long)]
        stream: bool,
        #[arg(long)]
        json: bool,
    },
    /// Download and package tools, core packs, and/or custom toolbox
    Update {
        #[arg(long, default_value = "all")]
        target: String,
        #[arg(long)]
        only: Vec<String>,
        #[arg(long, default_value = "")]
        proxy: String,
        #[arg(long)]
        force: bool,
        #[arg(long)]
        skip_download: bool,
    },
    /// Replace a core WTDR.Pack from a local installer or .7z archive
    ReplacePack {
        #[arg(long)]
        pack_id: String,
        #[arg(long)]
        source: String,
        #[arg(long, default_value = "")]
        silent_args: String,
        #[arg(long)]
        json: bool,
    },
    /// Replace a toolbox item cache from a local binary, archive, or folder
    ReplaceToolbox {
        #[arg(long)]
        tool_id: String,
        #[arg(long)]
        source: String,
        #[arg(long)]
        json: bool,
    },
    /// 3-in-1 local software importer (inspect/add/remove/list)
    Import {
        #[command(subcommand)]
        action: ImportAction,
    },
    /// Inspect detected external CLI tools and runtime status
    Tools {
        #[arg(long)]
        json: bool,
    },
    /// Emit WindsysTools+ companion package asset manifest from YAML catalogs
    ToolsPlusManifest {
        #[arg(long)]
        offline_only: bool,
        #[arg(long)]
        json: bool,
    },
    /// Run elevated synthetic WIM pipeline self-test
    TestElevated {
        #[arg(long)]
        log_path: Option<String>,
        #[arg(long)]
        done_marker: Option<String>,
    },
}

#[derive(Subcommand)]
enum ImportAction {
    Inspect {
        #[arg(long)]
        source: String,
        #[arg(long)]
        json: bool,
    },
    Add {
        #[arg(long)]
        source: String,
        #[arg(long)]
        mode: String,
        #[arg(long)]
        name: String,
        #[arg(long)]
        id: Option<String>,
        #[arg(long)]
        category: Option<String>,
        #[arg(long)]
        target_exe: Option<String>,
        #[arg(long)]
        shortcut_name: Option<String>,
        #[arg(long)]
        silent_args: Option<String>,
        #[arg(long)]
        first_desktop: bool,
        #[arg(long)]
        os_update: bool,
        #[arg(long)]
        run_timing: Option<String>,
        #[arg(long)]
        hide_window: Option<bool>,
        #[arg(long)]
        no_wait: Option<bool>,
        #[arg(long)]
        profile: Option<String>,
        #[arg(long)]
        description: Option<String>,
        #[arg(long)]
        json: bool,
    },
    Remove {
        #[arg(long)]
        id: String,
        #[arg(long)]
        kind: String,
        #[arg(long)]
        profile: Option<String>,
        #[arg(long)]
        json: bool,
    },
    List {
        #[arg(long)]
        json: bool,
    },
    /// Read-only analyzer/mapper for legacy TIS config.ini files
    TisIni {
        #[arg(long)]
        source: String,
        #[arg(long)]
        json: bool,
    },
}

fn resolve_root(opt: Option<&str>) -> Result<PathBuf, String> {
    if let Some(raw) = opt.map(str::trim).filter(|s| !s.is_empty()) {
        let p = PathBuf::from(raw);
        if is_valid_workspace(&p) {
            return Ok(PathBuf::from(strip_win_verbatim_prefix(&p)));
        }
        return Err(format!("Invalid workflow root: {}", p.display()));
    }
    auto_detect_workspace().ok_or_else(|| {
        "Unable to locate Windsys workflow root (pass --repo-root <path>).".into()
    })
}

fn parse_update_target(s: &str) -> Result<UpdateTarget, String> {
    match s.trim().to_ascii_lowercase().as_str() {
        "all" => Ok(UpdateTarget::All),
        "tools" => Ok(UpdateTarget::Tools),
        "corepacks" | "core-packs" | "packs" => Ok(UpdateTarget::CorePacks),
        "toolbox" => Ok(UpdateTarget::Toolbox),
        other => Err(format!("Invalid update target '{other}' (expected all|tools|core-packs|toolbox).")),
    }
}

#[tokio::main]
async fn main() {
    let cli = Cli::parse();
    let res = run_cli(cli).await;
    if let Err(e) = res {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

async fn run_cli(cli: Cli) -> Result<(), String> {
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
        } => {
            if !dry_run && !is_current_process_admin() && auto_elevate {
                let exe = std::env::current_exe().map_err(|e| e.to_string())?;
                let root_str = strip_win_verbatim_prefix(&root);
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
                    let sudo_policy = read_hklm_reg_dword(
                        r"SOFTWARE\Policies\Microsoft\Windows\Sudo",
                        "Enabled",
                    );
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
                                .current_dir(&root)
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
                    launch_elevated_executable(&exe, &quoted_args, &root, false)?;
                }
                return Ok(());
            }

            let req = BuildRequest {
                repo_root: strip_win_verbatim_prefix(&root),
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
        Commands::Scan {
            source,
            image_index,
            edition,
            json,
        } => {
            let appx_cat = read_yaml_as_json(&root.join(r"catalog\appx-catalog.yaml"))?;
            let res = scan_source_image_appx(&source, &appx_cat, &tools, image_index, &edition)?;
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
        Commands::CheckUpdates {
            scope,
            only,
            proxy,
            stream,
            json,
        } => {
            let cancel = Arc::new(AtomicBool::new(false));
            let res = check_updates_async(
                &root,
                &scope,
                &only,
                None,
                (!proxy.trim().is_empty()).then_some(proxy.as_str()),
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
        Commands::Update {
            target,
            only,
            proxy,
            force,
            skip_download,
        } => {
            let opts = UpdatePacksOptions {
                target: parse_update_target(&target)?,
                only,
                proxy: (!proxy.trim().is_empty()).then_some(proxy),
                force,
                skip_download,
            };
            let cancel = Arc::new(AtomicBool::new(false));
            run_update_packs_async(&root, &opts, cancel, |st, line| {
                if st == "stderr" {
                    eprintln!("{line}");
                } else {
                    println!("{line}");
                }
            })
            .await
        }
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
        Commands::Import { action } => match action {
            ImportAction::Inspect { source, json } => {
                let res = inspect_software_import_source(
                    Path::new(&source),
                    tools.seven_zip_path.as_deref(),
                )?;
                if json {
                    println!("{}", serde_json::to_string(&res).map_err(|e| e.to_string())?);
                } else {
                    println!("{} -> mode={} args='{}'", res.SignatureNote, res.SuggestedMode, res.SuggestedSilentArgs);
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
                let res = import_custom_software(&root, &req, tools.seven_zip_path.as_deref())?;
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
                let res = remove_custom_software(&root, &id, &kind, profile.as_deref())?;
                if json {
                    println!("{}", serde_json::to_string(&res).map_err(|e| e.to_string())?);
                } else {
                    println!("Removed {} ({})", res["Id"], res["Kind"]);
                }
                Ok(())
            }
            ImportAction::List { json } => {
                let res = get_custom_software_inventory(&root)?;
                if json {
                    println!("{}", serde_json::to_string(&res).map_err(|e| e.to_string())?);
                } else {
                    println!("{}", serde_json::to_string_pretty(&res).map_err(|e| e.to_string())?);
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
        },
        Commands::Tools { json } => {
            if json {
                let out = json!({
                    "repoRoot": strip_win_verbatim_prefix(&root),
                    "rustEngine": true,
                    "tools": tools
                });
                println!("{}", serde_json::to_string(&out).map_err(|e| e.to_string())?);
            } else {
                println!("RepoRoot : {}", strip_win_verbatim_prefix(&root));
                println!("Engine   : windsys-core (Rust)");
                println!("7-Zip    : {}", tools.seven_zip_path.as_ref().map(|p| p.display().to_string()).unwrap_or_else(|| "MISSING".into()));
                println!("oscdimg  : {}", tools.oscdimg_path.as_ref().map(|p| p.display().to_string()).unwrap_or_else(|| "MISSING".into()));
                println!("wimlib   : {}", tools.wimlib_path.as_ref().map(|p| p.display().to_string()).unwrap_or_else(|| "MISSING".into()));
                println!("DISM     : {}", tools.dism_path.as_ref().map(|p| p.display().to_string()).unwrap_or_else(|| "MISSING".into()));
                println!("WSHub    : {}", if tools.wshub_built { "READY" } else { "MISSING" });
                println!("Admin    : {}", tools.is_admin);
            }
            Ok(())
        }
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
                println!("{}", serde_json::to_string(&manifest).map_err(|e| e.to_string())?);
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
        } => {
            run_elevated_self_test(
                &root,
                log_path.as_deref().map(Path::new),
                done_marker.as_deref().map(Path::new),
            )
        }
    }
}
