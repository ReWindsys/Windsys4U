use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

mod app_updater;
mod helpers;
mod pack_updater;
mod tool_installer;
mod update_checker;

pub use app_updater::*;
pub use helpers::{
    extract_version_from_file_name, get_remote_head_info, normalize_version_token,
    test_version_differs,
};
pub use pack_updater::*;
pub use tool_installer::import_local_tool_binary;
pub use update_checker::*;
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SoftwareUpdateItem {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub category: String,
    pub updatable: bool,
    pub has_update: bool,
    pub status: String,
    pub reason: String,
    pub local_version: String,
    pub remote_version: String,
    pub local_file: String,
    pub error: String,
    pub manual_download_url: String,
}

#[derive(Debug, Clone)]
pub struct RemoteHeadInfo {
    pub url: String,
    pub status: String,
    pub etag: String,
    pub last_modified: String,
    pub last_modified_utc: Option<DateTime<Utc>>,
    pub content_length: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateTarget {
    All,
    Tools,
    CorePacks,
    Toolbox,
}

#[derive(Debug, Clone)]
pub struct UpdatePacksOptions {
    pub target: UpdateTarget,
    pub only: Vec<String>,
    pub proxy: Option<String>,
    pub force: bool,
    pub skip_download: bool,
}

