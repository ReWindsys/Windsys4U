#[derive(Debug, Clone, Default)]
pub struct SystemSnapshot {
    pub os_version: String,
    pub system_setup_in_progress: Option<u32>,
    pub audit_boot: Option<u32>,
    pub setup_shutdown_required: Option<u32>,
    pub child_setup_complete: Option<u32>,
    pub image_state: String,
    pub cmd_line: String,
    pub running_processes: Vec<String>,
}

impl SystemSnapshot {
    pub fn has_process(&self, name_lower: &str) -> bool {
        self.running_processes
            .iter()
            .any(|p| p.eq_ignore_ascii_case(name_lower))
    }

    pub fn cmdline_targets_windeploy(&self) -> bool {
        let lower = self.cmd_line.to_ascii_lowercase();
        lower.contains("windeploy.exe") && !lower.contains("windsystakeover.exe")
    }

    pub fn setup_completed_or_oobe_active(&self) -> Option<&'static str> {
        if self.system_setup_in_progress == Some(0) {
            return Some("SystemSetupInProgress=0");
        }
        if self.audit_boot.unwrap_or(0) != 0 {
            return Some("AuditBoot!=0");
        }
        if self.image_state.eq_ignore_ascii_case("IMAGE_STATE_COMPLETE") {
            return Some("ImageState=IMAGE_STATE_COMPLETE");
        }
        if self.has_process("oobeldr.exe") {
            return Some("oobeldr.exe running");
        }
        if self.has_process("msoobe.exe") {
            return Some("msoobe.exe running");
        }
        if self.has_process("explorer.exe") {
            return Some("explorer.exe running");
        }
        None
    }

    pub fn specialize_marked_complete(&self) -> bool {
        self.child_setup_complete == Some(3)
            || self
                .image_state
                .eq_ignore_ascii_case("IMAGE_STATE_SPECIALIZE_RESEAL_TO_OOBE")
    }
}

#[derive(Debug, Clone)]
pub struct WatcherConfig {
    pub native_reboot_grace_ms: u64,
    pub powershell_wait_cap_ms: u64,
    pub setup_stuck_cap_ms: u64,
    pub winlogon_handoff_grace_ms: u64,
}

