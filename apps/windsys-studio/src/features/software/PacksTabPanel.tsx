import * as React from 'react';
import {
  ChevronDown,
  ChevronUp,
  Copy,
  Download,
  ExternalLink,
  FolderOpen,
  GripVertical,
  PackageCheck,
  PackagePlus,
  RotateCcw,
  Trash2,
  UploadCloud,
} from 'lucide-react';
import { studioApi } from '../../api/bridge';
import { useStudio } from '../../store/studioStore';
import { cn, copyToClipboard } from '../../lib/utils';
import type {
  CustomPackManifestItem,
  PackItem,
  PackOrderCustomize,
  ProfileData,
  SoftwareUpdateItem,
  WindsysToolsPlusStatus,
} from '../../types';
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
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
  TabsContent,
} from '../../components/ui';
import {
  formatSizeMb,
  getCustomPackRef,
  getCustomTimingBadge,
  getSourceKindLabel,
  resolveCustomTiming,
  type OrderedPackItem,
  type PointerDragState,
} from './softwareHelpers';
import { WindsysToolsPlusBanner } from './WindsysToolsPlusBanner';

interface PacksTabPanelProps {
  profileData: ProfileData;
  packs: PackItem[];
  customManifest: CustomPackManifestItem[];
  packsWithUpdate: string[];
  wtPlusMissing: boolean;
  wtPlus?: WindsysToolsPlusStatus;
  wtPlusUrl: string;
  enabledToolCount: number;
  selectedPackKey: string | null;
  setSelectedPackKey: (key: string | null) => void;
  orderedEnabledPacks: OrderedPackItem[];
  deployOrderedPacks: OrderedPackItem[];
  desktopOrderedPacks: OrderedPackItem[];
  packPhaseRankMap: Map<string, { phase: 'deploy' | 'desktop'; index: number; total: number }>;
  hasCustomOrder: boolean;
  pointerDrag: PointerDragState | null;
  pointerDragRef: React.MutableRefObject<PointerDragState | null>;
  orderRowRefs: React.MutableRefObject<Map<string, HTMLLIElement>>;
  setPointerDrag: React.Dispatch<React.SetStateAction<PointerDragState | null>>;
  proxy?: string;
  findLocalPack: (pk: PackItem) => { name: string; sizeMb: number } | undefined;
  findLocalFile: (fileName: string) => { name: string; sizeMb: number } | undefined;
  getPackStatus: (pkId: string) => SoftwareUpdateItem | undefined;
  isPackOnlineUpdatable: (pk: PackItem) => boolean;
  renderPackBadge: (pk: PackItem, hit?: { name: string; sizeMb: number }) => React.ReactNode;
  movePackByKey: (orderKey: string, delta: -1 | 1) => void;
  resetPackOrder: () => void;
  toggleCustomPack: (cm: CustomPackManifestItem, checked: boolean) => void;
  revealLocalPack: (fileName: string) => Promise<void>;
  removeCustomPack: (id: string) => Promise<void>;
}

