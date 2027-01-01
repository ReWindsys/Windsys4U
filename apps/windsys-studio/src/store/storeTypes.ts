import type * as React from 'react';
import type {
  AppUpdateInfo,
  BuildProgressSnapshot,
  CatalogBundle,
  ImageAppxScanResult,
  ImportInspection,
  ImportIntent,
  NavView,
  ProfileData,
  ProfileListItem,
  ReplaceTarget,
  SnapshotCandidate,
  SoftwareUpdateItem,
  StudioPrefs,
  TaskRecord,
  ThemeMode,
  ToastItem,
  UacHandoffState,
  UpdateCenterSession,
} from '../types';

export const INITIAL_UPDATE_CENTER: UpdateCenterSession = {
  open: false,
  scope: 'packs',
  checkedAt: '',
  items: [],
  updatingTaskId: null,
  targetKeys: [],
  currentKey: null,
  updatedKeys: [],
  failedMap: {},
};

const BUILTIN_PROFILE_NAMES = new Set(['pro-standard', 'pro-ltsc-like']);

export function isBuiltinProfileName(
  name: string,
  builtinProfiles?: readonly string[]
): boolean {
  const norm = name.trim().replace(/\.yaml$/i, '').toLowerCase();
  if (builtinProfiles && builtinProfiles.length > 0) {
    return builtinProfiles.some((p) => p.trim().toLowerCase() === norm);
  }
  return BUILTIN_PROFILE_NAMES.has(norm);
}

export const DEFAULT_PREFS: StudioPrefs = {
  theme: 'system',
  lastWorkspace: null,
  lastProfile: null,
  sidebarCollapsed: false,
  inspectorOpen: true,
  notificationsEnabled: true,
  proxyMode: 'auto',
  defaultProxy: '',
  saveProfileSidecar: true,
  embedProfileInImage: true,
  ignoredAppUpdateVersion: null,
  windowWidth: null,
  windowHeight: null,
  windowX: null,
  windowY: null,
  windowMaximized: false,
};

export function applyThemeToDom(mode: ThemeMode): void {
  if (mode === 'system') {
    document.documentElement.removeAttribute('data-theme');
  } else {
    document.documentElement.setAttribute('data-theme', mode);
  }
}

export interface PendingUnsavedAction {
  title: string;
  description: string;
  bodyText?: string;
  discardLabel: string;
  hideSave?: boolean;
  onSaveThenProceed: () => Promise<void>;
  onDiscardProceed: () => Promise<void>;
}

export interface UiChromeContextValue {
  activeView: NavView;
  setActiveView: (v: NavView) => void;
  deployTab: string;
  setDeployTab: (t: string) => void;
  tweaksTab: string;
  setTweaksTab: (t: string) => void;
  softwareTab: string;
  setSoftwareTab: (t: string) => void;

  inspectorOpen: boolean;
  setInspectorOpen: (v: boolean) => void;
  inspectorContent: React.ReactNode;
  setInspectorContent: (node: React.ReactNode) => void;
  sidebarCollapsed: boolean;
  setSidebarCollapsed: (v: boolean) => void;
  toggleSidebar: () => void;
  tempLogDrawerOpen: boolean;
  setTempLogDrawerOpen: (v: boolean) => void;

  prefs: StudioPrefs;
  updatePrefs: (patch: Partial<StudioPrefs>) => Promise<void>;
  setTheme: (mode: ThemeMode) => Promise<void>;

  saveAsOpen: boolean;
  setSaveAsOpen: (open: boolean) => void;
  renameProfileOpen: boolean;
  setRenameProfileOpen: (open: boolean) => void;
  deleteProfileOpen: boolean;
  setDeleteProfileOpen: (open: boolean) => void;
  unsavedAction: PendingUnsavedAction | null;
  setUnsavedAction: (a: PendingUnsavedAction | null) => void;
  snapshotCandidate: SnapshotCandidate | null;
  setSnapshotCandidate: (c: SnapshotCandidate | null) => void;
  importInspection: ImportInspection | null;
  importIntent: ImportIntent;
  setImportInspection: (i: ImportInspection | null) => void;

  proxyOverride: string;
  setProxyOverride: (p: string) => void;
  effectiveProxyArg: string | undefined;

  toasts: ToastItem[];
  notify: (
    message: string,
    tone?: ToastItem['tone'],
    opts?: { durationMs?: number; action?: { label: string; onClick: () => void } }
  ) => void;
  dismissToast: (id: string) => void;

