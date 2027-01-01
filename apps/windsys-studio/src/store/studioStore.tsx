import * as React from 'react';
import { getVersion } from '@tauri-apps/api/app';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { isTauriRuntime, studioApi } from '../api/bridge';
import { mergeProfileWithDefaults } from '../lib/validation';
import type {
  CatalogBundle,
  ImageAppxScanResult,
  ImportIntent,
  ProfileData,
  ProfileListItem,
} from '../types';
import {
  applyThemeToDom,
  DEFAULT_PREFS,
  INITIAL_UPDATE_CENTER,
  isBuiltinProfileName,
  type PendingUnsavedAction,
  type ProfileContextValue,
  type StudioContextValue,
  type TaskBuildContextValue,
  type UiChromeContextValue,
  type UpdateCenterContextValue,
  type WorkspaceContextValue,
} from './storeTypes';
import { useTaskAndUpdateState } from './useTaskAndUpdate';
import { useUiChromeState } from './useUiChrome';

export {
  DEFAULT_PREFS,
  INITIAL_UPDATE_CENTER,
  isBuiltinProfileName,
  applyThemeToDom,
  type PendingUnsavedAction,
  type ProfileContextValue,
  type StudioContextValue,
  type TaskBuildContextValue,
  type UiChromeContextValue,
  type UpdateCenterContextValue,
  type WorkspaceContextValue,
};

const UiChromeContext = React.createContext<UiChromeContextValue | null>(null);
const WorkspaceContext = React.createContext<WorkspaceContextValue | null>(null);
const ProfileContext = React.createContext<ProfileContextValue | null>(null);
const TaskBuildContext = React.createContext<TaskBuildContextValue | null>(null);
const UpdateCenterContext = React.createContext<UpdateCenterContextValue | null>(null);
const StudioContext = React.createContext<StudioContextValue | null>(null);

export function useUiChrome(): UiChromeContextValue {
  const ctx = React.useContext(UiChromeContext);
  if (!ctx) throw new Error('useUiChrome must be used inside StudioProvider');
  return ctx;
}

export function useWorkspace(): WorkspaceContextValue {
  const ctx = React.useContext(WorkspaceContext);
  if (!ctx) throw new Error('useWorkspace must be used inside StudioProvider');
  return ctx;
}

export function useProfile(): ProfileContextValue {
  const ctx = React.useContext(ProfileContext);
  if (!ctx) throw new Error('useProfile must be used inside StudioProvider');
  return ctx;
}

export function useTaskBuild(): TaskBuildContextValue {
  const ctx = React.useContext(TaskBuildContext);
  if (!ctx) throw new Error('useTaskBuild must be used inside StudioProvider');
  return ctx;
}

export function useUpdateCenter(): UpdateCenterContextValue {
  const ctx = React.useContext(UpdateCenterContext);
  if (!ctx) throw new Error('useUpdateCenter must be used inside StudioProvider');
  return ctx;
}

