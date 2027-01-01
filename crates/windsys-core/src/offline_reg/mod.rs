mod hive;
mod tweaks;

pub use crate::schema::{get_eea_geo_info, EEA_COUNTRIES};
pub use hive::{
    apply_boot_wim_labconfig, build_transparent_ico_16x16, get_offline_windows_display_version,
    is_win10_build, parse_windows_build_number, read_hklm_reg_dword, read_hklm_reg_sz,
    read_offline_windows_build_number, remove_offline_reg_key, remove_offline_reg_value,
    resolve_offline_control_set, set_offline_reg_default_value, set_offline_reg_value,
    set_offline_reg_value_soft, set_offline_reg_value_soft_with_log, OfflineHiveGuard,
    OfflineWindowsVersion,
};
pub use tweaks::{apply_offline_registry_tweaks, apply_offline_registry_tweaks_with_log};

pub const WTDR_TAKEOVER_CMDLINE: &str = r"..\..\Windsys_Setup\WTDR\WindsysTakeover.exe";

pub const PHOTO_VIEWER_FILE_ASSOCS: &[&str] = &[
    ".bmp", ".dib", ".gif", ".jfif", ".jpe", ".jpeg", ".jpg", ".jxr", ".png", ".tif",
];
