import * as React from 'react';
import { getVersion } from '@tauri-apps/api/app';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { isTauriRuntime, studioApi } from '../api/bridge';
import { mergeProfileWithDefaults } from '../lib/validation';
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

const INITIAL_UPDATE_CENTER: UpdateCenterSession = {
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

export interface PendingUnsavedAction {
  title: string;
  description: string;
  bodyText?: string;
  discardLabel: string;
  hideSave?: boolean;
  onSaveThenProceed: () => Promise<void>;
  onDiscardProceed: () => Promise<void>;
}

export interface StudioContextValue {
  isTauri: boolean;
  appVersion: string;
  loading: boolean;
  workspaceValid: boolean;
  catalog: CatalogBundle | null;
  profiles: ProfileListItem[];
  profileName: string;
  profileMeta: ProfileListItem | null;
  isBuiltinProfile: boolean;
  baseProfile: string | null;
  profileData: ProfileData | null;
  profileYaml: string;
  dirty: boolean;

  activeView: NavView;
  setActiveView: (v: NavView) => void;
  deployTab: string;
  setDeployTab: (t: string) => void;
  tweaksTab: string;
  setTweaksTab: (t: string) => void;
  softwareTab: string;
  setSoftwareTab: (t: string) => void;

  sourceImagePath: string;
  setSourceImagePath: (p: string) => void;
  sourceScanResult: ImageAppxScanResult | null;
  setSourceScanResult: (r: ImageAppxScanResult | null) => void;
  scanningSource: boolean;
  scanSourceImage: (opts?: { path?: string; imageIndex?: number; silent?: boolean }) => Promise<ImageAppxScanResult | null>;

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
    action: 'check_updates' | 'rebuild_toolbox' | 'update_tools' | 'update_all' | 'update_packs' | 'update_toolbox',
    proxy?: string,
    only?: string[],
    scope?: 'Packs' | 'Toolbox' | 'All',
    enabledPacks?: string[]
  ) => Promise<void>;
  cancelTask: (taskId: string) => Promise<void>;
  cancelCheckUpdates: () => Promise<void>;
  clearTaskLogs: (taskId: string) => void;

  toolboxEnabledMap: Record<string, boolean>;
  toolboxSelectionDirty: boolean;
  savingToolboxSelection: boolean;
  setToolboxItemEnabled: (id: string, enabled: boolean) => void;
  saveToolboxSelection: (opts?: { silent?: boolean }) => Promise<boolean>;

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

  saveProfile: (targetName?: string) => Promise<string | null>;
  mutateProfile: (updater: (draft: ProfileData) => void) => void;
  replaceProfileData: (next: ProfileData, markAsDirty?: boolean) => void;
  requestSwitchProfile: (nextName: string) => void;
  renameCurrentProfile: (newName: string) => Promise<boolean>;
  deleteCurrentProfile: () => Promise<boolean>;
  switchWorkspace: (dir: string) => Promise<void>;
  reloadCatalog: () => Promise<void>;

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
  openImportForPath: (path: string, intent?: ImportIntent) => Promise<void>;
  openSnapshotFile: (path: string) => Promise<void>;
  openEmbeddedSnapshot: () => Promise<void>;

  outputDir: string;
  setOutputDir: (d: string) => void;
  proxyOverride: string;
  setProxyOverride: (p: string) => void;
  effectiveProxyArg: string | undefined;
  uacHandoff: UacHandoffState | null;
  setUacHandoff: (s: UacHandoffState | null) => void;

  toasts: ToastItem[];
  notify: (
    message: string,
    tone?: ToastItem['tone'],
    opts?: { durationMs?: number; action?: { label: string; onClick: () => void } }
  ) => void;
  dismissToast: (id: string) => void;
  helpFor: (id: string) => CatalogBundle['optionsHelp']['items'][number] | undefined;

  appUpdate: AppUpdateInfo | null;
  appUpdateStatus: 'idle' | 'checking' | 'available' | 'up_to_date' | 'error';
  appUpdateError: string | null;
  appUpdateDialogOpen: boolean;
  setAppUpdateDialogOpen: (open: boolean) => void;
  checkAppUpdate: (opts?: { silent?: boolean }) => Promise<void>;
  ignoreAppUpdate: (version: string | null) => Promise<void>;
}

const StudioContext = React.createContext<StudioContextValue | null>(null);

export function useStudio(): StudioContextValue {
  const ctx = React.useContext(StudioContext);
  if (!ctx) throw new Error('useStudio must be used inside StudioProvider');
  return ctx;
}

function applyThemeToDom(mode: ThemeMode): void {
  if (mode === 'system') {
    document.documentElement.removeAttribute('data-theme');
  } else {
    document.documentElement.setAttribute('data-theme', mode);
  }
}

