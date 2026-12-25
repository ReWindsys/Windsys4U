import * as React from 'react';
import { Copy, RotateCcw, ShieldAlert } from 'lucide-react';
import { useStudio } from '../../store/studioStore';
import { cn, copyToClipboard } from '../../lib/utils';
import type { TweakItem } from '../../types';
import { WorkspaceHeader } from '../../components/shell/WorkspaceHeader';
import { InspectorPanel } from '../../components/shell/InspectorPanel';
import {
  AlertBanner,
  Badge,
  Button,
  CollapsibleGroup,
  ContextMenu,
  ContextMenuContent,
  ContextMenuItem,
  ContextMenuSeparator,
  ContextMenuTrigger,
  FormField,
  HelpTip,
  Input,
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

const GROUP_NAMES: Record<string, string> = {
  security: '安全与权限',
  win11_modern: 'Win11 24H2–26H2 现代治理',
  performance: '性能与电源',
  privacy: '隐私与去广告',
  explorer: '资源管理器与桌面',
  taskbar: '任务栏',
  ime: '输入法',
  updates: 'Windows 更新',
};

export function TweaksStep() {
  const s = useStudio();
  const p = s.profileData;
  const tweaks = s.catalog?.tweaks.tweaks || [];
  const [search, setSearch] = React.useState('');
  const [selectedId, setSelectedId] = React.useState<string | null>(null);
  const searchRef = React.useRef<HTMLInputElement>(null);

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

  React.useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (s.activeView !== 'tweaks' || s.tweaksTab !== 'list') return;
      const tag = (e.target as HTMLElement)?.tagName;
      if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT') return;
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'f') {
        e.preventDefault();
        searchRef.current?.focus();
        return;
      }
      if (!flatFiltered.length) return;
      const idx = flatFiltered.findIndex((x) => x.id === selectedId);
      if (e.key === 'ArrowDown') {
        e.preventDefault();
        setSelectedId(flatFiltered[Math.min(flatFiltered.length - 1, idx + 1)].id);
      } else if (e.key === 'ArrowUp') {
        e.preventDefault();
        setSelectedId(flatFiltered[Math.max(0, idx <= 0 ? 0 : idx - 1)].id);
      } else if (e.key === ' ' && selectedId && p) {
        const cur = flatFiltered.find((x) => x.id === selectedId);
        if (cur && cur.type === 'bool') {
          e.preventDefault();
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
  }, [flatFiltered, p, s, selectedId]);

  if (!p) return null;

  const h = (id: string) => s.helpFor(id);
  const chromeEnabled = Boolean((p.packs['chrome'] as { enabled?: boolean } | undefined)?.enabled);
  const showEdgeWarn = p.eeaRegion.enabled && p.eeaRegion.uninstallEdge && !chromeEnabled;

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
        {/* Main pane */}
        <div className={cn('min-w-0 flex-1 overflow-y-auto', isListTab ? '' : 'p-5')}>
          {/* Sub-tab 1: Modern features & hardware bypass */}
          <TabsContent value="modern" className="animate-view-enter mx-auto flex max-w-[920px] flex-col gap-4 focus:outline-none">
            <section className="rounded-[8px] border border-border bg-surface p-4">
              <h2 className="mb-3 text-[13.5px] font-semibold text-fg">现代特性与版本策略</h2>
              <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                <FormField label="原生 Windows 11 sudo 模式" help={h('builtinSudoMode')}>
                  <Select
                    value={p.features.builtinSudoMode}
                    onValueChange={(v) => s.mutateProfile((d) => { d.features.builtinSudoMode = v; })}
                  >
                    <SelectTrigger><SelectValue /></SelectTrigger>
                    <SelectContent>
                      <SelectItem value="inline">inline（当前终端内联运行，推荐）</SelectItem>
                      <SelectItem value="disableInput">disableInput（禁用输入新会话）</SelectItem>
                      <SelectItem value="newWindow">newWindow（弹出新窗口）</SelectItem>
                      <SelectItem value="off">off（保持关闭）</SelectItem>
                    </SelectContent>
                  </Select>
                </FormField>
                <FormField label="类 LTSC 锁定版本号（留空自动探测）" htmlFor="ltscVer" help={h('likeLtscTargetVer')}>
                  <Input
                    id="ltscVer"
                    value={p.likeLtsc.targetReleaseVersion || ''}
                    placeholder="如 25H2 / 26H2"
                    onChange={(e) => s.mutateProfile((d) => { d.likeLtsc.targetReleaseVersion = e.target.value.trim(); })}
                  />
                </FormField>
              </div>

              <div className="mt-4 divide-y divide-border rounded-[6px] border border-border overflow-hidden">
                {[
                  {
                    id: 'removeRecall',
                    label: '离线禁用 Windows Recall 可选特性',
                    desc: 'DISM 离线禁用 AI 屏幕记忆快照功能，防止未来更新挂载。',
                    checked: p.features.removeRecall,
                    set: (v: boolean) => s.mutateProfile((d) => { d.features.removeRecall = v; }),
                  },
                  {
                    id: 'likeLtscPause',
                    label: '类 LTSC：锁定当前大版本',
                    desc: '仅接收质量与安全补丁，不推送年度大版本更新。',
                    checked: p.likeLtsc.pauseFeatureUpdates,
                    set: (v: boolean) => s.mutateProfile((d) => { d.likeLtsc.pauseFeatureUpdates = v; }),
                  },
                ].map((r) => (
                  <div key={r.id} className="flex items-center justify-between gap-4 px-3.5 py-2.5">
                    <div>
                      <div className="flex items-center gap-1.5 text-[13px] font-medium text-fg">
                        <span>{r.label}</span>
                        <HelpTip help={h(r.id)} />
                      </div>
                      <div className="text-[11.5px] text-fg-secondary">{r.desc}</div>
                    </div>
                    <Switch checked={r.checked} onCheckedChange={r.set} />
                  </div>
                ))}
              </div>
            </section>

            <section className="rounded-[8px] border border-border bg-surface divide-y divide-border overflow-hidden">
              <div className="px-4 py-2.5 text-[13.5px] font-semibold text-fg">硬件与安装绕过</div>
              {[
                {
                  id: 'bypassHardware',
                  label: '双端 LabConfig 硬件绕过',
                  desc: '同时写入 boot.wim 卷 2 与 install.wim，兼容旧硬件与虚拟机。',
                  checked: p.bypass.hardwareChecks,
                  set: (v: boolean) => s.mutateProfile((d) => { d.bypass.hardwareChecks = v; }),
                },
                {
                  id: 'bypassBitLocker',
                  label: '禁用 BitLocker 自动设备加密',
                  desc: '防止 Win11 24H2+ 全新安装自动加密系统盘丢失密钥。',
                  checked: p.bypass.preventBitLockerAutoEncrypt,
                  set: (v: boolean) => s.mutateProfile((d) => { d.bypass.preventBitLockerAutoEncrypt = v; }),
                },
                {
                  id: 'bypassNro',
                  label: '离线写入 OOBE\\BypassNRO = 1',
                  desc: '支持断网创建本地账户，不强制联网登录微软账户。',
                  checked: p.bypass.oobeBypassNro,
                  set: (v: boolean) => s.mutateProfile((d) => { d.bypass.oobeBypassNro = v; }),
                },
                {
                  id: 'bypassWatermark',
                  label: '隐藏不支持硬件桌面水印',
                  desc: '移除旧硬件桌面右下角的系统要求警告文字。',
                  checked: p.bypass.hideUnsupportedHardwareWatermark,
                  set: (v: boolean) => s.mutateProfile((d) => { d.bypass.hideUnsupportedHardwareWatermark = v; }),
                },
              ].map((r) => (
                <div key={r.id} className="flex items-center justify-between gap-4 px-4 py-3 hover:bg-hover/35">
                  <div>
                    <div className="flex items-center gap-1.5 text-[13px] font-medium text-fg">
                      <span>{r.label}</span>
                      <HelpTip help={h(r.id)} />
                    </div>
                    <div className="text-[11.5px] text-fg-secondary">{r.desc}</div>
                  </div>
                  <Switch checked={r.checked} onCheckedChange={r.set} />
                </div>
              ))}
            </section>
          </TabsContent>

          {/* Sub-tab 2: EEA / EU region compliance */}
          <TabsContent value="eea" className="animate-view-enter mx-auto flex max-w-[920px] flex-col gap-4 focus:outline-none">
            {showEdgeWarn && (
              <AlertBanner
                tone="warning"
                title="缺少备用浏览器："
                action={
                  <Button
                    size="sm"
                    variant="secondary"
                    onClick={() => {
                      s.mutateProfile((d) => {
                        if (!d.packs['chrome'] || typeof d.packs['chrome'] !== 'object') d.packs['chrome'] = {};
                        (d.packs['chrome'] as { enabled: boolean }).enabled = true;
                      });
                      s.notify('已在第 5 步启用 Google Chrome', 'success');
                    }}
                  >
                    一键启用 Chrome
                  </Button>
                }
              >
                你已勾选「卸载 Edge 本体」但尚未启用 Google Chrome，建议先启用作为备用浏览器。
              </AlertBanner>
            )}

            <section className="rounded-[8px] border border-border bg-surface divide-y divide-border overflow-hidden">
              <div className="flex items-center justify-between gap-4 px-4 py-3">
                <div>
                  <div className="flex items-center gap-1.5 text-[13px] font-medium text-fg">
                    <span>启用欧盟 / EEA 区域合规模式</span>
                    <Badge variant="info">纯注册表安全模式</Badge>
                    <HelpTip help={h('eeaEnabled')} />
                  </div>
                  <div className="text-[11.5px] text-fg-secondary">
                    仅写入 DeviceRegion 注册表，绝不修改签名文件 IntegratedServicesRegionPolicySet.json。
                  </div>
                </div>
                <Switch
                  checked={p.eeaRegion.enabled}
                  onCheckedChange={(v) => s.mutateProfile((d) => { d.eeaRegion.enabled = v; })}
                />
              </div>

              <div className="flex items-center justify-between gap-4 px-4 py-3">
                <div>
                  <div className="flex items-center gap-1.5 text-[13px] font-medium text-fg">
                    <span>同步默认 / 当前用户区域为欧盟</span>
                    <HelpTip help={h('eeaSyncGeo')} />
                  </div>
                  <div className="text-[11.5px] text-fg-secondary">保持中文显示语言与东八区时区不变。</div>
                </div>
                <Switch
                  checked={p.eeaRegion.syncUserGeo}
                  onCheckedChange={(v) => s.mutateProfile((d) => { d.eeaRegion.syncUserGeo = v; })}
                />
              </div>

              <div className="flex items-center justify-between gap-4 px-4 py-3">
                <div>
                  <div className="flex items-center gap-1.5 text-[13px] font-medium text-fg">
                    <span>部署后卸载 Edge 本体</span>
                    <Badge variant="warning">保留 WebView2</Badge>
                    <HelpTip help={h('eeaUninstallEdge')} />
                  </div>
                  <div className="text-[11.5px] text-fg-secondary">
                    调用官方卸载器移除浏览器本体，严格保留 EdgeWebView2 运行时。
                  </div>
                </div>
                <Switch
                  checked={p.eeaRegion.uninstallEdge}
                  onCheckedChange={(v) => s.mutateProfile((d) => { d.eeaRegion.uninstallEdge = v; })}
                />
              </div>

              <div className="px-4 py-3">
                <FormField label="目标欧盟国家 (GeoID)" help={h('eeaCountry')} className="max-w-[320px]">
                  <Select
                    value={p.eeaRegion.country}
                    onValueChange={(v) => s.mutateProfile((d) => { d.eeaRegion.country = v; })}
                  >
                    <SelectTrigger><SelectValue /></SelectTrigger>
                    <SelectContent>
                      <SelectItem value="IE">爱尔兰 Ireland (GeoID 68)</SelectItem>
                      <SelectItem value="DE">德国 Germany (GeoID 94)</SelectItem>
                      <SelectItem value="FR">法国 France (GeoID 84)</SelectItem>
                    </SelectContent>
                  </Select>
                </FormField>
              </div>
            </section>
          </TabsContent>

          {/* Sub-tab 3: Dense Master-Detail Tweaks List */}
          <TabsContent value="list" className="animate-view-enter flex h-full flex-col focus:outline-none">
            <div className="sticky top-0 z-10 flex items-center justify-between gap-3 border-b border-border bg-surface px-3.5 py-2">
              <div className="flex min-w-0 items-center gap-2 text-[12px] text-fg-secondary">
                <ShieldAlert className="h-3.5 w-3.5 shrink-0 text-success" strokeWidth={1.75} />
                <span className="truncate">
                  已强制屏蔽 SSD TRIM 禁用、BootExecute 清空、Spectre/Meltdown 关闭等危险规则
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

            <div className="flex-1 overflow-y-auto">
              {Object.entries(GROUP_NAMES).map(([gKey, gTitle]) => {
                const items = flatFiltered.filter((t) => t.group === gKey);
                if (!items.length) return null;
                return (
                  <CollapsibleGroup key={gKey} title={gTitle} count={items.length} defaultOpen>
                    <div className="divide-y divide-border/70">
                      {items.map((t) => {
                        const isSel = selectedId === t.id;
                        const boolVal =
                          st[t.id] !== undefined ? Boolean(st[t.id]) : Boolean(t.defaultValue);
                        const strVal =
                          st[t.id] !== undefined ? String(st[t.id]) : String(t.defaultValue);

                        return (
                          <ContextMenu key={t.id}>
                            <ContextMenuTrigger asChild>
                              <div
                                role="row"
                                aria-selected={isSel}
                                onClick={() => setSelectedId(t.id)}
                                className={cn(
                                  'relative flex min-h-[38px] cursor-pointer items-center justify-between gap-3 px-3.5 py-1.5 transition-colors duration-100',
                                  isSel
                                    ? 'bg-selected'
                                    : 'hover:bg-hover/60'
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
                                </div>
                                <div
                                  className="flex shrink-0 items-center gap-2"
                                  onClick={(e) => e.stopPropagation()}
                                >
                                  {t.type === 'enum' ? (
                                    <Select
                                      value={strVal}
                                      onValueChange={(v) =>
                                        s.mutateProfile((d) => {
                                          d.securityAndTweaks[t.id] = v;
                                        })
                                      }
                                    >
                                      <SelectTrigger className="h-7 w-[148px] text-[12px]">
                                        <SelectValue />
                                      </SelectTrigger>
                                      <SelectContent>
                                        {(t.options || []).map((opt) => (
                                          <SelectItem key={opt} value={opt}>
                                            {opt}
                                          </SelectItem>
                                        ))}
                                      </SelectContent>
                                    </Select>
                                  ) : (
                                    <Switch
                                      checked={boolVal}
                                      aria-label={t.name}
                                      onCheckedChange={(v) =>
                                        s.mutateProfile((d) => {
                                          d.securityAndTweaks[t.id] = v;
                                        })
                                      }
                                    />
                                  )}
                                </div>
                              </div>
                            </ContextMenuTrigger>
                            <ContextMenuContent>
                              {t.type === 'bool' && (
                                <ContextMenuItem
                                  onSelect={() =>
                                    s.mutateProfile((d) => {
                                      d.securityAndTweaks[t.id] = !boolVal;
                                    })
                                  }
                                >
                                  切换为「{boolVal ? '关闭' : '开启'}」
                                </ContextMenuItem>
                              )}
                              <ContextMenuItem
                                onSelect={() =>
                                  s.mutateProfile((d) => {
                                    d.securityAndTweaks[t.id] = t.defaultValue;
                                  })
                                }
                              >
                                <RotateCcw className="h-3.5 w-3.5" />
                                恢复默认值 ({String(t.defaultValue)})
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
                      })}
                    </div>
                  </CollapsibleGroup>
                );
              })}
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

                <p className="text-[12.5px] leading-relaxed text-fg-secondary">
                  {selectedTweak.description}
                </p>

                {selectedTweak.detail && (
                  <div className="flex flex-col gap-2.5 rounded-[8px] border border-border bg-subtle p-3 text-[12px] leading-relaxed">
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
                    默认值：<code className="text-fg-secondary">{String(selectedTweak.defaultValue)}</code>
                  </div>
                </div>

                <Button
                  size="sm"
                  variant="outline"
                  onClick={() =>
                    s.mutateProfile((d) => {
                      d.securityAndTweaks[selectedTweak.id] = selectedTweak.defaultValue;
                    })
                  }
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
