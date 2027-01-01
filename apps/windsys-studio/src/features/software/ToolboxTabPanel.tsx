import type * as React from 'react';
import {
  Copy,
  Download,
  PackagePlus,
  Trash2,
  UploadCloud,
} from 'lucide-react';
import { studioApi } from '../../api/bridge';
import { useStudio } from '../../store/studioStore';
import { cn, copyToClipboard } from '../../lib/utils';
import type { SoftwareUpdateItem, ToolboxItem, WindsysToolsPlusStatus } from '../../types';
import {
  AlertBanner,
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
  Switch,
  TabsContent,
} from '../../components/ui';
import { CAT_LABELS, CAT_ORDER } from './softwareHelpers';
import { WindsysToolsPlusBanner } from './WindsysToolsPlusBanner';

interface ToolboxTabPanelProps {
  searchRef: React.RefObject<HTMLInputElement | null>;
  tbSearch: string;
  setTbSearch: (v: string) => void;
  toolboxMasterEnabled: boolean;
  setToolboxMasterEnabled: (v: boolean) => void;
  wtPlusMissing: boolean;
  wtPlus?: WindsysToolsPlusStatus;
  wtPlusUrl: string;
  filteredTools: ToolboxItem[];
  selectedToolId: string | null;
  setSelectedToolId: (id: string) => void;
  isToolLockedByMissingWtPlus: (t: ToolboxItem) => boolean;
  getToolStatus: (toolId: string) => SoftwareUpdateItem | undefined;
  isToolOnlineUpdatable: (t: ToolboxItem) => boolean;
  updateToolboxOnline: (only?: string[]) => Promise<void>;
  removeCustomTool: (id: string) => Promise<void>;
  renderToolBadge: (t: ToolboxItem) => React.ReactNode;
}

export function ToolboxTabPanel({
  searchRef,
  tbSearch,
  setTbSearch,
  toolboxMasterEnabled,
  setToolboxMasterEnabled,
  wtPlusMissing,
  wtPlus,
  wtPlusUrl,
  filteredTools,
  selectedToolId,
  setSelectedToolId,
  isToolLockedByMissingWtPlus,
  getToolStatus,
  isToolOnlineUpdatable,
  updateToolboxOnline,
  removeCustomTool,
  renderToolBadge,
}: ToolboxTabPanelProps) {
  const s = useStudio();

  return (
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

      {wtPlusMissing && wtPlus && wtPlus.missingToolboxIds.length > 0 && (
        <WindsysToolsPlusBanner
          variant="toolbox"
          wtPlus={wtPlus}
          wtPlusUrl={wtPlusUrl}
          onReload={() => s.reloadCatalog()}
          onError={(msg) => s.notify(msg, 'danger')}
        />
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
                    const locked = isToolLockedByMissingWtPlus(t);
                    const checked = !locked && Boolean(s.toolboxEnabledMap[t.id]);
                    const st = getToolStatus(t.id);
                    return (
                      <ContextMenu key={t.id}>
                        <ContextMenuTrigger asChild>
                          <tr
                            aria-selected={isSel}
                            onClick={() => setSelectedToolId(t.id)}
                            className={cn(
                              'h-9 cursor-pointer transition-colors duration-100',
                              isSel
                                ? 'bg-selected'
                                : locked
                                ? 'bg-subtle/35 hover:bg-hover/40'
                                : 'hover:bg-hover/55'
                            )}
                          >
                            <td className="w-10 px-3 text-center" onClick={(e) => e.stopPropagation()}>
                              <Checkbox
                                checked={checked}
                                disabled={locked}
                                aria-label={
                                  locked
                                    ? `${t.name}，缺少 WindsysTools+，暂不可勾选`
                                    : `启用 ${t.name}`
                                }
                                onCheckedChange={(c) => {
                                  if (!locked) {
                                    s.setToolboxItemEnabled(t.id, c === true);
                                  }
                                }}
                              />
                            </td>
                            <td
                              className={cn(
                                'min-w-[160px] px-2 font-medium',
                                locked ? 'text-fg-muted opacity-75' : 'text-fg'
                              )}
                            >
                              <span className="block truncate">{t.name}</span>
                            </td>
                            <td
                              className={cn(
                                'hidden max-w-[180px] truncate px-2 font-mono text-[11px] text-fg-muted lg:table-cell',
                                locked && 'opacity-75'
                              )}
                            >
                              {t.targetExe || '—'}
                            </td>
                            <td className="w-[132px] pl-2 pr-3.5 text-right">
                              {renderToolBadge(t)}
                            </td>
                          </tr>
                        </ContextMenuTrigger>
                        <ContextMenuContent>
                          <ContextMenuItem
                            disabled={locked}
                            onSelect={() => {
                              if (!locked) {
                                s.setToolboxItemEnabled(t.id, !checked);
                              }
                            }}
                          >
                            {locked
                              ? '缺少 WindsysTools+，暂不可勾选'
                              : checked
                              ? '从工具箱取消勾选'
                              : '勾选加入工具箱'}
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
  );
}
