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
    #[serde(default)]
    pub local_available: bool,
    #[serde(default)]
    pub local_source: String,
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

#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum UpdateEvent {
    CheckItem {
        item: SoftwareUpdateItem,
    },
    CheckSummary {
        total: usize,
        updatable: usize,
        up_to_date: usize,
        cannot_update: usize,
    },
    UpdateStart {
        kind: String,
        id: String,
        name: String,
    },
    UpdateOk {
        kind: String,
        id: String,
        detail: String,
    },
    UpdateFail {
        kind: String,
        id: String,
        error: String,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn update_event_serializes_tagged_snake_case_variants() {
        let ev_start = serde_json::to_value(UpdateEvent::UpdateStart {
            kind: "pack".into(),
            id: "7zip".into(),
            name: "7-Zip".into(),
        })
        .unwrap();
        assert_eq!(ev_start["type"], "update_start");
        assert_eq!(ev_start["kind"], "pack");
        assert_eq!(ev_start["id"], "7zip");
        assert_eq!(ev_start["name"], "7-Zip");

        let ev_sum = serde_json::to_value(UpdateEvent::CheckSummary {
            total: 10,
            updatable: 2,
            up_to_date: 7,
            cannot_update: 1,
        })
        .unwrap();
        assert_eq!(ev_sum["type"], "check_summary");
        assert_eq!(ev_sum["total"], 10);
        assert_eq!(ev_sum["updatable"], 2);
        assert_eq!(ev_sum["up_to_date"], 7);
        assert_eq!(ev_sum["cannot_update"], 1);
    }
}

