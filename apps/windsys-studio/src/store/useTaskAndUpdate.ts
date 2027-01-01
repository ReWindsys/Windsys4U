import * as React from 'react';
import { studioApi } from '../api/bridge';
import type {
  BuildProgressSnapshot,
  CatalogBundle,
  ProfileData,
  ReplaceTarget,
  SoftwareUpdateItem,
  StudioPrefs,
  TaskRecord,
  ToastItem,
  UacHandoffState,
  UpdateCenterSession,
} from '../types';
import { INITIAL_UPDATE_CENTER } from './storeTypes';

interface UseTaskAndUpdateDeps {
  isTauri: boolean;
  prefsRef: React.MutableRefObject<StudioPrefs>;
  catalogRef: React.MutableRefObject<CatalogBundle | null>;
  profileDataRef: React.MutableRefObject<ProfileData | null>;
  toolboxSelectionDirtyRef: React.MutableRefObject<boolean>;
  saveToolboxSelection: (opts?: { silent?: boolean }) => Promise<boolean>;
  reloadCatalog: () => Promise<void>;
  resolveEffectiveProxyArg: () => string | undefined;
  notify: (
    message: string,
    tone?: ToastItem['tone'],
    opts?: { durationMs?: number; action?: { label: string; onClick: () => void } }
  ) => void;
}

export function useTaskAndUpdateState(deps: UseTaskAndUpdateDeps) {
  const {
    isTauri,
    prefsRef,
    catalogRef,
    profileDataRef,
    toolboxSelectionDirtyRef,
    saveToolboxSelection,
    reloadCatalog,
    resolveEffectiveProxyArg,
    notify,
  } = deps;

  const [tasks, setTasks] = React.useState<TaskRecord[]>([]);
  const [selectedTaskId, setSelectedTaskId] = React.useState<string | null>(null);
  const [uacHandoff, setUacHandoff] = React.useState<UacHandoffState | null>(null);
  const [buildProgress, setBuildProgress] = React.useState<BuildProgressSnapshot | null>(null);

  const [updateStatusMap, setUpdateStatusMap] = React.useState<Record<string, SoftwareUpdateItem>>({});
  const [checkingUpdates, setCheckingUpdates] = React.useState<'none' | 'packs' | 'toolbox' | 'all'>('none');
  const [updateCenter, setUpdateCenter] = React.useState<UpdateCenterSession>(INITIAL_UPDATE_CENTER);
  const [replaceTarget, setReplaceTarget] = React.useState<ReplaceTarget | null>(null);

  const tasksRef = React.useRef(tasks);
  tasksRef.current = tasks;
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

  // Listen for streaming task events
  React.useEffect(() => {
    if (!isTauri) return;
    let disposed = false;
    let unLog: (() => void) | undefined;
    let unUpdate: (() => void) | undefined;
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
      .onUpdateEvent((ev) => {
        if (disposed) return;
        const payload = ev.event;
        switch (payload.type) {
          case 'check_item': {
            const parsed = payload.item;
            const key = `${parsed.kind}:${parsed.id}`;
            if (!checkItemsAccRef.current[ev.taskId]) checkItemsAccRef.current[ev.taskId] = [];
            checkItemsAccRef.current[ev.taskId].push(parsed);
            setUpdateStatusMap((prev) => ({ ...prev, [key]: parsed }));
            break;
          }
          case 'update_start': {
            const key = `${payload.kind}:${payload.id}`;
            setUpdateCenter((prev) =>
              prev.updatingTaskId === ev.taskId ? { ...prev, currentKey: key } : prev
            );
            break;
          }
          case 'update_ok': {
            const kind = payload.kind as 'pack' | 'toolbox';
            const id = payload.id;
            const detail = payload.detail;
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
            break;
          }
          case 'update_fail': {
            const kind = payload.kind as 'pack' | 'toolbox';
            const id = payload.id;
            const err = payload.error;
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
            break;
          }
          case 'check_summary':
            break;
        }
      })
      .then((fn) => {
        if (disposed) fn();
        else unUpdate = fn;
      })
      .catch(() => {});

    studioApi
      .onTaskLog((ev) => {
        if (disposed) return;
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
      unUpdate?.();
      unDone?.();
      unProg?.();
    };
  }, [isTauri, notify, prefsRef, reloadCatalog]);

  const runWorkflowTask = React.useCallback(
    async (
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
    [catalogRef, isTauri, profileDataRef, resolveEffectiveProxyArg, runWorkflowTask, saveToolboxSelection, toolboxSelectionDirtyRef]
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
    [saveToolboxSelection, startUpdateCenterBatch, toolboxSelectionDirtyRef]
  );

  const runUpdateInCenter = React.useCallback(
    async (kind: 'pack' | 'toolbox', ids: string[]) => {
      await runUpdatesInCenter([{ kind, ids }]);
    },
    [runUpdatesInCenter]
  );

  const markItemReplaced = React.useCallback((kind: 'pack' | 'toolbox', id: string, fileName?: string) => {
    const key = `${kind}:${id}`;
    const verLabel = fileName || '手动替换';
    const skipReason = `已手动替换（${verLabel}），跳过自动更新检查；如需恢复在线更新请点击「重新拉取」`;
    setUpdateStatusMap((prev) => {
      const cur = prev[key];
      return {
        ...prev,
        [key]: {
          id,
          name: cur?.name,
          kind,
          category: 'skipped',
          updatable: cur?.updatable ?? true,
          hasUpdate: false,
          status: 'local_only',
          reason: skipReason,
          localVersion: verLabel,
          remoteVersion: cur?.remoteVersion || '',
          localFile: kind === 'pack' ? fileName : cur?.localFile,
          localAvailable: true,
          localSource: kind === 'pack' ? 'pack' : 'cache',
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
              category: 'skipped',
              status: 'local_only',
              localVersion: verLabel,
              localAvailable: true,
              localSource: kind === 'pack' ? 'pack' : 'cache',
              error: '',
              reason: skipReason,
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

  return {
    tasks,
    setTasks,
    tasksRef,
    pendingUpdateQueueRef,
    selectedTaskId,
    setSelectedTaskId,
    uacHandoff,
    setUacHandoff,
    buildProgress,
    setBuildProgress,
    activeTaskId,
    activeBuildTaskId,
    startElevatedBuild,
    runWorkflowTask,
    cancelTask,
    cancelCheckUpdates,
    clearTaskLogs,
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
  };
}