export function PacksTabPanel({
  profileData: p,
  packs,
  customManifest,
  packsWithUpdate,
  wtPlusMissing,
  wtPlus,
  wtPlusUrl,
  enabledToolCount,
  selectedPackKey,
  setSelectedPackKey,
  orderedEnabledPacks,
  deployOrderedPacks,
  desktopOrderedPacks,
  packPhaseRankMap,
  hasCustomOrder,
  pointerDrag,
  pointerDragRef,
  orderRowRefs,
  setPointerDrag,
  proxy,
  findLocalPack,
  findLocalFile,
  getPackStatus,
  isPackOnlineUpdatable,
  renderPackBadge,
  movePackByKey,
  resetPackOrder,
  toggleCustomPack,
  revealLocalPack,
  removeCustomPack,
}: PacksTabPanelProps) {
  const s = useStudio();

  return (
    <TabsContent value="packs" className="animate-view-enter flex-1 overflow-y-auto focus:outline-none">
      <div className="flex flex-col gap-2 border-b border-border bg-surface px-3.5 py-2.5">
        <div className="flex flex-wrap items-center gap-2">
          <Button
            size="sm"
            variant="secondary"
            onClick={async () => {
              const f = await studioApi.pickFile('选择安装包、可执行文件或脚本', [
                'exe',
                'msi',
                'cmd',
                'bat',
                'ps1',
                'reg',
                'msix',
                'appx',
                'appxbundle',
                'zip',
                '7z',
                'pack',
              ]);
              if (f) await s.openImportForPath(f, 'auto');
            }}
          >
            <PackagePlus className="h-3.5 w-3.5" aria-hidden="true" />
            导入可执行文件
          </Button>
          <Button
            size="sm"
            variant="secondary"
            onClick={async () => {
              const f = await studioApi.pickFile('选择自定义 WTDR.Pack 软件包', [
                '7z',
                'pack',
              ]);
              if (f) await s.openImportForPath(f, 'wtdr_pack');
            }}
          >
            <PackageCheck className="h-3.5 w-3.5" aria-hidden="true" />
            导入自定义 WTDR.Pack
          </Button>
          <span className="text-[12px] text-fg-muted">支持拖动操作</span>
          {packsWithUpdate.length > 0 && (
            <Badge variant="warning" className="ml-auto">
              检测到 {packsWithUpdate.length} 项有可用更新
            </Badge>
          )}
        </div>
        <div className="flex flex-wrap items-center gap-x-2 gap-y-1 text-[12px] text-fg-secondary">
          <span>此功能由 WTDR 驱动</span>
          <button
            type="button"
            aria-label="什么是 WTDR？在浏览器打开 WTDR 官方文档"
            title="https://github.com/whatk233/WTDR-Docs"
            onClick={async () => {
              try {
                await studioApi.openExternalUrl('https://github.com/whatk233/WTDR-Docs');
              } catch (err) {
                s.notify(String(err), 'danger');
              }
            }}
            className="inline-flex min-h-6 items-center gap-1 rounded-[4px] px-1 py-0.5 font-medium text-primary hover:underline focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-primary/50"
          >
            <span>什么是 WTDR？</span>
            <ExternalLink className="h-3 w-3" aria-hidden="true" />
          </button>
        </div>
      </div>

      {wtPlusMissing && wtPlus && (
        <WindsysToolsPlusBanner
          variant="packs"
          wtPlus={wtPlus}
          wtPlusUrl={wtPlusUrl}
          onReload={() => s.reloadCatalog()}
          onError={(msg) => s.notify(msg, 'danger')}
        />
      )}

      <CollapsibleGroup title="核心软件与运行库" count={packs.length} defaultOpen>
        <table className="w-full table-fixed border-collapse text-left text-[12.5px]">
          <tbody className="divide-y divide-border/70">
            {packs.map((pk) => {
              const cfg = (p.packs[pk.id] as { enabled?: boolean; mode?: string } | undefined) || {
                enabled: pk.defaultEnabled,
                mode: pk.defaultMode,
              };
              const hit = findLocalPack(pk);
              const st = getPackStatus(pk.id);
              const isSel = selectedPackKey === `core:${pk.id}`;
              const canReplace = pk.id !== 'windsystool';
              const rank = cfg.enabled ? packPhaseRankMap.get(pk.id.toLowerCase()) : undefined;
              const isVcFull = pk.id === 'vcredist' && cfg.mode === 'full_aio';
              const isDesktop =
                pk.firstDesktop ||
                (pk.id === 'chrome' &&
                  (hit?.name || pk.defaultPackFile).toLowerCase() ===
                    'chrome_enterprise_x64_pack.7z');
              const phaseChip = rank
                ? `${isVcFull ? '双段' : isDesktop ? '桌面' : '部署'} #${rank.index}`
                : isVcFull
                ? '部署+桌面'
                : isDesktop
                ? '桌面期'
                : '部署期';
              return (
                <ContextMenu key={pk.id}>
                  <ContextMenuTrigger asChild>
                    <tr
                      aria-selected={isSel}
                      onClick={() => setSelectedPackKey(`core:${pk.id}`)}
                      className={cn(
                        'h-10 cursor-pointer transition-colors duration-100',
                        isSel ? 'bg-selected' : 'hover:bg-hover/55'
                      )}
                    >
                      <td className="w-10 px-3 text-center" onClick={(e) => e.stopPropagation()}>
                        <Checkbox
                          checked={Boolean(cfg.enabled)}
                          aria-label={`启用 ${pk.name}`}
                          onCheckedChange={(c) =>
                            s.mutateProfile((d) => {
                              if (!d.packs[pk.id] || typeof d.packs[pk.id] !== 'object') d.packs[pk.id] = {};
                              (d.packs[pk.id] as { enabled: boolean }).enabled = c === true;
                            })
                          }
                        />
                      </td>
                      <td className="min-w-[180px] px-2 font-medium text-fg">
                        <div className="flex min-w-0 items-center gap-2">
                          <span className="truncate">{pk.name}</span>
                          {pk.id === 'windsystool' && (
                            <Badge variant="info" className="shrink-0 tabular-nums">
                              工具箱前置开关 · 已选 {enabledToolCount} 项
                            </Badge>
                          )}
                        </div>
                      </td>
                      <td className="w-[96px] px-2">
                        <Badge
                          variant={isDesktop || isVcFull ? 'info' : 'neutral'}
                          className="tabular-nums whitespace-nowrap"
                        >
                          {phaseChip}
                        </Badge>
                      </td>
                      <td className="hidden w-[96px] px-2 text-right font-mono text-[11px] text-fg-muted tabular-nums lg:table-cell">
                        {hit ? formatSizeMb(hit.sizeMb) : '—'}
                      </td>
                      <td className="w-[132px] pr-3.5 pl-2 text-right">
                        {renderPackBadge(pk, hit)}
                      </td>
                    </tr>
                  </ContextMenuTrigger>
                  <ContextMenuContent>
                    <ContextMenuItem
                      onSelect={() =>
                        s.mutateProfile((d) => {
                          if (!d.packs[pk.id] || typeof d.packs[pk.id] !== 'object') d.packs[pk.id] = {};
                          (d.packs[pk.id] as { enabled: boolean }).enabled = !cfg.enabled;
                        })
                      }
                    >
                      {cfg.enabled ? '禁用此软件包' : '启用此软件包'}
                    </ContextMenuItem>
                    {rank !== undefined && (
                      <>
                        <ContextMenuItem
                          disabled={rank.index <= 1}
                          onSelect={() => movePackByKey(pk.id, -1)}
                        >
                          <ChevronUp className="h-3.5 w-3.5" aria-hidden="true" />
                          上移安装顺序
                        </ContextMenuItem>
                        <ContextMenuItem
                          disabled={rank.index >= rank.total}
                          onSelect={() => movePackByKey(pk.id, 1)}
                        >
                          <ChevronDown className="h-3.5 w-3.5" aria-hidden="true" />
                          下移安装顺序
                        </ContextMenuItem>
                      </>
                    )}
                    {isPackOnlineUpdatable(pk) && (
                      <ContextMenuItem
                        disabled={Boolean(s.activeTaskId)}
                        onSelect={() => s.runWorkflowTask('update_packs', proxy, [pk.id])}
                      >
                        <Download className="h-3.5 w-3.5" aria-hidden="true" />
                        {st?.hasUpdate ? '更新至最新版' : '重新在线更新'}
                      </ContextMenuItem>
                    )}
                    {canReplace && (
                      <ContextMenuItem
                        onSelect={() => s.setReplaceTarget({ kind: 'pack', id: pk.id })}
                      >
                        <UploadCloud className="h-3.5 w-3.5" aria-hidden="true" />
                        替换安装文件…
                      </ContextMenuItem>
                    )}
                    {hit && (
                      <>
                        <ContextMenuSeparator />
                        <ContextMenuItem onSelect={() => revealLocalPack(hit.name)}>
                          <FolderOpen className="h-3.5 w-3.5" aria-hidden="true" />
                          在资源管理器中定位文件
                        </ContextMenuItem>
                        <ContextMenuItem
                          onSelect={async () => {
                            await copyToClipboard(hit.name);
                            s.notify('已复制包文件名', 'success');
                          }}
                        >
                          <Copy className="h-3.5 w-3.5" aria-hidden="true" />
                          复制文件名
                        </ContextMenuItem>
                      </>
                    )}
                  </ContextMenuContent>
                </ContextMenu>
              );
            })}
          </tbody>
        </table>
      </CollapsibleGroup>

      <CollapsibleGroup
        title="自定义软件包与可执行任务"
        count={customManifest.length}
        defaultOpen
      >
        {customManifest.length === 0 ? (
          <div className="bg-surface px-4 py-5 text-[12px] text-fg-muted">
            暂无自定义软件包或脚本任务。可点击上方「导入可执行文件」或「导入自定义 WTDR.Pack」添加。
          </div>
        ) : (
          <table className="w-full table-fixed border-collapse text-left text-[12.5px]">
            <tbody className="divide-y divide-border/70">
              {customManifest.map((cm) => {
                const entryHit = getCustomPackRef(p.packs.customPacks, cm);
                const enabled = Boolean(entryHit);
                const timing = resolveCustomTiming(entryHit?.ref, cm);
                const tBadge = getCustomTimingBadge(timing, cm.packMeta?.runTiming);
                const localHit = findLocalFile(cm.file);
                const isSel =
                  selectedPackKey?.toLowerCase() === `custom:${cm.id.toLowerCase()}`;
                const orderKey = `custom:${cm.id}`;
                const rank = enabled
                  ? packPhaseRankMap.get(orderKey.toLowerCase()) ||
                    packPhaseRankMap.get(`custom:${cm.file.toLowerCase()}`)
                  : undefined;
                const customPhaseChip = rank
                  ? `${rank.phase === 'desktop' ? '桌面' : '部署'} #${rank.index}`
                  : tBadge.label;
                return (
                  <ContextMenu key={cm.id}>
                    <ContextMenuTrigger asChild>
                      <tr
                        aria-selected={isSel}
                        onClick={() => setSelectedPackKey(orderKey)}
                        className={cn(
                          'h-10 cursor-pointer transition-colors duration-100',
                          isSel ? 'bg-selected' : 'hover:bg-hover/55'
                        )}
                      >
                        <td className="w-10 px-3 text-center" onClick={(e) => e.stopPropagation()}>
                          <Checkbox
                            checked={enabled}
                            aria-label={`在当前方案启用 ${cm.title}`}
                            onCheckedChange={(c) => toggleCustomPack(cm, c === true)}
                          />
                        </td>
                        <td className="min-w-[180px] px-2 font-medium text-fg">
                          <div className="flex min-w-0 items-center gap-2">
                            <span className="truncate">{cm.title}</span>
                            <Badge variant="neutral" className="shrink-0">
                              {getSourceKindLabel(cm.sourceKind)}
                            </Badge>
                            {cm.hasVbsWarning && (
                              <Badge variant="warning" className="shrink-0">
                                含 VBS
                              </Badge>
                            )}
                          </div>
                        </td>
                        <td className="w-[96px] px-2">
                          <Badge
                            variant={tBadge.variant}
                            className="tabular-nums whitespace-nowrap"
                          >
                            {customPhaseChip}
                          </Badge>
                        </td>
                        <td className="hidden w-[96px] px-2 text-right font-mono text-[11px] text-fg-muted tabular-nums lg:table-cell">
                          {localHit ? formatSizeMb(localHit.sizeMb) : '缺失'}
                        </td>
                        <td className="w-[132px] pr-3.5 pl-2 text-right">
                          <Badge variant={localHit ? 'success' : 'danger'}>
                            {localHit ? '已就绪' : '文件缺失'}
                          </Badge>
                        </td>
                      </tr>
                    </ContextMenuTrigger>
                    <ContextMenuContent>
                      <ContextMenuItem onSelect={() => toggleCustomPack(cm, !enabled)}>
                        {enabled ? '从当前方案停用' : '在当前方案启用'}
                      </ContextMenuItem>
                      {rank !== undefined && (
                        <>
                          <ContextMenuItem
                            disabled={rank.index <= 1}
                            onSelect={() => movePackByKey(orderKey, -1)}
                          >
                            <ChevronUp className="h-3.5 w-3.5" aria-hidden="true" />
                            上移安装顺序
                          </ContextMenuItem>
                          <ContextMenuItem
                            disabled={rank.index >= rank.total}
                            onSelect={() => movePackByKey(orderKey, 1)}
                          >
                            <ChevronDown className="h-3.5 w-3.5" aria-hidden="true" />
                            下移安装顺序
                          </ContextMenuItem>
                        </>
                      )}
                      {localHit && (
                        <>
                          <ContextMenuSeparator />
                          <ContextMenuItem onSelect={() => revealLocalPack(cm.file)}>
                            <FolderOpen className="h-3.5 w-3.5" aria-hidden="true" />
                            在资源管理器中定位文件
                          </ContextMenuItem>
                          <ContextMenuItem
                            onSelect={async () => {
                              await copyToClipboard(cm.file);
                              s.notify('已复制包文件名', 'success');
                            }}
                          >
                            <Copy className="h-3.5 w-3.5" aria-hidden="true" />
                            复制文件名
                          </ContextMenuItem>
                        </>
                      )}
                      <ContextMenuSeparator />
                      <ContextMenuItem danger onSelect={() => removeCustomPack(cm.id)}>
                        <Trash2 className="h-3.5 w-3.5" aria-hidden="true" />
                        从磁盘彻底移除
                      </ContextMenuItem>
                    </ContextMenuContent>
                  </ContextMenu>
                );
              })}
            </tbody>
          </table>
        )}
      </CollapsibleGroup>

      <CollapsibleGroup
        title="安装顺序与阶段调用"
        count={orderedEnabledPacks.length}
        defaultOpen
      >
        <div className="flex flex-col bg-surface">
          <div className="flex flex-wrap items-center justify-between gap-2 border-b border-border/70 px-3.5 py-2 text-[11.5px] text-fg-secondary">
            <span>按住行拖动或点击上下按钮调整同阶段顺序；部署期包全部完成后才会执行桌面期包。</span>
            <Button
              type="button"
              size="sm"
              variant="ghost"
              disabled={!hasCustomOrder}
              onClick={resetPackOrder}
            >
              <RotateCcw className="h-3.5 w-3.5" aria-hidden="true" />
              恢复默认顺序
            </Button>
          </div>

          {(['deploy', 'desktop'] as const).map((phase) => {
            const list = phase === 'deploy' ? deployOrderedPacks : desktopOrderedPacks;
            const isDeploy = phase === 'deploy';
            const stageVal = isDeploy
              ? p.packs.deployOrderCustomize || '__default__'
              : p.packs.desktopOrderCustomize || '__default__';
            return (
              <div
                key={phase}
                className={cn(
                  'flex flex-col',
                  !isDeploy && 'border-t border-border'
                )}
              >
                <div className="flex flex-wrap items-center justify-between gap-2 border-b border-border/60 bg-subtle/60 px-3.5 py-2">
                  <div className="flex items-center gap-2">
                    <span className="text-[12px] font-semibold text-fg">
                      {isDeploy ? '阶段 1 · 系统部署期' : '阶段 2 · 首次进入桌面期'}
                    </span>
                    <Badge variant={isDeploy ? 'neutral' : 'info'} className="tabular-nums">
                      {list.length}
                    </Badge>
                  </div>
                  <label className="flex items-center gap-2 text-[11.5px] text-fg-secondary">
                    <span className="whitespace-nowrap">
                      {isDeploy ? '部署期包调用时机' : '桌面期包调用时机'}
                    </span>
                    <Select
                      value={stageVal}
                      onValueChange={(v) =>
                        s.mutateProfile((d) => {
                          if (isDeploy) {
                            if (v === '__default__') delete d.packs.deployOrderCustomize;
                            else d.packs.deployOrderCustomize = v as PackOrderCustomize;
                          } else {
                            if (v === '__default__') delete d.packs.desktopOrderCustomize;
                            else d.packs.desktopOrderCustomize = v as PackOrderCustomize;
                          }
                        })
                      }
                    >
                      <SelectTrigger className="h-7 w-[148px] bg-surface text-[11.5px]">
                        <SelectValue />
                      </SelectTrigger>
                      <SelectContent>
                        <SelectItem value="__default__">
                          {isDeploy ? '默认 · 任务后' : '默认 · 任务前'}
                        </SelectItem>
                        <SelectItem value="BeforeTask">
                          {isDeploy ? '部署任务前调用' : '桌面任务前调用'}
                        </SelectItem>
                        <SelectItem value="AfterTask">
                          {isDeploy ? '部署任务后调用' : '桌面任务后调用'}
                        </SelectItem>
                      </SelectContent>
                    </Select>
                  </label>
                </div>

                {list.length === 0 ? (
                  <div className="px-4 py-4 text-[12px] text-fg-muted">
                    当前阶段无启用软件包。
                  </div>
                ) : (
                  <ul
                    className="divide-y divide-border/70"
                    aria-label={isDeploy ? '系统部署期安装顺序列表' : '首次进入桌面期安装顺序列表'}
                  >
                    {list.map((item, idx) => {
                      const isDragged =
                        pointerDrag?.active && pointerDrag.key === item.key;
                      const isTarget =
                        pointerDrag?.active &&
                        pointerDrag.phase === phase &&
                        pointerDrag.targetKey === item.key &&
                        pointerDrag.key !== item.key;
                      return (
                        <li
                          key={item.key}
                          ref={(el) => {
                            if (el) orderRowRefs.current.set(item.key, el);
                            else orderRowRefs.current.delete(item.key);
                          }}
                          onPointerDown={(e) => {
                            if (e.button !== 0) return;
                            if ((e.target as HTMLElement).closest('button')) return;
                            e.preventDefault();
                            const initState: PointerDragState = {
                              phase,
                              key: item.key,
                              startY: e.clientY,
                              active: false,
                              targetKey: null,
                              insertAfter: false,
                            };
                            pointerDragRef.current = initState;
                            setPointerDrag(initState);
                          }}
                          className={cn(
                            'flex h-10 cursor-grab touch-none items-center gap-2 px-3 transition-colors select-none',
                            isDragged
                              ? 'bg-primary-soft/60 opacity-60'
                              : 'hover:bg-hover/45',
                            isTarget && !pointerDrag?.insertAfter && 'border-t-2 border-t-primary',
                            isTarget && pointerDrag?.insertAfter && 'border-b-2 border-b-primary'
                          )}
                        >
                          <GripVertical
                            className="h-3.5 w-3.5 shrink-0 text-fg-muted"
                            aria-hidden="true"
                          />
                          <span className="w-7 shrink-0 font-mono text-[11px] font-semibold text-fg-muted tabular-nums">
                            #{idx + 1}
                          </span>
                          <span className="min-w-0 flex-1 truncate text-[12.5px] font-medium text-fg">
                            {item.name}
                          </span>
                          <Badge variant="neutral" className="hidden shrink-0 sm:inline-flex">
                            {item.isCustom ? '自定义' : '核心'}
                          </Badge>
                          <Badge variant={item.phaseVariant} className="shrink-0">
                            {item.phaseLabel}
                          </Badge>
                          <div className="flex shrink-0 items-center gap-1">
                            <button
                              type="button"
                              disabled={idx === 0}
                              aria-label={`上移 ${item.name} 安装顺序`}
                              onClick={() => movePackByKey(item.key, -1)}
                              className="inline-flex h-6 w-6 cursor-pointer items-center justify-center rounded-[5px] border border-border bg-subtle text-fg-secondary hover:bg-hover hover:text-fg disabled:cursor-not-allowed disabled:opacity-35 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-primary/50"
                            >
                              <ChevronUp className="h-3.5 w-3.5" aria-hidden="true" />
                            </button>
                            <button
                              type="button"
                              disabled={idx === list.length - 1}
                              aria-label={`下移 ${item.name} 安装顺序`}
                              onClick={() => movePackByKey(item.key, 1)}
                              className="inline-flex h-6 w-6 cursor-pointer items-center justify-center rounded-[5px] border border-border bg-subtle text-fg-secondary hover:bg-hover hover:text-fg disabled:cursor-not-allowed disabled:opacity-35 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-primary/50"
                            >
                              <ChevronDown className="h-3.5 w-3.5" aria-hidden="true" />
                            </button>
                          </div>
                        </li>
                      );
                    })}
                  </ul>
                )}
              </div>
            );
          })}
        </div>
      </CollapsibleGroup>
    </TabsContent>
  );
}
