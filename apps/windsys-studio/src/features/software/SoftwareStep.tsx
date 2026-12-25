import * as React from 'react';
import {
  ArrowRight,
  Copy,
  Download,
  ExternalLink,
  FolderOpen,
  PackagePlus,
  RefreshCw,
  Save,
  SearchCheck,
  Trash2,
  UploadCloud,
} from 'lucide-react';
import { studioApi } from '../../api/bridge';
import { useStudio } from '../../store/studioStore';
import { cn, copyToClipboard, matchPackPattern } from '../../lib/utils';
import type { PackItem, SoftwareUpdateItem, ToolboxItem } from '../../types';
import { WorkspaceHeader } from '../../components/shell/WorkspaceHeader';
import { InspectorPanel } from '../../components/shell/InspectorPanel';
import {
  AlertBanner,
  Badge,
  Button,
  Checkbox,
  CollapsibleGroup,
  ContextMenu,
  ContextMenuContent,
  ContextMenuItem,
  ContextMenuSeparator,
  ContextMenuTrigger,
  HelpTip,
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
} from '../../components/ui';

const CAT_LABELS: Record<string, string> = {
  custom: '用户导入',
  hardware: '硬件检测',
  disk: '磁盘与启动盘',
  driver: '驱动管理',
  system: '系统维护',
  network: '网络工具',
  file: '文件工具',
};
const CAT_ORDER = ['custom', 'hardware', 'disk', 'driver', 'system', 'network', 'file'];

function formatSizeMb(sizeMb: number): string {
  if (sizeMb === 0) return '< 10 KB';
  if (sizeMb < 0.1) return '< 0.1 MB';
  return `${sizeMb.toFixed(1)} MB`;
}