export function StudioProvider({ children }: { children: React.ReactNode }) {
  const isTauri = React.useMemo(() => isTauriRuntime(), []);
  const [appVersion, setAppVersion] = React.useState('');
  const [loading, setLoading] = React.useState(true);
  const [workspaceValid, setWorkspaceValid] = React.useState(false);
  const [catalog, setCatalog] = React.useState<CatalogBundle | null>(null);
  const [profiles, setProfiles] = React.useState<ProfileListItem[]>([]);
  const [profileName, setProfileName] = React.useState('pro-standard');
  const [profileData, setProfileData] = React.useState<ProfileData | null>(null);
  const [profileYaml, setProfileYaml] = React.useState('');
  const [dirty, setDirty] = React.useState(false);

  const [activeView, setActiveView] = React.useState<NavView>('source');
  const [deployTab, setDeployTab] = React.useState('meta');
  const [tweaksTab, setTweaksTab] = React.useState('modern');
  const [softwareTab, setSoftwareTab] = React.useState('packs');

  const [sourceImagePath, setSourceImagePath] = React.useState('');
  const [sourceScanResult, setSourceScanResult] = React.useState<ImageAppxScanResult | null>(null);
  const [scanningSource, setScanningSource] = React.useState(false);

  const [inspectorOpen, setInspectorOpen] = React.useState(true);
  const [inspectorContent, setInspectorContent] = React.useState<React.ReactNode>(null);
  const [sidebarCollapsed, setSidebarCollapsed] = React.useState(false);
  const [isNarrowViewport, setIsNarrowViewport] = React.useState(() =>
    typeof window !== 'undefined' ? window.innerWidth < 1120 : false
  );
  const [narrowSidebarExpanded, setNarrowSidebarExpanded] = React.useState(false);
  const [tempLogDrawerOpen, setTempLogDrawerOpen] = React.useState(false);

  const [prefs, setPrefs] = React.useState<StudioPrefs>(DEFAULT_PREFS);
  const [tasks, setTasks] = React.useState<TaskRecord[]>([]);
  const [selectedTaskId, setSelectedTaskId] = React.useState<string | null>(null);

  const [saveAsOpen, setSaveAsOpen] = React.useState(false);
  const [renameProfileOpen, setRenameProfileOpen] = React.useState(false);
  const [deleteProfileOpen, setDeleteProfileOpen] = React.useState(false);
  const [unsavedAction, setUnsavedAction] = React.useState<PendingUnsavedAction | null>(null);
  const [snapshotCandidate, setSnapshotCandidate] = React.useState<SnapshotCandidate | null>(null);
  const [importInspection, setImportInspectionState] = React.useState<ImportInspection | null>(null);
  const [importIntent, setImportIntent] = React.useState<ImportIntent>('auto');
  const setImportInspection = React.useCallback((i: ImportInspection | null) => {
    setImportInspectionState(i);
    if (i === null) setImportIntent('auto');
  }, []);
  const [updateStatusMap, setUpdateStatusMap] = React.useState<Record<string, SoftwareUpdateItem>>({});
  const [checkingUpdates, setCheckingUpdates] = React.useState<'none' | 'packs' | 'toolbox' | 'all'>('none');
  const [updateCenter, setUpdateCenter] = React.useState<UpdateCenterSession>(INITIAL_UPDATE_CENTER);
  const [replaceTarget, setReplaceTarget] = React.useState<ReplaceTarget | null>(null);
  const [toolboxEnabledMap, setToolboxEnabledMap] = React.useState<Record<string, boolean>>({});
  const [toolboxSelectionDirty, setToolboxSelectionDirty] = React.useState(false);
  const [savingToolboxSelection, setSavingToolboxSelection] = React.useState(false);
  const catalogRef = React.useRef<CatalogBundle | null>(catalog);
  catalogRef.current = catalog;
  const toolboxEnabledMapRef = React.useRef<Record<string, boolean>>(toolboxEnabledMap);
  toolboxEnabledMapRef.current = toolboxEnabledMap;
  const toolboxSelectionDirtyRef = React.useRef(toolboxSelectionDirty);
  toolboxSelectionDirtyRef.current = toolboxSelectionDirty;
  const checkItemsAccRef = React.useRef<Record<string, SoftwareUpdateItem[]>>({});
  const checkScopeRef = React.useRef<Record<string, 'packs' | 'toolbox' | 'all'>>({});
  const activeCheckTaskIdRef = React.useRef<string | null>(null);
  const updateOkAccRef = React.useRef<
    Record<string, Array<{ kind: 'pack' | 'toolbox'; id: string; detail: string }>>
  >({});
  const updateFailAccRef = React.useRef<
    Record<string, Array<{ kind: 'pack' | 'toolbox'; id: string; error: string }>>
  >({});
  const pendingUpdateQueueRef = React.useRef<Array<{ kind: 'pack' | 'toolbox'; ids: string[] }>>([]);
  const updateCenterSessionFailsRef = React.useRef<
    Array<{ kind: 'pack' | 'toolbox'; id: string; error: string }>
  >([]);
  const updateCenterOpenRef = React.useRef(false);
  updateCenterOpenRef.current = updateCenter.open;
  const updateCenterTaskIdRef = React.useRef<string | null>(null);
  updateCenterTaskIdRef.current = updateCenter.updatingTaskId;
  const startNextUpdateBatchRef = React.useRef<
    (batch: { kind: 'pack' | 'toolbox'; ids: string[] }, isFirst: boolean, allKeys?: string[]) => Promise<void>
  >(async () => {});

  const [outputDir, setOutputDir] = React.useState('output');
  const [proxyOverride, setProxyOverride] = React.useState('');
  const [uacHandoff, setUacHandoff] = React.useState<UacHandoffState | null>(null);
  const [buildProgress, setBuildProgress] = React.useState<BuildProgressSnapshot | null>(null);

  const [toasts, setToasts] = React.useState<ToastItem[]>([]);
  const [appUpdate, setAppUpdate] = React.useState<AppUpdateInfo | null>(null);
  const [appUpdateStatus, setAppUpdateStatus] = React.useState<
    'idle' | 'checking' | 'available' | 'up_to_date' | 'error'
  >('idle');
  const [appUpdateError, setAppUpdateError] = React.useState<string | null>(null);
  const [appUpdateDialogOpen, setAppUpdateDialogOpen] = React.useState(false);
  const checkingAppUpdateRef = React.useRef(false);
  const appUpdateBootTriggeredRef = React.useRef(false);
  const prefsRef = React.useRef(prefs);
  prefsRef.current = prefs;
  const dirtyRef = React.useRef(dirty);
  dirtyRef.current = dirty;
  const profileNameRef = React.useRef(profileName);
  profileNameRef.current = profileName;
  const profileDataRef = React.useRef(profileData);
  profileDataRef.current = profileData;
  const profilesRef = React.useRef(profiles);
  profilesRef.current = profiles;
  const saveProfileRef = React.useRef<(targetName?: string) => Promise<string | null>>(async () => null);
  const tasksRef = React.useRef(tasks);
  tasksRef.current = tasks;

  const dismissToast = React.useCallback((id: string) => {
    setToasts((prev) => prev.filter((t) => t.id !== id));
  }, []);

  const notify = React.useCallback(
    (
      message: string,
      tone: ToastItem['tone'] = 'neutral',
      opts?: { durationMs?: number; action?: { label: string; onClick: () => void } }
    ) => {
      const id = `t-${Date.now()}-${Math.random().toString(36).slice(2, 6)}`;
      setToasts((prev) => [
        ...prev.slice(-3),
        { id, message, tone, durationMs: opts?.durationMs, action: opts?.action },
      ]);
    },
    []
  );

  const updatePrefs = React.useCallback(
    async (patch: Partial<StudioPrefs>) => {
      const next = { ...prefsRef.current, ...patch };
      setPrefs(next);
      prefsRef.current = next;
      if (isTauri) {
        try {
          await studioApi.saveStudioPrefs(next);
        } catch {
          // Non-fatal
        }
      }
    },
    [isTauri]
  );

  const setTheme = React.useCallback(
    async (mode: ThemeMode) => {
      applyThemeToDom(mode);
      if (isTauri) {
        try {
          await studioApi.setWindowTheme(mode);
        } catch {
          // Non-fatal
        }
      }
      await updatePrefs({ theme: mode });
    },
    [isTauri, updatePrefs]
  );

  const syncToolboxMapFromCatalog = React.useCallback((cat: CatalogBundle, preserveDirty: boolean) => {
    const nextMap: Record<string, boolean> = {};
    for (const t of cat.toolbox.tools) {
      nextMap[t.id] = Boolean(t.enabled);
    }
    if (preserveDirty && toolboxSelectionDirtyRef.current) {
      const prev = toolboxEnabledMapRef.current;
      for (const t of cat.toolbox.tools) {
        if (t.id in prev) {
          nextMap[t.id] = Boolean(prev[t.id]);
        }
      }
    } else {
      toolboxSelectionDirtyRef.current = false;
      setToolboxSelectionDirty(false);
    }
    toolboxEnabledMapRef.current = nextMap;
    setToolboxEnabledMap(nextMap);
  }, []);

  const setToolboxItemEnabled = React.useCallback((id: string, enabled: boolean) => {
    const next = { ...toolboxEnabledMapRef.current, [id]: enabled };
    toolboxEnabledMapRef.current = next;
    toolboxSelectionDirtyRef.current = true;
    setToolboxEnabledMap(next);
    setToolboxSelectionDirty(true);
  }, []);

  const reloadCatalog = React.useCallback(async () => {
    if (!isTauri) return;
    const cat = await studioApi.getCatalogBundle();
    catalogRef.current = cat;
    setCatalog(cat);
    syncToolboxMapFromCatalog(cat, true);
  }, [isTauri, syncToolboxMapFromCatalog]);

  const saveToolboxSelection = React.useCallback(
    async (opts?: { silent?: boolean }): Promise<boolean> => {
      const cat = catalogRef.current;
      if (!cat) return false;
      setSavingToolboxSelection(true);
      try {
        const curMap = toolboxEnabledMapRef.current;
        const enabledIds = cat.toolbox.tools
          .filter((t) => Boolean(curMap[t.id]))
          .map((t) => t.id);
        await studioApi.saveToolboxSelection(enabledIds);
        toolboxSelectionDirtyRef.current = false;
        setToolboxSelectionDirty(false);
        await reloadCatalog();
        if (!opts?.silent) {
          notify(`已保存工具箱勾选（启用 ${enabledIds.length} 项）`, 'success');
        }
        return true;
      } catch (err) {
        notify(`保存工具箱勾选失败：${String(err)}`, 'danger');
        return false;
      } finally {
        setSavingToolboxSelection(false);
      }
    },
    [notify, reloadCatalog]
  );

  const loadProfileByName = React.useCallback(
    async (name: string, persistPref = true) => {
      const res = await studioApi.readProfile(name);
      const cat = catalogRef.current;
      const safeData = mergeProfileWithDefaults(res.data, cat?.defaultProfile, {
        eeaCountries: cat?.eeaCountries,
        eeaLinkedTweakIds: cat?.eeaLinkedTweakIds,
      });
      profileNameRef.current = res.name;
      profileDataRef.current = safeData;
      dirtyRef.current = false;
      setProfileName(res.name);
      setProfileData(safeData);
      setProfileYaml(res.yaml);
      setDirty(false);
      if (persistPref && prefsRef.current.lastProfile !== res.name) {
        await updatePrefs({ lastProfile: res.name });
      }
    },
    [updatePrefs]
  );

  const refreshProfilesList = React.useCallback(async () => {
    const list = await studioApi.listProfiles();
    profilesRef.current = list.profiles;
    setProfiles(list.profiles);
    return list.profiles;
  }, []);

  const bootstrap = React.useCallback(async () => {
    if (!isTauri) {
      setLoading(false);
      return;
    }
    try {
      getVersion()
        .then((v) => setAppVersion(v))
        .catch(() => {});
      const savedPrefs = await studioApi.loadStudioPrefs();
      const merged = { ...DEFAULT_PREFS, ...savedPrefs };
      setPrefs(merged);
      prefsRef.current = merged;
      setSidebarCollapsed(Boolean(merged.sidebarCollapsed));
      setInspectorOpen(merged.inspectorOpen !== false);
      setProxyOverride(merged.defaultProxy || '');
      applyThemeToDom(merged.theme);
      await studioApi.setWindowTheme(merged.theme).catch(() => {});

      const ws = await studioApi.detectWorkspace();
      setWorkspaceValid(ws.valid);
      if (!ws.valid) {
        setLoading(false);
        return;
      }
      const cat = await studioApi.getCatalogBundle();
      catalogRef.current = cat;
      setCatalog(cat);
      syncToolboxMapFromCatalog(cat, false);
      studioApi
        .readBuildProgress()
        .then((snap) => {
          if (snap) setBuildProgress(snap);
        })
        .catch(() => {});
      const list = await refreshProfilesList();
      const preferred = merged.lastProfile
        ? list.find((x) => x.name === merged.lastProfile)?.name
        : undefined;
      const initial =
        preferred || list.find((x) => x.name === 'pro-standard')?.name || list[0]?.name;
      if (initial) {
        await loadProfileByName(initial, false);
      }
    } catch (err) {
      notify(`初始化失败：${String(err)}`, 'danger');
    } finally {
      setLoading(false);
    }
  }, [isTauri, loadProfileByName, notify, refreshProfilesList, syncToolboxMapFromCatalog]);

  React.useEffect(() => {
    bootstrap();
  }, [bootstrap]);

  // Listen for streaming task events
  React.useEffect(() => {
    if (!isTauri) return;
    let disposed = false;
    let unLog: (() => void) | undefined;
    let unDone: (() => void) | undefined;
    let unProg: (() => void) | undefined;

    studioApi
      .onBuildProgress((snap) => {
        if (!disposed) setBuildProgress(snap);
      })
      .then((fn) => {
        if (disposed) fn();
        else unProg = fn;
      })
      .catch(() => {});

    studioApi
      .onTaskLog((ev) => {
        if (disposed) return;
        const lineText = ev.line;

        // Parse live streaming markers for check_updates and update_packs/update_toolbox
        if (lineText.startsWith('[CHECK_ITEM] ')) {
          try {
            const parsed = JSON.parse(lineText.slice(13)) as SoftwareUpdateItem;
            const key = `${parsed.kind}:${parsed.id}`;
            if (!checkItemsAccRef.current[ev.taskId]) checkItemsAccRef.current[ev.taskId] = [];
            checkItemsAccRef.current[ev.taskId].push(parsed);
            setUpdateStatusMap((prev) => ({ ...prev, [key]: parsed }));
          } catch {
            // Ignore malformed line
          }
        } else if (lineText.startsWith('[UPDATE_START] ')) {
          const m = lineText.match(/^\[UPDATE_START\]\s+(pack|toolbox):([^|]+)\|/);
          if (m) {
            const key = `${m[1]}:${m[2].trim()}`;
            setUpdateCenter((prev) =>
              prev.updatingTaskId === ev.taskId ? { ...prev, currentKey: key } : prev
            );
          }
        } else if (lineText.startsWith('[UPDATE_OK] ')) {
          const m = lineText.match(/^\[UPDATE_OK\]\s+(pack|toolbox):([^|]+)\|(.*)$/);
          if (m) {
            const kind = m[1] as 'pack' | 'toolbox';
            const id = m[2].trim();
            const detail = m[3].trim();
            const key = `${kind}:${id}`;
            if (!updateOkAccRef.current[ev.taskId]) updateOkAccRef.current[ev.taskId] = [];
            updateOkAccRef.current[ev.taskId].push({ kind, id, detail });
            setUpdateCenter((prev) => {
              if (prev.updatingTaskId !== ev.taskId) return prev;
              const nextUpdated = prev.updatedKeys.includes(key)
                ? prev.updatedKeys
                : [...prev.updatedKeys, key];
              const nextFailed = { ...prev.failedMap };
              delete nextFailed[key];
              const nextItems = prev.items.map((it) =>
                `${it.kind}:${it.id}` === key
                  ? {
                      ...it,
                      hasUpdate: false,
                      category: 'up_to_date' as const,
                      status: 'up_to_date' as const,
                      localVersion: it.remoteVersion || detail || it.localVersion,
                      localFile: kind === 'pack' ? detail : it.localFile,
                      error: '',
                    }
                  : it
              );
              return { ...prev, updatedKeys: nextUpdated, failedMap: nextFailed, items: nextItems };
            });
          }
        } else if (lineText.startsWith('[UPDATE_FAIL] ')) {
          const m = lineText.match(/^\[UPDATE_FAIL\]\s+(pack|toolbox):([^|]+)\|(.*)$/);
          if (m) {
            const kind = m[1] as 'pack' | 'toolbox';
            const id = m[2].trim();
            const err = m[3].trim();
            const key = `${kind}:${id}`;
            if (!updateFailAccRef.current[ev.taskId]) updateFailAccRef.current[ev.taskId] = [];
            updateFailAccRef.current[ev.taskId].push({ kind, id, error: err });
            setUpdateCenter((prev) => {
              if (prev.updatingTaskId !== ev.taskId) return prev;
              const nextItems = prev.items.map((it) =>
                `${it.kind}:${it.id}` === key
                  ? {
                      ...it,
                      category: 'cannot_update' as const,
                      status: 'update_failed' as const,
                      reason: `自动更新失败: ${err}`,
                      error: err,
                    }
                  : it
              );
              return {
                ...prev,
                failedMap: { ...prev.failedMap, [key]: err },
                items: nextItems,
              };
            });
          }
        }

        const isMachineCheckLine =
          lineText.startsWith('[CHECK_ITEM] ') || lineText.startsWith('[CHECK_SUMMARY] ');
        if (!isMachineCheckLine) {
          setTasks((prev) =>
            prev.map((t) =>
              t.id === ev.taskId
                ? {
                    ...t,
                    lastLine: ev.line,
                    lines: [...t.lines.slice(-2500), { stream: ev.stream, line: ev.line, ts: Date.now() }],
                  }
                : t
            )
          );
        }
      })
      .then((fn) => {
        if (disposed) fn();
        else unLog = fn;
      })
      .catch(() => {});

    studioApi
      .onTaskDone(async (ev) => {
        if (disposed) return;
        const snapshotTask = tasksRef.current.find((t) => t.id === ev.taskId);
        let finishedLabel = snapshotTask?.label || '后台任务';
        const isCheckTask = snapshotTask?.kind === 'check_updates' || ev.taskId.startsWith('check_updates-');
        const isCancelled = snapshotTask?.status === 'cancelled' || Boolean(ev.cancelled);

        if (isCheckTask) {
          const collected = checkItemsAccRef.current[ev.taskId] || [];
          const scope = checkScopeRef.current[ev.taskId] || 'packs';
          delete checkItemsAccRef.current[ev.taskId];
          delete checkScopeRef.current[ev.taskId];
          if (activeCheckTaskIdRef.current === ev.taskId) {
            activeCheckTaskIdRef.current = null;
          }
          setCheckingUpdates('none');
          setTasks((prev) =>
            prev.map((t) =>
              t.id === ev.taskId
                ? {
                    ...t,
                    status: isCancelled ? 'cancelled' : ev.ok ? 'completed' : 'failed',
                    endedAt: Date.now(),
                    exitCode: ev.code,
                    lastLine: isCancelled
                      ? '已中止检查更新'
                      : ev.ok
                      ? `检查完成：共 ${collected.length} 项`
                      : `检查结束（退出码 ${ev.code}）`,
                    lines: [
                      ...t.lines,
                      {
                        stream: isCancelled ? 'system' : ev.ok ? 'system' : 'stderr',
                        line: isCancelled
                          ? '■ 已中止检查更新'
                          : ev.ok
                          ? `✓ 检查更新完成（共归类 ${collected.length} 项）`
                          : `✗ 检查更新失败（退出码 ${ev.code}）`,
                        ts: Date.now(),
                      },
                    ],
                  }
                : t
            )
          );
          if (isCancelled) {
            notify('已中止检查更新', 'warning');
          } else if (collected.length > 0) {
            setUpdateCenter((prev) => ({
              ...prev,
              open: true,
              scope,
              checkedAt: new Date().toLocaleTimeString('zh-CN', { hour12: false }),
              items: collected,
              updatingTaskId: null,
              currentKey: null,
              targetKeys: [],
              updatedKeys: [],
              failedMap: {},
            }));
            const avail = collected.filter((x) => x.category === 'update_available').length;
            const cannot = collected.filter((x) => x.category === 'cannot_update').length;
            notify(
              avail > 0
                ? `检查完成：${avail} 项可更新${cannot > 0 ? `，${cannot} 项无法自动更新` : ''}`
                : `检查完成：当前无可用更新${cannot > 0 ? `（${cannot} 项无法自动更新）` : ''}`,
              avail > 0 ? 'warning' : 'success'
            );
          } else if (!ev.ok) {
            notify(`检查更新失败（退出码 ${ev.code}），请查看任务日志`, 'danger');
          }
          return;
        }

        // Read synchronously accumulated markers first to avoid React state batching race on trailing lines
        const parsedOkKeys: Array<{ kind: 'pack' | 'toolbox'; id: string; detail: string }> = [
          ...(updateOkAccRef.current[ev.taskId] || []),
        ];
        const parsedFailKeys: Array<{ kind: 'pack' | 'toolbox'; id: string; error: string }> = [
          ...(updateFailAccRef.current[ev.taskId] || []),
        ];
        delete updateOkAccRef.current[ev.taskId];
        delete updateFailAccRef.current[ev.taskId];

        const isCenterTask = updateCenterTaskIdRef.current === ev.taskId;
        if (isCancelled) {
          if (isCenterTask) {
            pendingUpdateQueueRef.current = [];
            updateCenterSessionFailsRef.current = [];
            setUpdateCenter((prev) =>
              prev.updatingTaskId === ev.taskId
                ? { ...prev, updatingTaskId: null, currentKey: null }
                : prev
            );
          }
          setTasks((prev) =>
            prev.map((t) => {
              if (t.id !== ev.taskId) return t;
              finishedLabel = t.label;
              return {
                ...t,
                status: 'cancelled',
                endedAt: Date.now(),
                exitCode: ev.code,
                lastLine: '任务已中止',
                lines: [
                  ...t.lines,
                  {
                    stream: 'system',
                    line: '■ 任务已中止',
                    ts: Date.now(),
                  },
                ],
              };
            })
          );
          await reloadCatalog().catch(() => {});
          notify(`${finishedLabel} 已中止`, 'warning');
          return;
        }

        const seenOk = new Set(parsedOkKeys.map((x) => `${x.kind}:${x.id}`));
        const seenFail = new Set(parsedFailKeys.map((x) => `${x.kind}:${x.id}`));
        for (const ln of snapshotTask?.lines || []) {
          const okMatch = ln.line.match(/^\[UPDATE_OK\]\s+(pack|toolbox):([^|]+)\|(.*)$/);
          if (okMatch) {
            const key = `${okMatch[1]}:${okMatch[2].trim()}`;
            if (!seenOk.has(key)) {
              seenOk.add(key);
              parsedOkKeys.push({
                kind: okMatch[1] as 'pack' | 'toolbox',
                id: okMatch[2].trim(),
                detail: okMatch[3].trim(),
              });
            }
            continue;
          }
          const failMatch = ln.line.match(/^\[UPDATE_FAIL\]\s+(pack|toolbox):([^|]+)\|(.*)$/);
          if (failMatch) {
            const key = `${failMatch[1]}:${failMatch[2].trim()}`;
            if (!seenFail.has(key)) {
              seenFail.add(key);
              parsedFailKeys.push({
                kind: failMatch[1] as 'pack' | 'toolbox',
                id: failMatch[2].trim(),
                error: failMatch[3].trim(),
              });
            }
          }
        }

        if (isCenterTask && parsedFailKeys.length > 0) {
          for (const fk of parsedFailKeys) {
            const key = `${fk.kind}:${fk.id}`;
            if (!updateCenterSessionFailsRef.current.some((x) => `${x.kind}:${x.id}` === key)) {
              updateCenterSessionFailsRef.current.push(fk);
            }
          }
        }
        const nextQueuedBatch =
          isCenterTask && pendingUpdateQueueRef.current.length > 0
            ? pendingUpdateQueueRef.current.shift() || null
            : null;

        if (!nextQueuedBatch) {
          setUpdateCenter((prev) =>
            prev.updatingTaskId === ev.taskId
              ? { ...prev, updatingTaskId: null, currentKey: null }
              : prev
          );
        }

        if (parsedOkKeys.length > 0 || parsedFailKeys.length > 0) {
          setUpdateStatusMap((prev) => {
            const next = { ...prev };
            for (const item of parsedOkKeys) {
              const key = `${item.kind}:${item.id}`;
              const cur = next[key];
              next[key] = {
                id: item.id,
                name: cur?.name,
                kind: item.kind,
                category: 'up_to_date',
                updatable: true,
                hasUpdate: false,
                status: 'up_to_date',
                localVersion: cur?.remoteVersion || cur?.localVersion || '',
                remoteVersion: cur?.remoteVersion || '',
                localFile: item.kind === 'pack' ? item.detail : cur?.localFile,
                reason: '',
                error: '',
                manualDownloadUrl: cur?.manualDownloadUrl,
              };
            }
            for (const item of parsedFailKeys) {
              const key = `${item.kind}:${item.id}`;
              const cur = next[key];
              next[key] = {
                id: item.id,
                name: cur?.name,
                kind: item.kind,
                category: 'cannot_update',
                updatable: true,
                hasUpdate: cur?.hasUpdate ?? false,
                status: 'update_failed',
                localVersion: cur?.localVersion || '',
                remoteVersion: cur?.remoteVersion || '',
                localFile: cur?.localFile,
                reason: `自动更新失败: ${item.error}`,
                error: item.error,
                manualDownloadUrl: cur?.manualDownloadUrl,
              };
            }
            return next;
          });
        }

        setTasks((prev) =>
          prev.map((t) => {
            if (t.id !== ev.taskId) return t;
            finishedLabel = t.label;
            const nextStatus =
              t.status === 'cancelled' ? 'cancelled' : ev.ok ? 'completed' : 'failed';
            return {
              ...t,
              status: nextStatus,
              endedAt: Date.now(),
              exitCode: ev.code,
              lastLine: ev.ok ? '任务完成（退出码 0）' : `任务结束（退出码 ${ev.code}）`,
              lines: [
                ...t.lines,
                {
                  stream: ev.ok ? 'system' : 'stderr',
                  line: ev.ok ? '✓ 任务完成（退出码 0）' : `✗ 任务失败（退出码 ${ev.code}）`,
                  ts: Date.now(),
                },
              ],
            };
          })
        );
        await reloadCatalog().catch(() => {});

        if (nextQueuedBatch) {
          await startNextUpdateBatchRef.current(nextQueuedBatch, false);
          return;
        }

        const effectiveFailKeys = isCenterTask
          ? [...updateCenterSessionFailsRef.current]
          : parsedFailKeys;
        if (isCenterTask) {
          updateCenterSessionFailsRef.current = [];
        }

        if (effectiveFailKeys.length > 0) {
          if (effectiveFailKeys.length === 1 && !updateCenterOpenRef.current) {
            const f = effectiveFailKeys[0];
            notify(`${f.id} 自动更新失败，请手动选择更新包`, 'danger');
            setReplaceTarget({ kind: f.kind, id: f.id, errorHint: f.error });
          } else {
            notify(`${effectiveFailKeys.length} 项自动更新失败，可在更新中心或详情面板手动替换`, 'danger');
          }
        } else if (ev.ok) {
          notify(`${finishedLabel} 已完成`, 'success');
        } else {
          notify(`${finishedLabel} 失败（退出码 ${ev.code}）`, 'danger');
        }
        if (prefsRef.current.notificationsEnabled && !document.hasFocus()) {
          studioApi
            .sendDesktopNotification(
              `Windsys Studio · ${finishedLabel}`,
              effectiveFailKeys.length > 0
                ? `${effectiveFailKeys.length} 项自动更新失败，请切回手动选择更新包。`
                : ev.ok
                ? '后台任务已成功完成。'
                : `任务结束，退出码 ${ev.code}，请切回查看日志。`
            )
            .catch(() => {});
        }
      })
      .then((fn) => {
        if (disposed) fn();
        else unDone = fn;
      })
      .catch(() => {});

    return () => {
      disposed = true;
      unLog?.();
      unDone?.();
      unProg?.();
    };
  }, [isTauri, notify, reloadCatalog]);

  // Persist window geometry & unsaved/active-task close guard
  React.useEffect(() => {
    if (!isTauri) return;
    let disposed = false;
    let unlisten: (() => void) | undefined;
    const win = getCurrentWindow();

    const saveGeometry = async () => {
      try {
        const maximized = await win.isMaximized();
        if (!maximized) {
          const sz = await win.innerSize();
          const pos = await win.outerPosition();
          await studioApi.saveStudioPrefs({
            ...prefsRef.current,
            windowMaximized: false,
            windowWidth: sz.width,
            windowHeight: sz.height,
            windowX: pos.x,
            windowY: pos.y,
          });
        } else {
          await studioApi.saveStudioPrefs({
            ...prefsRef.current,
            windowMaximized: true,
          });
        }
      } catch {
        // Non-fatal
      }
    };

    win
      .onCloseRequested(async (ev) => {
        if (disposed) return;
        await saveGeometry();
        const runningLocalTasks = tasksRef.current.filter(
          (t) => t.status === 'running' && t.kind !== 'build_image' && t.kind !== 'scan_image'
        );
        const hasRunningLocal = runningLocalTasks.length > 0;
        const cancelRunningLocal = async () => {
          pendingUpdateQueueRef.current = [];
          await Promise.all(
            runningLocalTasks.map((t) => studioApi.cancelWorkflowTask(t.id).catch(() => {}))
          );
        };

        if (dirtyRef.current || hasRunningLocal) {
          ev.preventDefault();
          const onBuiltin = isBuiltinProfileName(
            profileNameRef.current,
            catalogRef.current?.builtinProfiles
          );
          if (hasRunningLocal && !dirtyRef.current) {
            setUnsavedAction({
              title: '仍有软件更新 / 打包任务正在运行',
              description: `当前有 ${runningLocalTasks.length} 项本地任务（如「${runningLocalTasks[0].label}」）尚未完成，强行关闭将中止下载或封装。`,
              bodyText: '建议等待当前任务完成后再关闭窗口；如需立即退出，将先发送取消信号并强制关闭。',
              discardLabel: '中止任务并退出',
              hideSave: true,
              onSaveThenProceed: async () => {},
              onDiscardProceed: async () => {
                await cancelRunningLocal();
                await win.destroy();
              },
            });
            return;
          }
          const taskNote = hasRunningLocal
            ? ` 同时还有 ${runningLocalTasks.length} 项更新/打包任务正在运行，退出时将被中止。`
            : '';
          setUnsavedAction({
            title: hasRunningLocal ? '退出前存在未保存更改与运行中任务' : '退出前存在未保存的更改',
            description:
              (onBuiltin
                ? `你修改了内置只读模板「${profileNameRef.current}.yaml」。选择保存将自动创建自定义分支，内置模板保持不变。`
                : `当前分支「${profileNameRef.current}.yaml」有尚未保存的修改。是否先保存后再退出？`) +
              taskNote,
            discardLabel: hasRunningLocal ? '放弃更改并中止退出' : '放弃更改并退出',
            onSaveThenProceed: async () => {
              const saved = await saveProfileRef.current();
              if (saved) {
                if (hasRunningLocal) await cancelRunningLocal();
                await win.destroy();
              }
            },
            onDiscardProceed: async () => {
              if (hasRunningLocal) await cancelRunningLocal();
              await win.destroy();
            },
          });
        }
      })
      .then((fn) => {
        if (disposed) fn();
        else unlisten = fn;
      })
      .catch(() => {});

    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [isTauri]);

  const mutateProfile = React.useCallback((updater: (draft: ProfileData) => void) => {
    const prev = profileDataRef.current;
    if (!prev) return;
    const clone: ProfileData = JSON.parse(JSON.stringify(prev));
    updater(clone);
    profileDataRef.current = clone;
    dirtyRef.current = true;
    setProfileData(clone);
    setDirty(true);
  }, []);

  const replaceProfileData = React.useCallback((next: ProfileData, markAsDirty = true) => {
    profileDataRef.current = next;
    dirtyRef.current = markAsDirty;
    setProfileData(next);
    setDirty(markAsDirty);
  }, []);

  const saveProfile = React.useCallback(
    async (targetName?: string): Promise<string | null> => {
      const data = profileDataRef.current;
      if (!data) return null;
      const curName = profileNameRef.current;
      const explicitTarget =
        targetName !== undefined ? targetName.trim().replace(/\.yaml$/i, '') : '';
      try {
        if (explicitTarget) {
          if (isBuiltinProfileName(explicitTarget, catalogRef.current?.builtinProfiles)) {
            notify('不能覆盖内置只读预设，请使用新的分支名称', 'danger');
            return null;
          }
          const res = await studioApi.forkProfileBranch({
            baseName: curName,
            data,
            customName: explicitTarget,
          });
          profileNameRef.current = res.name;
          dirtyRef.current = false;
          setProfileName(res.name);
          setProfileYaml(res.yaml);
          setDirty(false);
          await refreshProfilesList();
          await updatePrefs({ lastProfile: res.name });
          notify(`已另存为分支 profiles/${res.name}.yaml`, 'success');
          return res.name;
        }

        if (isBuiltinProfileName(curName, catalogRef.current?.builtinProfiles)) {
          const res = await studioApi.forkProfileBranch({
            baseName: curName,
            data,
          });
          profileNameRef.current = res.name;
          dirtyRef.current = false;
          setProfileName(res.name);
          setProfileYaml(res.yaml);
          setDirty(false);
          await refreshProfilesList();
          await updatePrefs({ lastProfile: res.name });
          notify(
            `已自动保存至分支 profiles/${res.name}.yaml（内置模板 ${curName}.yaml 保持不变）`,
            'success'
          );
          return res.name;
        }

        const res = await studioApi.saveProfile(curName, data);
        profileNameRef.current = res.name;
        dirtyRef.current = false;
        setProfileName(res.name);
        setProfileYaml(res.yaml);
        setDirty(false);
        await refreshProfilesList();
        await updatePrefs({ lastProfile: res.name });
        notify(`已保存分支 profiles/${res.name}.yaml`, 'success');
        return res.name;
      } catch (err) {
        notify(`保存失败：${String(err)}`, 'danger');
        return null;
      }
    },
    [notify, refreshProfilesList, updatePrefs]
  );
  saveProfileRef.current = saveProfile;

  const renameCurrentProfile = React.useCallback(
    async (newName: string): Promise<boolean> => {
      const curName = profileNameRef.current;
      const clean = newName.trim().replace(/\.yaml$/i, '');
      if (isBuiltinProfileName(curName, catalogRef.current?.builtinProfiles)) {
        notify('内置只读预设不可重命名', 'danger');
        return false;
      }
      if (isBuiltinProfileName(clean, catalogRef.current?.builtinProfiles)) {
        notify('不能使用内置预设名称', 'danger');
        return false;
      }
      try {
        const res = await studioApi.renameProfile(curName, clean);
        profileNameRef.current = res.name;
        setProfileName(res.name);
        await refreshProfilesList();
        await updatePrefs({ lastProfile: res.name });
        notify(`分支已重命名为 profiles/${res.name}.yaml`, 'success');
        return true;
      } catch (err) {
        notify(`重命名失败：${String(err)}`, 'danger');
        return false;
      }
    },
    [notify, refreshProfilesList, updatePrefs]
  );

  const deleteCurrentProfile = React.useCallback(async (): Promise<boolean> => {
    const curName = profileNameRef.current;
    if (isBuiltinProfileName(curName, catalogRef.current?.builtinProfiles)) {
      notify('内置只读预设不可删除', 'danger');
      return false;
    }
    const curMeta = profilesRef.current.find((x) => x.name === curName);
    const fallbackBase = curMeta?.baseProfile || null;
    try {
      await studioApi.deleteProfile(curName);
      const list = await refreshProfilesList();
      const nextTarget =
        (fallbackBase && list.find((x) => x.name === fallbackBase)?.name) ||
        list.find((x) => x.name === 'pro-standard')?.name ||
        list[0]?.name;
      if (nextTarget) {
        await loadProfileByName(nextTarget);
      } else {
        dirtyRef.current = false;
        setDirty(false);
      }
      notify(`已删除分支 profiles/${curName}.yaml`, 'success');
      return true;
    } catch (err) {
      notify(`删除失败：${String(err)}`, 'danger');
      return false;
    }
  }, [loadProfileByName, notify, refreshProfilesList]);

  const requestSwitchProfile = React.useCallback(
    (nextName: string) => {
      if (nextName === profileNameRef.current) return;
      if (!dirtyRef.current) {
        loadProfileByName(nextName).catch((err) => notify(`读取配置失败：${String(err)}`, 'danger'));
        return;
      }
      const onBuiltin = isBuiltinProfileName(
        profileNameRef.current,
        catalogRef.current?.builtinProfiles
      );
      setUnsavedAction({
        title: '存在未保存的更改',
        description: onBuiltin
          ? `切换至「${nextName}.yaml」前，你修改了内置只读模板「${profileNameRef.current}.yaml」。选择保存将自动创建自定义分支并保持内置模板不变。`
          : `切换至「${nextName}.yaml」将丢失当前分支「${profileNameRef.current}.yaml」的未保存修改。`,
        discardLabel: '放弃更改并切换',
        onSaveThenProceed: async () => {
          const saved = await saveProfile();
          if (saved) await loadProfileByName(nextName);
        },
        onDiscardProceed: async () => {
          await loadProfileByName(nextName);
        },
      });
    },
    [loadProfileByName, notify, saveProfile]
  );

  const switchWorkspace = React.useCallback(
    async (dir: string) => {
      try {
        await studioApi.setWorkspace(dir);
        setWorkspaceValid(true);
        const cat = await studioApi.getCatalogBundle();
        catalogRef.current = cat;
        setCatalog(cat);
        syncToolboxMapFromCatalog(cat, false);
        const list = await refreshProfilesList();
        const preferred = prefsRef.current.lastProfile
          ? list.find((x) => x.name === prefsRef.current.lastProfile)?.name
          : undefined;
        const initial =
          preferred || list.find((x) => x.name === 'pro-standard')?.name || list[0]?.name;
        if (initial) await loadProfileByName(initial);
        notify(`已切换工作目录：${dir}`, 'success');
      } catch (err) {
        notify(`切换工作目录失败：${String(err)}`, 'danger');
      }
    },
    [loadProfileByName, notify, refreshProfilesList, syncToolboxMapFromCatalog]
  );

  const scanSourceImage = React.useCallback(
    async (opts?: { path?: string; imageIndex?: number; silent?: boolean }) => {
      const targetPath = (opts?.path ?? sourceImagePath).trim();
      if (!targetPath) {
        if (!opts?.silent) notify('请先选择源镜像 (.iso / .wim / .esd) 或输入已挂载盘符', 'warning');
        return null;
      }
      setSourceImagePath(targetPath);
      setScanningSource(true);
      const taskId = `scan-${Date.now()}`;
      const startedAt = Date.now();
      setTasks((prev) => [
        {
          id: taskId,
          kind: 'scan_image',
          label: '扫描源镜像',
          status: 'running',
          startedAt,
          lastLine: `正在只读扫描 ${targetPath} ...`,
          lines: [{ stream: 'system', line: `> 只读扫描源镜像: ${targetPath}`, ts: startedAt }],
        },
        ...prev.slice(0, 19),
      ]);
      try {
        const res = await studioApi.scanSourceImageAppx({
          sourcePath: targetPath,
          imageIndex: opts?.imageIndex,
          preferredEdition: opts?.imageIndex ? undefined : profileDataRef.current?.source.editionName || undefined,
        });
        setSourceScanResult(res);
        const curSrc = profileDataRef.current?.source;
        const indexChanged = curSrc ? res.selectedIndex !== curSrc.editionIndex : true;
        const edChanged = Boolean(res.selectedEdition) && curSrc
          ? res.selectedEdition !== curSrc.editionName
          : false;
        if (indexChanged || edChanged) {
          mutateProfile((draft) => {
            draft.source.editionIndex = res.selectedIndex;
            if (res.selectedEdition) draft.source.editionName = res.selectedEdition;
          });
        }
        setTasks((prev) =>
          prev.map((t) =>
            t.id === taskId
              ? {
                  ...t,
                  status: 'completed',
                  endedAt: Date.now(),
                  exitCode: 0,
                  lastLine: `Build ${res.buildVer} (${res.selectedEdition}) · ${res.totalFound} 项 UWP`,
                  lines: [
                    ...t.lines,
                    {
                      stream: 'stdout',
                      line: `Build ${res.buildVer} · ${res.arch} · ${res.selectedEdition} · 引擎=${res.scanner} · ${res.elapsedMs} ms`,
                      ts: Date.now(),
                    },
                    {
                      stream: 'system',
                      line: `✓ 实测预装 ${res.totalFound} 项 UWP（新发现 ${res.unknownPackages.length} 项，过滤 ${res.frameworkCount} 框架）${res.hasEmbeddedProfile ? ' · 检测到内嵌配置快照' : ''}`,
                      ts: Date.now(),
                    },
                  ],
                }
              : t
          )
        );
        if (!opts?.silent) {
          notify(
            `读取完成：Build ${res.buildVer}，共 ${res.totalFound} 项 UWP${res.hasEmbeddedProfile ? '（含历史配置快照）' : ''}`,
            'success'
          );
        }
        return res;
      } catch (err) {
        const msg = String(err);
        setTasks((prev) =>
          prev.map((t) =>
            t.id === taskId
              ? {
                  ...t,
                  status: 'failed',
                  endedAt: Date.now(),
                  exitCode: 1,
                  lastLine: msg,
                  lines: [...t.lines, { stream: 'stderr', line: msg, ts: Date.now() }],
                }
              : t
          )
        );
        if (!opts?.silent) notify(`扫描失败：${msg}`, 'danger');
        return null;
      } finally {
        setScanningSource(false);
      }
    },
    [mutateProfile, notify, sourceImagePath]
  );

  const runWorkflowTask = React.useCallback(
    async (
      action: 'check_updates' | 'rebuild_toolbox' | 'update_tools' | 'update_all' | 'update_packs' | 'update_toolbox',
      proxy?: string,
      only?: string[],
      scope?: 'Packs' | 'Toolbox' | 'All',
      enabledPacks?: string[]
    ) => {
      const taskId = `${action}-${Date.now()}`;
      const label =
        action === 'check_updates'
          ? scope === 'Packs'
            ? '检查核心软件包更新'
            : scope === 'Toolbox'
            ? '检查工具箱更新'
            : '检查全部软件更新'
          : action === 'rebuild_toolbox'
          ? '重打包工具箱'
          : action === 'update_tools'
          ? only?.length === 1 && only[0] === 'wimlib'
            ? '下载便携版 wimlib'
            : only?.length === 1 && (only[0] === '7zip' || only[0] === '7z')
            ? '下载便携版 7-Zip'
            : '一键下载缺失工具'
          : action === 'update_packs'
          ? only?.length === 1
            ? `更新软件包 (${only[0]})`
            : '在线更新核心软件包'
          : action === 'update_toolbox'
          ? only?.length === 1
            ? `更新工具 (${only[0]})`
            : '在线更新工具箱'
          : '在线更新软件与工具箱';
      const now = Date.now();
      setTasks((prev) => [
        {
          id: taskId,
          kind: action,
          label,
          status: 'running',
          startedAt: now,
          lastLine: '正在启动…',
          lines: [],
        },
        ...prev.slice(0, 19),
      ]);
      setSelectedTaskId(taskId);
      if (action === 'check_updates') {
        checkItemsAccRef.current[taskId] = [];
        checkScopeRef.current[taskId] =
          scope === 'Packs' ? 'packs' : scope === 'Toolbox' ? 'toolbox' : 'all';
        activeCheckTaskIdRef.current = taskId;
      }
      try {
        await studioApi.runWorkflowTask({
          taskId,
          action,
          proxy: proxy?.trim() || undefined,
          only: only?.length ? only : undefined,
          scope,
          enabledPacks,
        });
        notify(`已启动：${label}`, 'neutral');
      } catch (err) {
        const msg = String(err);
        if (action === 'check_updates') {
          setCheckingUpdates('none');
          delete checkItemsAccRef.current[taskId];
          delete checkScopeRef.current[taskId];
          if (activeCheckTaskIdRef.current === taskId) activeCheckTaskIdRef.current = null;
        }
        setTasks((prev) =>
          prev.map((t) =>
            t.id === taskId
              ? {
                  ...t,
                  status: 'failed',
                  endedAt: Date.now(),
                  exitCode: -1,
                  lastLine: msg,
                  lines: [{ stream: 'stderr', line: msg, ts: Date.now() }],
                }
              : t
          )
        );
        notify(`启动失败：${msg}`, 'danger');
      }
    },
    [notify]
  );

  const resolveEffectiveProxyArg = React.useCallback((): string | undefined => {
    const mode = prefsRef.current.proxyMode || 'auto';
    if (mode === 'direct') return 'direct';
    if (mode === 'manual') {
      return proxyOverride.trim() || prefsRef.current.defaultProxy.trim() || undefined;
    }
    return 'auto';
  }, [proxyOverride]);

  const effectiveProxyArg = React.useMemo(() => {
    const mode = prefs.proxyMode || 'auto';
    if (mode === 'direct') return 'direct';
    if (mode === 'manual') {
      return proxyOverride.trim() || prefs.defaultProxy.trim() || undefined;
    }
    return 'auto';
  }, [prefs.defaultProxy, prefs.proxyMode, proxyOverride]);

  const checkAppUpdate = React.useCallback(
    async (opts?: { silent?: boolean }) => {
      if (!isTauri || checkingAppUpdateRef.current) return;
      checkingAppUpdateRef.current = true;
      setAppUpdateStatus('checking');
      try {
        const info = await studioApi.checkAppUpdate(resolveEffectiveProxyArg());
        setAppUpdate(info);
        setAppUpdateError(null);
        if (info.hasUpdate) {
          setAppUpdateStatus('available');
          if (!opts?.silent || prefsRef.current.ignoredAppUpdateVersion !== info.latestAppVersion) {
            setAppUpdateDialogOpen(true);
          }
        } else {
          setAppUpdateStatus('up_to_date');
          if (!opts?.silent) {
            notify(`当前已是最新版本 v${info.currentVersion}`, 'success');
          }
        }
      } catch (err) {
        const errText = String(err);
        const isRateLimit = /频率限制|rate limit|HTTP 403|HTTP 429/i.test(errText);
        setAppUpdateStatus('error');
        setAppUpdateError(errText);
        if (isRateLimit) {
          if (opts?.silent) {
            notify('程序更新检查触发 GitHub 频次限制，请稍后在设置中重试', 'warning', {
              durationMs: 6000,
            });
          } else {
            notify('检查程序更新失败，GitHub 频次已达上限，请稍后重试', 'warning', {
              durationMs: 5500,
            });
          }
        } else if (opts?.silent) {
          notify('无法检查程序更新，GitHub 访问受限，可在设置中配置代理', 'warning', {
            durationMs: 7000,
            action: { label: '代理设置', onClick: () => setActiveView('settings') },
          });
        } else {
          notify('检查程序更新失败，GitHub 访问受限或网络异常', 'warning', { durationMs: 5500 });
        }
      } finally {
        checkingAppUpdateRef.current = false;
      }
    },
    [isTauri, notify, resolveEffectiveProxyArg]
  );

  const ignoreAppUpdate = React.useCallback(
    async (version: string | null) => {
      await updatePrefs({ ignoredAppUpdateVersion: version });
      if (version !== null) {
        setAppUpdateDialogOpen(false);
        notify(`已忽略 v${version} 更新弹窗，仍可在环境与设置中查看`, 'neutral');
      } else {
        notify('已恢复该版本的启动更新提醒', 'success');
      }
    },
    [notify, updatePrefs]
  );

  React.useEffect(() => {
    if (!isTauri || loading || appUpdateBootTriggeredRef.current) return;
    appUpdateBootTriggeredRef.current = true;
    void checkAppUpdate({ silent: true });
  }, [checkAppUpdate, isTauri, loading]);

  const checkUpdates = React.useCallback(
    async (scope: 'packs' | 'toolbox' | 'all', only?: string[]) => {
      if (!isTauri) return;
      if ((scope === 'toolbox' || scope === 'all') && toolboxSelectionDirtyRef.current) {
        const saved = await saveToolboxSelection({ silent: true });
        if (!saved) return;
      }
      let enabledPacks: string[] | undefined;
      if (
        (scope === 'packs' || scope === 'all') &&
        (!only || only.length === 0) &&
        profileDataRef.current &&
        catalogRef.current
      ) {
        const pPacks = profileDataRef.current.packs;
        enabledPacks = catalogRef.current.packs.packs
          .filter((pk) => {
            const cfg = pPacks[pk.id] as { enabled?: boolean } | undefined;
            if (cfg && typeof cfg.enabled === 'boolean') return cfg.enabled;
            return Boolean(pk.defaultEnabled);
          })
          .map((pk) => pk.id);
      }
      setCheckingUpdates(scope);
      const apiScope = scope === 'packs' ? 'Packs' : scope === 'toolbox' ? 'Toolbox' : 'All';
      const proxy = resolveEffectiveProxyArg();
      await runWorkflowTask('check_updates', proxy, only, apiScope, enabledPacks);
    },
    [isTauri, resolveEffectiveProxyArg, runWorkflowTask, saveToolboxSelection]
  );

  const setUpdateCenterOpen = React.useCallback((open: boolean) => {
    setUpdateCenter((prev) => ({ ...prev, open }));
  }, []);

  const startUpdateCenterBatch = React.useCallback(
    async (
      batch: { kind: 'pack' | 'toolbox'; ids: string[] },
      isFirst: boolean,
      allTargetKeys?: string[]
    ) => {
      const { kind, ids } = batch;
      if (!ids.length) return;
      const action = kind === 'pack' ? 'update_packs' : 'update_toolbox';
      const batchKeys = ids.map((id) => `${kind}:${id}`);
      const keys = allTargetKeys && allTargetKeys.length > 0 ? allTargetKeys : batchKeys;
      const taskId = `${action}-${Date.now()}`;
      const label =
        kind === 'pack'
          ? ids.length === 1
            ? `更新软件包 (${ids[0]})`
            : `批量更新 ${ids.length} 个核心软件包`
          : ids.length === 1
          ? `更新工具 (${ids[0]})`
          : `批量更新 ${ids.length} 个工具箱项`;
      const now = Date.now();
      updateOkAccRef.current[taskId] = [];
      updateFailAccRef.current[taskId] = [];
      setTasks((prev) => [
        {
          id: taskId,
          kind: action,
          label,
          status: 'running',
          startedAt: now,
          lastLine: '正在准备下载…',
          lines: [],
        },
        ...prev.slice(0, 19),
      ]);
      setSelectedTaskId(taskId);
      setUpdateCenter((prev) => ({
        ...prev,
        updatingTaskId: taskId,
        targetKeys: isFirst ? keys : prev.targetKeys,
        currentKey: batchKeys[0] || null,
        failedMap: isFirst
          ? Object.fromEntries(Object.entries(prev.failedMap).filter(([k]) => !keys.includes(k)))
          : prev.failedMap,
      }));
      try {
        await studioApi.runWorkflowTask({
          taskId,
          action,
          proxy: resolveEffectiveProxyArg(),
          only: ids,
        });
      } catch (err) {
        const msg = String(err);
        pendingUpdateQueueRef.current = [];
        delete updateOkAccRef.current[taskId];
        delete updateFailAccRef.current[taskId];
        setUpdateCenter((prev) => ({ ...prev, updatingTaskId: null, currentKey: null }));
        setTasks((prev) =>
          prev.map((t) =>
            t.id === taskId
              ? {
                  ...t,
                  status: 'failed',
                  endedAt: Date.now(),
                  exitCode: -1,
                  lastLine: msg,
                  lines: [{ stream: 'stderr', line: msg, ts: Date.now() }],
                }
              : t
          )
        );
        notify(`更新启动失败：${msg}`, 'danger');
      }
    },
    [notify, resolveEffectiveProxyArg]
  );
  startNextUpdateBatchRef.current = startUpdateCenterBatch;

  const runUpdatesInCenter = React.useCallback(
    async (batches: Array<{ kind: 'pack' | 'toolbox'; ids: string[] }>) => {
      const valid = batches.filter((b) => b.ids.length > 0);
      if (!valid.length) return;
      if (valid.some((b) => b.kind === 'toolbox') && toolboxSelectionDirtyRef.current) {
        const saved = await saveToolboxSelection({ silent: true });
        if (!saved) return;
      }
      const allKeys = valid.flatMap((b) => b.ids.map((id) => `${b.kind}:${id}`));
      pendingUpdateQueueRef.current = valid.slice(1);
      updateCenterSessionFailsRef.current = [];
      await startUpdateCenterBatch(valid[0], true, allKeys);
    },
    [saveToolboxSelection, startUpdateCenterBatch]
  );

  const runUpdateInCenter = React.useCallback(
    async (kind: 'pack' | 'toolbox', ids: string[]) => {
      await runUpdatesInCenter([{ kind, ids }]);
    },
    [runUpdatesInCenter]
  );

  const markItemReplaced = React.useCallback((kind: 'pack' | 'toolbox', id: string, fileName?: string) => {
    const key = `${kind}:${id}`;
    setUpdateStatusMap((prev) => {
      const cur = prev[key];
      return {
        ...prev,
        [key]: {
          id,
          name: cur?.name,
          kind,
          category: 'up_to_date',
          updatable: cur?.updatable ?? true,
          hasUpdate: false,
          status: 'up_to_date',
          reason: '',
          localVersion: fileName || '手动替换',
          remoteVersion: cur?.remoteVersion || '',
          localFile: kind === 'pack' ? fileName : cur?.localFile,
          error: '',
          manualDownloadUrl: cur?.manualDownloadUrl,
        },
      };
    });
    setUpdateCenter((prev) => ({
      ...prev,
      updatedKeys: prev.updatedKeys.includes(key) ? prev.updatedKeys : [...prev.updatedKeys, key],
      failedMap: Object.fromEntries(Object.entries(prev.failedMap).filter(([k]) => k !== key)),
      items: prev.items.map((it) =>
        `${it.kind}:${it.id}` === key
          ? {
              ...it,
              hasUpdate: false,
              category: 'up_to_date',
              status: 'up_to_date',
              localVersion: fileName || '手动替换',
              error: '',
              reason: '',
            }
          : it
      ),
    }));
  }, []);

  const cancelTask = React.useCallback(
    async (taskId: string) => {
      if (updateCenterTaskIdRef.current === taskId) {
        pendingUpdateQueueRef.current = [];
      }
      try {
        const ok = await studioApi.cancelWorkflowTask(taskId);
        setTasks((prev) =>
          prev.map((t) =>
            t.id === taskId
              ? {
                  ...t,
                  status: 'cancelled',
                  lastLine: ok ? '正在中止…' : '任务已中止',
                  endedAt: ok ? t.endedAt : t.endedAt ?? Date.now(),
                  lines: [
                    ...t.lines,
                    {
                      stream: 'system',
                      line: ok ? '> 已发送终止信号 (IPC / 取消令牌)' : '> 任务已终止',
                      ts: Date.now(),
                    },
                  ],
                }
              : t
          )
        );
        if (!ok) {
          if (updateCenterTaskIdRef.current === taskId) {
            updateCenterSessionFailsRef.current = [];
            setUpdateCenter((prev) =>
              prev.updatingTaskId === taskId
                ? { ...prev, updatingTaskId: null, currentKey: null }
                : prev
            );
          }
          if (activeCheckTaskIdRef.current === taskId) {
            activeCheckTaskIdRef.current = null;
            setCheckingUpdates('none');
          }
          notify('任务已中止', 'warning');
        } else {
          notify('正在中止任务…', 'warning');
        }
      } catch (err) {
        notify(`终止任务失败：${String(err)}`, 'danger');
      }
    },
    [notify]
  );

  const cancelCheckUpdates = React.useCallback(async () => {
    const tid = activeCheckTaskIdRef.current;
    if (tid) {
      await cancelTask(tid);
    }
  }, [cancelTask]);

  const clearTaskLogs = React.useCallback((taskId: string) => {
    setTasks((prev) => prev.map((t) => (t.id === taskId ? { ...t, lines: [] } : t)));
  }, []);

  const openImportForPath = React.useCallback(
    async (path: string, intent?: ImportIntent) => {
      try {
        const info = await studioApi.inspectImportFile(path);
        setImportIntent(intent ?? 'auto');
        setImportInspectionState(info);
      } catch (err) {
        notify(`无法识别导入项：${String(err)}`, 'danger');
      }
    },
    [notify]
  );

  const openSnapshotFile = React.useCallback(
    async (path: string) => {
      try {
        const res = await studioApi.readExternalProfile(path);
        setSnapshotCandidate({
          origin: 'external_file',
          label: res.name,
          path: res.path,
          yaml: res.yaml,
          data: res.data,
        });
      } catch (err) {
        notify(`读取配置快照失败：${String(err)}`, 'danger');
      }
    },
    [notify]
  );

  const openEmbeddedSnapshot = React.useCallback(async () => {
    const rawYaml = sourceScanResult?.embeddedProfileYaml;
    if (!rawYaml) return;
    try {
      const res = await studioApi.parseProfileYaml(rawYaml);
      setSnapshotCandidate({
        origin: 'embedded_image',
        label: `镜像内嵌快照 (Build ${sourceScanResult.buildVer})`,
        yaml: res.yaml,
        data: res.data,
      });
    } catch (err) {
      notify(`解析镜像内嵌快照失败：${String(err)}`, 'danger');
    }
  }, [notify, sourceScanResult]);

  const startElevatedBuild = React.useCallback(
    async (opts: {
      profile: string;
      isoPath: string;
      outputDir: string;
      noProfileSidecar?: boolean;
      noEmbedProfile?: boolean;
    }): Promise<boolean> => {
      const taskId = `build_image-${Date.now()}`;
      const now = Date.now();
      setTasks((prev) => [
        {
          id: taskId,
          kind: 'build_image',
          label: `构建镜像 (${opts.profile})`,
          status: 'running',
          startedAt: now,
          lastLine: '正在等待 UAC 提权确认…',
          lines: [{ stream: 'system', line: `> 启动提权构建 Worker: ${opts.profile}`, ts: now }],
        },
        ...prev.slice(0, 19),
      ]);
      setSelectedTaskId(taskId);
      try {
        await studioApi.launchElevatedBuild({
          profile: opts.profile,
          isoPath: opts.isoPath,
          outputDir: opts.outputDir,
          noProfileSidecar: opts.noProfileSidecar,
          noEmbedProfile: opts.noEmbedProfile,
          taskId,
        });
        setUacHandoff({
          startedAt: now,
          profileName: opts.profile,
          outputDir: opts.outputDir,
          expectedSidecar: !opts.noProfileSidecar,
          expectedEmbed: !opts.noEmbedProfile,
        });
        notify('已在后台提权启动构建', 'success');
        return true;
      } catch (err) {
        const msg = String(err);
        setTasks((prev) =>
          prev.map((t) =>
            t.id === taskId
              ? {
                  ...t,
                  status: 'failed',
                  endedAt: Date.now(),
                  exitCode: -1,
                  lastLine: msg,
                  lines: [...t.lines, { stream: 'stderr', line: msg, ts: Date.now() }],
                }
              : t
          )
        );
        notify(`提权启动失败：${msg}`, 'danger');
        return false;
      }
    },
    [notify]
  );

  const activeTaskId = React.useMemo(
    () => tasks.find((t) => t.status === 'running' && t.kind !== 'scan_image')?.id ?? null,
    [tasks]
  );
  const activeBuildTaskId = React.useMemo(
    () => tasks.find((t) => t.status === 'running' && t.kind === 'build_image')?.id ?? null,
    [tasks]
  );

  const helpFor = React.useCallback(
    (id: string) => catalog?.optionsHelp.items.find((x) => x.id === id),
    [catalog]
  );

  React.useEffect(() => {
    const mq = window.matchMedia('(max-width: 1119px)');
    const update = () => {
      setIsNarrowViewport(mq.matches);
      if (mq.matches) {
        setNarrowSidebarExpanded(false);
      }
    };
    update();
    mq.addEventListener('change', update);
    return () => mq.removeEventListener('change', update);
  }, []);

  const effectiveSidebarCollapsed = isNarrowViewport ? !narrowSidebarExpanded : sidebarCollapsed;

  const handleSetSidebarCollapsed = React.useCallback(
    (v: boolean) => {
      if (isNarrowViewport) {
        setNarrowSidebarExpanded(!v);
      } else {
        setSidebarCollapsed(v);
        updatePrefs({ sidebarCollapsed: v });
      }
    },
    [isNarrowViewport, updatePrefs]
  );

  const toggleSidebar = React.useCallback(() => {
    if (isNarrowViewport) {
      setNarrowSidebarExpanded((prev) => !prev);
    } else {
      setSidebarCollapsed((prev) => {
        const next = !prev;
        updatePrefs({ sidebarCollapsed: next });
        return next;
      });
    }
  }, [isNarrowViewport, updatePrefs]);

  const handleSetInspectorOpen = React.useCallback(
    (v: boolean) => {
      setInspectorOpen(v);
      updatePrefs({ inspectorOpen: v });
    },
    [updatePrefs]
  );

  const profileMeta = React.useMemo(
    () => profiles.find((x) => x.name === profileName) || null,
    [profileName, profiles]
  );
  const isBuiltinProfile = profileMeta
    ? profileMeta.builtin
    : isBuiltinProfileName(profileName, catalog?.builtinProfiles);
  const baseProfile = isBuiltinProfile ? null : profileMeta?.baseProfile || null;

  const value = React.useMemo<StudioContextValue>(
    () => ({
      isTauri,
      appVersion,
      loading,
      workspaceValid,
      catalog,
      profiles,
      profileName,
      profileMeta,
      isBuiltinProfile,
      baseProfile,
      profileData,
      profileYaml,
      dirty,
      activeView,
      setActiveView,
      deployTab,
      setDeployTab,
      tweaksTab,
      setTweaksTab,
      softwareTab,
      setSoftwareTab,
      sourceImagePath,
      setSourceImagePath,
      sourceScanResult,
      setSourceScanResult,
      scanningSource,
      scanSourceImage,
      inspectorOpen,
      setInspectorOpen: handleSetInspectorOpen,
      inspectorContent,
      setInspectorContent,
      sidebarCollapsed: effectiveSidebarCollapsed,
      setSidebarCollapsed: handleSetSidebarCollapsed,
      toggleSidebar,
      tempLogDrawerOpen,
      setTempLogDrawerOpen,
      prefs,
      updatePrefs,
      setTheme,
      tasks,
      activeTaskId,
      activeBuildTaskId,
      buildProgress,
      setBuildProgress,
      startElevatedBuild,
      selectedTaskId,
      setSelectedTaskId,
      runWorkflowTask,
      cancelTask,
      cancelCheckUpdates,
      clearTaskLogs,
      toolboxEnabledMap,
      toolboxSelectionDirty,
      savingToolboxSelection,
      setToolboxItemEnabled,
      saveToolboxSelection,
      updateStatusMap,
      checkingUpdates,
      checkUpdates,
      updateCenter,
      setUpdateCenterOpen,
      runUpdateInCenter,
      runUpdatesInCenter,
      markItemReplaced,
      replaceTarget,
      setReplaceTarget,
      saveProfile,
      mutateProfile,
      replaceProfileData,
      requestSwitchProfile,
      renameCurrentProfile,
      deleteCurrentProfile,
      switchWorkspace,
      reloadCatalog,
      saveAsOpen,
      setSaveAsOpen,
      renameProfileOpen,
      setRenameProfileOpen,
      deleteProfileOpen,
      setDeleteProfileOpen,
      unsavedAction,
      setUnsavedAction,
      snapshotCandidate,
      setSnapshotCandidate,
      importInspection,
      importIntent,
      setImportInspection,
      openImportForPath,
      openSnapshotFile,
      openEmbeddedSnapshot,
      outputDir,
      setOutputDir,
      proxyOverride,
      setProxyOverride,
      effectiveProxyArg,
      uacHandoff,
      setUacHandoff,
      toasts,
      notify,
      dismissToast,
      helpFor,
      appUpdate,
      appUpdateStatus,
      appUpdateError,
      appUpdateDialogOpen,
      setAppUpdateDialogOpen,
      checkAppUpdate,
      ignoreAppUpdate,
    }),
    [
      isTauri,
      appVersion,
      loading,
      workspaceValid,
      catalog,
      profiles,
      profileName,
      profileMeta,
      isBuiltinProfile,
      baseProfile,
      profileData,
      profileYaml,
      dirty,
      activeView,
      deployTab,
      tweaksTab,
      softwareTab,
      sourceImagePath,
      sourceScanResult,
      scanningSource,
      scanSourceImage,
      inspectorOpen,
      handleSetInspectorOpen,
      inspectorContent,
      effectiveSidebarCollapsed,
      handleSetSidebarCollapsed,
      toggleSidebar,
      tempLogDrawerOpen,
      prefs,
      updatePrefs,
      setTheme,
      tasks,
      activeTaskId,
      activeBuildTaskId,
      buildProgress,
      startElevatedBuild,
      selectedTaskId,
      runWorkflowTask,
      cancelTask,
      cancelCheckUpdates,
      clearTaskLogs,
      toolboxEnabledMap,
      toolboxSelectionDirty,
      savingToolboxSelection,
      setToolboxItemEnabled,
      saveToolboxSelection,
      updateStatusMap,
      checkingUpdates,
      checkUpdates,
      updateCenter,
      setUpdateCenterOpen,
      runUpdateInCenter,
      runUpdatesInCenter,
      markItemReplaced,
      replaceTarget,
      saveProfile,
      mutateProfile,
      replaceProfileData,
      requestSwitchProfile,
      renameCurrentProfile,
      deleteCurrentProfile,
      switchWorkspace,
      reloadCatalog,
      saveAsOpen,
      renameProfileOpen,
      deleteProfileOpen,
      unsavedAction,
      snapshotCandidate,
      importInspection,
      importIntent,
      setImportInspection,
      openImportForPath,
      openSnapshotFile,
      openEmbeddedSnapshot,
      outputDir,
      proxyOverride,
      effectiveProxyArg,
      uacHandoff,
      toasts,
      notify,
      dismissToast,
      helpFor,
      appUpdate,
      appUpdateStatus,
      appUpdateError,
      appUpdateDialogOpen,
      checkAppUpdate,
      ignoreAppUpdate,
    ]
  );

  return <StudioContext.Provider value={value}>{children}</StudioContext.Provider>;
}
