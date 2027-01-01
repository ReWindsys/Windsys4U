import type * as React from 'react';
import {
  ArrowRight,
  Download,
  ExternalLink,
  FolderOpen,
  Trash2,
  UploadCloud,
} from 'lucide-react';
import { studioApi } from '../../api/bridge';
import { useStudio } from '../../store/studioStore';
import type {
  CustomPackManifestItem,
  CustomPackRef,
  PackItem,
  PackRunTiming,
  ProfileData,
  SoftwareUpdateItem,
  ToolboxItemAvailability,
  ToolboxItem,
} from '../../types';
import { InspectorPanel } from '../../components/shell/InspectorPanel';
import {
  AlertBanner,
  Badge,
  Button,
  Checkbox,
  HelpTip,
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '../../components/ui';
import {
  formatInternalPackTiming,
  formatSizeMb,
  getCustomPackRef,
  getCustomTimingBadge,
  getSourceKindLabel,
  resolveCustomTiming,
} from './softwareHelpers';

interface SoftwareInspectorPanelProps {
  profileData: ProfileData;
  isPacksTab: boolean;
  selectedPack: PackItem | null;
  selectedCustomPack: CustomPackManifestItem | null;
  selectedTool: ToolboxItem | null;
  requiredPackIdSet: Set<string>;
  wtPlusUrl: string;
  enabledToolCount: number;
  proxy: string | undefined;
  findLocalPack: (pk: PackItem) => { name: string; sizeMb: number } | undefined;
  findLocalFile: (fileName: string) => { name: string; sizeMb: number } | undefined;
  getPackStatus: (pkId: string) => SoftwareUpdateItem | undefined;
  getToolStatus: (toolId: string) => SoftwareUpdateItem | undefined;
  getToolAvail: (t: ToolboxItem) => ToolboxItemAvailability | undefined;
  isToolLockedByMissingWtPlus: (t: ToolboxItem) => boolean;
  isPackOnlineUpdatable: (pk: PackItem) => boolean;
  isToolOnlineUpdatable: (t: ToolboxItem) => boolean;
  renderPackBadge: (pk: PackItem, hit?: { name: string; sizeMb: number }) => React.ReactNode;
  renderToolBadge: (t: ToolboxItem) => React.ReactNode;
  revealLocalPack: (fileName: string) => Promise<void>;
  updateCustomPackRef: (cm: CustomPackManifestItem, patch: Partial<CustomPackRef>) => void;
  removeCustomPack: (id: string) => Promise<void>;
  updateToolboxOnline: (only?: string[]) => Promise<void>;
  removeCustomTool: (id: string) => Promise<void>;
}

export function SoftwareInspectorPanel({
  profileData: p,
  isPacksTab,
  selectedPack,
  selectedCustomPack,
  selectedTool,
  requiredPackIdSet,
  wtPlusUrl,
  enabledToolCount,
  proxy,
  findLocalPack,
  findLocalFile,
  getPackStatus,
  getToolStatus,
  getToolAvail,
  isToolLockedByMissingWtPlus,
  isPackOnlineUpdatable,
  isToolOnlineUpdatable,
  renderPackBadge,
  renderToolBadge,
  revealLocalPack,
  updateCustomPackRef,
  removeCustomPack,
  updateToolboxOnline,
  removeCustomTool,
}: SoftwareInspectorPanelProps) {
  const s = useStudio();

  return (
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

              {!hit && requiredPackIdSet.has(selectedPack.id.toLowerCase()) && (
                <AlertBanner tone="warning" title="需离线补充包 WindsysTools+">
                  <div className="flex flex-col gap-2">
                    <span>
                      该组件包含在 <code>WindsysTools+.zip</code> 中，请下载解压覆盖至工作流根目录，或点击下方「替换安装文件…」手动导入。
                    </span>
                    <div>
                      <Button
                        size="sm"
                        variant="outline"
                        onClick={async () => {
                          try {
                            await studioApi.openExternalUrl(wtPlusUrl);
                          } catch (err) {
                            s.notify(String(err), 'danger');
                          }
                        }}
                      >
                        <ExternalLink className="h-3.5 w-3.5" aria-hidden="true" />
                        打开 Release 下载页
                      </Button>
                    </div>
                  </div>
                </AlertBanner>
              )}

              {st?.status === 'check_failed' && (
                <AlertBanner
                  tone={hit ? 'warning' : 'danger'}
                  title={hit ? '在线检测失败（本地旧包仍可用）' : '在线检测失败（本地无文件）'}
                >
                  <div className="break-words text-[11.5px]">{st.error || st.reason}</div>
                  <div className="mt-1 text-[11px] opacity-90">
                    {hit
                      ? `离线构建可正常使用当前本地包：${hit.name}。`
                      : '当前本地尚无可用安装包，请检查网络/代理或手动替换。'}
                  </div>
                </AlertBanner>
              )}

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
                  当前文件：<code className="break-all text-fg-secondary">{hit ? hit.name : selectedPack.defaultPackFile}</code>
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
                      <strong className="tabular-nums text-fg">{enabledToolCount}</strong> 项）请在「WindsysTool 工具箱」页签定制。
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
      ) : isPacksTab && selectedCustomPack ? (
        (() => {
          const entryHit = getCustomPackRef(p.packs.customPacks, selectedCustomPack);
          const enabled = Boolean(entryHit);
          const timing = resolveCustomTiming(entryHit?.ref, selectedCustomPack);
          const tBadge = getCustomTimingBadge(timing, selectedCustomPack.packMeta?.runTiming);
          const localHit = findLocalFile(selectedCustomPack.file);
          const isWtdr = selectedCustomPack.sourceKind === 'wtdr_pack';
          const meta = selectedCustomPack.packMeta;
          return (
            <div className="flex flex-col gap-3.5">
              <div>
                <h3 className="text-[14px] font-semibold text-fg">{selectedCustomPack.title}</h3>
                <div className="mt-1 flex flex-wrap gap-1.5">
                  <Badge variant="neutral">{getSourceKindLabel(selectedCustomPack.sourceKind)}</Badge>
                  <Badge variant={tBadge.variant}>{tBadge.label}</Badge>
                  <Badge variant={localHit ? 'success' : 'danger'}>
                    {localHit ? '已就绪' : '文件缺失'}
                  </Badge>
                </div>
              </div>

              <p className="text-[12.5px] leading-relaxed text-fg-secondary">
                {selectedCustomPack.description}
              </p>

              {selectedCustomPack.hasVbsWarning && (
                <AlertBanner tone="warning" title="包内包含 .vbs 脚本">
                  Win11 24H2 起微软已弃用 VBScript，相关任务可能无法正常执行。
                </AlertBanner>
              )}

              {enabled && (
                <div className="flex flex-col gap-2.5 rounded-[8px] border border-border bg-subtle p-3">
                  <label className="flex flex-col gap-1 text-[12px] font-semibold text-fg">
                    <span>当前方案执行时机</span>
                    <Select
                      value={timing}
                      onValueChange={(val) =>
                        updateCustomPackRef(selectedCustomPack, {
                          runTiming: val as PackRunTiming,
                        })
                      }
                    >
                      <SelectTrigger className="bg-surface">
                        <SelectValue />
                      </SelectTrigger>
                      <SelectContent>
                        {isWtdr && (
                          <SelectItem value="pack_default">
                            遵循包内配置 — {formatInternalPackTiming(meta?.runTiming)}
                          </SelectItem>
                        )}
                        <SelectItem value="deploy">系统部署期 — SYSTEM 权限</SelectItem>
                        <SelectItem value="desktop">首次进入桌面期</SelectItem>
                      </SelectContent>
                    </Select>
                  </label>
                  <label className="flex min-h-6 cursor-pointer items-center gap-2 text-[12px] text-fg-secondary">
                    <Checkbox
                      checked={Boolean(entryHit?.ref.osUpdate)}
                      onCheckedChange={(c) =>
                        updateCustomPackRef(selectedCustomPack, { osUpdate: c === true })
                      }
                    />
                    大版本覆盖升级时重新应用
                  </label>
                </div>
              )}

              {isWtdr && meta && (
                <div className="flex flex-col gap-1.5 rounded-[8px] border border-border bg-subtle p-3 text-[11.5px] text-fg-secondary">
                  <div className="font-semibold text-fg">Config.ini 摘要</div>
                  <div>包内标题：<span className="text-fg">{meta.title || '未填写'}</span></div>
                  <div>适用系统：<span className="text-fg">{meta.sys || '不限'}</span></div>
                  <div>架构限制：<span className="text-fg">{meta.arch || '不限'}</span></div>
                  <div>包内时机：<span className="text-fg">{formatInternalPackTiming(meta.runTiming)}</span></div>
                  <div>释放路径：<code className="break-all text-fg">{meta.applyPath || '系统盘根目录'}</code></div>
                  {(meta.beforeTasks.length > 0 || meta.afterTasks.length > 0) && (
                    <div className="mt-1 flex flex-col gap-0.5 border-t border-border/70 pt-1.5 font-mono text-[11px] text-fg-muted">
                      {meta.beforeTasks.slice(0, 3).map((t, i) => (
                        <div key={`b-${i}`} className="truncate">前 {i + 1}: {t}</div>
                      ))}
                      {meta.afterTasks.slice(0, 3).map((t, i) => (
                        <div key={`a-${i}`} className="truncate">后 {i + 1}: {t}</div>
                      ))}
                    </div>
                  )}
                </div>
              )}

              <div className="flex flex-col gap-1.5 border-t border-border pt-3 text-[11.5px] text-fg-muted">
                <div>
                  包文件：<code className="break-all text-fg-secondary">{selectedCustomPack.file}</code>
                </div>
                {!isWtdr && (
                  <>
                    <div>
                      主文件：<code className="break-all text-fg-secondary">{selectedCustomPack.mainFile}</code>
                    </div>
                    <div>
                      运行参数：<code className="break-all text-fg-secondary">{selectedCustomPack.silentArgs || '无'}</code>
                    </div>
                    <div>
                      选项：<span className="text-fg-secondary">
                        {selectedCustomPack.hideWindow === false ? '显示窗口' : '隐藏窗口'}
                        {selectedCustomPack.noWait ? ' · 不等待完成' : ' · 等待完成'}
                      </span>
                    </div>
                  </>
                )}
                {localHit && (
                  <div>
                    包体积：<code className="text-fg-secondary">{formatSizeMb(localHit.sizeMb)}</code>
                  </div>
                )}
              </div>

              <div className="flex flex-col gap-2">
                {localHit && (
                  <Button size="sm" variant="secondary" onClick={() => revealLocalPack(selectedCustomPack.file)}>
                    <FolderOpen className="h-3.5 w-3.5" aria-hidden="true" />
                    在资源管理器中定位文件
                  </Button>
                )}
                <Button size="sm" variant="danger" onClick={() => removeCustomPack(selectedCustomPack.id)}>
                  <Trash2 className="h-3.5 w-3.5" aria-hidden="true" />
                  从磁盘彻底移除
                </Button>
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

              {isToolLockedByMissingWtPlus(selectedTool) && (
                <AlertBanner tone="warning" title="需离线补充包 WindsysTools+">
                  <div className="flex flex-col gap-2">
                    <span>
                      本地未检测到该离线工具文件。请下载 <code>WindsysTools+.zip</code> 解压覆盖至工作流根目录，或点击下方「手动替换文件 / 目录…」补齐后即可勾选启用。
                    </span>
                    <div>
                      <Button
                        size="sm"
                        variant="outline"
                        onClick={async () => {
                          try {
                            await studioApi.openExternalUrl(wtPlusUrl);
                          } catch (err) {
                            s.notify(String(err), 'danger');
                          }
                        }}
                      >
                        <ExternalLink className="h-3.5 w-3.5" aria-hidden="true" />
                        打开 Release 下载页
                      </Button>
                    </div>
                  </div>
                </AlertBanner>
              )}

              {(() => {
                const av = getToolAvail(selectedTool);
                if (!av || av.available || !av.onlineUpdatable || av.requiresWindsysToolsPlus) {
                  return null;
                }
                return (
                  <AlertBanner tone="info" title="尚未下载缓存">
                    本地暂无缓存文件，可勾选后点击「在线更新此项」自动拉取最新便携版。
                  </AlertBanner>
                );
              })()}

              {st?.status === 'check_failed' && (() => {
                const av = getToolAvail(selectedTool);
                const localOk = Boolean(av?.available || st.localAvailable);
                return (
                  <AlertBanner
                    tone={localOk ? 'warning' : 'danger'}
                    title={localOk ? '在线检测失败（本地已有可用文件）' : '在线检测失败（本地无缓存）'}
                  >
                    <div className="break-words text-[11.5px]">{st.error || st.reason}</div>
                    <div className="mt-1 text-[11px] opacity-90">
                      {localOk
                        ? '本地已有可用工具文件或缓存，重打包与构建不受本次检测失败影响。'
                        : '当前本地尚无该工具文件，请检查网络/代理或手动替换。'}
                    </div>
                  </AlertBanner>
                );
              })()}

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
  );
}
