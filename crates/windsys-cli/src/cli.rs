use clap::{Parser, Subcommand};
use windsys_core::pack_manager::UpdateTarget;

#[derive(Parser)]
#[command(name = "windsys-cli", version, about = "Windsys For You native Rust CLI")]
pub struct Cli {
    /// Override workflow repository root directory
    #[arg(long, global = true)]
    pub repo_root: Option<String>,

    #[command(subcommand)]
    pub command: Commands,
}

#[derive(Subcommand)]
pub enum Commands {
    /// Build or dry-run a customized Windows 10/11 image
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
pub enum ImportAction {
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

pub fn parse_update_target(s: &str) -> Result<UpdateTarget, String> {
    match s.trim().to_ascii_lowercase().as_str() {
        "all" => Ok(UpdateTarget::All),
        "tools" => Ok(UpdateTarget::Tools),
        "corepacks" | "core-packs" | "packs" => Ok(UpdateTarget::CorePacks),
        "toolbox" => Ok(UpdateTarget::Toolbox),
        other => Err(format!(
            "Invalid update target '{other}' (expected all|tools|core-packs|toolbox)."
        )),
    }
}
