import * as React from 'react';
import { ChevronDown, Copy, Trash2, LayoutGrid } from 'lucide-react';
import { useStudio } from '../../store/studioStore';
import { cn, copyToClipboard } from '../../lib/utils';
import type { ScannedAppxPackage } from '../../types';
import { WorkspaceHeader } from '../../components/shell/WorkspaceHeader';
import { InspectorPanel } from '../../components/shell/InspectorPanel';
import {
  Badge,
  Button,
  Checkbox,
  CollapsibleGroup,
  ContextMenu,
  ContextMenuContent,
  ContextMenuItem,
  ContextMenuSeparator,
  ContextMenuTrigger,
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
  EmptyState,
  HelpTip,
  SearchInput,
  SegmentedTabsList,
  SegmentedTabsTrigger,
  Switch,
  Tabs,
  Textarea,
} from '../../components/ui';

interface UnifiedAppxRow {
  id: string;
  name: string;
  group: 'discovered' | 'recommended_keep' | 'system_inbox' | 'bloat_and_ai';
  description: string;
  isUnknown: boolean;
  kept: boolean;
  present: boolean;
  version?: string;
}

const GROUP_META: Array<[UnifiedAppxRow['group'], string]> = [
  ['discovered', '本镜像新发现（取消勾选自动加入 extraRemoveList）'],
  ['recommended_keep', '核心与编解码依赖（强烈建议保留）'],
  ['system_inbox', '系统常用内置应用（按需保留）'],
  ['bloat_and_ai', '冗余资讯、推广与 AI 包（默认移除）'],
];

