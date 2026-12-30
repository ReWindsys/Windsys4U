import * as React from 'react';
import {
  ArrowRight,
  Copy,
  Globe,
  LayoutGrid,
  Lock,
  PackageX,
  RotateCcw,
  SearchX,
  ShieldAlert,
  ShieldCheck,
  Sparkles,
} from 'lucide-react';
import { useStudio } from '../../store/studioStore';
import { cn, copyToClipboard } from '../../lib/utils';
import {
  EEA_COUNTRIES,
  EEA_LINKED_TWEAK_IDS,
  EEA_LINKED_TWEAK_ID_SET,
  formatEeaCountryLabel,
  validateTargetReleaseVersion,
} from '../../lib/validation';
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
  EmptyState,
  FormField,
  HelpTip,
  Input,
  SearchInput,
  SegmentedTabsList,
  SegmentedTabsTrigger,
  Select,
  SelectContent,
  SelectGroup,
  SelectItem,
  SelectLabel,
  SelectSeparator,
  SelectTrigger,
  SelectValue,
  Switch,
  Tabs,
  TabsContent,
} from '../../components/ui';

const GROUP_NAMES: Record<string, string> = {
  security: '安全与权限',
  win11_modern: 'Win11 24H2–26H2 现代治理',
  eea_benefits: 'EEA 权益关联项',
  performance: '性能与电源',
  privacy: '隐私与去广告',
  explorer: '资源管理器与桌面',
  taskbar: '任务栏',
  ime: '输入法',
  updates: 'Windows 更新',
};

const ENUM_OPTION_LABELS: Record<string, Record<string, string>> = {
  defender: {
    enabled: '保持开启（推荐）',
    disabled: '策略禁用',
  },
  firewall: {
    enabled: '全部开启',
    disabled_profiles: '关闭配置档（保留服务）',
  },
  smartScreen: {
    enabled: '开启筛选',
    disabled: '关闭拦截',
  },
  powerPlan: {
    auto: '智能自动（推荐）',
    ultimate: '强制卓越性能',
    balanced: '保持平衡',
  },
  taskbarAlign: {
    default: '系统默认（居中）',
    center: '居中对齐',
    left: '经典左对齐',
  },
  taskbarSearchMode: {
    iconOnly: '仅显示图标',
    hide: '完全隐藏',
    iconAndLabel: '图标和标签',
    bar: '完整搜索框',
  },
  taskbarCombine: {
    default: '系统默认（始终合并）',
    always: '始终合并并隐藏标签',
    whenFull: '任务栏已满时合并',
    never: '从不合并',
  },
};

interface EeaBenefitItem {
  id: string;
  title: string;
  description: string;
  Icon: React.ComponentType<{ className?: string; strokeWidth?: number; 'aria-hidden'?: boolean }>;
}

const EEA_AUTO_BENEFITS: readonly EeaBenefitItem[] = [
  {
    id: 'uninstallable',
    title: '原生卸载 Microsoft Edge 与应用商店',
    description:
      '解锁 Edge 官方系统级卸载入口并保留 WebView2，装机后亦可在系统设置中随时卸载或重装 Microsoft Store。',
    Icon: PackageX,
  },
  {
    id: 'default-browser',
    title: '默认浏览器一键关联与防劫持',
    description:
      '在默认应用中一键关联 .pdf、.svg、.mht、.xhtml、ftp、read 并支持固定任务栏；禁止推广弹窗绕过默认浏览器拉起 Edge，小组件与搜索外链均改走默认浏览器。',
    Icon: Globe,
  },
  {
    id: 'privacy-consent',
    title: '关闭跨应用自动登录与数据共享限制',
    description:
      '停用微软账户跨应用自动静默登录并启用显式同步同意；限制搜索框与小组件向 Bing 发送客户端数据，并将相关遥测事件标记为受限。',
    Icon: ShieldCheck,
  },
  {
    id: 'update-guard',
    title: '防止累计更新返潮与 Copilot 实体键改走搜索',
    description:
      '阻止 LCU 月度补丁自动重新固定 Copilot PWA，禁止 Copilot 读取前台窗口 OCR 内容，并将 Copilot 实体键默认行为切为系统搜索。',
    Icon: Sparkles,
  },
  {
    id: 'interop',
    title: '开放第三方生态与清晰区分系统组件',
    description:
      '允许第三方搜索引擎、小组件资讯流与系统共享扩展接入，在已安装的应用列表中将系统组件与普通应用分区展示。',
    Icon: LayoutGrid,
  },
];

const preEeaTweaksCache = new Map<string, Record<string, boolean>>();

