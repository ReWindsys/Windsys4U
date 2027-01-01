import * as React from 'react';
import {
  Disc3,
  Layers,
  SlidersHorizontal,
  LayoutGrid,
  Package,
  ShieldCheck,
  Terminal,
  Settings,
  PanelLeftClose,
  PanelLeftOpen,
  Save,
  CopyPlus,
  GitBranch,
  Lock,
  Pencil,
  Trash2,
  Sun,
  Moon,
  Monitor,
} from 'lucide-react';
import { useStudio } from '../../store/studioStore';
import { cn, matchPackPattern } from '../../lib/utils';
import { isWindows10Build, resolveEeaMode } from '../../lib/validation';
import type { NavView, ThemeMode } from '../../types';
import {
  Select,
  SelectContent,
  SelectGroup,
  SelectItem,
  SelectLabel,
  SelectSeparator,
  SelectTrigger,
  SelectValue,
  Tooltip,
  TooltipContent,
  TooltipTrigger,
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
  Button,
} from '../ui';

const PIPELINE_STEPS: Array<{
  key: NavView;
  num: number;
  label: string;
  icon: React.ComponentType<{ className?: string; strokeWidth?: number }>;
}> = [
  { key: 'source', num: 1, label: '源镜像与方案起点', icon: Disc3 },
  { key: 'deploy', num: 2, label: '镜像与部署', icon: Layers },
  { key: 'tweaks', num: 3, label: '系统特性与调优', icon: SlidersHorizontal },
  { key: 'appx', num: 4, label: '预装 UWP 应用', icon: LayoutGrid },
  { key: 'software', num: 5, label: '软件与工具箱', icon: Package },
  { key: 'build', num: 6, label: '核验与构建', icon: ShieldCheck },
];