  appUpdate: AppUpdateInfo | null;
  appUpdateStatus: 'idle' | 'checking' | 'available' | 'up_to_date' | 'error';
  appUpdateError: string | null;
  appUpdateDialogOpen: boolean;
  setAppUpdateDialogOpen: (open: boolean) => void;
  checkAppUpdate: (opts?: { silent?: boolean }) => Promise<void>;
  ignoreAppUpdate: (version: string | null) => Promise<void>;
}

export interface WorkspaceContextValue {
  isTauri: boolean;
  appVersion: string;
  loading: boolean;
  workspaceValid: boolean;
  catalog: CatalogBundle | null;
  sourceImagePath: string;
  setSourceImagePath: (p: string) => void;
  sourceScanResult: ImageAppxScanResult | null;
  setSourceScanResult: (r: ImageAppxScanResult | null) => void;
  scanningSource: boolean;
  scanSourceImage: (opts?: {
    path?: string;
    imageIndex?: number;
    silent?: boolean;
  }) => Promise<ImageAppxScanResult | null>;
  toolboxEnabledMap: Record<string, boolean>;
  toolboxSelectionDirty: boolean;
  savingToolboxSelection: boolean;
  setToolboxItemEnabled: (id: string, enabled: boolean) => void;
  saveToolboxSelection: (opts?: { silent?: boolean }) => Promise<boolean>;
  switchWorkspace: (dir: string) => Promise<void>;
  reloadCatalog: () => Promise<void>;
  openImportForPath: (path: string, intent?: ImportIntent) => Promise<void>;
  openSnapshotFile: (path: string) => Promise<void>;
  openEmbeddedSnapshot: () => Promise<void>;
  outputDir: string;
  setOutputDir: (d: string) => void;
  helpFor: (id: string) => CatalogBundle['optionsHelp']['items'][number] | undefined;
}

export interface ProfileContextValue {
  profiles: ProfileListItem[];
  profileName: string;
  profileMeta: ProfileListItem | null;
  isBuiltinProfile: boolean;
  baseProfile: string | null;
  profileData: ProfileData | null;
  profileYaml: string;
  dirty: boolean;
  saveProfile: (targetName?: string) => Promise<string | null>;
  mutateProfile: (updater: (draft: ProfileData) => void) => void;
  replaceProfileData: (next: ProfileData, markAsDirty?: boolean) => void;
  requestSwitchProfile: (nextName: string) => void;
  renameCurrentProfile: (newName: string) => Promise<boolean>;
  deleteCurrentProfile: () => Promise<boolean>;
}

export interface TaskBuildContextValue {
  tasks: TaskRecord[];
  activeTaskId: string | null;
  activeBuildTaskId: string | null;
  buildProgress: BuildProgressSnapshot | null;
  setBuildProgress: (s: BuildProgressSnapshot | null) => void;
  startElevatedBuild: (opts: {
    profile: string;
    isoPath: string;
    outputDir: string;
    noProfileSidecar?: boolean;
    noEmbedProfile?: boolean;
  }) => Promise<boolean>;
  selectedTaskId: string | null;
  setSelectedTaskId: (id: string | null) => void;
  runWorkflowTask: (
    action:
      | 'check_updates'
      | 'rebuild_toolbox'
      | 'update_tools'
      | 'update_all'
      | 'update_packs'
      | 'update_toolbox',
    proxy?: string,
    only?: string[],
    scope?: 'Packs' | 'Toolbox' | 'All',
    enabledPacks?: string[]
  ) => Promise<void>;
  cancelTask: (taskId: string) => Promise<void>;
  cancelCheckUpdates: () => Promise<void>;
  clearTaskLogs: (taskId: string) => void;
  uacHandoff: UacHandoffState | null;
  setUacHandoff: (s: UacHandoffState | null) => void;
}

export interface UpdateCenterContextValue {
  updateStatusMap: Record<string, SoftwareUpdateItem>;
  checkingUpdates: 'none' | 'packs' | 'toolbox' | 'all';
  checkUpdates: (scope: 'packs' | 'toolbox' | 'all', only?: string[]) => Promise<void>;
  updateCenter: UpdateCenterSession;
  setUpdateCenterOpen: (open: boolean) => void;
  runUpdateInCenter: (kind: 'pack' | 'toolbox', ids: string[]) => Promise<void>;
  runUpdatesInCenter: (batches: Array<{ kind: 'pack' | 'toolbox'; ids: string[] }>) => Promise<void>;
  markItemReplaced: (kind: 'pack' | 'toolbox', id: string, fileName?: string) => void;
  replaceTarget: ReplaceTarget | null;
  setReplaceTarget: (t: ReplaceTarget | null) => void;
}

export interface StudioContextValue
  extends UiChromeContextValue,
    WorkspaceContextValue,
    ProfileContextValue,
    TaskBuildContextValue,
    UpdateCenterContextValue {}