export function useStudio(): StudioContextValue {
  const ctx = React.useContext(StudioContext);
  if (!ctx) throw new Error('useStudio must be used inside StudioProvider');
  return ctx;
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

  const [sourceImagePath, setSourceImagePath] = React.useState('');
  const [sourceScanResult, setSourceScanResult] = React.useState<ImageAppxScanResult | null>(null);
  const [scanningSource, setScanningSource] = React.useState(false);
  const [outputDir, setOutputDir] = React.useState('output');

  const [toolboxEnabledMap, setToolboxEnabledMap] = React.useState<Record<string, boolean>>({});
  const [toolboxSelectionDirty, setToolboxSelectionDirty] = React.useState(false);
  const [savingToolboxSelection, setSavingToolboxSelection] = React.useState(false);

  const catalogRef = React.useRef<CatalogBundle | null>(catalog);
  catalogRef.current = catalog;
  const toolboxEnabledMapRef = React.useRef<Record<string, boolean>>(toolboxEnabledMap);
  toolboxEnabledMapRef.current = toolboxEnabledMap;
  const toolboxSelectionDirtyRef = React.useRef(toolboxSelectionDirty);
  toolboxSelectionDirtyRef.current = toolboxSelectionDirty;
  const dirtyRef = React.useRef(dirty);
  dirtyRef.current = dirty;
  const profileNameRef = React.useRef(profileName);
  profileNameRef.current = profileName;
  const profileDataRef = React.useRef(profileData);
  profileDataRef.current = profileData;
  const profilesRef = React.useRef(profiles);
  profilesRef.current = profiles;
  const saveProfileRef = React.useRef<(targetName?: string) => Promise<string | null>>(async () => null);

  const ui = useUiChromeState(isTauri, loading);
  const {
    prefsRef,
    notify,
    updatePrefs,
    setPrefs,
    setSidebarCollapsed,
    setInspectorOpen,
    setProxyOverride,
    setUnsavedAction,
    setSnapshotCandidate,
    setImportIntent,
    setImportInspectionState,
    resolveEffectiveProxyArg,
  } = ui;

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

  const tu = useTaskAndUpdateState({
    isTauri,
    prefsRef,
    catalogRef,
    profileDataRef,
    toolboxSelectionDirtyRef,
    saveToolboxSelection,
    reloadCatalog,
    resolveEffectiveProxyArg,
    notify,
  });
  const { setTasks, setBuildProgress, tasksRef, pendingUpdateQueueRef } = tu;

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
    [prefsRef, updatePrefs]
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
  }, [
    isTauri,
    loadProfileByName,
    notify,
    prefsRef,
    refreshProfilesList,
    setBuildProgress,
    setInspectorOpen,
    setPrefs,
    setProxyOverride,
    setSidebarCollapsed,
    syncToolboxMapFromCatalog,
  ]);

  React.useEffect(() => {
    bootstrap();
  }, [bootstrap]);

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
  }, [isTauri, pendingUpdateQueueRef, prefsRef, setUnsavedAction, tasksRef]);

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
    [loadProfileByName, notify, saveProfile, setUnsavedAction]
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
    [loadProfileByName, notify, prefsRef, refreshProfilesList, syncToolboxMapFromCatalog]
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
        const edChanged =
          Boolean(res.selectedEdition) && curSrc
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
    [mutateProfile, notify, setTasks, sourceImagePath]
  );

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
    [notify, setImportInspectionState, setImportIntent]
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
    [notify, setSnapshotCandidate]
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
  }, [notify, setSnapshotCandidate, sourceScanResult]);

  const helpFor = React.useCallback(
    (id: string) => catalog?.optionsHelp.items.find((x) => x.id === id),
    [catalog]
  );

  const profileMeta = React.useMemo(
    () => profiles.find((x) => x.name === profileName) || null,
    [profileName, profiles]
  );
  const isBuiltinProfile = profileMeta
    ? profileMeta.builtin
    : isBuiltinProfileName(profileName, catalog?.builtinProfiles);
  const baseProfile = isBuiltinProfile ? null : profileMeta?.baseProfile || null;

  const uiValue = React.useMemo<UiChromeContextValue>(
    () => ({
      activeView: ui.activeView,
      setActiveView: ui.setActiveView,
      deployTab: ui.deployTab,
      setDeployTab: ui.setDeployTab,
      tweaksTab: ui.tweaksTab,
      setTweaksTab: ui.setTweaksTab,
      softwareTab: ui.softwareTab,
      setSoftwareTab: ui.setSoftwareTab,
      inspectorOpen: ui.inspectorOpen,
      setInspectorOpen: ui.handleSetInspectorOpen,
      inspectorContent: ui.inspectorContent,
      setInspectorContent: ui.setInspectorContent,
      sidebarCollapsed: ui.effectiveSidebarCollapsed,
      setSidebarCollapsed: ui.handleSetSidebarCollapsed,
      toggleSidebar: ui.toggleSidebar,
      tempLogDrawerOpen: ui.tempLogDrawerOpen,
      setTempLogDrawerOpen: ui.setTempLogDrawerOpen,
      prefs: ui.prefs,
      updatePrefs: ui.updatePrefs,
      setTheme: ui.setTheme,
      saveAsOpen: ui.saveAsOpen,
      setSaveAsOpen: ui.setSaveAsOpen,
      renameProfileOpen: ui.renameProfileOpen,
      setRenameProfileOpen: ui.setRenameProfileOpen,
      deleteProfileOpen: ui.deleteProfileOpen,
      setDeleteProfileOpen: ui.setDeleteProfileOpen,
      unsavedAction: ui.unsavedAction,
      setUnsavedAction: ui.setUnsavedAction,
      snapshotCandidate: ui.snapshotCandidate,
      setSnapshotCandidate: ui.setSnapshotCandidate,
      importInspection: ui.importInspection,
      importIntent: ui.importIntent,
      setImportInspection: ui.setImportInspection,
      proxyOverride: ui.proxyOverride,
      setProxyOverride: ui.setProxyOverride,
      effectiveProxyArg: ui.effectiveProxyArg,
      toasts: ui.toasts,
      notify: ui.notify,
      dismissToast: ui.dismissToast,
      appUpdate: ui.appUpdate,
      appUpdateStatus: ui.appUpdateStatus,
      appUpdateError: ui.appUpdateError,
      appUpdateDialogOpen: ui.appUpdateDialogOpen,
      setAppUpdateDialogOpen: ui.setAppUpdateDialogOpen,
      checkAppUpdate: ui.checkAppUpdate,
      ignoreAppUpdate: ui.ignoreAppUpdate,
    }),
    [ui]
  );

  const workspaceValue = React.useMemo<WorkspaceContextValue>(
    () => ({
      isTauri,
      appVersion,
      loading,
      workspaceValid,
      catalog,
      sourceImagePath,
      setSourceImagePath,
      sourceScanResult,
      setSourceScanResult,
      scanningSource,
      scanSourceImage,
      toolboxEnabledMap,
      toolboxSelectionDirty,
      savingToolboxSelection,
      setToolboxItemEnabled,
      saveToolboxSelection,
      switchWorkspace,
      reloadCatalog,
      openImportForPath,
      openSnapshotFile,
      openEmbeddedSnapshot,
      outputDir,
      setOutputDir,
      helpFor,
    }),
    [
      isTauri,
      appVersion,
      loading,
      workspaceValid,
      catalog,
      sourceImagePath,
      sourceScanResult,
      scanningSource,
      scanSourceImage,
      toolboxEnabledMap,
      toolboxSelectionDirty,
      savingToolboxSelection,
      setToolboxItemEnabled,
      saveToolboxSelection,
      switchWorkspace,
      reloadCatalog,
      openImportForPath,
      openSnapshotFile,
      openEmbeddedSnapshot,
      outputDir,
      helpFor,
    ]
  );

  const profileValue = React.useMemo<ProfileContextValue>(
    () => ({
      profiles,
      profileName,
      profileMeta,
      isBuiltinProfile,
      baseProfile,
      profileData,
      profileYaml,
      dirty,
      saveProfile,
      mutateProfile,
      replaceProfileData,
      requestSwitchProfile,
      renameCurrentProfile,
      deleteCurrentProfile,
    }),
    [
      profiles,
      profileName,
      profileMeta,
      isBuiltinProfile,
      baseProfile,
      profileData,
      profileYaml,
      dirty,
      saveProfile,
      mutateProfile,
      replaceProfileData,
      requestSwitchProfile,
      renameCurrentProfile,
      deleteCurrentProfile,
    ]
  );

  const taskBuildValue = React.useMemo<TaskBuildContextValue>(
    () => ({
      tasks: tu.tasks,
      activeTaskId: tu.activeTaskId,
      activeBuildTaskId: tu.activeBuildTaskId,
      buildProgress: tu.buildProgress,
      setBuildProgress: tu.setBuildProgress,
      startElevatedBuild: tu.startElevatedBuild,
      selectedTaskId: tu.selectedTaskId,
      setSelectedTaskId: tu.setSelectedTaskId,
      runWorkflowTask: tu.runWorkflowTask,
      cancelTask: tu.cancelTask,
      cancelCheckUpdates: tu.cancelCheckUpdates,
      clearTaskLogs: tu.clearTaskLogs,
      uacHandoff: tu.uacHandoff,
      setUacHandoff: tu.setUacHandoff,
    }),
    [
      tu.tasks,
      tu.activeTaskId,
      tu.activeBuildTaskId,
      tu.buildProgress,
      tu.setBuildProgress,
      tu.startElevatedBuild,
      tu.selectedTaskId,
      tu.setSelectedTaskId,
      tu.runWorkflowTask,
      tu.cancelTask,
      tu.cancelCheckUpdates,
      tu.clearTaskLogs,
      tu.uacHandoff,
      tu.setUacHandoff,
    ]
  );

  const updateCenterValue = React.useMemo<UpdateCenterContextValue>(
    () => ({
      updateStatusMap: tu.updateStatusMap,
      checkingUpdates: tu.checkingUpdates,
      checkUpdates: tu.checkUpdates,
      updateCenter: tu.updateCenter,
      setUpdateCenterOpen: tu.setUpdateCenterOpen,
      runUpdateInCenter: tu.runUpdateInCenter,
      runUpdatesInCenter: tu.runUpdatesInCenter,
      markItemReplaced: tu.markItemReplaced,
      replaceTarget: tu.replaceTarget,
      setReplaceTarget: tu.setReplaceTarget,
    }),
    [
      tu.updateStatusMap,
      tu.checkingUpdates,
      tu.checkUpdates,
      tu.updateCenter,
      tu.setUpdateCenterOpen,
      tu.runUpdateInCenter,
      tu.runUpdatesInCenter,
      tu.markItemReplaced,
      tu.replaceTarget,
      tu.setReplaceTarget,
    ]
  );

  const value = React.useMemo<StudioContextValue>(
    () => ({
      ...uiValue,
      ...workspaceValue,
      ...profileValue,
      ...taskBuildValue,
      ...updateCenterValue,
    }),
    [uiValue, workspaceValue, profileValue, taskBuildValue, updateCenterValue]
  );

  return (
    <UiChromeContext.Provider value={uiValue}>
      <WorkspaceContext.Provider value={workspaceValue}>
        <ProfileContext.Provider value={profileValue}>
          <TaskBuildContext.Provider value={taskBuildValue}>
            <UpdateCenterContext.Provider value={updateCenterValue}>
              <StudioContext.Provider value={value}>{children}</StudioContext.Provider>
            </UpdateCenterContext.Provider>
          </TaskBuildContext.Provider>
        </ProfileContext.Provider>
      </WorkspaceContext.Provider>
    </UiChromeContext.Provider>
  );
}
