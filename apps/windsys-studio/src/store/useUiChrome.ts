import * as React from 'react';
import { studioApi } from '../api/bridge';
import type {
  AppUpdateInfo,
  ImportInspection,
  ImportIntent,
  NavView,
  SnapshotCandidate,
  StudioPrefs,
  ThemeMode,
  ToastItem,
} from '../types';
import { applyThemeToDom, DEFAULT_PREFS, type PendingUnsavedAction } from './storeTypes';

export function useUiChromeState(isTauri: boolean, loading: boolean) {
  const [activeView, setActiveView] = React.useState<NavView>('source');
  const [deployTab, setDeployTab] = React.useState('meta');
  const [tweaksTab, setTweaksTab] = React.useState('modern');
  const [softwareTab, setSoftwareTab] = React.useState('packs');

  const [inspectorOpen, setInspectorOpen] = React.useState(true);
  const [inspectorContent, setInspectorContent] = React.useState<React.ReactNode>(null);
  const [sidebarCollapsed, setSidebarCollapsed] = React.useState(false);
  const [isNarrowViewport, setIsNarrowViewport] = React.useState(() =>
    typeof window !== 'undefined' ? window.innerWidth < 1120 : false
  );
  const [narrowSidebarExpanded, setNarrowSidebarExpanded] = React.useState(false);
  const [tempLogDrawerOpen, setTempLogDrawerOpen] = React.useState(false);

  const [prefs, setPrefs] = React.useState<StudioPrefs>(DEFAULT_PREFS);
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

  const [proxyOverride, setProxyOverride] = React.useState('');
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

  return {
    activeView,
    setActiveView,
    deployTab,
    setDeployTab,
    tweaksTab,
    setTweaksTab,
    softwareTab,
    setSoftwareTab,
    inspectorOpen,
    setInspectorOpen,
    handleSetInspectorOpen,
    inspectorContent,
    setInspectorContent,
    sidebarCollapsed,
    setSidebarCollapsed,
    effectiveSidebarCollapsed,
    handleSetSidebarCollapsed,
    toggleSidebar,
    tempLogDrawerOpen,
    setTempLogDrawerOpen,
    prefs,
    setPrefs,
    prefsRef,
    updatePrefs,
    setTheme,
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
    setImportInspectionState,
    importIntent,
    setImportIntent,
    setImportInspection,
    proxyOverride,
    setProxyOverride,
    resolveEffectiveProxyArg,
    effectiveProxyArg,
    toasts,
    notify,
    dismissToast,
    appUpdate,
    appUpdateStatus,
    appUpdateError,
    appUpdateDialogOpen,
    setAppUpdateDialogOpen,
    checkAppUpdate,
    ignoreAppUpdate,
  };
}