impl Default for WatcherConfig {
    fn default() -> Self {
        Self {
            native_reboot_grace_ms: 15_000,
            powershell_wait_cap_ms: 120_000,
            setup_stuck_cap_ms: 30_000,
            winlogon_handoff_grace_ms: 10_000,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WatcherAction {
    Stop(String),
    Wait(Option<String>),
    TerminateHungWtdr(String),
    TriggerReboot(String),
}

#[derive(Debug, Default)]
pub struct WatcherState {
    idle_since: Option<u64>,
    ps_wait_since: Option<u64>,
    ps_cap_logged: bool,
    setup_complete_since: Option<u64>,
    setup_wait_logged: bool,
    handoff_triggered_at: Option<u64>,
    last_wait_kind: Option<&'static str>,
}

impl WatcherState {
    pub fn reset_timers(&mut self) {
        self.idle_since = None;
        self.ps_wait_since = None;
        self.ps_cap_logged = false;
        self.setup_complete_since = None;
        self.setup_wait_logged = false;
        self.handoff_triggered_at = None;
        self.last_wait_kind = None;
    }

    pub fn evaluate_tick(
        &mut self,
        snap: &SystemSnapshot,
        now_ms: u64,
        cfg: &WatcherConfig,
    ) -> WatcherAction {
        if let Some(reason) = snap.setup_completed_or_oobe_active() {
            return WatcherAction::Stop(format!("{reason}; stopping watcher safely."));
        }

        if !snap.cmdline_targets_windeploy() {
            self.reset_timers();
            return WatcherAction::Wait(None);
        }

        // Active deploy worker guards; intentionally ignores persistent UI helpers
        // (wtdr.exe, wshub.exe, deploying_helper.exe) and msiexec.exe.
        if snap.has_process("wtdr.pack.exe") {
            self.idle_since = None;
            let msg = if self.last_wait_kind != Some("wtdr_pack") {
                self.last_wait_kind = Some("wtdr_pack");
                Some("windeploy.exe seen in CmdLine; waiting for WTDR.Pack.exe...".into())
            } else {
                None
            };
            return WatcherAction::Wait(msg);
        }

        if snap.has_process("tis.exe") {
            self.idle_since = None;
            let msg = if self.last_wait_kind != Some("tis") {
                self.last_wait_kind = Some("tis");
                Some("windeploy.exe seen in CmdLine; waiting for tis.exe...".into())
            } else {
                None
            };
            return WatcherAction::Wait(msg);
        }

        let mut ps_cap_msg: Option<String> = None;
        if snap.has_process("powershell.exe") || snap.has_process("pwsh.exe") {
            let start = *self.ps_wait_since.get_or_insert(now_ms);
            if now_ms.saturating_sub(start) < cfg.powershell_wait_cap_ms {
                self.idle_since = None;
                let msg = if self.last_wait_kind != Some("ps") {
                    self.last_wait_kind = Some("ps");
                    Some(
                        "windeploy.exe seen in CmdLine; waiting for PowerShell deploy script..."
                            .into(),
                    )
                } else {
                    None
                };
                return WatcherAction::Wait(msg);
            } else if !self.ps_cap_logged {
                self.ps_cap_logged = true;
                ps_cap_msg = Some(
                    "PowerShell wait cap reached; continuing reboot evaluation.".into(),
                );
            }
        } else {
            self.ps_wait_since = None;
            self.ps_cap_logged = false;
        }

        let mut setup_stuck_proceed = false;
        if snap.has_process("setup.exe") {
            if !snap.specialize_marked_complete() {
                self.idle_since = None;
                self.setup_complete_since = None;
                self.setup_wait_logged = false;
                let msg = if self.last_wait_kind != Some("setup_active") {
                    self.last_wait_kind = Some("setup_active");
                    Some(
                        "windeploy.exe seen in CmdLine; waiting for setup.exe specialize pass..."
                            .into(),
                    )
                } else {
                    None
                };
                return WatcherAction::Wait(msg);
            }

            let start = *self.setup_complete_since.get_or_insert(now_ms);
            if now_ms.saturating_sub(start) < cfg.setup_stuck_cap_ms {
                let msg = if !self.setup_wait_logged {
                    self.setup_wait_logged = true;
                    self.last_wait_kind = Some("setup_stuck_wait");
                    Some(
                        "setup.exe still alive after specialize completion; waiting for clean exit..."
                            .into(),
                    )
                } else {
                    None
                };
                return WatcherAction::Wait(msg);
            }
            setup_stuck_proceed = true;
        } else {
            self.setup_complete_since = None;
            self.setup_wait_logged = false;
        }

        // Two-stage rescue: handoff to winlogon first, then clean kernel reboot fallback.
        if let Some(t0) = self.handoff_triggered_at {
            if now_ms.saturating_sub(t0) >= cfg.winlogon_handoff_grace_ms {
                return WatcherAction::TriggerReboot(
                    "Winlogon did not reboot within grace period after WTDR termination; initiating clean kernel reboot.".into(),
                );
            }
            return WatcherAction::Wait(ps_cap_msg);
        }

        if !setup_stuck_proceed {
            let idle_start = *self.idle_since.get_or_insert(now_ms);
            let transition_msg = if self.last_wait_kind != Some("idle_grace") {
                self.last_wait_kind = Some("idle_grace");
                Some(
                    "windeploy.exe detected in CmdLine and deploy workers idle; waiting native reboot grace period..."
                        .into(),
                )
            } else {
                ps_cap_msg
            };
            if now_ms.saturating_sub(idle_start) < cfg.native_reboot_grace_ms {
                return WatcherAction::Wait(transition_msg);
            }
        }

        if snap.has_process("wtdr.exe") {
            self.handoff_triggered_at = Some(now_ms);
            self.last_wait_kind = Some("handoff_wait");
            WatcherAction::TerminateHungWtdr(
                "WTDR.exe still alive after native reboot grace; terminating WTDR.exe for native winlogon handoff."
                    .into(),
            )
        } else {
            WatcherAction::TriggerReboot(
                "WTDR.exe already exited and CmdLine=windeploy.exe remained idle past grace; initiating clean kernel reboot."
                    .into(),
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base_deploy_snap() -> SystemSnapshot {
        SystemSnapshot {
            os_version: "10.0.26300".into(),
            system_setup_in_progress: Some(1),
            audit_boot: Some(0),
            setup_shutdown_required: Some(1),
            child_setup_complete: Some(3),
            image_state: "IMAGE_STATE_SPECIALIZE_RESEAL_TO_OOBE".into(),
            cmd_line: r"oobe\windeploy.exe".into(),
            running_processes: vec!["winlogon.exe".into()],
        }
    }

    #[test]
    fn stops_on_booted_os_complete_state_or_audit_mode() {
        let cfg = WatcherConfig::default();

        let mut s1 = base_deploy_snap();
        s1.system_setup_in_progress = Some(0);
        assert!(matches!(
            WatcherState::default().evaluate_tick(&s1, 0, &cfg),
            WatcherAction::Stop(_)
        ));

        let mut s2 = base_deploy_snap();
        s2.image_state = "IMAGE_STATE_COMPLETE".into();
        assert!(matches!(
            WatcherState::default().evaluate_tick(&s2, 0, &cfg),
            WatcherAction::Stop(_)
        ));

        let mut s3 = base_deploy_snap();
        s3.audit_boot = Some(1);
        assert!(matches!(
            WatcherState::default().evaluate_tick(&s3, 0, &cfg),
            WatcherAction::Stop(_)
        ));
    }

    #[test]
    fn stops_on_direct_to_oobe_or_desktop_even_with_windeploy_cmdline() {
        let cfg = WatcherConfig::default();
        for proc_name in ["oobeldr.exe", "msoobe.exe", "explorer.exe"] {
            let mut snap = base_deploy_snap();
            snap.running_processes.push(proc_name.into());
            let act = WatcherState::default().evaluate_tick(&snap, 50_000, &cfg);
            assert!(
                matches!(act, WatcherAction::Stop(_)),
                "expected Stop when {proc_name} is running, got {act:?}"
            );
        }
    }

    #[test]
    fn waits_while_cmdline_is_still_takeover() {
        let cfg = WatcherConfig::default();
        let mut snap = base_deploy_snap();
        snap.cmd_line = r"..\..\Windsys_Setup\WTDR\WindsysTakeover.exe".into();
        snap.running_processes.push("wtdr.exe".into());
        let mut st = WatcherState::default();
        assert_eq!(st.evaluate_tick(&snap, 0, &cfg), WatcherAction::Wait(None));
        assert_eq!(
            st.evaluate_tick(&snap, 60_000, &cfg),
            WatcherAction::Wait(None)
        );
    }

    #[test]
    fn waits_and_resets_idle_timer_for_pack_and_tis() {
        let cfg = WatcherConfig::default();
        let mut st = WatcherState::default();

        let idle_snap = base_deploy_snap();
        assert!(matches!(
            st.evaluate_tick(&idle_snap, 0, &cfg),
            WatcherAction::Wait(Some(_))
        ));
        assert!(matches!(
            st.evaluate_tick(&idle_snap, 10_000, &cfg),
            WatcherAction::Wait(None)
        ));

        let mut pack_snap = base_deploy_snap();
        pack_snap.running_processes.push("wtdr.pack.exe".into());
        assert!(matches!(
            st.evaluate_tick(&pack_snap, 12_000, &cfg),
            WatcherAction::Wait(Some(_))
        ));

        // Timer must restart from 20_000 after pack exits
        assert!(matches!(
            st.evaluate_tick(&idle_snap, 20_000, &cfg),
            WatcherAction::Wait(Some(_))
        ));
        assert!(matches!(
            st.evaluate_tick(&idle_snap, 34_999, &cfg),
            WatcherAction::Wait(None)
        ));

        let mut tis_snap = base_deploy_snap();
        tis_snap.running_processes.push("TIS.EXE".into());
        assert!(matches!(
            st.evaluate_tick(&tis_snap, 35_000, &cfg),
            WatcherAction::Wait(Some(_))
        ));
    }

    #[test]
    fn waits_for_powershell_up_to_cap_then_proceeds() {
        let cfg = WatcherConfig::default();
        let mut st = WatcherState::default();
        let mut snap = base_deploy_snap();
        snap.running_processes.push("powershell.exe".into());
        snap.running_processes.push("wtdr.exe".into());

        assert!(matches!(
            st.evaluate_tick(&snap, 0, &cfg),
            WatcherAction::Wait(Some(_))
        ));
        assert!(matches!(
            st.evaluate_tick(&snap, 119_999, &cfg),
            WatcherAction::Wait(None)
        ));
        // Cap reached at 120s -> enters 15s native reboot grace
        assert!(matches!(
            st.evaluate_tick(&snap, 120_000, &cfg),
            WatcherAction::Wait(Some(_))
        ));
        assert!(matches!(
            st.evaluate_tick(&snap, 134_999, &cfg),
            WatcherAction::Wait(None)
        ));
        assert!(matches!(
            st.evaluate_tick(&snap, 135_000, &cfg),
            WatcherAction::TerminateHungWtdr(_)
        ));
    }

    #[test]
    fn handles_setup_exe_incomplete_and_stuck_after_complete() {
        let cfg = WatcherConfig::default();
        let mut st = WatcherState::default();

        let mut active = base_deploy_snap();
        active.child_setup_complete = Some(1);
        active.image_state = "IMAGE_STATE_UNDEPLOYABLE".into();
        active.running_processes.push("setup.exe".into());
        assert!(matches!(
            st.evaluate_tick(&active, 0, &cfg),
            WatcherAction::Wait(Some(_))
        ));
        assert!(matches!(
            st.evaluate_tick(&active, 600_000, &cfg),
            WatcherAction::Wait(None)
        ));

        let mut done = base_deploy_snap();
        done.running_processes.push("setup.exe".into());
        assert!(matches!(
            st.evaluate_tick(&done, 605_000, &cfg),
            WatcherAction::Wait(Some(_))
        ));
        assert!(matches!(
            st.evaluate_tick(&done, 634_999, &cfg),
            WatcherAction::Wait(None)
        ));
        // At 30s past specialize completion, proceeds straight to rescue
        assert!(matches!(
            st.evaluate_tick(&done, 635_000, &cfg),
            WatcherAction::TriggerReboot(_)
        ));
    }

    #[test]
    fn rescues_hang_mode_1_with_two_stage_handoff_then_reboot() {
        let cfg = WatcherConfig::default();
        let mut st = WatcherState::default();
        let mut snap = base_deploy_snap();
        snap.running_processes.extend([
            "wtdr.exe".into(),
            "wshub.exe".into(),
            "deploying_helper.exe".into(),
            "msiexec.exe".into(),
        ]);

        assert!(matches!(
            st.evaluate_tick(&snap, 0, &cfg),
            WatcherAction::Wait(Some(_))
        ));
        assert!(matches!(
            st.evaluate_tick(&snap, 14_999, &cfg),
            WatcherAction::Wait(None)
        ));
        assert!(matches!(
            st.evaluate_tick(&snap, 15_000, &cfg),
            WatcherAction::TerminateHungWtdr(_)
        ));
        assert!(matches!(
            st.evaluate_tick(&snap, 24_999, &cfg),
            WatcherAction::Wait(None)
        ));
        assert!(matches!(
            st.evaluate_tick(&snap, 25_000, &cfg),
            WatcherAction::TriggerReboot(_)
        ));
    }

    #[test]
    fn rescues_hang_mode_2_when_wtdr_already_exited() {
        let cfg = WatcherConfig::default();
        let mut st = WatcherState::default();
        let snap = base_deploy_snap();

        assert!(matches!(
            st.evaluate_tick(&snap, 0, &cfg),
            WatcherAction::Wait(Some(_))
        ));
        assert!(matches!(
            st.evaluate_tick(&snap, 14_999, &cfg),
            WatcherAction::Wait(None)
        ));
        assert!(matches!(
            st.evaluate_tick(&snap, 15_000, &cfg),
            WatcherAction::TriggerReboot(_)
        ));
    }
}
