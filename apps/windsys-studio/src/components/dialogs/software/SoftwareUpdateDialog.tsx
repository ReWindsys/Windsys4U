import * as React from 'react';
import {
  CheckCircle2,
  Download,
  ExternalLink,
  RefreshCw,
  Square,
  Terminal,
  UploadCloud,
  AlertTriangle,
} from 'lucide-react';
import { studioApi } from '../../../api/bridge';
import { useStudio } from '../../../store/studioStore';
import type { SoftwareUpdateItem } from '../../../types';
import {
  AlertBanner,
  Badge,
  Button,
  Checkbox,
  CollapsibleGroup,
  Dialog,
  DialogBody,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '../../ui';

export function SoftwareUpdateDialog() {
  const s = useStudio();
  const uc = s.updateCenter;
  const [selectedKeys, setSelectedKeys] = React.useState<Set<string>>(new Set());

  const availItems = React.useMemo(
    () =>
      uc.items.filter(
        (x) =>
          x.category === 'update_available' &&
          !uc.updatedKeys.includes(`${x.kind}:${x.id}`) &&
          !( `${x.kind}:${x.id}` in uc.failedMap )
      ),
    [uc.failedMap, uc.items, uc.updatedKeys]
  );

  const updatedItems = React.useMemo(
    () => uc.items.filter((x) => uc.updatedKeys.includes(`${x.kind}:${x.id}`)),
    [uc.items, uc.updatedKeys]
  );

  const latestItems = React.useMemo(
    () =>
      uc.items.filter(
        (x) =>
          x.category === 'up_to_date' &&
          !uc.updatedKeys.includes(`${x.kind}:${x.id}`) &&
          !( `${x.kind}:${x.id}` in uc.failedMap )
      ),
    [uc.failedMap, uc.items, uc.updatedKeys]
  );

  const cannotItems = React.useMemo(
    () =>
      uc.items.filter(
        (x) =>
          !uc.updatedKeys.includes(`${x.kind}:${x.id}`) &&
          (x.category === 'cannot_update' || `${x.kind}:${x.id}` in uc.failedMap)
      ),
    [uc.failedMap, uc.items, uc.updatedKeys]
  );

  const skippedItems = React.useMemo(
    () => uc.items.filter((x) => x.category === 'skipped'),
    [uc.items]
  );

  const isItemEnabledInStep5 = React.useCallback(
    (it: SoftwareUpdateItem): boolean => {
      if (it.kind === 'pack') {
        const cfg = s.profileData?.packs[it.id] as { enabled?: boolean } | undefined;
        if (cfg && typeof cfg.enabled === 'boolean') return cfg.enabled;
        const meta = s.catalog?.packs.packs.find((pk) => pk.id === it.id);
        return meta ? Boolean(meta.defaultEnabled) : true;
      }
      if (it.id in s.toolboxEnabledMap) {
        return Boolean(s.toolboxEnabledMap[it.id]);
      }
      const meta = s.catalog?.toolbox.tools.find((t) => t.id === it.id);
      return meta ? Boolean(meta.enabled) : true;
    },
    [s.catalog, s.profileData, s.toolboxEnabledMap]
  );

  const availItemsRef = React.useRef(availItems);
  availItemsRef.current = availItems;
  const isItemEnabledRef = React.useRef(isItemEnabledInStep5);
  isItemEnabledRef.current = isItemEnabledInStep5;

  React.useEffect(() => {
    if (uc.open) {
      setSelectedKeys(
        new Set(
          availItemsRef.current
            .filter((x) => isItemEnabledRef.current(x))
            .map((x) => `${x.kind}:${x.id}`)
        )
      );
    }
  }, [uc.checkedAt, uc.open]);

  const activeTask = uc.updatingTaskId
    ? s.tasks.find((t) => t.id === uc.updatingTaskId) || null
    : null;
  const doneCount = uc.targetKeys.filter(
    (k) => uc.updatedKeys.includes(k) || k in uc.failedMap
  ).length;
  const totalCount = uc.targetKeys.length;
  const currentItem = uc.currentKey
    ? uc.items.find((x) => `${x.kind}:${x.id}` === uc.currentKey)
    : null;

  const isBusy = Boolean(uc.updatingTaskId);
  const isCancelling = isBusy && activeTask?.status === 'cancelled';
  const selectedAvailCount = availItems.filter((x) =>
    selectedKeys.has(`${x.kind}:${x.id}`)
  ).length;
  const scopeLabel =
    uc.scope === 'packs'
      ? '核心软件包与运行库'
      : uc.scope === 'toolbox'
      ? 'WindsysTool 工具箱'
      : '全部软件与工具箱';

  const canReplaceItem = (it: SoftwareUpdateItem) => {
    if (it.kind === 'pack') return it.id !== 'windsystool';
    const meta = s.catalog?.toolbox.tools.find((t) => t.id === it.id);
    return meta ? meta.sourceType !== 'built_in_script' : false;
  };

  const toggleKey = (key: string, checked: boolean) => {
    setSelectedKeys((prev) => {
      const next = new Set(prev);
      if (checked) next.add(key);
      else next.delete(key);
      return next;
    });
  };

  const runSelectedUpdates = async () => {
    const packIds = availItems
      .filter((x) => x.kind === 'pack' && selectedKeys.has(`pack:${x.id}`))
      .map((x) => x.id);
    const toolIds = availItems
      .filter((x) => x.kind === 'toolbox' && selectedKeys.has(`toolbox:${x.id}`))
      .map((x) => x.id);
    const batches: Array<{ kind: 'pack' | 'toolbox'; ids: string[] }> = [];
    if (packIds.length > 0) batches.push({ kind: 'pack', ids: packIds });
    if (toolIds.length > 0) batches.push({ kind: 'toolbox', ids: toolIds });
    if (batches.length > 0) {
      await s.runUpdatesInCenter(batches);
    }
  };

  const renderVersionPair = (it: SoftwareUpdateItem) => {
    const loc = it.localVersion || '本地缺失';
    const rem = it.remoteVersion || '远端新版';
    return (
      <span className="font-mono text-[11px] text-fg-secondary tabular-nums">
        {loc} → <strong className="text-fg">{rem}</strong>
      </span>
    );
  };

  return (
    <Dialog open={uc.open} onOpenChange={(o) => !o && !isBusy && s.setUpdateCenterOpen(false)}>
      <DialogContent
        className="flex max-h-[86vh] w-[min(760px,94vw)] flex-col overflow-hidden"
        onInteractOutside={(e) => isBusy && e.preventDefault()}
        onEscapeKeyDown={(e) => isBusy && e.preventDefault()}
      >
        <DialogHeader>
          <DialogTitle className="flex items-center gap-2">
            <span>软件更新中心</span>
            <Badge variant="info">{scopeLabel}</Badge>
          </DialogTitle>
          <DialogDescription>
            上次检查时间：{uc.checkedAt || '—'} · 共检查 {uc.items.length} 项组件（可在本窗口内独立执行更新）
          </DialogDescription>
        </DialogHeader>

        <DialogBody className="min-h-0 flex-1 overflow-y-auto gap-3">
          {/* Summary KPI strip */}
          <div className="grid grid-cols-2 gap-2 sm:grid-cols-4">
            <div className="rounded-[7px] border border-border bg-subtle px-3 py-2">
              <div className="text-[11px] text-fg-muted">有可用更新</div>
              <div className="text-[16px] font-semibold text-warning tabular-nums">{availItems.length}</div>
            </div>
            <div className="rounded-[7px] border border-border bg-subtle px-3 py-2">
              <div className="text-[11px] text-fg-muted">本次已更新</div>
              <div className="text-[16px] font-semibold text-success tabular-nums">{updatedItems.length}</div>
            </div>
            <div className="rounded-[7px] border border-border bg-subtle px-3 py-2">
              <div className="text-[11px] text-fg-muted">已是最新</div>
              <div className="text-[16px] font-semibold text-fg tabular-nums">{latestItems.length}</div>
            </div>
            <div className="rounded-[7px] border border-border bg-subtle px-3 py-2">
              <div className="text-[11px] text-fg-muted">无法更新 / 已跳过</div>
              <div className="text-[16px] font-semibold text-fg-secondary tabular-nums">
                {cannotItems.length} / {skippedItems.length}
              </div>
            </div>
          </div>

          {/* Active update native <progress> panel */}
          {isBusy && (
            <div
              role="status"
              aria-live="polite"
              className="flex flex-col gap-2 rounded-[8px] border border-primary/35 bg-primary-soft/60 p-3"
            >
              <div className="flex items-center justify-between gap-2 text-[12px]">
                <span className="font-semibold text-fg truncate">
                  {isCancelling
                    ? '正在中止更新…'
                    : `正在更新：${currentItem?.name || uc.currentKey || '准备中…'}`}
                </span>
                <div className="flex shrink-0 items-center gap-2">
                  <span className="font-mono text-[11px] text-fg-secondary tabular-nums">
                    已完成 {doneCount} / {Math.max(1, totalCount)}
                  </span>
                  <Button
                    size="sm"
                    variant="danger"
                    disabled={isCancelling}
                    onClick={() => uc.updatingTaskId && s.cancelTask(uc.updatingTaskId)}
                  >
                    <Square className="h-3 w-3 fill-current" />
                    {isCancelling ? '中止中…' : '中止'}
                  </Button>
                </div>
              </div>
              <progress
                className="studio-progress"
                aria-label="软件更新进度"
                max={Math.max(1, totalCount)}
                value={doneCount > 0 ? doneCount : undefined}
              />
              {activeTask?.lastLine && (
                <div className="truncate font-mono text-[11px] text-fg-muted">
                  {activeTask.lastLine}
                </div>
              )}
            </div>
          )}

          {/* Group 1: Updated in this session */}
          {updatedItems.length > 0 && (
            <CollapsibleGroup
              title="本次已更新完成"
              count={updatedItems.length}
              defaultOpen
              className="rounded-[7px] border border-success/35 overflow-clip"
            >
              <div className="divide-y divide-border bg-surface">
                {updatedItems.map((it) => (
                  <div key={`${it.kind}:${it.id}`} className="flex items-center justify-between gap-3 px-3.5 py-2 text-[12.5px]">
                    <div className="flex min-w-0 items-center gap-2">
                      <CheckCircle2 className="h-4 w-4 shrink-0 text-success" />
                      <span className="truncate font-medium text-fg">{it.name || it.id}</span>
                      <Badge variant="success">已更新</Badge>
                    </div>
                    <span className="shrink-0 font-mono text-[11px] text-fg-muted tabular-nums">
                      {it.remoteVersion || it.localVersion || '最新'}
                    </span>
                  </div>
                ))}
              </div>
            </CollapsibleGroup>
          )}

          {/* Group 2: Available Updates */}
          <CollapsibleGroup
            title="有可用更新"
            count={availItems.length}
            defaultOpen
            className="rounded-[7px] border border-border overflow-clip"
          >
            {availItems.length === 0 ? (
              <div className="bg-surface px-3.5 py-3 text-[12px] text-fg-muted">
                当前没有待更新的组件。
              </div>
            ) : (
              <div className="divide-y divide-border bg-surface">
                <div className="flex items-center justify-between bg-subtle/60 px-3.5 py-1.5 text-[11.5px] text-fg-secondary">
                  <label className="flex items-center gap-2 cursor-pointer">
                    <Checkbox
                      checked={
                        availItems.length > 0 &&
                        availItems.every((x) => selectedKeys.has(`${x.kind}:${x.id}`))
                      }
                      onCheckedChange={(c) => {
                        if (c === true) {
                          setSelectedKeys(new Set(availItems.map((x) => `${x.kind}:${x.id}`)));
                        } else {
                          setSelectedKeys(new Set());
                        }
                      }}
                    />
                    全选可更新项 ({availItems.length})
                  </label>
                </div>
                {availItems.map((it) => {
                  const key = `${it.kind}:${it.id}`;
                  return (
                    <div key={key} className="flex items-center justify-between gap-3 px-3.5 py-2 text-[12.5px]">
                      <div className="flex min-w-0 items-center gap-2.5">
                        <Checkbox
                          checked={selectedKeys.has(key)}
                          disabled={isBusy}
                          onCheckedChange={(c) => toggleKey(key, c === true)}
                        />
                        <div className="min-w-0">
                          <div className="flex items-center gap-1.5">
                            <span className="truncate font-medium text-fg">{it.name || it.id}</span>
                            <Badge variant="neutral">{it.kind === 'pack' ? '核心包' : '工具箱'}</Badge>
                            {!isItemEnabledInStep5(it) && (
                              <Badge variant="neutral">未启用</Badge>
                            )}
                          </div>
                          <div>{renderVersionPair(it)}</div>
                        </div>
                      </div>
                      <Button
                        size="sm"
                        variant="primary"
                        disabled={isBusy}
                        onClick={() => s.runUpdateInCenter(it.kind, [it.id])}
                      >
                        <Download className="h-3.5 w-3.5" />
                        更新
                      </Button>
                    </div>
                  );
                })}
              </div>
            )}
          </CollapsibleGroup>

          {/* Group 3: Up-to-date */}
          <CollapsibleGroup
            title="已是最新（含本地与远端版本号）"
            count={latestItems.length}
            defaultOpen={availItems.length === 0}
            className="rounded-[7px] border border-border overflow-clip"
          >
            {latestItems.length === 0 ? (
              <div className="bg-surface px-3.5 py-3 text-[12px] text-fg-muted">
                本次范围暂无在线确认最新的组件。
              </div>
            ) : (
              <div className="divide-y divide-border bg-surface">
                {latestItems.map((it) => (
                  <div key={`${it.kind}:${it.id}`} className="flex items-center justify-between gap-3 px-3.5 py-2 text-[12.5px]">
                    <div className="flex min-w-0 items-center gap-2">
                      <span className="truncate font-medium text-fg">{it.name || it.id}</span>
                      <Badge variant="success">最新</Badge>
                    </div>
                    <div className="flex shrink-0 items-center gap-2.5">
                      <span className="font-mono text-[11px] text-fg-secondary tabular-nums">
                        {it.remoteVersion || it.localVersion || '—'}
                      </span>
                      <Button
                        size="sm"
                        variant="ghost"
                        disabled={isBusy}
                        onClick={() => s.runUpdateInCenter(it.kind, [it.id])}
                      >
                        重拉
                      </Button>
                    </div>
                  </div>
                ))}
              </div>
            )}
          </CollapsibleGroup>

          {/* Group 4: Cannot auto-update / failed */}
          {cannotItems.length > 0 && (
            <CollapsibleGroup
              title="无法自动更新 / 检测或更新失败"
              count={cannotItems.length}
              defaultOpen
              className="rounded-[7px] border border-danger/35 overflow-clip"
            >
              <div className="divide-y divide-border bg-surface">
                {cannotItems.map((it) => {
                  const key = `${it.kind}:${it.id}`;
                  const errText = uc.failedMap[key] || it.reason || it.error || '无法自动更新';
                  const manualUrl = it.manualDownloadUrl || '';
                  return (
                    <div key={key} className="flex flex-wrap items-center justify-between gap-2.5 px-3.5 py-2.5 text-[12px]">
                      <div className="min-w-0 flex-1">
                        <div className="flex flex-wrap items-center gap-1.5">
                          <AlertTriangle className="h-3.5 w-3.5 shrink-0 text-danger" />
                          <span className="truncate font-medium text-fg">{it.name || it.id}</span>
                          <Badge variant="danger">
                            {key in uc.failedMap
                              ? '更新失败'
                              : it.status === 'check_failed'
                              ? '检测失败'
                              : '无法自动更新'}
                          </Badge>
                          {it.localAvailable !== undefined && (
                            <Badge variant={it.localAvailable ? 'success' : 'warning'}>
                              {it.localAvailable
                                ? `本地已有旧版${it.localVersion ? ` (${it.localVersion})` : ''}`
                                : '本地无文件'}
                            </Badge>
                          )}
                        </div>
                        <div className="mt-0.5 break-words text-[11px] text-fg-muted">{errText}</div>
                      </div>
                      <div className="flex shrink-0 items-center gap-1.5">
                        {manualUrl.startsWith('https://') && (
                          <Button
                            size="sm"
                            variant="ghost"
                            onClick={() => studioApi.openExternalUrl(manualUrl).catch(() => {})}
                          >
                            <ExternalLink className="h-3.5 w-3.5" />
                            下载页
                          </Button>
                        )}
                        {canReplaceItem(it) && (
                          <Button
                            size="sm"
                            variant="secondary"
                            onClick={() =>
                              s.setReplaceTarget({
                                kind: it.kind,
                                id: it.id,
                                errorHint: errText,
                              })
                            }
                          >
                            <UploadCloud className="h-3.5 w-3.5" />
                            手动替换
                          </Button>
                        )}
                      </div>
                    </div>
                  );
                })}
              </div>
            </CollapsibleGroup>
          )}

          {/* Group 5: Skipped */}
          {skippedItems.length > 0 && (
            <CollapsibleGroup
              title="跳过检查更新（手动替换 / 本地内置 / 未启用 / 脚本）"
              count={skippedItems.length}
              defaultOpen={false}
              className="rounded-[7px] border border-border overflow-clip"
            >
              <div className="divide-y divide-border bg-surface">
                {skippedItems.map((it) => (
                  <div key={`${it.kind}:${it.id}`} className="flex items-center justify-between gap-3 px-3.5 py-2 text-[12px]">
                    <div className="min-w-0">
                      <div className="flex items-center gap-1.5">
                        <span className="truncate font-medium text-fg">{it.name || it.id}</span>
                        <Badge variant="neutral">
                          {it.reason?.includes('手动替换') ? '已手动替换' : '已跳过'}
                        </Badge>
                      </div>
                      <div className="truncate text-[11px] text-fg-muted">{it.reason || '无在线更新源'}</div>
                    </div>
                    <div className="flex shrink-0 items-center gap-1.5">
                      {it.updatable && (
                        <Button
                          size="sm"
                          variant="ghost"
                          disabled={isBusy}
                          onClick={() => s.runUpdateInCenter(it.kind, [it.id])}
                        >
                          <Download className="h-3.5 w-3.5" />
                          恢复在线版
                        </Button>
                      )}
                      {canReplaceItem(it) && (
                        <Button
                          size="sm"
                          variant="ghost"
                          onClick={() => s.setReplaceTarget({ kind: it.kind, id: it.id })}
                        >
                          手动替换
                        </Button>
                      )}
                    </div>
                  </div>
                ))}
              </div>
            </CollapsibleGroup>
          )}

          {Object.keys(uc.failedMap).length > 0 && (
            <AlertBanner tone="danger">
              部分组件自动更新失败，请点击对应项右侧的「手动替换」选择本地安装包完成封装或更新。
            </AlertBanner>
          )}
        </DialogBody>

        <DialogFooter className="justify-between sm:justify-between">
          <div className="flex items-center gap-1.5">
            <Button
              size="sm"
              variant="ghost"
              disabled={isBusy || s.checkingUpdates !== 'none'}
              onClick={() => {
                s.setUpdateCenterOpen(false);
                s.checkUpdates(uc.scope);
              }}
            >
              <RefreshCw className="h-3.5 w-3.5" />
              重新检查
            </Button>
            <Button
              size="sm"
              variant="ghost"
              onClick={() => {
                s.setUpdateCenterOpen(false);
                s.setActiveView('tasks');
              }}
            >
              <Terminal className="h-3.5 w-3.5" />
              查看完整日志
            </Button>
          </div>
          <div className="flex items-center gap-2">
            <Button variant="secondary" disabled={isBusy} onClick={() => s.setUpdateCenterOpen(false)}>
              关闭
            </Button>
            {availItems.length > 0 && (
              <Button
                variant="primary"
                disabled={isBusy || selectedAvailCount === 0}
                onClick={runSelectedUpdates}
              >
                <Download className="h-3.5 w-3.5" />
                更新已勾选 ({selectedAvailCount})
              </Button>
            )}
          </div>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