export function SoftwareStep() {
  const s = useStudio();
  const p = s.profileData;
  const packs = s.catalog?.packs.packs || [];
  const localPacks = s.catalog?.localPacks || [];
  const customManifest = s.catalog?.customPacksManifest || [];
  const tools = s.catalog?.toolbox.tools || [];

  const [selectedPackId, setSelectedPackId] = React.useState<string | null>(null);
  const [selectedToolId, setSelectedToolId] = React.useState<string | null>(null);
  const [tbSearch, setTbSearch] = React.useState('');
  const [savingTb, setSavingTb] = React.useState(false);
  const [localTbEnabled, setLocalTbEnabled] = React.useState<Record<string, boolean>>({});
  const searchRef = React.useRef<HTMLInputElement>(null);

  React.useEffect(() => {
    const map: Record<string, boolean> = {};
    for (const t of tools) map[t.id] = Boolean(t.enabled);
    setLocalTbEnabled(map);
  }, [tools]);

  React.useEffect(() => {
    if (!selectedPackId && packs.length > 0) setSelectedPackId(packs[0].id);
  }, [packs, selectedPackId]);

  React.useEffect(() => {
    if (!selectedToolId && tools.length > 0) setSelectedToolId(tools[0].id);
  }, [selectedToolId, tools]);

  const enabledToolCount = React.useMemo(
    () => tools.filter((t) => Boolean(localTbEnabled[t.id])).length,
    [tools, localTbEnabled]
  );
  const toolboxMasterEnabled = Boolean((p?.packs.windsystool as { enabled?: boolean } | undefined)?.enabled);
  const setToolboxMasterEnabled = (checked: boolean) =>
    s.mutateProfile((d) => {
      if (!d.packs.windsystool || typeof d.packs.windsystool !== 'object') d.packs.windsystool = {};
      (d.packs.windsystool as { enabled: boolean }).enabled = checked;
    });

  const filteredTools = React.useMemo(() => {
    const q = tbSearch.trim().toLowerCase();
    return tools.filter(
      (t) =>
        !q ||
        t.name.toLowerCase().includes(q) ||
        t.description.toLowerCase().includes(q) ||
        t.id.toLowerCase().includes(q)
    );
  }, [tbSearch, tools]);

  React.useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (s.activeView !== 'software') return;
      const tag = (e.target as HTMLElement)?.tagName;
      if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT') return;
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'f' && s.softwareTab === 'toolbox') {
        e.preventDefault();
        searchRef.current?.focus();
        return;
      }
      if (s.softwareTab === 'packs') {
        if (!packs.length) return;
        const idx = packs.findIndex((x) => x.id === selectedPackId);
        if (e.key === 'ArrowDown') {
          e.preventDefault();
          setSelectedPackId(packs[Math.min(packs.length - 1, idx + 1)].id);
        } else if (e.key === 'ArrowUp') {
          e.preventDefault();
          setSelectedPackId(packs[Math.max(0, idx <= 0 ? 0 : idx - 1)].id);
        } else if (e.key === ' ' && selectedPackId && p) {
          e.preventDefault();
          const pk = packs.find((x) => x.id === selectedPackId);
          if (pk) {
            const cur = Boolean((p.packs[pk.id] as { enabled?: boolean } | undefined)?.enabled);
            s.mutateProfile((d) => {
              if (!d.packs[pk.id] || typeof d.packs[pk.id] !== 'object') d.packs[pk.id] = {};
              (d.packs[pk.id] as { enabled: boolean }).enabled = !cur;
            });
          }
        }
      } else {
        if (!filteredTools.length) return;
        const idx = filteredTools.findIndex((x) => x.id === selectedToolId);
        if (e.key === 'ArrowDown') {
          e.preventDefault();
          setSelectedToolId(filteredTools[Math.min(filteredTools.length - 1, idx + 1)].id);
        } else if (e.key === 'ArrowUp') {
          e.preventDefault();
          setSelectedToolId(filteredTools[Math.max(0, idx <= 0 ? 0 : idx - 1)].id);
        } else if (e.key === ' ' && selectedToolId) {
          e.preventDefault();
          setLocalTbEnabled((prev) => ({ ...prev, [selectedToolId]: !prev[selectedToolId] }));
        }
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [filteredTools, p, packs, s, selectedPackId, selectedToolId]);

  if (!p) return null;

  const findLocalPack = (pk: PackItem) =>
    localPacks.find((x) => matchPackPattern(x.name, pk.packFilePattern, pk.defaultPackFile));

  const getPackStatus = (pkId: string): SoftwareUpdateItem | undefined =>
    s.updateStatusMap[`pack:${pkId}`];

  const getToolStatus = (toolId: string): SoftwareUpdateItem | undefined =>
    s.updateStatusMap[`toolbox:${toolId}`];

  const packsWithUpdate = packs
    .filter((pk) => getPackStatus(pk.id)?.hasUpdate)
    .map((pk) => pk.id);
  const toolsWithUpdate = tools
    .filter((t) => getToolStatus(t.id)?.hasUpdate)
    .map((t) => t.id);

  const revealLocalPack = async (fileName: string) => {
    if (!s.catalog?.repoRoot) return;
    try {
      await studioApi.revealInExplorer(`${s.catalog.repoRoot}\\assets\\packs\\${fileName}`);
    } catch (err) {
      s.notify(String(err), 'danger');
    }
  };

  const removeCustomPack = async (id: string) => {
    const targetManifest = customManifest.find((cm) => cm.id.toLowerCase() === id.toLowerCase());
    const targetFileLower = targetManifest?.file?.toLowerCase() || '';
    const targetIdLower = id.toLowerCase();
    try {
      await studioApi.removeCustomSoftware(id, 'pack', s.profileName);
      if (s.profileData && Array.isArray(s.profileData.packs.customPacks)) {
        const prevList = s.profileData.packs.customPacks;
        const filtered = prevList.filter((entry) => {
          if (typeof entry === 'string') {
            const low = entry.toLowerCase();
            return low !== targetFileLower && low !== targetIdLower;
          }
          const entryId = (entry.id || '').toLowerCase();
          const entryFile = (entry.file || '').toLowerCase();
          return (
            entryId !== targetIdLower &&
            (!targetFileLower || entryFile !== targetFileLower)
          );
        });
        if (filtered.length !== prevList.length) {
          const clone = JSON.parse(JSON.stringify(s.profileData));
          clone.packs.customPacks = filtered;
          // Non-builtin profile YAML on disk was already synced by backend; preserve existing dirty flag.
          s.replaceProfileData(clone, s.dirty);
        }
      }
      await s.reloadCatalog();
      s.notify(`已移除自定义安装包：${id}`, 'success');
    } catch (err) {
      s.notify(`移除失败：${String(err)}`, 'danger');
    }
  };

  const removeCustomTool = async (id: string) => {
    try {
      await studioApi.removeCustomSoftware(id, 'toolbox');
      await s.reloadCatalog();
      s.notify(`已移除导入项：${id}`, 'success');
    } catch (err) {
      s.notify(`移除失败：${String(err)}`, 'danger');
    }
  };

  const saveToolboxSelection = async () => {
    setSavingTb(true);
    try {
      const enabledIds = tools.filter((t) => localTbEnabled[t.id]).map((t) => t.id);
      await studioApi.saveToolboxSelection(enabledIds);
      await s.reloadCatalog();
      s.notify(`已保存工具箱勾选（启用 ${enabledIds.length} 项）`, 'success');
      return true;
    } catch (err) {
      s.notify(`保存失败：${String(err)}`, 'danger');
      return false;
    } finally {
      setSavingTb(false);
    }
  };

  const rebuildToolbox = async () => {
    const ok = await saveToolboxSelection();
    if (!ok) return;
    await s.runWorkflowTask('rebuild_toolbox', s.proxyOverride || s.prefs.defaultProxy);
  };

  const updateToolboxOnline = async (only?: string[]) => {
    const ok = await saveToolboxSelection();
    if (!ok) return;
    await s.runWorkflowTask('update_toolbox', s.proxyOverride || s.prefs.defaultProxy, only);
  };

  const selectedPack = packs.find((x) => x.id === selectedPackId) || null;
  const selectedTool = tools.find((x) => x.id === selectedToolId) || null;
  const isPacksTab = s.softwareTab === 'packs';
  const proxy = s.proxyOverride || s.prefs.defaultProxy;

  const isPackOnlineUpdatable = (pk: PackItem) =>
    pk.sourceType === 'github_release' ||
    pk.sourceType === 'direct_url' ||
    pk.sourceType === 'page_scrape';

  const isToolOnlineUpdatable = (t: ToolboxItem) =>
    !t.scrapeOnly &&
    (t.sourceType === 'github_release' ||
      t.sourceType === 'direct_url' ||
      t.sourceType === 'page_scrape');

  const renderPackBadge = (pk: PackItem, hit?: { name: string; sizeMb: number }) => {
    const st = getPackStatus(pk.id);
    if (st?.status === 'update_failed') return <Badge variant="danger">更新失败</Badge>;
    if (st?.hasUpdate) return <Badge variant="warning">有可用更新</Badge>;
    if (st?.status === 'check_failed') return <Badge variant="danger">检测失败</Badge>;
    if (st?.category === 'skipped' && hit) return <Badge variant="neutral">已跳过</Badge>;
    if (st?.status === 'up_to_date' && hit) return <Badge variant="success">已是最新</Badge>;
    if (hit) return <Badge variant="success" title={hit.name}>已就绪</Badge>;
    return <Badge variant="warning">未打包</Badge>;
  };

  const renderToolBadge = (t: ToolboxItem) => {
    const st = getToolStatus(t.id);
    if (st?.status === 'update_failed') return <Badge variant="danger">更新失败</Badge>;
    if (st?.hasUpdate) return <Badge variant="warning">有可用更新</Badge>;
    if (st?.status === 'check_failed') return <Badge variant="danger">检测失败</Badge>;
    if (st?.category === 'cannot_update') return <Badge variant="warning">无法自动更新</Badge>;
    if (st?.status === 'up_to_date') return <Badge variant="success">已是最新</Badge>;
    if (t.sourceType === 'user_imported') {
      return (
        <Badge variant="success">
          {t.importMode === 'manual_installer' ? '导入·手动' : '导入·便携'}
        </Badge>
      );
    }
    if (t.sourceType === 'built_in_script') return <Badge variant="info">内置脚本</Badge>;
    return <Badge variant="neutral">本地内置</Badge>;
  };

  return (
    <Tabs value={s.softwareTab} onValueChange={s.setSoftwareTab} className="flex h-full min-h-0 flex-col">
      <WorkspaceHeader
        title="5. 软件与工具箱"
        showInspectorToggle
        inspectorOpen={s.inspectorOpen}
        onToggleInspector={() => s.setInspectorOpen(!s.inspectorOpen)}
        centerSlot={
          <SegmentedTabsList>
            <SegmentedTabsTrigger value="packs">预装软件与运行库</SegmentedTabsTrigger>
            <SegmentedTabsTrigger value="toolbox">WindsysTool 工具箱</SegmentedTabsTrigger>
          </SegmentedTabsList>
        }
        actions={
          isPacksTab ? (
            <>
              {s.updateCenter.items.length > 0 && (
                <Button size="sm" variant="ghost" onClick={() => s.setUpdateCenterOpen(true)}>
                  更新中心
                </Button>
              )}
              <Button
                size="sm"
                variant="secondary"
                loading={s.checkingUpdates === 'packs' || s.checkingUpdates === 'all'}
                disabled={s.checkingUpdates !== 'none'}
                onClick={() => s.checkUpdates('packs')}
              >
                <SearchCheck className="h-3.5 w-3.5" />
                检查更新
              </Button>
              <Button
                size="sm"
                variant={packsWithUpdate.length > 0 ? 'primary' : 'outline'}
                disabled={Boolean(s.activeTaskId)}
                onClick={() =>
                  s.runWorkflowTask(
                    'update_packs',
                    proxy,
                    packsWithUpdate.length > 0 ? packsWithUpdate : undefined
                  )
                }
              >
                <Download className="h-3.5 w-3.5" />
                {packsWithUpdate.length > 0 ? `更新可用项 (${packsWithUpdate.length})` : '在线更新'}
              </Button>
            </>
          ) : (
            <>
              {s.updateCenter.items.length > 0 && (
                <Button size="sm" variant="ghost" onClick={() => s.setUpdateCenterOpen(true)}>
                  更新中心
                </Button>
              )}
              <Button
                size="sm"
                variant="secondary"
                loading={s.checkingUpdates === 'toolbox' || s.checkingUpdates === 'all'}
                disabled={s.checkingUpdates !== 'none'}
                onClick={() => s.checkUpdates('toolbox')}
              >
                <SearchCheck className="h-3.5 w-3.5" />
                检查更新
              </Button>
              <Button
                size="sm"
                variant="secondary"
                loading={savingTb}
                onClick={saveToolboxSelection}
              >
                <Save className="h-3.5 w-3.5" />
                保存勾选
              </Button>
              <Button
                size="sm"
                variant={toolsWithUpdate.length > 0 ? 'primary' : 'outline'}
                disabled={Boolean(s.activeTaskId)}
                onClick={() =>
                  updateToolboxOnline(toolsWithUpdate.length > 0 ? toolsWithUpdate : undefined)
                }
              >
                <Download className="h-3.5 w-3.5" />
                {toolsWithUpdate.length > 0
                  ? `更新可用项 (${toolsWithUpdate.length})`
                  : '在线更新'}
              </Button>
              <Button
                size="sm"
                variant="primary"
                disabled={Boolean(s.activeTaskId)}
                onClick={rebuildToolbox}
              >
                <RefreshCw className="h-3.5 w-3.5" />
                本地重打包
              </Button>
            </>
          )
        }
      />

      <div className="flex min-h-0 flex-1 overflow-hidden">
        <div className="flex min-w-0 flex-1 flex-col overflow-hidden">
          {/* Sub-tab 1: WTDR.Pack core & custom silent packages */}
          <TabsContent value="packs" className="animate-view-enter flex-1 overflow-y-auto focus:outline-none">
            <div className="flex flex-wrap items-center justify-between gap-2.5 border-b border-border bg-surface px-3.5 py-2">
              <div className="flex items-center gap-2 text-[12px] text-fg-secondary">
                <Button
                  size="sm"
                  variant="secondary"
                  onClick={async () => {
                    const f = await studioApi.pickFile('导入或替换安装包', ['exe', 'msi', 'zip', '7z']);
                    if (f) await s.openImportForPath(f);
                  }}
                >
                  <PackagePlus className="h-3.5 w-3.5" />
                  导入 / 替换安装包
                </Button>
                <span className="hidden text-fg-muted sm:inline">
                  也可直接将 <code>.exe</code> / <code>.msi</code> / <code>.7z</code> 拖入窗口替换任意组件
                </span>
              </div>
              {packsWithUpdate.length > 0 && (
                <Badge variant="warning">检测到 {packsWithUpdate.length} 项有可用更新</Badge>
              )}
            </div>

            <CollapsibleGroup title="核心软件与运行库 (WTDR.Pack)" count={packs.length} defaultOpen>
              <table className="w-full table-fixed border-collapse text-left text-[12.5px]">
                <tbody className="divide-y divide-border/70">
                  {packs.map((pk) => {
                    const cfg = (p.packs[pk.id] as { enabled?: boolean; mode?: string } | undefined) || {
                      enabled: pk.defaultEnabled,
                      mode: pk.defaultMode,
                    };
                    const hit = findLocalPack(pk);
                    const st = getPackStatus(pk.id);
                    const isSel = selectedPackId === pk.id;
                    const canReplace = pk.id !== 'windsystool';
                    return (
                      <ContextMenu key={pk.id}>
                        <ContextMenuTrigger asChild>
                          <tr
                            aria-selected={isSel}
                            onClick={() => setSelectedPackId(pk.id)}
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
                                    总开关 · 已选 {enabledToolCount} 项
                                  </Badge>
                                )}
                              </div>
                            </td>
                            <td className="w-[74px] px-2">
                              <Badge variant={pk.firstDesktop ? 'info' : 'neutral'}>
                                {pk.firstDesktop ? '桌面期' : '部署期'}
                              </Badge>
                            </td>
                            <td className="hidden w-[104px] px-2 text-right font-mono text-[11px] text-fg-muted tabular-nums lg:table-cell">
                              {hit ? formatSizeMb(hit.sizeMb) : '—'}
                            </td>
                            <td className="w-[100px] pr-3.5 pl-2 text-right">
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
                          {isPackOnlineUpdatable(pk) && (
                            <ContextMenuItem
                              disabled={Boolean(s.activeTaskId)}
                              onSelect={() => s.runWorkflowTask('update_packs', proxy, [pk.id])}
                            >
                              <Download className="h-3.5 w-3.5" />
                              {st?.hasUpdate ? '更新至最新版' : '重新在线更新'}
                            </ContextMenuItem>
                          )}
                          {canReplace && (
                            <ContextMenuItem
                              onSelect={() => s.setReplaceTarget({ kind: 'pack', id: pk.id })}
                            >
                              <UploadCloud className="h-3.5 w-3.5" />
                              替换安装文件…
                            </ContextMenuItem>
                          )}
                          {hit && (
                            <>
                              <ContextMenuSeparator />
                              <ContextMenuItem onSelect={() => revealLocalPack(hit.name)}>
                                <FolderOpen className="h-3.5 w-3.5" />
                                在资源管理器中定位 .7z
                              </ContextMenuItem>
                              <ContextMenuItem
                                onSelect={async () => {
                                  await copyToClipboard(hit.name);
                                  s.notify('已复制包文件名', 'success');
                                }}
                              >
                                <Copy className="h-3.5 w-3.5" />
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
              title="已封装的自定义静默安装包"
              count={customManifest.length}
              defaultOpen
            >
              {customManifest.length === 0 ? (
                <div className="px-4 py-6 text-[12px] text-fg-muted bg-surface">
                  暂无自定义静默安装包。可点击上方「导入 / 替换安装包」选择 .exe/.msi 并封装为 WTDR.Pack。
                </div>
              ) : (
                <div className="divide-y divide-border bg-surface">
                  {customManifest.map((cm) => (
                    <div key={cm.id} className="flex items-center justify-between gap-3 px-4 py-2.5">
                      <div className="min-w-0">
                        <div className="flex items-center gap-2">
                          <span className="truncate text-[12.5px] font-medium text-fg">{cm.title}</span>
                          <Badge variant={cm.firstDesktop ? 'info' : 'neutral'}>
                            {cm.firstDesktop ? '桌面期' : '部署期'}
                          </Badge>
                          <Badge variant="success">用户导入</Badge>
                        </div>
                        <div className="truncate text-[11.5px] text-fg-muted">
                          <code className="mr-1.5">{cm.file}</code>
                          参数：{cm.silentArgs || '(无)'}
                        </div>
                      </div>
                      <Button size="sm" variant="danger" onClick={() => removeCustomPack(cm.id)}>
                        <Trash2 className="h-3.5 w-3.5" />
                        移除
                      </Button>
                    </div>
                  ))}
                </div>
              )}
            </CollapsibleGroup>
          </TabsContent>

          {/* Sub-tab 2: WindsysTool toolbox */}
          <TabsContent value="toolbox" className="animate-view-enter flex h-full flex-col focus:outline-none">
            <div className="flex flex-wrap items-center justify-between gap-2.5 border-b border-border bg-surface px-3.5 py-2.5">
              <div className="flex flex-wrap items-center gap-2">
                <Button
                  size="sm"
                  variant="primary"
                  onClick={async () => {
                    const f = await studioApi.pickFile('选择软件或安装包', ['exe', 'msi', 'zip', '7z']);
                    if (f) await s.openImportForPath(f);
                  }}
                >
                  <PackagePlus className="h-3.5 w-3.5" />
                  导入文件
                </Button>
                <Button
                  size="sm"
                  variant="secondary"
                  onClick={async () => {
                    const d = await studioApi.pickDirectory('选择便携工具文件夹');
                    if (d) await s.openImportForPath(d);
                  }}
                >
                  <UploadCloud className="h-3.5 w-3.5" />
                  导入文件夹
                </Button>
                <label className="ml-1 inline-flex cursor-pointer items-center gap-2 rounded-[6px] border border-border bg-subtle px-2.5 py-1 text-[12px] text-fg-secondary">
                  <Switch
                    checked={toolboxMasterEnabled}
                    onCheckedChange={(c) => setToolboxMasterEnabled(c === true)}
                    aria-label="在当前方案中启用工具箱"
                  />
                  <span>在当前方案中启用工具箱</span>
                </label>
                <HelpTip help={s.helpFor('customImportModes')} />
              </div>

              <SearchInput
                ref={searchRef}
                value={tbSearch}
                onChange={setTbSearch}
                placeholder="搜索工具名称或说明…"
                className="w-[220px]"
              />
            </div>

            {!toolboxMasterEnabled && (
              <div className="px-3.5 pt-2.5">
                <AlertBanner
                  tone="warning"
                  title="当前方案未启用工具箱"
                  action={
                    <Button size="sm" variant="primary" onClick={() => setToolboxMasterEnabled(true)}>
                      立即启用
                    </Button>
                  }
                >
                  你可以在下方自由勾选工具并点击「本地重打包」，但只有打开上方总开关后，工具箱才会被打包进本次镜像。
                </AlertBanner>
              </div>
            )}

            <div className="flex-1 overflow-y-auto">
              {CAT_ORDER.map((cat) => {
                const items = filteredTools.filter(
                  (t) => t.category === cat || (cat === 'custom' && !CAT_LABELS[t.category])
                );
                if (!items.length) return null;
                return (
                  <CollapsibleGroup key={cat} title={CAT_LABELS[cat] || cat} count={items.length} defaultOpen>
                    <table className="w-full table-fixed border-collapse text-left text-[12.5px]">
                      <tbody className="divide-y divide-border/70">
                        {items.map((t: ToolboxItem) => {
                          const isSel = selectedToolId === t.id;
                          const isCustom = t.sourceType === 'user_imported';
                          const checked = Boolean(localTbEnabled[t.id]);
                          const st = getToolStatus(t.id);
                          return (
                            <ContextMenu key={t.id}>
                              <ContextMenuTrigger asChild>
                                <tr
                                  aria-selected={isSel}
                                  onClick={() => setSelectedToolId(t.id)}
                                  className={cn(
                                    'h-9 cursor-pointer transition-colors duration-100',
                                    isSel ? 'bg-selected' : 'hover:bg-hover/55'
                                  )}
                                >
                                  <td className="w-10 px-3 text-center" onClick={(e) => e.stopPropagation()}>
                                    <Checkbox
                                      checked={checked}
                                      aria-label={`启用 ${t.name}`}
                                      onCheckedChange={(c) =>
                                        setLocalTbEnabled((prev) => ({ ...prev, [t.id]: c === true }))
                                      }
                                    />
                                  </td>
                                  <td className="min-w-[160px] px-2 font-medium text-fg">
                                    <span className="truncate block">{t.name}</span>
                                  </td>
                                  <td className="hidden max-w-[180px] truncate px-2 font-mono text-[11px] text-fg-muted lg:table-cell">
                                    {t.targetExe || '—'}
                                  </td>
                                  <td className="w-[116px] pr-3.5 pl-2 text-right">
                                    {renderToolBadge(t)}
                                  </td>
                                </tr>
                              </ContextMenuTrigger>
                              <ContextMenuContent>
                                <ContextMenuItem
                                  onSelect={() =>
                                    setLocalTbEnabled((prev) => ({ ...prev, [t.id]: !checked }))
                                  }
                                >
                                  {checked ? '从工具箱取消勾选' : '勾选加入工具箱'}
                                </ContextMenuItem>
                                {isToolOnlineUpdatable(t) && (
                                  <ContextMenuItem
                                    disabled={Boolean(s.activeTaskId)}
                                    onSelect={() => updateToolboxOnline([t.id])}
                                  >
                                    <Download className="h-3.5 w-3.5" />
                                    {st?.hasUpdate ? '在线更新此工具' : '重新在线更新'}
                                  </ContextMenuItem>
                                )}
                                {t.sourceType !== 'built_in_script' && (
                                  <ContextMenuItem
                                    onSelect={() => s.setReplaceTarget({ kind: 'toolbox', id: t.id })}
                                  >
                                    <UploadCloud className="h-3.5 w-3.5" />
                                    手动替换文件 / 目录…
                                  </ContextMenuItem>
                                )}
                                <ContextMenuSeparator />
                                <ContextMenuItem
                                  onSelect={async () => {
                                    await copyToClipboard(t.id);
                                    s.notify(`已复制工具 ID: ${t.id}`, 'success');
                                  }}
                                >
                                  <Copy className="h-3.5 w-3.5" />
                                  复制工具 ID
                                </ContextMenuItem>
                                {t.targetExe && (
                                  <ContextMenuItem
                                    onSelect={async () => {
                                      await copyToClipboard(t.targetExe);
                                      s.notify('已复制主程序名', 'success');
                                    }}
                                  >
                                    复制主程序路径
                                  </ContextMenuItem>
                                )}
                                {isCustom && (
                                  <>
                                    <ContextMenuSeparator />
                                    <ContextMenuItem danger onSelect={() => removeCustomTool(t.id)}>
                                      <Trash2 className="h-3.5 w-3.5" />
                                      移除导入项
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
                );
              })}
            </div>
          </TabsContent>
        </div>

        {/* Right Detail Inspector */}
        <InspectorPanel
          open={s.inspectorOpen}
          title={isPacksTab ? '软件包详情' : '工具详情'}
          onClose={() => s.setInspectorOpen(false)}
        >
          {isPacksTab && selectedPack ? (
            (() => {
              const hit = findLocalPack(selectedPack);
              const st = getPackStatus(selectedPack.id);
              const cfg = (p.packs[selectedPack.id] as { enabled?: boolean; mode?: string } | undefined) || {
                enabled: selectedPack.defaultEnabled,
                mode: selectedPack.defaultMode,
              };
              const canReplace = selectedPack.id !== 'windsystool';
              const manualUrl = selectedPack.manualDownloadUrl || st?.manualDownloadUrl || '';
              return (
                <div className="flex flex-col gap-3.5">
                  <div>
                    <h3 className="text-[14px] font-semibold text-fg">{selectedPack.name}</h3>
                    <div className="mt-1 flex flex-wrap gap-1.5">
                      <Badge variant={selectedPack.firstDesktop ? 'info' : 'neutral'}>
                        {selectedPack.firstDesktop ? '首次桌面期安装' : '系统部署期安装'}
                      </Badge>
                      {renderPackBadge(selectedPack, hit)}
                    </div>
                  </div>

                  <p className="text-[12.5px] leading-relaxed text-fg-secondary">
                    {selectedPack.description}
                  </p>

                  {st?.status === 'update_failed' && (
                    <AlertBanner
                      tone="danger"
                      title="自动更新失败"
                      action={
                        canReplace ? (
                          <Button
                            size="sm"
                            variant="danger"
                            onClick={() =>
                              s.setReplaceTarget({
                                kind: 'pack',
                                id: selectedPack.id,
                                errorHint: st.error,
                              })
                            }
                          >
                            手动选择更新包
                          </Button>
                        ) : undefined
                      }
                    >
                      <div className="break-words text-[11.5px]">{st.error}</div>
                    </AlertBanner>
                  )}

                  {st?.hasUpdate && st.status !== 'update_failed' && (
                    <AlertBanner
                      tone="warning"
                      title="检测到可用更新"
                      action={
                        <Button
                          size="sm"
                          variant="primary"
                          disabled={Boolean(s.activeTaskId)}
                          onClick={() => s.runWorkflowTask('update_packs', proxy, [selectedPack.id])}
                        >
                          立即更新
                        </Button>
                      }
                    >
                      当前：{st.localVersion || '未安装'} → 最新：{st.remoteVersion || '远端新版'}
                    </AlertBanner>
                  )}

                  {selectedPack.supportsMode && selectedPack.modes && (
                    <div className="flex flex-col gap-1.5 rounded-[8px] border border-border bg-subtle p-3">
                      <div className="flex items-center gap-1.5 text-[12px] font-semibold text-fg">
                        <span>安装方式</span>
                        <HelpTip help={s.helpFor('vcredistMode')} />
                      </div>
                      <Select
                        value={cfg.mode || selectedPack.defaultMode}
                        onValueChange={(val) =>
                          s.mutateProfile((d) => {
                            if (!d.packs[selectedPack.id] || typeof d.packs[selectedPack.id] !== 'object') {
                              d.packs[selectedPack.id] = {};
                            }
                            (d.packs[selectedPack.id] as { mode: string }).mode = val;
                          })
                        }
                      >
                        <SelectTrigger className="bg-surface">
                          <SelectValue />
                        </SelectTrigger>
                        <SelectContent>
                          {Object.entries(selectedPack.modes).map(([k, lbl]) => (
                            <SelectItem key={k} value={k}>
                              {lbl}
                            </SelectItem>
                          ))}
                        </SelectContent>
                      </Select>
                    </div>
                  )}

                  <div className="flex flex-col gap-1.5 border-t border-border pt-3 text-[11.5px] text-fg-muted">
                    <div>
                      匹配规则：<code className="text-fg-secondary">{selectedPack.packFilePattern}</code>
                    </div>
                    <div>
                      当前文件：<code className="text-fg-secondary break-all">{hit ? hit.name : selectedPack.defaultPackFile}</code>
                    </div>
                    {st?.localVersion && (
                      <div>
                        本地版本：<code className="text-fg-secondary">{st.localVersion}</code>
                      </div>
                    )}
                    {st?.remoteVersion && (
                      <div>
                        远端版本：<code className="text-fg-secondary">{st.remoteVersion}</code>
                      </div>
                    )}
                    {hit && (
                      <div>
                        包体积：<code className="text-fg-secondary">{formatSizeMb(hit.sizeMb)}</code>
                      </div>
                    )}
                  </div>

                  <div className="flex flex-col gap-2">
                    {selectedPack.id === 'windsystool' && (
                      <div className="flex flex-col gap-2 rounded-[8px] border border-border bg-subtle p-3 text-[12px] text-fg-secondary">
                        <div>
                          此处是<strong>当前方案是否包含工具箱的总开关</strong>；具体收录哪些工具（当前已勾选{' '}
                          <strong className="text-fg tabular-nums">{enabledToolCount}</strong> 项）请在「WindsysTool 工具箱」页签定制。
                        </div>
                        <Button
                          size="sm"
                          variant="primary"
                          onClick={() => s.setSoftwareTab('toolbox')}
                        >
                          定制工具箱子项
                          <ArrowRight className="h-3.5 w-3.5" />
                        </Button>
                      </div>
                    )}
                    {canReplace && (
                      <Button
                        size="sm"
                        variant="secondary"
                        onClick={() => s.setReplaceTarget({ kind: 'pack', id: selectedPack.id })}
                      >
                        <UploadCloud className="h-3.5 w-3.5" />
                        替换安装文件…
                      </Button>
                    )}
                    {isPackOnlineUpdatable(selectedPack) && (
                      <Button
                        size="sm"
                        variant="outline"
                        disabled={Boolean(s.activeTaskId)}
                        onClick={() => s.runWorkflowTask('update_packs', proxy, [selectedPack.id])}
                      >
                        <Download className="h-3.5 w-3.5" />
                        {st?.hasUpdate ? '在线更新至最新版' : '重新在线拉取'}
                      </Button>
                    )}
                    {manualUrl && manualUrl.startsWith('https://') && (
                      <Button
                        size="sm"
                        variant="ghost"
                        onClick={async () => {
                          try {
                            await studioApi.openExternalUrl(manualUrl);
                          } catch (err) {
                            s.notify(String(err), 'danger');
                          }
                        }}
                      >
                        <ExternalLink className="h-3.5 w-3.5" />
                        打开官方手动下载页
                      </Button>
                    )}
                    {hit && (
                      <Button size="sm" variant="ghost" onClick={() => revealLocalPack(hit.name)}>
                        <FolderOpen className="h-3.5 w-3.5" />
                        在资源管理器中定位 .7z
                      </Button>
                    )}
                  </div>
                </div>
              );
            })()
          ) : !isPacksTab && selectedTool ? (
            (() => {
              const st = getToolStatus(selectedTool.id);
              const manualUrl =
                selectedTool.manualDownloadUrl ||
                st?.manualDownloadUrl ||
                selectedTool.pageUrl ||
                selectedTool.downloadUrl ||
                '';
              return (
                <div className="flex flex-col gap-3.5">
                  <div>
                    <h3 className="text-[14px] font-semibold text-fg">{selectedTool.name}</h3>
                    <div className="mt-1 flex flex-wrap items-center gap-1.5">
                      <span className="font-mono text-[11px] text-fg-muted">{selectedTool.id}</span>
                      {renderToolBadge(selectedTool)}
                    </div>
                  </div>
                  <p className="text-[12.5px] leading-relaxed text-fg-secondary">
                    {selectedTool.description}
                  </p>

                  {st?.status === 'update_failed' && (
                    <AlertBanner
                      tone="danger"
                      title="自动更新失败"
                      action={
                        selectedTool.sourceType !== 'built_in_script' ? (
                          <Button
                            size="sm"
                            variant="danger"
                            onClick={() =>
                              s.setReplaceTarget({
                                kind: 'toolbox',
                                id: selectedTool.id,
                                errorHint: st.error,
                              })
                            }
                          >
                            手动选择更新包
                          </Button>
                        ) : undefined
                      }
                    >
                      <div className="break-words text-[11.5px]">{st.error}</div>
                    </AlertBanner>
                  )}

                  {st?.hasUpdate && st.status !== 'update_failed' && (
                    <AlertBanner
                      tone="warning"
                      title="检测到可用更新"
                      action={
                        <Button
                          size="sm"
                          variant="primary"
                          disabled={Boolean(s.activeTaskId)}
                          onClick={() => updateToolboxOnline([selectedTool.id])}
                        >
                          立即更新
                        </Button>
                      }
                    >
                      当前：{st.localVersion || '本地版'} → 最新：{st.remoteVersion || '远端新版'}
                    </AlertBanner>
                  )}

                  <div className="flex flex-col gap-1.5 rounded-[8px] border border-border bg-subtle p-3 text-[11.5px]">
                    <div>
                      <span className="text-fg-muted">快捷方式：</span>
                      <span className="text-fg">{selectedTool.shortcutName || selectedTool.name}</span>
                    </div>
                    <div>
                      <span className="text-fg-muted">子目录：</span>
                      <code className="text-fg-secondary">{selectedTool.targetSubDir || '—'}</code>
                    </div>
                    <div>
                      <span className="text-fg-muted">主程序：</span>
                      <code className="text-fg-secondary">{selectedTool.targetExe || '—'}</code>
                    </div>
                  </div>

                  <div className="flex flex-col gap-2">
                    {selectedTool.sourceType !== 'built_in_script' && (
                      <Button
                        size="sm"
                        variant="secondary"
                        onClick={() => s.setReplaceTarget({ kind: 'toolbox', id: selectedTool.id })}
                      >
                        <UploadCloud className="h-3.5 w-3.5" />
                        手动替换文件 / 目录…
                      </Button>
                    )}
                    {isToolOnlineUpdatable(selectedTool) && (
                      <Button
                        size="sm"
                        variant="outline"
                        disabled={Boolean(s.activeTaskId)}
                        onClick={() => updateToolboxOnline([selectedTool.id])}
                      >
                        <Download className="h-3.5 w-3.5" />
                        在线更新此项
                      </Button>
                    )}
                    {manualUrl && manualUrl.startsWith('https://') && (
                      <Button
                        size="sm"
                        variant="ghost"
                        onClick={async () => {
                          try {
                            await studioApi.openExternalUrl(manualUrl);
                          } catch (err) {
                            s.notify(String(err), 'danger');
                          }
                        }}
                      >
                        <ExternalLink className="h-3.5 w-3.5" />
                        打开官方页面
                      </Button>
                    )}
                    {selectedTool.sourceType === 'user_imported' && (
                      <Button size="sm" variant="danger" onClick={() => removeCustomTool(selectedTool.id)}>
                        <Trash2 className="h-3.5 w-3.5" />
                        移除导入项
                      </Button>
                    )}
                  </div>
                </div>
              );
            })()
          ) : null}
        </InspectorPanel>
      </div>
    </Tabs>
  );
}