function formatEnumOption(tweakId: string, opt: string): string {
  return ENUM_OPTION_LABELS[tweakId]?.[opt] || opt;
}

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
  const searchRef = React.useRef<HTMLInputElement>(null);
  const rowRefs = React.useRef<Record<string, HTMLDivElement | null>>({});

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
    (t: TweakItem) => Boolean(p?.eeaRegion.enabled) && isEeaLinkedTweak(t),
    [isEeaLinkedTweak, p?.eeaRegion.enabled]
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
    for (const gKey of Object.keys(GROUP_NAMES)) {
      if (openGroups[gKey] === false) continue;
      for (const item of flatFiltered) {
        if (item.group === gKey) ordered.push(item);
      }
    }
    return ordered;
  }, [flatFiltered, openGroups]);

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
          if (isTweakLockedByEea(cur)) return;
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
  }, [isTweakLockedByEea, p, s, selectedId, visibleFiltered]);

  if (!p) return null;

  const h = (id: string) => s.helpFor(id);
  const chromeEnabled = Boolean((p.packs['chrome'] as { enabled?: boolean } | undefined)?.enabled);
  const showEdgeWarn = p.eeaRegion.enabled && p.eeaRegion.uninstallEdge && !chromeEnabled;
  const ltscVerCheck = validateTargetReleaseVersion(
    p.likeLtsc.pauseFeatureUpdates,
    p.likeLtsc.targetReleaseVersion || ''
  );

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
        <div className={cn('min-w-0 flex-1', isListTab ? 'overflow-hidden' : 'overflow-y-auto p-5')}>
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
                <FormField
                  label="类 LTSC 锁定版本号（留空自动探测）"
                  htmlFor="ltscVer"
                  help={h('likeLtscTargetVer')}
                  error={ltscVerCheck.valid ? undefined : ltscVerCheck.error}
                  description={
                    !p.likeLtsc.pauseFeatureUpdates
                      ? '开启下方「类 LTSC：锁定当前大版本」后生效'
                      : undefined
                  }
                >
                  <Input
                    id="ltscVer"
                    disabled={!p.likeLtsc.pauseFeatureUpdates}
                    aria-invalid={!ltscVerCheck.valid}
                    value={p.likeLtsc.targetReleaseVersion || ''}
                    placeholder="如 25H2 / 26H2"
                    onChange={(e) => s.mutateProfile((d) => { d.likeLtsc.targetReleaseVersion = e.target.value; })}
                    onBlur={(e) => {
                      const norm = e.target.value.trim().toUpperCase();
                      if (norm !== (p.likeLtsc.targetReleaseVersion || '')) {
                        s.mutateProfile((d) => { d.likeLtsc.targetReleaseVersion = norm; });
                      }
                    }}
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
                    <Badge variant="info">欧盟权益</Badge>
                    <HelpTip help={h('eeaEnabled')} />
                  </div>
                  <div className="text-[11.5px] text-fg-secondary">
                    写入 DeviceRegion 注册表，启用Windows在欧盟区域内允许的功能。
                  </div>
                </div>
                <Switch
                  checked={p.eeaRegion.enabled}
                  onCheckedChange={(v) => {
                    const cacheKey = s.profileName;
                    if (v) {
                      const snap: Record<string, boolean> = {};
                      for (const id of activeEeaLinkedIds) {
                        const meta = tweaks.find((item) => item.id === id);
                        snap[id] =
                          p.securityAndTweaks[id] !== undefined
                            ? Boolean(p.securityAndTweaks[id])
                            : Boolean(meta?.defaultValue);
                      }
                      preEeaTweaksCache.set(cacheKey, snap);
                      s.mutateProfile((d) => {
                        d.eeaRegion.enabled = true;
                        for (const id of activeEeaLinkedIds) {
                          d.securityAndTweaks[id] = true;
                        }
                      });
                    } else {
                      const snap = preEeaTweaksCache.get(cacheKey);
                      preEeaTweaksCache.delete(cacheKey);
                      s.mutateProfile((d) => {
                        d.eeaRegion.enabled = false;
                        if (snap) {
                          for (const id of activeEeaLinkedIds) {
                            d.securityAndTweaks[id] = snap[id];
                          }
                        }
                      });
                    }
                  }}
                />
              </div>

              <div
                className={cn(
                  'flex items-center justify-between gap-4 px-4 py-3',
                  !p.eeaRegion.enabled && 'opacity-60'
                )}
              >
                <div>
                  <div className="flex items-center gap-1.5 text-[13px] font-medium text-fg">
                    <span>同步默认 / 当前用户区域为欧盟</span>
                    <HelpTip help={h('eeaSyncGeo')} />
                  </div>
                  <div className="text-[11.5px] text-fg-secondary">
                    同步 OOBE 地区预选与用户区域，显示语言与时区不受影响
                  </div>
                </div>
                <Switch
                  disabled={!p.eeaRegion.enabled}
                  checked={p.eeaRegion.syncUserGeo}
                  onCheckedChange={(v) => s.mutateProfile((d) => { d.eeaRegion.syncUserGeo = v; })}
                />
              </div>

              <div
                className={cn(
                  'flex items-center justify-between gap-4 px-4 py-3',
                  !p.eeaRegion.enabled && 'opacity-60'
                )}
              >
                <div>
                  <div className="flex items-center gap-1.5 text-[13px] font-medium text-fg">
                    <span>部署后卸载 Edge 本体</span>
                    <Badge variant="warning">保留 WebView2</Badge>
                    <HelpTip help={h('eeaUninstallEdge')} />
                  </div>
                  <div className="text-[11.5px] text-fg-secondary">
                    开启EEA合规模式后调用官方卸载器移除浏览器本体，保留 EdgeWebView2 运行时。
                  </div>
                </div>
                <Switch
                  disabled={!p.eeaRegion.enabled}
                  checked={p.eeaRegion.uninstallEdge}
                  onCheckedChange={(v) => s.mutateProfile((d) => { d.eeaRegion.uninstallEdge = v; })}
                />
              </div>

              <div className={cn('px-4 py-3', !p.eeaRegion.enabled && 'opacity-60')}>
                <FormField label="目标 EEA 国家 / 地区 (GeoID)" help={h('eeaCountry')} className="max-w-[380px]">
                  <Select
                    disabled={!p.eeaRegion.enabled}
                    value={p.eeaRegion.country}
                    onValueChange={(v) => s.mutateProfile((d) => { d.eeaRegion.country = v; })}
                  >
                    <SelectTrigger><SelectValue /></SelectTrigger>
                    <SelectContent>
                      <SelectGroup>
                        <SelectLabel>欧盟成员国（27 国）</SelectLabel>
                        {activeEeaCountries.filter((c) => c.group === 'eu').map((c) => (
                          <SelectItem key={c.code} value={c.code}>
                            {formatEeaCountryLabel(c.code, activeEeaCountries)}
                          </SelectItem>
                        ))}
                      </SelectGroup>
                      <SelectSeparator />
                      <SelectGroup>
                        <SelectLabel>EEA 非欧盟成员国（3 国）</SelectLabel>
                        {activeEeaCountries.filter((c) => c.group === 'efta').map((c) => (
                          <SelectItem key={c.code} value={c.code}>
                            {formatEeaCountryLabel(c.code, activeEeaCountries)}
                          </SelectItem>
                        ))}
                      </SelectGroup>
                    </SelectContent>
                  </Select>
                </FormField>
              </div>
            </section>

            <section className="overflow-hidden rounded-[8px] border border-border bg-surface">
              <div className="flex flex-wrap items-center justify-between gap-2 border-b border-border px-4 py-3">
                <div className="flex flex-wrap items-center gap-2">
                  <h2 className="text-[13.5px] font-semibold text-fg">开启 EEA 后自动生效的系统权益</h2>
                  <Badge variant={p.eeaRegion.enabled ? 'success' : 'neutral'}>
                    {p.eeaRegion.enabled ? '当前配置已启用' : '开启上方模式后生效'}
                  </Badge>
                </div>
                <Button
                  type="button"
                  size="sm"
                  variant="secondary"
                  onClick={() => {
                    setSearch('');
                    setOpenGroups((prev) => ({ ...prev, eea_benefits: true }));
                    const firstId = activeEeaLinkedIds[0];
                    setSelectedId(firstId);
                    s.setTweaksTab('list');
                    requestAnimationFrame(() => {
                      rowRefs.current[firstId]?.scrollIntoView({ block: 'center' });
                    });
                  }}
                >
                  <span>查看 EEA 权益关联项</span>
                  <ArrowRight className="h-3.5 w-3.5" strokeWidth={1.75} aria-hidden={true} />
                </Button>
              </div>
              <p className="border-b border-border/70 bg-subtle px-4 py-2 text-[11.5px] leading-relaxed text-fg-secondary">
                以下权益由 Windows 11 按 <code>DeviceRegion</code> 自动生效；锁屏小组件、搜索亮点、更新推广页、Windows 备份与资源管理器云端推荐等 6 项已单独归入「安全、隐私与调优 → EEA 权益关联项」，开启 EEA 时同步锁定开启，关闭 EEA 时可按需单独开关。
              </p>
              <ul
                role="list"
                className={cn(
                  'divide-y divide-border/70 transition-opacity duration-150',
                  !p.eeaRegion.enabled && 'opacity-80'
                )}
              >
                {EEA_AUTO_BENEFITS.map(({ id, title, description, Icon }) => (
                  <li key={id} className="flex items-start gap-3 px-4 py-3">
                    <span
                      className={cn(
                        'mt-0.5 flex h-6 w-6 shrink-0 items-center justify-center rounded-[6px]',
                        p.eeaRegion.enabled
                          ? 'bg-primary-soft text-primary'
                          : 'bg-hover text-fg-muted'
                      )}
                    >
                      <Icon className="h-3.5 w-3.5" strokeWidth={1.75} aria-hidden={true} />
                    </span>
                    <div className="min-w-0 flex-1">
                      <div className="text-[12.5px] font-medium text-fg">{title}</div>
                      <p className="mt-0.5 text-[11.5px] leading-relaxed text-fg-secondary">
                        {description}
                      </p>
                    </div>
                  </li>
                ))}
              </ul>
            </section>
          </TabsContent>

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
                          p.eeaRegion.enabled ? (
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
                        {items.map((t) => {
                          const isSel = selectedId === t.id;
                          const lockedByEea = isTweakLockedByEea(t);
                          const boolVal = lockedByEea
                            ? true
                            : st[t.id] !== undefined
                            ? Boolean(st[t.id])
                            : Boolean(t.defaultValue);
                          const strVal =
                            st[t.id] !== undefined ? String(st[t.id]) : String(t.defaultValue);

                          return (
                            <ContextMenu key={t.id}>
                              <ContextMenuTrigger asChild>
                                <div
                                  ref={(el) => {
                                    rowRefs.current[t.id] = el;
                                  }}
                                  role="row"
                                  aria-selected={isSel}
                                  onClick={() => setSelectedId(t.id)}
                                  className={cn(
                                    'relative flex min-h-[38px] cursor-pointer items-center justify-between gap-3 px-3.5 py-1.5 transition-colors duration-100',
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
                                    {lockedByEea && <Badge variant="info">EEA 锁定</Badge>}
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
                                        onOpenChange={(open) => {
                                          if (open) setSelectedId(t.id);
                                        }}
                                        onValueChange={(v) => {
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
                                          {(t.options || []).map((opt) => (
                                            <SelectItem key={opt} value={opt}>
                                              {formatEnumOption(t.id, opt)}
                                            </SelectItem>
                                          ))}
                                        </SelectContent>
                                      </Select>
                                    ) : (
                                      <Switch
                                        checked={boolVal}
                                        disabled={lockedByEea}
                                        aria-label={t.name}
                                        onCheckedChange={(v) => {
                                          if (lockedByEea) return;
                                          setSelectedId(t.id);
                                          s.mutateProfile((d) => {
                                            d.securityAndTweaks[t.id] = v;
                                          });
                                        }}
                                      />
                                    )}
                                  </div>
                                </div>
                              </ContextMenuTrigger>
                              <ContextMenuContent>
                                {t.type === 'bool' && (
                                  <ContextMenuItem
                                    disabled={lockedByEea}
                                    onSelect={() => {
                                      if (lockedByEea) return;
                                      s.mutateProfile((d) => {
                                        d.securityAndTweaks[t.id] = !boolVal;
                                      });
                                    }}
                                  >
                                    切换为「{boolVal ? '关闭' : '开启'}」
                                  </ContextMenuItem>
                                )}
                                <ContextMenuItem
                                  disabled={lockedByEea}
                                  onSelect={() => {
                                    if (lockedByEea) return;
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
                        })}
                      </div>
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

                {isTweakLockedByEea(selectedTweak) && (
                  <div className="flex items-start gap-2 rounded-[6px] border border-border bg-info-soft px-2.5 py-2 text-[11.5px] leading-relaxed text-info">
                    <Lock className="mt-0.5 h-3.5 w-3.5 shrink-0" strokeWidth={1.75} aria-hidden={true} />
                    <span>已随 EEA 合规模式联动锁定开启；关闭 EEA 模式后可单独调整。</span>
                  </div>
                )}

                <Button
                  size="sm"
                  variant="outline"
                  disabled={isTweakLockedByEea(selectedTweak)}
                  onClick={() => {
                    if (isTweakLockedByEea(selectedTweak)) return;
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