export function Sidebar() {
  const s = useStudio();
  const collapsed = s.sidebarCollapsed;
  const toggleSidebar = s.toggleSidebar;

  const getStepSummary = (key: NavView): { text: string; ok?: boolean } => {
    const p = s.profileData;
    switch (key) {
      case 'source':
        if (s.sourceScanResult) {
          return {
            text: `${s.sourceScanResult.buildVer} · ${s.sourceScanResult.selectedEdition}`,
            ok: true,
          };
        }
        return s.sourceImagePath ? { text: '已选待扫描', ok: false } : { text: '未导入源镜像' };
      case 'deploy': {
        if (!p) return { text: '—' };
        const outs = [p.output.iso && 'ISO', p.output.esd && 'ESD', p.output.wim && 'WIM']
          .filter(Boolean)
          .join('+');
        return { text: `${p.volumes.length} 卷 · ${outs || '无输出'}` };
      }
      case 'tweaks': {
        if (!p) return { text: '—' };
        const eeaMode = resolveEeaMode(p.eeaRegion);
        const isWin10 = isWindows10Build(s.sourceScanResult?.buildVer);
        const parts = [
          eeaMode === 'eea'
            ? `欧盟(${p.eeaRegion.country})`
            : eeaMode === 'edge_only'
            ? '仅卸Edge'
            : '常规区域',
          isWin10 ? 'Win10 兼容' : p.features.removeRecall ? '禁用Recall' : '保留Recall',
        ];
        return { text: parts.join(' · ') };
      }
      case 'appx': {
        if (!p || !s.catalog) return { text: '—' };
        const keptSet = new Set((p.appx.keepList || []).map((x) => x.toLowerCase()));
        if (s.sourceScanResult) {
          const present = new Set(s.sourceScanResult.packages.map((x) => x.id.toLowerCase()));
          const extraSet = new Set((p.appx.extraRemoveList || []).map((x) => x.toLowerCase()));
          const kKnown = s.catalog.appx.apps.filter(
            (a) => present.has(a.id.toLowerCase()) && keptSet.has(a.id.toLowerCase())
          ).length;
          const kUnk = s.sourceScanResult.unknownPackages.filter(
            (u) => !extraSet.has(u.id.toLowerCase())
          ).length;
          const totalK = kKnown + kUnk;
          return {
            text: `保留 ${totalK} / 移除 ${Math.max(0, s.sourceScanResult.totalFound - totalK)}`,
            ok: true,
          };
        }
        const total = s.catalog.appx.apps.length;
        const k = s.catalog.appx.apps.filter((a) => keptSet.has(a.id.toLowerCase())).length;
        return { text: `保留 ${k} / 移除 ${total - k}` };
      }
      case 'software': {
        if (!p || !s.catalog) return { text: '—' };
        const localNames = s.catalog.localPacks.map((x) => x.name);
        const enabledPacks = s.catalog.packs.packs.filter(
          (pk) => Boolean((p.packs[pk.id] as { enabled?: boolean } | undefined)?.enabled)
        );
        const ready = enabledPacks.filter((pk) =>
          localNames.some((n) => matchPackPattern(n, pk.packFilePattern, pk.defaultPackFile))
        ).length;
        return {
          text: `已选包 ${ready}/${enabledPacks.length} 就绪`,
          ok: ready === enabledPacks.length,
        };
      }
      case 'build': {
        const ready = Boolean(s.sourceImagePath.trim() && s.catalog?.tools.sevenZip && !s.dirty);
        return { text: ready ? '待核验启动' : '检查前提项', ok: ready };
      }
      default:
        return { text: '' };
    }
  };

  const toolsMissing =
    s.catalog && (!s.catalog.tools.sevenZip || !s.catalog.tools.oscdimg || !s.catalog.tools.wimlib);
  const hasAppUpdate = Boolean(s.appUpdate?.hasUpdate);

  const cycleTheme = async () => {
    const order: ThemeMode[] = ['system', 'dark', 'light'];
    const idx = order.indexOf(s.prefs.theme);
    await s.setTheme(order[(idx + 1) % order.length]);
  };

  const ThemeIcon =
    s.prefs.theme === 'dark' ? Moon : s.prefs.theme === 'light' ? Sun : Monitor;
  const themeLabel =
    s.prefs.theme === 'dark' ? '深色' : s.prefs.theme === 'light' ? '浅色' : '系统';

  return (
    <aside
      aria-label="主导航"
      className={cn(
        'flex shrink-0 flex-col border-r border-border bg-shell transition-[width] duration-200 ease-[cubic-bezier(0.2,0,0,1)]',
        collapsed ? 'w-[60px]' : 'w-[248px]'
      )}
    >
      {/* Brand + Collapse */}
      <div className={cn('flex h-[46px] shrink-0 items-center border-b border-border', collapsed ? 'justify-center px-2' : 'justify-between px-3')}>
        {!collapsed && (
          <div className="flex min-w-0 items-center gap-2.5">
            <div className="flex h-7 w-7 shrink-0 items-center justify-center rounded-[7px] bg-primary text-[13px] font-bold text-white">
              W
            </div>
            <div className="min-w-0 leading-tight">
              <div className="flex items-center gap-1.5">
                <span className="truncate text-[13px] font-semibold text-fg">Windsys Studio</span>
                {s.appVersion && (
                  hasAppUpdate ? (
                    <button
                      type="button"
                      onClick={() => s.setAppUpdateDialogOpen(true)}
                      title={`发现新版本 v${s.appUpdate?.latestAppVersion}，点击查看更新详情`}
                      className="shrink-0 rounded-[4px] bg-primary-soft px-1 py-0.5 font-mono text-[10px] font-medium leading-none text-primary tabular-nums cursor-pointer hover:bg-primary/20"
                    >
                      v{s.appVersion}
                    </button>
                  ) : (
                    <span className="shrink-0 rounded-[4px] bg-subtle px-1 py-0.5 font-mono text-[10px] leading-none text-fg-muted tabular-nums">
                      v{s.appVersion}
                    </span>
                  )
                )}
              </div>
              <div className="truncate text-[10.5px] text-fg-muted">Windows 个性化镜像构建</div>
            </div>
          </div>
        )}
        <Tooltip>
          <TooltipTrigger asChild>
            <Button
              size="icon"
              variant="ghost"
              aria-label={collapsed ? '展开侧边栏' : '折叠侧边栏'}
              onClick={toggleSidebar}
            >
              {collapsed ? (
                <PanelLeftOpen className="h-4 w-4" strokeWidth={1.75} />
              ) : (
                <PanelLeftClose className="h-4 w-4" strokeWidth={1.75} />
              )}
            </Button>
          </TooltipTrigger>
          <TooltipContent side="right">
            {collapsed ? '展开侧边栏 (Ctrl+B)' : '折叠侧边栏 (Ctrl+B)'}
          </TooltipContent>
        </Tooltip>
      </div>

      {/* Active profile switcher */}
      {!collapsed && (
        <div className="flex flex-col gap-1.5 border-b border-border px-3 py-2.5">
          <div className="flex items-center justify-between">
            <span className="text-[10.5px] font-semibold uppercase tracking-[0.04em] text-fg-muted">
              当前配置方案
            </span>
            {s.dirty && (
              <span className="inline-flex items-center gap-1 text-[10.5px] font-medium text-warning">
                <span className="h-1.5 w-1.5 rounded-full bg-warning" />
                未保存
              </span>
            )}
          </div>
          <div className="flex items-center gap-1">
            <Select
              value={s.profileName}
              onValueChange={(v) => s.requestSwitchProfile(v)}
              disabled={!s.workspaceValid || s.profiles.length === 0}
            >
              <SelectTrigger aria-label="切换配置方案" className="flex-1 bg-surface h-7 text-[12px]">
                <SelectValue placeholder="选择配置…" />
              </SelectTrigger>
              <SelectContent>
                {(() => {
                  const builtins = s.profiles.filter((pr) => pr.builtin);
                  const branches = s.profiles.filter((pr) => !pr.builtin);
                  return (
                    <>
                      {builtins.length > 0 && (
                        <SelectGroup>
                          <SelectLabel>内置模板（只读）</SelectLabel>
                          {builtins.map((pr) => (
                            <SelectItem key={pr.name} value={pr.name}>
                              {pr.fileName}
                            </SelectItem>
                          ))}
                        </SelectGroup>
                      )}
                      {builtins.length > 0 && branches.length > 0 && <SelectSeparator />}
                      {branches.length > 0 && (
                        <SelectGroup>
                          <SelectLabel>自定义分支</SelectLabel>
                          {branches.map((pr) => (
                            <SelectItem key={pr.name} value={pr.name}>
                              {pr.fileName}
                            </SelectItem>
                          ))}
                        </SelectGroup>
                      )}
                    </>
                  );
                })()}
              </SelectContent>
            </Select>
            <DropdownMenu>
              <DropdownMenuTrigger asChild>
                <Button
                  size="icon"
                  variant="secondary"
                  aria-label="配置保存与分支操作"
                  disabled={!s.profileData}
                  className="bg-surface"
                >
                  {s.isBuiltinProfile ? (
                    <GitBranch className="h-3.5 w-3.5" strokeWidth={1.75} />
                  ) : (
                    <Save className="h-3.5 w-3.5" strokeWidth={1.75} />
                  )}
                </Button>
              </DropdownMenuTrigger>
              <DropdownMenuContent align="end">
                {s.isBuiltinProfile ? (
                  <>
                    <DropdownMenuItem onSelect={() => s.saveProfile()}>
                      <GitBranch className="h-3.5 w-3.5" />
                      <span>自动保存为新分支 (Ctrl+S)</span>
                    </DropdownMenuItem>
                    <DropdownMenuItem onSelect={() => s.setSaveAsOpen(true)}>
                      <CopyPlus className="h-3.5 w-3.5" />
                      <span>指定名称另存为分支… (Ctrl+Shift+S)</span>
                    </DropdownMenuItem>
                  </>
                ) : (
                  <>
                    <DropdownMenuItem onSelect={() => s.saveProfile()}>
                      <Save className="h-3.5 w-3.5" />
                      <span>保存分支 ({s.profileName}.yaml)</span>
                    </DropdownMenuItem>
                    <DropdownMenuItem onSelect={() => s.setSaveAsOpen(true)}>
                      <CopyPlus className="h-3.5 w-3.5" />
                      <span>另存为新分支…</span>
                    </DropdownMenuItem>
                    <DropdownMenuSeparator />
                    <DropdownMenuItem onSelect={() => s.setRenameProfileOpen(true)}>
                      <Pencil className="h-3.5 w-3.5" />
                      <span>重命名分支…</span>
                    </DropdownMenuItem>
                    <DropdownMenuItem
                      onSelect={() => s.setDeleteProfileOpen(true)}
                      className="text-danger data-[highlighted]:text-danger"
                    >
                      <Trash2 className="h-3.5 w-3.5" />
                      <span>删除此分支</span>
                    </DropdownMenuItem>
                  </>
                )}
              </DropdownMenuContent>
            </DropdownMenu>
          </div>
          <div className="flex items-center gap-1.5 text-[10.5px] text-fg-muted">
            {s.isBuiltinProfile ? (
              <>
                <Lock className="h-3 w-3 shrink-0" strokeWidth={1.75} />
                <span className="truncate">内置只读 · 保存自动建分支</span>
              </>
            ) : (
              <>
                <GitBranch className="h-3 w-3 shrink-0 text-primary" strokeWidth={1.75} />
                <span className="truncate">
                  {s.baseProfile ? `基于 ${s.baseProfile}` : '自定义分支'}
                </span>
              </>
            )}
          </div>
        </div>
      )}

      {/* 6-step Build Pipeline */}
      <nav aria-label="构建流水线" className="flex-1 overflow-y-auto px-2 py-2.5">
        {!collapsed && (
          <div className="mb-1.5 px-2 text-[10.5px] font-semibold uppercase tracking-[0.04em] text-fg-muted">
            构建流水线
          </div>
        )}
        <div className="flex flex-col gap-0.5">
          {PIPELINE_STEPS.map((st) => {
            const Icon = st.icon;
            const active = s.activeView === st.key;
            const sum = getStepSummary(st.key);

            const btn = (
              <button
                key={st.key}
                type="button"
                onClick={() => s.setActiveView(st.key)}
                aria-current={active ? 'step' : undefined}
                className={cn(
                  'group relative flex w-full items-center rounded-[6px] text-left cursor-pointer transition-colors duration-120',
                  collapsed ? 'h-9 justify-center px-0' : 'gap-2.5 px-2.5 py-2',
                  active
                    ? 'bg-primary-soft text-fg'
                    : 'text-fg-secondary hover:bg-hover hover:text-fg'
                )}
              >
                {active && (
                  <span className="absolute left-0 top-2 bottom-2 w-[2.5px] rounded-full bg-primary" />
                )}
                <span
                  className={cn(
                    'relative flex h-6 w-6 shrink-0 items-center justify-center rounded-[5px] text-[11px] font-semibold tabular-nums',
                    active
                      ? 'bg-primary text-white'
                      : 'bg-surface text-fg-secondary border border-border'
                  )}
                >
                  {collapsed ? (
                    <Icon className="h-3.5 w-3.5" strokeWidth={active ? 2 : 1.75} />
                  ) : (
                    st.num
                  )}
                  {!active && sum.ok && (
                    <span
                      aria-hidden="true"
                      className="absolute -right-0.5 -top-0.5 h-2 w-2 rounded-full border border-shell bg-success"
                    />
                  )}
                </span>
                {!collapsed && (
                  <span className="flex min-w-0 flex-1 flex-col">
                    <span
                      className={cn(
                        'truncate text-[12.5px] leading-tight',
                        active ? 'font-semibold text-fg' : 'font-medium'
                      )}
                    >
                      {st.label}
                    </span>
                    <span className="mt-0.5 truncate text-[11px] text-fg-muted tabular-nums">
                      {sum.text}
                    </span>
                  </span>
                )}
              </button>
            );

            if (collapsed) {
              return (
                <Tooltip key={st.key}>
                  <TooltipTrigger asChild>{btn}</TooltipTrigger>
                  <TooltipContent side="right">
                    <div className="font-semibold">
                      {st.num}. {st.label}
                    </div>
                    <div className="text-[11px] text-fg-muted">{sum.text}</div>
                  </TooltipContent>
                </Tooltip>
              );
            }
            return btn;
          })}
        </div>
      </nav>

      {/* Bottom pinned global utilities */}
      <div className="flex shrink-0 flex-col gap-0.5 border-t border-border p-2">
        {(() => {
          const active = s.activeView === 'tasks';
          const btn = (
            <button
              type="button"
              onClick={() => s.setActiveView('tasks')}
              aria-current={active ? 'page' : undefined}
              className={cn(
                'relative flex h-8 w-full items-center rounded-[6px] text-[12.5px] font-medium cursor-pointer transition-colors duration-120',
                collapsed ? 'justify-center' : 'gap-2.5 px-2.5',
                active ? 'bg-primary-soft text-fg font-semibold' : 'text-fg-secondary hover:bg-hover hover:text-fg'
              )}
            >
              <Terminal className="h-4 w-4 shrink-0" strokeWidth={1.75} />
              {!collapsed && <span className="flex-1 truncate text-left">任务与日志</span>}
              {s.activeTaskId && (
                <span
                  className={cn(
                    'animate-pulse-dot h-2 w-2 rounded-full bg-primary',
                    collapsed && 'absolute right-2 top-1.5'
                  )}
                />
              )}
            </button>
          );
          return collapsed ? (
            <Tooltip>
              <TooltipTrigger asChild>{btn}</TooltipTrigger>
              <TooltipContent side="right">任务与日志</TooltipContent>
            </Tooltip>
          ) : (
            btn
          );
        })()}

        {(() => {
          const active = s.activeView === 'settings';
          const btn = (
            <button
              type="button"
              onClick={() => s.setActiveView('settings')}
              aria-current={active ? 'page' : undefined}
              className={cn(
                'relative flex h-8 w-full items-center rounded-[6px] text-[12.5px] font-medium cursor-pointer transition-colors duration-120',
                collapsed ? 'justify-center' : 'gap-2.5 px-2.5',
                active ? 'bg-primary-soft text-fg font-semibold' : 'text-fg-secondary hover:bg-hover hover:text-fg'
              )}
            >
              <Settings className="h-4 w-4 shrink-0" strokeWidth={1.75} />
              {!collapsed && <span className="flex-1 truncate text-left">环境与设置</span>}
              {!collapsed && hasAppUpdate && (
                <span className="shrink-0 rounded-[4px] bg-primary-soft px-1.5 py-0.5 text-[10px] font-semibold leading-none text-primary">
                  新版
                </span>
              )}
              {(hasAppUpdate || toolsMissing) && collapsed && (
                <span
                  title={hasAppUpdate ? `发现新版本 v${s.appUpdate?.latestAppVersion}` : '检测到缺失工具链'}
                  className={cn(
                    'h-2 w-2 rounded-full absolute right-2 top-1.5',
                    hasAppUpdate ? 'bg-primary' : 'bg-warning'
                  )}
                />
              )}
              {!collapsed && !hasAppUpdate && toolsMissing && (
                <span
                  title="检测到缺失工具链"
                  className="h-2 w-2 rounded-full bg-warning"
                />
              )}
            </button>
          );
          return collapsed ? (
            <Tooltip>
              <TooltipTrigger asChild>{btn}</TooltipTrigger>
              <TooltipContent side="right">
                环境与设置
                {hasAppUpdate ? ` · 发现新版本 v${s.appUpdate?.latestAppVersion}` : ''}
                {toolsMissing ? ' · 工具链不完整' : ''}
              </TooltipContent>
            </Tooltip>
          ) : (
            btn
          );
        })()}

        {(() => {
          const btn = (
            <button
              type="button"
              onClick={cycleTheme}
              aria-label={`切换主题（当前：${themeLabel}）`}
              className={cn(
                'flex h-8 w-full items-center rounded-[6px] text-[12px] font-medium text-fg-muted cursor-pointer transition-colors duration-120 hover:bg-hover hover:text-fg',
                collapsed ? 'justify-center' : 'gap-2.5 px-2.5'
              )}
            >
              <ThemeIcon className="h-3.5 w-3.5 shrink-0" strokeWidth={1.75} />
              {!collapsed && <span className="flex-1 truncate text-left">主题：{themeLabel}</span>}
            </button>
          );
          return collapsed ? (
            <Tooltip>
              <TooltipTrigger asChild>{btn}</TooltipTrigger>
              <TooltipContent side="right">主题：{themeLabel}（点击切换）</TooltipContent>
            </Tooltip>
          ) : (
            btn
          );
        })()}
      </div>
    </aside>
  );
}
