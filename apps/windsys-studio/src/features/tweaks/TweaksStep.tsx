import * as React from 'react';
import {
  ChevronRight,
  Copy,
  Lock,
  RotateCcw,
  SearchX,
  ShieldAlert,
} from 'lucide-react';
import { useStudio } from '../../store/studioStore';
import { cn, copyToClipboard } from '../../lib/utils';
import {
  EEA_COUNTRIES,
  EEA_LINKED_TWEAK_IDS,
  EEA_LINKED_TWEAK_ID_SET,
  isTweakSupportedForBuild,
  isWindows10Build,
  parseWindowsBuildNumber,
  resolveEeaMode,
} from '../../lib/validation';
import type { TweakItem } from '../../types';
import { WorkspaceHeader } from '../../components/shell/WorkspaceHeader';
import { InspectorPanel } from '../../components/shell/InspectorPanel';
import {
  AlertBanner,
  Badge,
  Button,
  Collapsible,
  CollapsibleContent,
  CollapsibleGroup,
  CollapsibleTrigger,
  ContextMenu,
  ContextMenuContent,
  ContextMenuItem,
  ContextMenuSeparator,
  ContextMenuTrigger,
  EmptyState,
  SearchInput,
  SegmentedTabsList,
  SegmentedTabsTrigger,
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
  Switch,
  Tabs,
  TabsContent,
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from '../../components/ui';
import { formatEnumOption, GROUP_NAMES } from './tweaksConstants';
import { ModernOptionsTabPanel } from './ModernOptionsTabPanel';
import { EeaRegionTabPanel } from './EeaRegionTabPanel';

export function TweaksStep() {
  const s = useStudio();
  const p = s.profileData;
  const tweaks = s.catalog?.tweaks.tweaks || [];
  const [search, setSearch] = React.useState('');
  const [selectedId, setSelectedId] = React.useState<string | null>(null);
  const [openGroups, setOpenGroups] = React.useState<Record<string, boolean>>(() =>
    Object.keys(GROUP_NAMES).reduce<Record<string, boolean>>((acc, k) => {
      acc[k] = true;
      return acc;
    }, {})
  );
  const [openUnsupportedGroups, setOpenUnsupportedGroups] = React.useState<Record<string, boolean>>({});
  const searchRef = React.useRef<HTMLInputElement>(null);
  const rowRefs = React.useRef<Record<string, HTMLDivElement | null>>({});

  const buildVer = s.sourceScanResult?.buildVer;
  const detectedBuild = parseWindowsBuildNumber(buildVer);
  const isWin10 = isWindows10Build(buildVer);

  const activeEeaCountries = React.useMemo(
    () => (s.catalog?.eeaCountries?.length ? s.catalog.eeaCountries : EEA_COUNTRIES),
    [s.catalog?.eeaCountries]
  );
  const activeEeaLinkedIds = React.useMemo(
    () =>
      s.catalog?.eeaLinkedTweakIds?.length
        ? s.catalog.eeaLinkedTweakIds
        : EEA_LINKED_TWEAK_IDS,
    [s.catalog?.eeaLinkedTweakIds]
  );
  const activeEeaLinkedSet = React.useMemo(
    () => (activeEeaLinkedIds === EEA_LINKED_TWEAK_IDS ? EEA_LINKED_TWEAK_ID_SET : new Set(activeEeaLinkedIds)),
    [activeEeaLinkedIds]
  );

  const isEeaLinkedTweak = React.useCallback(
    (t: TweakItem) =>
      Boolean(t.forcedByEea) || t.group === 'eea_benefits' || activeEeaLinkedSet.has(t.id),
    [activeEeaLinkedSet]
  );
  const isTweakLockedByEea = React.useCallback(
    (t: TweakItem) => resolveEeaMode(p?.eeaRegion) === 'eea' && isEeaLinkedTweak(t),
    [isEeaLinkedTweak, p?.eeaRegion]
  );
  const isTweakUnsupported = React.useCallback(
    (t: TweakItem) => isWin10 && !isTweakSupportedForBuild(t.minBuild, buildVer),
    [buildVer, isWin10]
  );

  React.useEffect(() => {
    if (!selectedId && tweaks.length > 0 && s.tweaksTab === 'list') {
      setSelectedId(tweaks[0].id);
    }
  }, [selectedId, s.tweaksTab, tweaks]);

  const flatFiltered = React.useMemo(() => {
    const q = search.trim().toLowerCase();
    return tweaks.filter(
      (t) =>
        !q ||
        t.name.toLowerCase().includes(q) ||
        t.description.toLowerCase().includes(q) ||
        t.id.toLowerCase().includes(q)
    );
  }, [search, tweaks]);

  const visibleFiltered = React.useMemo(() => {
    const ordered: TweakItem[] = [];
    const hasSearch = search.trim().length > 0;
    for (const gKey of Object.keys(GROUP_NAMES)) {
      if (openGroups[gKey] === false) continue;
      const gItems = flatFiltered.filter((item) => item.group === gKey);
      for (const item of gItems) {
        if (!isTweakUnsupported(item)) ordered.push(item);
      }
      if (hasSearch || openUnsupportedGroups[gKey]) {
        for (const item of gItems) {
          if (isTweakUnsupported(item)) ordered.push(item);
        }
      }
    }
    return ordered;
  }, [flatFiltered, isTweakUnsupported, openGroups, openUnsupportedGroups, search]);

  React.useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (s.activeView !== 'tweaks' || s.tweaksTab !== 'list') return;
      const target = e.target as HTMLElement | null;
      const tag = target?.tagName || '';
      const role = target?.getAttribute('role') || '';
      const isEditable =
        tag === 'INPUT' ||
        tag === 'TEXTAREA' ||
        tag === 'SELECT' ||
        Boolean(target?.isContentEditable);
      const isInteractiveControl =
        tag === 'BUTTON' ||
        tag === 'A' ||
        role === 'switch' ||
        role === 'combobox' ||
        role === 'menuitem' ||
        role === 'option';
      if (isEditable) return;
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'f') {
        e.preventDefault();
        searchRef.current?.focus();
        return;
      }
      if (isInteractiveControl && e.key === ' ') return;
      if (!visibleFiltered.length) return;
      const idx = visibleFiltered.findIndex((x) => x.id === selectedId);
      if (e.key === 'ArrowDown') {
        e.preventDefault();
        const nextItem = visibleFiltered[Math.min(visibleFiltered.length - 1, idx + 1)];
        setSelectedId(nextItem.id);
        rowRefs.current[nextItem.id]?.scrollIntoView({ block: 'nearest' });
      } else if (e.key === 'ArrowUp') {
        e.preventDefault();
        const prevItem = visibleFiltered[Math.max(0, idx <= 0 ? 0 : idx - 1)];
        setSelectedId(prevItem.id);
        rowRefs.current[prevItem.id]?.scrollIntoView({ block: 'nearest' });
      } else if (e.key === ' ' && selectedId && p) {
        const cur = visibleFiltered.find((x) => x.id === selectedId);
        if (cur && cur.type === 'bool') {
          e.preventDefault();
          if (isTweakLockedByEea(cur) || isTweakUnsupported(cur)) return;
          const prevVal =
            p.securityAndTweaks[cur.id] !== undefined
              ? Boolean(p.securityAndTweaks[cur.id])
              : Boolean(cur.defaultValue);
          s.mutateProfile((d) => {
            d.securityAndTweaks[cur.id] = !prevVal;
          });
        }
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [isTweakLockedByEea, isTweakUnsupported, p, s, selectedId, visibleFiltered]);

  if (!p) return null;

  const selectedTweak: TweakItem | null = tweaks.find((x) => x.id === selectedId) || null;
  const st = p.securityAndTweaks;

  const riskBadge = (risk: TweakItem['risk']) =>
    risk === 'security' ? (
      <Badge variant="danger">安全关键</Badge>
    ) : risk === 'caution' ? (
      <Badge variant="warning">留意</Badge>
    ) : (
      <Badge variant="success">安全</Badge>
    );

  const isListTab = s.tweaksTab === 'list';

  return (
    <Tabs value={s.tweaksTab} onValueChange={s.setTweaksTab} className="flex h-full min-h-0 flex-col">
      <WorkspaceHeader
        title="3. 系统特性与调优"
        showInspectorToggle={isListTab}
        inspectorOpen={s.inspectorOpen}
        onToggleInspector={() => s.setInspectorOpen(!s.inspectorOpen)}
        centerSlot={
          <SegmentedTabsList>
            <SegmentedTabsTrigger value="modern">现代特性与硬件绕过</SegmentedTabsTrigger>
            <SegmentedTabsTrigger value="eea">欧盟 / EEA 区域</SegmentedTabsTrigger>
            <SegmentedTabsTrigger value="list">安全、隐私与调优</SegmentedTabsTrigger>
          </SegmentedTabsList>
        }
      />

      <div className="flex min-h-0 flex-1 overflow-hidden">
        <div className={cn('min-w-0 flex-1', isListTab ? 'overflow-hidden' : 'overflow-y-auto p-5')}>
          <ModernOptionsTabPanel profileData={p} />

          <EeaRegionTabPanel
            profileData={p}
            activeEeaCountries={activeEeaCountries}
            onJumpToEeaBenefits={() => {
              setSearch('');
              setOpenGroups((prev) => ({ ...prev, eea_benefits: true }));
              const firstId = activeEeaLinkedIds[0];
              setSelectedId(firstId);
              s.setTweaksTab('list');
              requestAnimationFrame(() => {
                rowRefs.current[firstId]?.scrollIntoView({ block: 'center' });
              });
            }}
          />

          {/* Sub-tab 3: Dense Master-Detail Tweaks List */}
          <TabsContent value="list" className="animate-view-enter flex h-full min-h-0 flex-col focus:outline-none">
            <div className="flex shrink-0 items-center justify-between gap-3 border-b border-border bg-surface px-3.5 py-2">
              <div className="flex min-w-0 items-center gap-2 text-[12px] text-fg-secondary">
                <ShieldAlert className="h-3.5 w-3.5 shrink-0 text-success" strokeWidth={1.75} />
                <span className="truncate">
                  由于现代化考虑 SSD TRIM 禁用、BootExecute 清空、Spectre/Meltdown 关闭等危险规则已被禁用
                </span>
              </div>
              <SearchInput
                ref={searchRef}
                value={search}
                onChange={setSearch}
                placeholder="搜索调优项 (Ctrl+F)…"
                className="w-[220px] shrink-0"
              />
            </div>

            {(() => {
              const recallPolicy =
                st.disableRecall !== undefined ? Boolean(st.disableRecall) : true;
              const recallMismatch = !isWin10 && Boolean(p.features.removeRecall) !== recallPolicy;
              const keepList = p.appx.keepList || [];
              const widgetsUnblockedButRemoved =
                !isWin10 &&
                p.appx.mode === 'keep_selected' &&
                st.disableWidgetsPolicy === false &&
                !keepList.includes('MicrosoftWindows.Client.WebExperience');
              const copilotUnblockedButRemoved =
                p.appx.mode === 'keep_selected' &&
                st.disableCopilot === false &&
                !keepList.includes('Microsoft.Copilot');
              if (!isWin10 && !recallMismatch && !widgetsUnblockedButRemoved && !copilotUnblockedButRemoved) {
                return null;
              }
              return (
                <div className="flex shrink-0 flex-col gap-2 border-b border-border bg-subtle/50 px-3.5 py-2">
                  {isWin10 && (
                    <AlertBanner tone="info" title={`检测到 Windows 10 源镜像（Build ${detectedBuild}）：`}>
                      各分组中仅支持 Windows 11 的选项已自动置灰并折叠收纳，悬停或聚焦可查看原因；原配置值完整保留，切换回 Windows 11 镜像后自动恢复可编辑。
                    </AlertBanner>
                  )}
                  {recallMismatch && (
                    <AlertBanner
                      tone="info"
                      title="Recall 设置不一致："
                      action={
                        <Button
                          size="sm"
                          variant="secondary"
                          onClick={() => {
                            const target = recallPolicy;
                            s.mutateProfile((d) => {
                              d.features.removeRecall = target;
                            });
                            s.notify(`已同步 DISM 可选特性 removeRecall 为${target ? '开启' : '关闭'}`, 'success');
                          }}
                        >
                          同步可选特性
                        </Button>
                      }
                    >
                      策略项 <code>disableRecall</code> 为{recallPolicy ? '开启' : '关闭'}，而「现代特性与硬件绕过」中的 DISM 可选特性为{p.features.removeRecall ? '开启' : '关闭'}。
                    </AlertBanner>
                  )}
                  {(widgetsUnblockedButRemoved || copilotUnblockedButRemoved) && (
                    <AlertBanner tone="info" title="跨步骤提示：">
                      {widgetsUnblockedButRemoved && '已关闭「禁用小组件策略」，但第 4 步保留列表未包含 WebExperience（小组件包）。'}
                      {widgetsUnblockedButRemoved && copilotUnblockedButRemoved && ' '}
                      {copilotUnblockedButRemoved && '已关闭「禁用 Copilot 策略」，但第 4 步保留列表未包含 Copilot 应用包。'}
                    </AlertBanner>
                  )}
                </div>
              );
            })()}

            <div className="min-h-0 flex-1 overflow-y-auto overscroll-contain [scrollbar-gutter:stable]">
              {flatFiltered.length === 0 ? (
                <div className="p-6">
                  <EmptyState
                    icon={<SearchX className="h-8 w-8" strokeWidth={1.5} />}
                    title="未找到匹配的调优项"
                    description={`当前关键词「${search.trim()}」没有命中任何调优规则。`}
                    action={
                      <Button size="sm" variant="secondary" onClick={() => setSearch('')}>
                        清空搜索条件
                      </Button>
                    }
                  />
                </div>
              ) : (
                Object.entries(GROUP_NAMES).map(([gKey, gTitle]) => {
                  const items = flatFiltered.filter((t) => t.group === gKey);
                  if (!items.length) return null;
                  const supportedItems = items.filter((t) => !isTweakUnsupported(t));
                  const unsupportedItems = items.filter((t) => isTweakUnsupported(t));
                  const unsupportedOpen =
                    search.trim().length > 0 || Boolean(openUnsupportedGroups[gKey]);

                  const renderTweakRow = (t: TweakItem) => {
                    const isSel = selectedId === t.id;
                    const lockedByEea = isTweakLockedByEea(t);
                    const unsupported = isTweakUnsupported(t);
                    const controlDisabled = lockedByEea || unsupported;
                    const boolVal = lockedByEea
                      ? true
                      : st[t.id] !== undefined
                      ? Boolean(st[t.id])
                      : Boolean(t.defaultValue);
                    const strVal =
                      st[t.id] !== undefined ? String(st[t.id]) : String(t.defaultValue);

                    const rowNode = (
                      <div
                        ref={(el) => {
                          rowRefs.current[t.id] = el;
                        }}
                        role="row"
                        aria-selected={isSel}
                        aria-disabled={unsupported || undefined}
                        tabIndex={unsupported ? 0 : undefined}
                        onClick={() => setSelectedId(t.id)}
                        className={cn(
                          'relative flex min-h-[38px] cursor-pointer items-center justify-between gap-3 px-3.5 py-1.5 transition-colors duration-100',
                          unsupported && 'opacity-55',
                          isSel ? 'bg-selected' : 'hover:bg-hover/60'
                        )}
                      >
                        {isSel && (
                          <span className="absolute left-0 top-1 bottom-1 w-[2.5px] rounded-full bg-primary" />
                        )}
                        <div className="flex min-w-0 flex-1 items-center gap-2">
                          <span className="truncate text-[12.5px] font-medium text-fg">
                            {t.name}
                          </span>
                          {riskBadge(t.risk)}
                          {unsupported && <Badge variant="neutral">仅 Win11</Badge>}
                          {!unsupported && lockedByEea && <Badge variant="info">EEA 锁定</Badge>}
                        </div>
                        <div
                          className="flex shrink-0 items-center gap-2"
                          onClick={(e) => {
                            setSelectedId(t.id);
                            e.stopPropagation();
                          }}
                        >
                          {t.type === 'enum' ? (
                            <Select
                              value={strVal}
                              disabled={controlDisabled}
                              onOpenChange={(open) => {
                                if (open) setSelectedId(t.id);
                              }}
                              onValueChange={(v) => {
                                if (controlDisabled) return;
                                setSelectedId(t.id);
                                s.mutateProfile((d) => {
                                  d.securityAndTweaks[t.id] = v;
                                });
                              }}
                            >
                              <SelectTrigger className="h-7 w-[186px] text-[12px]">
                                <SelectValue />
                              </SelectTrigger>
                              <SelectContent>
                                {(t.options || []).map((opt) => {
                                  const optWin11Only =
                                    isWin10 &&
                                    t.id === 'taskbarSearchMode' &&
                                    opt === 'iconAndLabel';
                                  return (
                                    <SelectItem key={opt} value={opt} disabled={optWin11Only}>
                                      {optWin11Only
                                        ? `${formatEnumOption(t.id, opt)}（仅 Win11）`
                                        : formatEnumOption(t.id, opt)}
                                    </SelectItem>
                                  );
                                })}
                              </SelectContent>
                            </Select>
                          ) : (
                            <Switch
                              checked={boolVal}
                              disabled={controlDisabled}
                              aria-label={t.name}
                              onCheckedChange={(v) => {
                                if (controlDisabled) return;
                                setSelectedId(t.id);
                                s.mutateProfile((d) => {
                                  d.securityAndTweaks[t.id] = v;
                                });
                              }}
                            />
                          )}
                        </div>
                      </div>
                    );

                    const wrappedRow = unsupported ? (
                      <Tooltip>
                        <TooltipTrigger asChild>{rowNode}</TooltipTrigger>
                        <TooltipContent side="top" className="max-w-[320px] leading-relaxed">
                          当前源镜像为 Windows 10（Build {detectedBuild}），此选项仅支持 Windows 11（Build {t.minBuild}+），构建时自动忽略并保留原配置值。
                        </TooltipContent>
                      </Tooltip>
                    ) : (
                      rowNode
                    );

                    return (
                      <ContextMenu key={t.id}>
                        <ContextMenuTrigger asChild>{wrappedRow}</ContextMenuTrigger>
                        <ContextMenuContent>
                          {t.type === 'bool' && (
                            <ContextMenuItem
                              disabled={controlDisabled}
                              onSelect={() => {
                                if (controlDisabled) return;
                                s.mutateProfile((d) => {
                                  d.securityAndTweaks[t.id] = !boolVal;
                                });
                              }}
                            >
                              切换为「{boolVal ? '关闭' : '开启'}」
                            </ContextMenuItem>
                          )}
                          <ContextMenuItem
                            disabled={controlDisabled}
                            onSelect={() => {
                              if (controlDisabled) return;
                              s.mutateProfile((d) => {
                                d.securityAndTweaks[t.id] = t.defaultValue;
                              });
                            }}
                          >
                            <RotateCcw className="h-3.5 w-3.5" />
                            恢复默认值 ({t.type === 'enum' ? formatEnumOption(t.id, String(t.defaultValue)) : String(t.defaultValue)})
                          </ContextMenuItem>
                          <ContextMenuSeparator />
                          <ContextMenuItem
                            onSelect={async () => {
                              await copyToClipboard(t.id);
                              s.notify(`已复制规则 ID: ${t.id}`, 'success');
                            }}
                          >
                            <Copy className="h-3.5 w-3.5" />
                            复制规则 ID
                          </ContextMenuItem>
                          <ContextMenuItem
                            onSelect={() => {
                              setSelectedId(t.id);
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
                    <CollapsibleGroup
                      key={gKey}
                      title={gTitle}
                      count={items.length}
                      open={openGroups[gKey] !== false}
                      onOpenChange={(nextOpen) =>
                        setOpenGroups((prev) => ({ ...prev, [gKey]: nextOpen }))
                      }
                      extra={
                        gKey === 'eea_benefits' ? (
                          resolveEeaMode(p.eeaRegion) === 'eea' ? (
                            <div className="flex items-center gap-2">
                              <Badge variant="info">
                                <Lock className="h-3 w-3" strokeWidth={1.75} aria-hidden={true} />
                                <span>EEA 已启用 默认锁定</span>
                              </Badge>
                              <button
                                type="button"
                                onClick={() => s.setTweaksTab('eea')}
                                className="cursor-pointer text-[11px] font-medium text-primary hover:underline"
                              >
                                管理 EEA
                              </button>
                            </div>
                          ) : (
                            <span className="text-[11px] text-fg-muted">
                              EEA 未启用 可独立开关
                            </span>
                          )
                        ) : undefined
                      }
                    >
                      <div className="divide-y divide-border/70">
                        {supportedItems.map(renderTweakRow)}
                      </div>
                      {unsupportedItems.length > 0 && (
                        <Collapsible
                          open={unsupportedOpen}
                          onOpenChange={(nextOpen) =>
                            setOpenUnsupportedGroups((prev) => ({ ...prev, [gKey]: nextOpen }))
                          }
                          className="border-t border-border/70 bg-subtle/40"
                        >
                          <CollapsibleTrigger className="flex w-full cursor-pointer items-center gap-1.5 px-3.5 py-1.5 text-[11.5px] font-medium text-fg-muted hover:bg-hover/50 hover:text-fg">
                            <ChevronRight
                              className={cn(
                                'h-3.5 w-3.5 shrink-0 transition-transform duration-160',
                                unsupportedOpen && 'rotate-90'
                              )}
                              strokeWidth={2}
                            />
                            <span>
                              当前 Win10 镜像不支持的 Win11 专属项（已折叠 {unsupportedItems.length} 项）
                            </span>
                          </CollapsibleTrigger>
                          <CollapsibleContent>
                            <div className="divide-y divide-border/60 border-t border-border/60">
                              {unsupportedItems.map(renderTweakRow)}
                            </div>
                          </CollapsibleContent>
                        </Collapsible>
                      )}
                    </CollapsibleGroup>
                  );
                })
              )}
            </div>
          </TabsContent>
        </div>

        {/* Right Detail Inspector for Tweaks List */}
        {isListTab && (
          <InspectorPanel
            open={s.inspectorOpen}
            title="调优项详情"
            onClose={() => s.setInspectorOpen(false)}
          >
            {selectedTweak ? (
              <div className="flex flex-col gap-3.5">
                <div>
                  <div className="flex flex-wrap items-center gap-1.5">
                    <h3 className="text-[14px] font-semibold text-fg">{selectedTweak.name}</h3>
                    {riskBadge(selectedTweak.risk)}
                  </div>
                  <div className="mt-1 flex items-center gap-1.5 text-[11px] font-mono text-fg-muted">
                    <span>{selectedTweak.id}</span>
                    <button
                      type="button"
                      onClick={async () => {
                        await copyToClipboard(selectedTweak.id);
                        s.notify('已复制规则 ID', 'success');
                      }}
                      className="rounded p-0.5 hover:bg-hover hover:text-fg cursor-pointer"
                      aria-label="复制规则 ID"
                    >
                      <Copy className="h-3 w-3" />
                    </button>
                  </div>
                </div>

                <p className="min-w-0 text-[12.5px] leading-relaxed text-fg-secondary [overflow-wrap:anywhere]">
                  {selectedTweak.description}
                </p>

                {selectedTweak.detail && (
                  <div className="flex min-w-0 flex-col gap-2.5 rounded-[8px] border border-border bg-subtle p-3 text-[12px] leading-relaxed [overflow-wrap:anywhere]">
                    <div>
                      <div className="font-semibold text-fg">这是什么</div>
                      <p className="mt-0.5 text-fg-secondary">{selectedTweak.detail.what}</p>
                    </div>
                    <div>
                      <div className="font-semibold text-fg">推荐设置</div>
                      <p className="mt-0.5 text-fg-secondary">{selectedTweak.detail.recommended}</p>
                    </div>
                    <div>
                      <div className="font-semibold text-fg">注意事项</div>
                      <p className="mt-0.5 text-fg-secondary">{selectedTweak.detail.notes}</p>
                    </div>
                  </div>
                )}

                <div className="flex flex-col gap-1.5 border-t border-border pt-3 text-[11.5px] text-fg-muted">
                  <div>
                    执行目标：<code className="text-fg-secondary">{selectedTweak.target}</code>
                  </div>
                  <div>
                    默认值：
                    <code className="text-fg-secondary">
                      {selectedTweak.type === 'enum'
                        ? formatEnumOption(selectedTweak.id, String(selectedTweak.defaultValue))
                        : String(selectedTweak.defaultValue)}
                    </code>
                  </div>
                </div>

                {isTweakUnsupported(selectedTweak) && (
                  <AlertBanner tone="info" title={`当前 Win10 镜像（Build ${detectedBuild}）不支持：`}>
                    此选项仅在 Windows 11（Build {selectedTweak.minBuild}+）生效；原配置值已保留，切回 Win11 镜像后恢复可编辑。
                  </AlertBanner>
                )}

                {isTweakLockedByEea(selectedTweak) && (
                  <div className="flex items-start gap-2 rounded-[6px] border border-border bg-info-soft px-2.5 py-2 text-[11.5px] leading-relaxed text-info">
                    <Lock className="mt-0.5 h-3.5 w-3.5 shrink-0" strokeWidth={1.75} aria-hidden={true} />
                    <span>已随 EEA 合规模式联动锁定开启；关闭 EEA 模式后可单独调整。</span>
                  </div>
                )}

                <Button
                  size="sm"
                  variant="outline"
                  disabled={isTweakLockedByEea(selectedTweak) || isTweakUnsupported(selectedTweak)}
                  onClick={() => {
                    if (isTweakLockedByEea(selectedTweak) || isTweakUnsupported(selectedTweak)) return;
                    s.mutateProfile((d) => {
                      d.securityAndTweaks[selectedTweak.id] = selectedTweak.defaultValue;
                    });
                  }}
                >
                  <RotateCcw className="h-3.5 w-3.5" />
                  恢复默认值
                </Button>
              </div>
            ) : null}
          </InspectorPanel>
        )}
      </div>
    </Tabs>
  );
}
