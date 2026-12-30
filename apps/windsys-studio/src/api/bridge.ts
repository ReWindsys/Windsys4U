import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { open } from '@tauri-apps/plugin-dialog';
import type {
  AppUpdateInfo,
  BuildProgressSnapshot,
  CatalogBundle,
  ImageAppxScanResult,
  ImportInspection,
  PackRunTiming,
  ProfileData,
  ProfileListItem,
  ProxyDiagnostics,
  ProxyMode,
  SoftwareUpdateItem,
  StudioPrefs,
  TaskDoneEvent,
  TaskLogEvent,
  TaskUpdateEvent,
  ThemeMode,
} from '../types';

export function isTauriRuntime(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

export const studioApi = {
  detectWorkspace: () =>
    invoke<{ root: string | null; valid: boolean }>('detect_workspace'),
  setWorkspace: (path: string) =>
    invoke<{ root: string | null; valid: boolean }>('set_workspace', { path }),
  loadStudioPrefs: () => invoke<StudioPrefs>('load_studio_prefs'),
  saveStudioPrefs: (prefs: StudioPrefs) =>
    invoke<StudioPrefs>('save_studio_prefs', { prefs }),
  setWindowTheme: (theme: ThemeMode) =>
    invoke<void>('set_window_theme', { theme }),
  revealInExplorer: (path: string) =>
    invoke<void>('reveal_in_explorer', { path }),
  sendDesktopNotification: (title: string, body: string) =>
    invoke<void>('send_desktop_notification', { title, body }),
  openExternalUrl: (url: string) =>
    invoke<void>('open_external_url', { url }),
  detectProxyStatus: (args?: { mode?: ProxyMode; manualProxy?: string }) =>
    invoke<ProxyDiagnostics>('detect_proxy_status', args ?? {}),
  checkAppUpdate: (proxy?: string) =>
    invoke<AppUpdateInfo>('check_app_update', { proxy }),
  checkSoftwareUpdates: (args: {
    scope: 'Packs' | 'Toolbox' | 'All';
    only?: string[];
    enabledPacks?: string[];
    proxy?: string;
  }) =>
    invoke<{ ok: boolean; scope: string; checkedAt: string; items: SoftwareUpdateItem[] }>(
      'check_software_updates',
      args
    ),
  replaceCorePack: (args: {
    packId: string;
    sourcePath: string;
    silentArgs?: string;
  }) =>
    invoke<{ ok: boolean; id: string; file: string; path: string; source: string }>(
      'replace_core_pack',
      args
    ),
  replaceToolboxTool: (args: {
    toolId: string;
    sourcePath: string;
  }) =>
    invoke<{ ok: boolean; id: string; cacheDir: string; source: string; file: string }>(
      'replace_toolbox_tool',
      args
    ),
  importLocalTool: (toolId: '7zip' | 'oscdimg' | 'wimlib', sourcePath: string) =>
    invoke<{ ok: boolean; toolId: string; path: string }>('import_local_tool', {
      toolId,
      sourcePath,
    }),
  getCatalogBundle: () => invoke<CatalogBundle>('get_catalog_bundle'),
  listProfiles: () =>
    invoke<{ profiles: ProfileListItem[] }>('list_profiles'),
  readProfile: (name: string) =>
    invoke<{
      name: string;
      data: ProfileData;
      yaml: string;
      builtin: boolean;
      baseProfile?: string | null;
    }>('read_profile', { name }),
  readExternalProfile: (path: string) =>
    invoke<{ path: string; name: string; data: ProfileData; yaml: string }>(
      'read_external_profile',
      { path }
    ),
  parseProfileYaml: (yaml: string) =>
    invoke<{ data: ProfileData; yaml: string }>('parse_profile_yaml', { yaml }),
  saveProfile: (name: string, data: ProfileData, baseProfile?: string | null) =>
    invoke<{
      ok: boolean;
      name: string;
      path: string;
      yaml: string;
      builtin: boolean;
      baseProfile?: string | null;
    }>('save_profile', {
      name,
      data,
      baseProfile: baseProfile ?? undefined,
    }),
  forkProfileBranch: (args: {
    baseName: string;
    data: ProfileData;
    customName?: string;
  }) =>
    invoke<{
      ok: boolean;
      name: string;
      path: string;
      yaml: string;
      builtin: boolean;
      baseProfile: string;
      autoBranched: boolean;
    }>('fork_profile_branch', args),
  renameProfile: (oldName: string, newName: string) =>
    invoke<{
      ok: boolean;
      name: string;
      path: string;
      baseProfile?: string | null;
    }>('rename_profile', { oldName, newName }),
  deleteProfile: (name: string) =>
    invoke<{ ok: boolean }>('delete_profile', { name }),
  saveToolboxSelection: (enabledIds: string[]) =>
    invoke<{ ok: boolean; count: number }>('save_toolbox_selection', { enabledIds }),
  inspectImportFile: (path: string) =>
    invoke<ImportInspection>('inspect_import_file', { path }),
  importCustomSoftware: (req: {
    sourcePath: string;
    mode: 'portable_toolbox' | 'silent_install' | 'manual_installer' | 'import_wtdr_pack';
    name: string;
    id?: string;
    category?: string;
    targetExe?: string;
    shortcutName?: string;
    silentArgs?: string;
    firstDesktop?: boolean;
    osUpdate?: boolean;
    runTiming?: PackRunTiming;
    hideWindow?: boolean;
    noWait?: boolean;
    profileName?: string;
    description?: string;
  }) =>
    invoke<{
      Ok: boolean;
      Kind: string;
      Id: string;
      File?: string;
      RunTiming?: PackRunTiming;
      FirstDesktop?: boolean;
      OsUpdate?: boolean;
    }>('import_custom_software', { req }),
  removeCustomSoftware: (id: string, kind: 'toolbox' | 'pack', profileName?: string) =>
    invoke<{ Ok: boolean }>('remove_custom_software', { id, kind, profileName }),
  previewOutDateDialog: (args: {
    mode: string;
    expireDays: number;
    fixedDate: string;
    title: string;
    message: string;
    actionUrl: string;
    actionButtonText: string;
    countdownSeconds: number;
    code: string;
    version: string;
    website?: string;
  }) => invoke<void>('preview_outdate_dialog', args),
  generateBuildCommand: (args: {
    profile: string;
    isoPath: string;
    outputDir: string;
    noProfileSidecar?: boolean;
    noEmbedProfile?: boolean;
  }) => invoke<{ command: string; updateCommand: string }>('generate_build_command', args),
  runWorkflowTask: (args: {
    taskId: string;
    action: 'check_updates' | 'rebuild_toolbox' | 'update_tools' | 'update_all' | 'update_packs' | 'update_toolbox';
    proxy?: string;
    only?: string[];
    scope?: 'Packs' | 'Toolbox' | 'All';
    enabledPacks?: string[];
  }) => invoke<void>('run_workflow_task', args),
  cancelWorkflowTask: (taskId: string) =>
    invoke<boolean>('cancel_workflow_task', { taskId }),
  scanSourceImageAppx: (args: {
    sourcePath: string;
    imageIndex?: number;
    preferredEdition?: string;
  }) => invoke<ImageAppxScanResult>('scan_source_image_appx', args),
  launchElevatedBuild: (args: {
    profile: string;
    isoPath: string;
    outputDir: string;
    noProfileSidecar?: boolean;
    noEmbedProfile?: boolean;
    taskId?: string;
  }) => invoke<{ ok: boolean; taskId: string; runId: string }>('launch_elevated_build', args),
  readBuildProgress: () => invoke<BuildProgressSnapshot | null>('read_build_progress'),
  onBuildProgress: (cb: (snap: BuildProgressSnapshot) => void): Promise<UnlistenFn> =>
    listen<BuildProgressSnapshot>('build-progress', (ev) => cb(ev.payload)),
  onTaskLog: (cb: (e: TaskLogEvent) => void): Promise<UnlistenFn> =>
    listen<TaskLogEvent>('task-log', (ev) => cb(ev.payload)),
  onUpdateEvent: (cb: (e: TaskUpdateEvent) => void): Promise<UnlistenFn> =>
    listen<TaskUpdateEvent>('update-event', (ev) => cb(ev.payload)),
  onTaskDone: (cb: (e: TaskDoneEvent) => void): Promise<UnlistenFn> =>
    listen<TaskDoneEvent>('task-done', (ev) => cb(ev.payload)),
  pickFile: async (title: string, extensions?: string[]): Promise<string | null> => {
    if (!isTauriRuntime()) return null;
    const res = await open({
      title,
      multiple: false,
      directory: false,
      filters: extensions ? [{ name: title, extensions }] : undefined,
    });
    return typeof res === 'string' ? res : null;
  },
  pickDirectory: async (title: string): Promise<string | null> => {
    if (!isTauriRuntime()) return null;
    const res = await open({ title, multiple: false, directory: true });
    return typeof res === 'string' ? res : null;
  },
};