export function AppxStep() {
  const s = useStudio();
  const p = s.profileData;
  const catalogApps = s.catalog?.appx.apps || [];
  const scan = s.sourceScanResult;

  const [search, setSearch] = React.useState('');
  const [filterMode, setFilterMode] = React.useState<'all' | 'keep' | 'remove' | 'unknown'>('all');
  const [onlyPresent, setOnlyPresent] = React.useState(true);
  const [selectedId, setSelectedId] = React.useState<string | null>(null);
  const searchRef = React.useRef<HTMLInputElement>(null);

  const keptSet = React.useMemo(() => {
    if (!p) return new Set<string>();
    if (p.appx.mode === 'keep_selected' || Array.isArray(p.appx.keepList)) {
      return new Set((p.appx.keepList || []).map((x) => x.toLowerCase()));
    }
    const rem = new Set((p.appx.removeList || []).map((x) => x.toLowerCase()));
    return new Set(
      catalogApps.filter((a) => !rem.has(a.id.toLowerCase())).map((a) => a.id.toLowerCase())
    );
  }, [catalogApps, p]);

  const extraSet = React.useMemo(
    () => new Set((p?.appx.extraRemoveList || []).map((x) => x.toLowerCase())),
    [p?.appx.extraRemoveList]
  );

  const presentMap = React.useMemo(() => {
    const map = new Map<string, ScannedAppxPackage>();
    if (scan) {
      for (const pk of scan.packages) map.set(pk.id.toLowerCase(), pk);
    }
    return map;
  }, [scan]);

  const allRows = React.useMemo<UnifiedAppxRow[]>(() => {
    const rows: UnifiedAppxRow[] = [];
    if (scan) {
      for (const u of scan.unknownPackages) {
        rows.push({
          id: u.id,
          name: u.id,
          group: 'discovered',
          description: '在当前源镜像中检测到、尚未收录进静态目录的应用；默认勾选保留，取消勾选后将自动加入 extraRemoveList 在构建时移除。',
          isUnknown: true,
          kept: !extraSet.has(u.id.toLowerCase()),
          present: true,
          version: u.version,
        });
      }
    }
    for (const a of catalogApps) {
      const hit = presentMap.get(a.id.toLowerCase());
      rows.push({
        id: a.id,
        name: a.name,
        group: a.group,
        description: a.description,
        isUnknown: false,
        kept: keptSet.has(a.id.toLowerCase()),
        present: !scan || Boolean(hit),
        version: hit?.version,
      });
    }
    return rows;
  }, [catalogApps, extraSet, keptSet, presentMap, scan]);

  const counts = React.useMemo(() => {
    const scoped = scan ? allRows.filter((r) => r.present) : allRows;
    const keep = scoped.filter((r) => r.kept).length;
    return {
      keep,
      remove: Math.max(0, scoped.length - keep),
      unknown: scan ? scan.unknownPackages.length : 0,
    };
  }, [allRows, scan]);

  const filteredRows = React.useMemo(() => {
    const q = search.trim().toLowerCase();
    return allRows.filter((r) => {
      if (filterMode === 'keep' && !r.kept) return false;
      if (filterMode === 'remove' && r.kept) return false;
      if (filterMode === 'unknown' && !r.isUnknown) return false;
      if (q) {
        return (
          r.name.toLowerCase().includes(q) ||
          r.id.toLowerCase().includes(q) ||
          r.description.toLowerCase().includes(q)
        );
      }
      return true;
    });
  }, [allRows, filterMode, search]);

  const visibleSelectable = React.useMemo(
    () => (scan && onlyPresent ? filteredRows.filter((r) => r.present) : filteredRows),
    [filteredRows, onlyPresent, scan]
  );

  React.useEffect(() => {
    if (!selectedId && visibleSelectable.length > 0) {
      setSelectedId(visibleSelectable[0].id);
    }
  }, [selectedId, visibleSelectable]);

  const toggleRow = React.useCallback(
    (row: UnifiedAppxRow, nextKept?: boolean) => {
      const target = nextKept !== undefined ? nextKept : !row.kept;
      s.mutateProfile((d) => {
        d.appx.mode = 'keep_selected';
        if (row.isUnknown) {
          const list = (d.appx.extraRemoveList || []).filter(
            (x) => x.toLowerCase() !== row.id.toLowerCase()
          );
          if (!target) list.push(row.id);
          d.appx.extraRemoveList = list;
        } else {
          const baseList = Array.isArray(d.appx.keepList)
            ? d.appx.keepList
            : catalogApps.filter((a) => keptSet.has(a.id.toLowerCase())).map((a) => a.id);
          const filtered = baseList.filter((x) => x.toLowerCase() !== row.id.toLowerCase());
          if (target) filtered.push(row.id);
          d.appx.keepList = filtered;
        }
      });
    },
    [catalogApps, keptSet, s]
  );

  React.useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (s.activeView !== 'appx') return;
      const tag = (e.target as HTMLElement)?.tagName;
      if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT') return;
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'f') {
        e.preventDefault();
        searchRef.current?.focus();
        return;
      }
      if (!visibleSelectable.length) return;
      const idx = visibleSelectable.findIndex((x) => x.id === selectedId);
      if (e.key === 'ArrowDown') {
        e.preventDefault();
        setSelectedId(visibleSelectable[Math.min(visibleSelectable.length - 1, idx + 1)].id);
      } else if (e.key === 'ArrowUp') {
        e.preventDefault();
        setSelectedId(visibleSelectable[Math.max(0, idx <= 0 ? 0 : idx - 1)].id);
      } else if (e.key === ' ' && selectedId) {
        const cur = visibleSelectable.find((x) => x.id === selectedId);
        if (cur) {
          e.preventDefault();
          toggleRow(cur);
        }
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [s.activeView, selectedId, toggleRow, visibleSelectable]);

  if (!p) return null;

  const applyPreset = (ids: string[], clearUnknowns = false) => {
    s.mutateProfile((d) => {
      d.appx.mode = 'keep_selected';
      d.appx.keepList = ids;
      if (clearUnknowns && scan) {
        const unk = new Set(scan.unknownPackages.map((u) => u.id.toLowerCase()));
        d.appx.extraRemoveList = (d.appx.extraRemoveList || []).filter(
          (x) => !unk.has(x.toLowerCase())
        );
      }
    });
    s.notify(`已应用预设（保留 ${ids.length} 项目录应用）`, 'success');
  };

  const selectedRow = allRows.find((r) => r.id === selectedId) || null;
  const absentRows = scan && onlyPresent ? filteredRows.filter((r) => !r.present) : [];

  const renderRow = (r: UnifiedAppxRow) => {
    const isSel = selectedId === r.id;
    return (
      <ContextMenu key={r.id}>
        <ContextMenuTrigger asChild>
          <tr
            aria-selected={isSel}
            onClick={() => setSelectedId(r.id)}
            className={cn(
              'h-9 cursor-pointer border-b border-border/70 transition-colors duration-100',
              isSel ? 'bg-selected' : 'hover:bg-hover/55',
              !r.present && 'opacity-60'
            )}
          >
            <td
              className="w-10 px-3 text-center"
              onClick={(e) => e.stopPropagation()}
            >
              <Checkbox
                checked={r.kept}
                aria-label={`保留 ${r.name}`}
                onCheckedChange={(c) => toggleRow(r, c === true)}
              />
            </td>
            <td className="w-[34%] px-2 font-medium text-fg">
              <div className="flex items-center gap-1.5 truncate">
                <span className="truncate">{r.name}</span>
                {r.isUnknown && <Badge variant="info">新发现</Badge>}
              </div>
            </td>
            <td className="hidden w-[30%] truncate px-2 font-mono text-[11.5px] text-fg-muted lg:table-cell">
              {r.id}
            </td>
            <td className="w-[132px] px-3 text-right font-mono text-[11px] text-fg-secondary tabular-nums whitespace-nowrap">
              {r.version ? `v${r.version}` : '—'}
            </td>
            <td className="w-[88px] pr-3.5 pl-1.5 text-right">
              {!scan ? (
                <Badge variant="outline">静态目录</Badge>
              ) : r.present ? (
                <Badge variant="success">镜像包含</Badge>
              ) : (
                <Badge variant="neutral">未包含</Badge>
              )}
            </td>
          </tr>
        </ContextMenuTrigger>
        <ContextMenuContent>
          <ContextMenuItem onSelect={() => toggleRow(r)}>
            {r.kept ? '设为移除此应用' : '设为保留此应用'}
          </ContextMenuItem>
          <ContextMenuSeparator />
          <ContextMenuItem
            onSelect={async () => {
              await copyToClipboard(r.id);
              s.notify(`已复制包 ID: ${r.id}`, 'success');
            }}
          >
            <Copy className="h-3.5 w-3.5" />
            复制包 ID
          </ContextMenuItem>
          <ContextMenuItem
            onSelect={async () => {
              await copyToClipboard(r.name);
              s.notify(`已复制名称: ${r.name}`, 'success');
            }}
          >
            复制应用名称
          </ContextMenuItem>
          <ContextMenuItem
            onSelect={() => {
              setSelectedId(r.id);
              s.setInspectorOpen(true);
            }}
          >
            在详情面板中查看
          </ContextMenuItem>
        </ContextMenuContent>
      </ContextMenu>
    );
  };

  return (
    <div className="flex h-full min-h-0 flex-col">
      <WorkspaceHeader
        title="4. 预装 UWP 应用"
        badge={
          <div className="flex items-center gap-1.5">
            <Badge variant="success">保留 {counts.keep}</Badge>
            <Badge variant="warning">移除 {counts.remove}</Badge>
            {counts.unknown > 0 && <Badge variant="info">新发现 {counts.unknown}</Badge>}
          </div>
        }
        showInspectorToggle
        inspectorOpen={s.inspectorOpen}
        onToggleInspector={() => s.setInspectorOpen(!s.inspectorOpen)}
        actions={
          <>
            {!scan && !s.sourceImagePath.trim() && (
              <Button size="sm" variant="secondary" onClick={() => s.setActiveView('source')}>
                去导入源镜像
              </Button>
            )}
            <DropdownMenu>
              <DropdownMenuTrigger asChild>
                <Button size="sm" variant="outline">
                  预设
                  <ChevronDown className="h-3.5 w-3.5" />
                </Button>
              </DropdownMenuTrigger>
              <DropdownMenuContent align="end">
                <DropdownMenuItem
                  onSelect={() =>
                    applyPreset(catalogApps.filter((a) => a.defaultKeepStandard).map((a) => a.id))
                  }
                >
                  标准 Pro 预设
                </DropdownMenuItem>
                <DropdownMenuItem
                  onSelect={() =>
                    applyPreset(catalogApps.filter((a) => a.defaultKeepLtsc).map((a) => a.id))
                  }
                >
                  类 LTSC 预设
                </DropdownMenuItem>
                <DropdownMenuItem
                  onSelect={() =>
                    applyPreset(catalogApps.filter((a) => a.group === 'recommended_keep').map((a) => a.id))
                  }
                >
                  仅保留核心依赖
                </DropdownMenuItem>
                <DropdownMenuItem
                  onSelect={() =>
                    applyPreset(catalogApps.map((a) => a.id), true)
                  }
                >
                  全部保留
                </DropdownMenuItem>
              </DropdownMenuContent>
            </DropdownMenu>
          </>
        }
      />

      <div className="flex min-h-0 flex-1 overflow-hidden">
        {/* Main full-height dense table */}
        <div className="flex min-w-0 flex-1 flex-col">
          {/* Toolbar */}
          <div className="flex flex-wrap items-center justify-between gap-2.5 border-b border-border bg-surface px-3.5 py-2">
            <div className="flex flex-wrap items-center gap-2.5">
              <Tabs value={filterMode} onValueChange={(v) => setFilterMode(v as typeof filterMode)}>
                <SegmentedTabsList>
                  <SegmentedTabsTrigger value="all">全部</SegmentedTabsTrigger>
                  <SegmentedTabsTrigger value="keep">已保留</SegmentedTabsTrigger>
                  <SegmentedTabsTrigger value="remove">将移除</SegmentedTabsTrigger>
                  <SegmentedTabsTrigger value="unknown">
                    新发现{counts.unknown > 0 ? ` (${counts.unknown})` : ''}
                  </SegmentedTabsTrigger>
                </SegmentedTabsList>
              </Tabs>
              {scan && (
                <label className="flex items-center gap-1.5 text-[12px] text-fg-secondary cursor-pointer">
                  <Switch checked={onlyPresent} onCheckedChange={setOnlyPresent} />
                  仅显示当前镜像存在
                </label>
              )}
            </div>
            <SearchInput
              ref={searchRef}
              value={search}
              onChange={setSearch}
              placeholder="搜索名称或包 ID (Ctrl+F)…"
              className="w-[230px]"
            />
          </div>

          <div className="flex-1 overflow-y-auto">
            {visibleSelectable.length === 0 && absentRows.length === 0 ? (
              <div className="p-6">
                <EmptyState
                  icon={<LayoutGrid className="h-7 w-7" strokeWidth={1.5} />}
                  title="没有匹配的 UWP 应用"
                  description="调整搜索关键词或筛选标签即可恢复完整清单。"
                  action={
                    <Button
                      size="sm"
                      variant="secondary"
                      onClick={() => {
                        setSearch('');
                        setFilterMode('all');
                      }}
                    >
                      清除筛选
                    </Button>
                  }
                />
              </div>
            ) : (
              <div>
                {GROUP_META.map(([gKey, gTitle]) => {
                  const items = visibleSelectable.filter((r) => r.group === gKey);
                  if (!items.length) return null;
                  return (
                    <CollapsibleGroup key={gKey} title={gTitle} count={items.length} defaultOpen>
                      <table className="w-full table-fixed border-collapse text-left text-[12.5px]">
                        <tbody>{items.map(renderRow)}</tbody>
                      </table>
                    </CollapsibleGroup>
                  );
                })}

                {absentRows.length > 0 && (
                  <CollapsibleGroup
                    title="当前镜像未包含的历史目录项（跨版本策略）"
                    count={absentRows.length}
                    defaultOpen={false}
                  >
                    <table className="w-full table-fixed border-collapse text-left text-[12.5px]">
                      <tbody>{absentRows.map(renderRow)}</tbody>
                    </table>
                  </CollapsibleGroup>
                )}

                <CollapsibleGroup
                  title="高级：额外移除清单与严格移除模式"
                  count={(p.appx.extraRemoveList || []).length}
                  defaultOpen={false}
                  extra={p.appx.strict ? <Badge variant="warning">严格模式</Badge> : undefined}
                >
                  <div className="flex flex-col gap-3 bg-surface p-3.5">
                    <div className="flex items-center justify-between gap-4 rounded-[6px] border border-border bg-subtle/50 px-3.5 py-2.5">
                      <div>
                        <div className="flex items-center gap-1.5 text-[12.5px] font-medium text-fg">
                          <span>严格移除模式 (appx.strict)</span>
                          <HelpTip help={s.helpFor('appxStrict')} />
                        </div>
                        <div className="text-[11.5px] text-fg-secondary">
                          若移除清单中某应用在当前源镜像中不存在，则立即中止构建并报错；跨版本复用方案建议保持关闭。
                        </div>
                      </div>
                      <Switch
                        checked={Boolean(p.appx.strict)}
                        aria-label="严格移除模式"
                        onCheckedChange={(v) => s.mutateProfile((d) => { d.appx.strict = v; })}
                      />
                    </div>
                    <div className="flex flex-col gap-1.5">
                      <label htmlFor="appxExtraRemove" className="text-[12px] font-medium text-fg">
                        额外移除的包 ID (extraRemoveList)
                      </label>
                      <Textarea
                        id="appxExtraRemove"
                        rows={3}
                        value={(p.appx.extraRemoveList || []).join('\n')}
                        placeholder="每行一个完整包 ID，如 Microsoft.ExampleApp"
                        className="font-mono text-[12px]"
                        onChange={(e) =>
                          s.mutateProfile((d) => {
                            d.appx.extraRemoveList = e.target.value
                              .split(/\r?\n/)
                              .map((x) => x.trim())
                              .filter(Boolean);
                          })
                        }
                      />
                    </div>
                  </div>
                </CollapsibleGroup>
              </div>
            )}
          </div>
        </div>

        {/* Right Detail Inspector */}
        <InspectorPanel
          open={s.inspectorOpen}
          title="应用详情"
          onClose={() => s.setInspectorOpen(false)}
        >
          {selectedRow ? (
            <div className="flex flex-col gap-3.5">
              <div>
                <div className="flex flex-wrap items-center gap-1.5">
                  <h3 className="text-[14px] font-semibold text-fg">{selectedRow.name}</h3>
                  <Badge variant={selectedRow.kept ? 'success' : 'warning'}>
                    {selectedRow.kept ? '构建时保留' : '构建时移除'}
                  </Badge>
                </div>
                <div className="mt-1.5 flex items-center gap-1.5 rounded-[5px] bg-subtle px-2 py-1 font-mono text-[11px] text-fg-secondary border border-border">
                  <span className="min-w-0 flex-1 break-all">{selectedRow.id}</span>
                  <button
                    type="button"
                    onClick={async () => {
                      await copyToClipboard(selectedRow.id);
                      s.notify('已复制包 ID', 'success');
                    }}
                    className="shrink-0 rounded p-0.5 hover:bg-hover hover:text-fg cursor-pointer"
                    aria-label="复制包 ID"
                  >
                    <Copy className="h-3 w-3" />
                  </button>
                </div>
              </div>

              <div className="grid grid-cols-2 gap-2 text-[12px]">
                <div className="rounded-[6px] border border-border bg-subtle px-2.5 py-2">
                  <div className="text-[10.5px] text-fg-muted">镜像版本</div>
                  <div className="font-mono text-fg tabular-nums">
                    {selectedRow.version ? `v${selectedRow.version}` : '未扫描'}
                  </div>
                </div>
                <div className="rounded-[6px] border border-border bg-subtle px-2.5 py-2">
                  <div className="text-[10.5px] text-fg-muted">当前状态</div>
                  <div className="text-fg">
                    {!scan ? '静态目录' : selectedRow.present ? '镜像包含' : '镜像不含'}
                  </div>
                </div>
              </div>

              <p className="text-[12.5px] leading-relaxed text-fg-secondary">
                {selectedRow.description}
              </p>

              <div className="flex flex-col gap-2 border-t border-border pt-3">
                <Button
                  size="sm"
                  variant={selectedRow.kept ? 'danger' : 'primary'}
                  onClick={() => toggleRow(selectedRow)}
                >
                  {selectedRow.kept ? (
                    <>
                      <Trash2 className="h-3.5 w-3.5" />
                      设为构建时移除
                    </>
                  ) : (
                    '设为构建时保留'
                  )}
                </Button>
                <p className="text-[11px] text-fg-muted">
                  勾选逻辑遵循反向差集：未收录于目录的未来新组件默认安全保留。
                </p>
              </div>
            </div>
          ) : null}
        </InspectorPanel>
      </div>
    </div>
  );
}
