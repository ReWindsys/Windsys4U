import * as React from 'react';
import {
  CheckCircle2,
  AlertTriangle,
  Sun,
  Moon,
  Monitor,
  FolderOpen,
  Download,
  ExternalLink,
  Upload,
  RefreshCw,
  Globe,
  SlidersHorizontal,
  Ban,
} from 'lucide-react';
import { studioApi } from '../../api/bridge';
import { useStudio } from '../../store/studioStore';
import type { ProxyDiagnostics, ProxyMode, ThemeMode } from '../../types';
import { WorkspaceHeader } from '../../components/shell/WorkspaceHeader';
import {
  AlertBanner,
  Badge,
  Button,
  FormField,
  Input,
  PathInput,
  Switch,
} from '../../components/ui';

export function SettingsView() {
  const s = useStudio();
  const [proxyDraft, setProxyDraft] = React.useState(s.prefs.defaultProxy || '');
  const [proxyError, setProxyError] = React.useState('');
  const [proxyDiag, setProxyDiag] = React.useState<ProxyDiagnostics | null>(null);
  const [detectingProxy, setDetectingProxy] = React.useState(false);
  const proxyDraftRef = React.useRef(proxyDraft);
  proxyDraftRef.current = proxyDraft;
  const prefsProxyRef = React.useRef(s.prefs.defaultProxy || '');
  prefsProxyRef.current = s.prefs.defaultProxy || '';
  const updatePrefsRef = React.useRef(s.updatePrefs);
  updatePrefsRef.current = s.updatePrefs;
  const proxyTimerRef = React.useRef<number | null>(null);

  const proxyMode: ProxyMode = s.prefs.proxyMode || 'auto';

  const validateManualProxyInput = React.useCallback((raw: string): string => {
    const trimmed = raw.trim();
    if (!trimmed) return '';
    const lower = trimmed.toLowerCase();
    if (
      lower.startsWith('socks4://') ||
      lower.startsWith('socks4a://') ||
      lower.startsWith('socks5://') ||
      lower.startsWith('socks5h://')
    ) {
      return '暂不支持 SOCKS 代理，请填写 HTTP 或混合端口，例如 http://127.0.0.1:7897';
    }
    const withScheme = trimmed.includes('://') ? trimmed : `http://${trimmed}`;
    try {
      const parsed = new URL(withScheme);
      if (parsed.protocol !== 'http:' && parsed.protocol !== 'https:') {
        return '仅支持 http:// 或 https:// 代理地址';
      }
      if (!parsed.hostname) {
        return '请输入有效的代理主机名或 IP 地址';
      }
    } catch {
      return '代理地址格式无效，例如 http://127.0.0.1:7897';
    }
    return '';
  }, []);

  const refreshProxyDiag = React.useCallback(
    async (modeOverride?: ProxyMode, manualOverride?: string) => {
      if (!s.isTauri) return;
      const effMode = modeOverride ?? proxyMode;
      const effManual = manualOverride ?? proxyDraftRef.current;
      setDetectingProxy(true);
      try {
        const res = await studioApi.detectProxyStatus({
          mode: effMode,
          manualProxy: effManual.trim() || undefined,
        });
        setProxyDiag(res);
      } catch {
        // Non-fatal diagnostic probe failure
      } finally {
        setDetectingProxy(false);
      }
    },
    [proxyMode, s.isTauri]
  );

  React.useEffect(() => {
    setProxyDraft(s.prefs.defaultProxy || '');
  }, [s.prefs.defaultProxy]);

  React.useEffect(() => {
    refreshProxyDiag(proxyMode, s.prefs.defaultProxy || '');
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [proxyMode, s.isTauri]);

  React.useEffect(() => {
    return () => {
      if (proxyTimerRef.current !== null) {
        window.clearTimeout(proxyTimerRef.current);
        proxyTimerRef.current = null;
        if (proxyDraftRef.current !== prefsProxyRef.current) {
          updatePrefsRef.current({ defaultProxy: proxyDraftRef.current });
        }
      }
    };
  }, []);

  const commitProxyPref = React.useCallback(
    async (v: string) => {
      if (proxyTimerRef.current !== null) {
        window.clearTimeout(proxyTimerRef.current);
        proxyTimerRef.current = null;
      }
      const err = validateManualProxyInput(v);
      setProxyError(err);
      if (v !== s.prefs.defaultProxy) {
        await s.updatePrefs({ defaultProxy: v });
      }
      await refreshProxyDiag('manual', v);
    },
    [refreshProxyDiag, s, validateManualProxyInput]
  );

  const selectProxyMode = React.useCallback(
    async (nextMode: ProxyMode) => {
      if (nextMode !== 'manual') {
        setProxyError('');
      } else {
        setProxyError(validateManualProxyInput(proxyDraftRef.current));
      }
      await s.updatePrefs({ proxyMode: nextMode });
      await refreshProxyDiag(nextMode, proxyDraftRef.current);
    },
    [refreshProxyDiag, s, validateManualProxyInput]
  );

  const applyCandidateProxy = React.useCallback(
    async (url: string) => {
      if (proxyTimerRef.current !== null) {
        window.clearTimeout(proxyTimerRef.current);
        proxyTimerRef.current = null;
      }
      setProxyError('');
      setProxyDraft(url);
      proxyDraftRef.current = url;
      s.setProxyOverride(url);
      await s.updatePrefs({ proxyMode: 'manual', defaultProxy: url });
      await refreshProxyDiag('manual', url);
      s.notify(`已切换至手动代理 ${url}`, 'success');
    },
    [refreshProxyDiag, s]
  );

  const tools = s.catalog?.tools;
  const wtPlus = s.catalog?.windsysToolsPlus;
  const wtPlusUrl =
    wtPlus?.downloadUrl || 'https://github.com/ReWindsys/Windsys4U/releases/latest';
  const proxy = s.effectiveProxyArg;
  const toolsTaskRunning = s.tasks.some(
    (t) => t.status === 'running' && (t.kind === 'update_tools' || t.kind === 'update_all')
  );
  const missingAutoIds = [
    !tools?.sevenZip ? '7zip' : null,
    !tools?.wimlib ? 'wimlib' : null,
  ].filter((x): x is '7zip' | 'wimlib' => Boolean(x));
  const missingBlocking = Boolean(tools && (!tools.sevenZip || !tools.oscdimg));
  const wtPlusMissing = Boolean(wtPlus && !wtPlus.installed);
  const hasAnyMissing = Boolean(
    tools &&
      (!tools.sevenZip ||
        !tools.oscdimg ||
        !tools.wimlib ||
        !tools.wshubBuilt ||
        wtPlusMissing)
  );

  const downloadTools = async (ids: string[]) => {
    if (!ids.length || toolsTaskRunning) return;
    await s.runWorkflowTask('update_tools', proxy, ids);
  };

  const importTool = async (toolId: '7zip' | 'oscdimg' | 'wimlib', label: string) => {
    const picked = await studioApi.pickFile(`选择 ${label}`, ['exe']);
    if (!picked) return;
    try {
      await studioApi.importLocalTool(toolId, picked);
      await s.reloadCatalog();
      s.notify(`已导入 ${label} 至 tools/ 目录`, 'success');
    } catch (err) {
      s.notify(`导入失败：${String(err)}`, 'danger');
    }
  };

  const revealWshubDir = async () => {
    if (!s.catalog?.repoRoot) return;
    try {
      await studioApi.revealInExplorer(`${s.catalog.repoRoot}\\runtime\\wshub`);
    } catch (err) {
      s.notify(String(err), 'danger');
    }
  };

  const pickWs = async () => {
    const dir = await studioApi.pickDirectory('选择 Windsys For You 根目录');
    if (dir) await s.switchWorkspace(dir);
  };

  const revealWs = async () => {
    if (!s.catalog?.repoRoot) return;
    try {
      await studioApi.revealInExplorer(s.catalog.repoRoot);
    } catch (err) {
      s.notify(String(err), 'danger');
    }
  };

  const toolRows: Array<{
    id: string;
    name: string;
    ok: boolean;
    optional?: boolean;
    note: string;
  }> = [
    {
      id: 'rust',
      name: 'Windsys Core 原生引擎',
      ok: tools?.rustEngine !== false,
      note: '并发更新检测、UWP 扫描、离线构建引擎与命名管道提权通信',
    },
    {
      id: '7zip',
      name: '7-Zip (7z.exe)',
      ok: Boolean(tools?.sevenZip),
      note: '核心解压、打包 WTDR.Pack 与扫描回退',
    },
    {
      id: 'oscdimg',
      name: 'oscdimg.exe',
      ok: Boolean(tools?.oscdimg),
      note: '生成双引导（UEFI + BIOS）ISO 镜像（来自微软 Windows ADK 部署工具）',
    },
    {
      id: 'wimlib',
      name: 'wimlib-imagex.exe',
      ok: Boolean(tools?.wimlib),
      optional: true,
      note: '推荐：64M 固实 LZMS 多线程压缩 ESD（缺失时回退较慢的原生 DISM）',
    },
    {
      id: 'wshub',
      name: 'WSHub (Tauri v2)',
      ok: Boolean(tools?.wshubBuilt),
      optional: true,
      note: '目标镜像轻量开源部署组件（可选，位于 runtime/wshub/）',
    },
    {
      id: 'windsystoolsplus',
      name: 'WindsysTools+ 离线补充包',
      ok: wtPlus ? wtPlus.installed : true,
      optional: true,
      note: wtPlus
        ? wtPlus.installed
          ? `全部 ${wtPlus.totalCount} 项离线组件与工具箱便携软件已就绪`
          : `包含 Win32Calc、DirectX 9 及 ${wtPlus.missingToolboxIds.length} 项缺失的离线便携工具（当前 ${wtPlus.presentCount}/${wtPlus.totalCount} 就绪，解压至工作流根目录覆盖 assets/ 后点击重新检测）`
        : '正在检测离线补充包状态…',
    },
  ];

  const themeOptions: Array<{ mode: ThemeMode; label: string; icon: React.ComponentType<{ className?: string }> }> = [
    { mode: 'system', label: '跟随系统', icon: Monitor },
    { mode: 'dark', label: '深色主题', icon: Moon },
    { mode: 'light', label: '浅色主题', icon: Sun },
  ];

  return (
    <div className="flex h-full min-h-0 flex-col">
      <WorkspaceHeader title="环境与设置" />
      <div className="flex-1 overflow-y-auto p-5">
        <div className="mx-auto flex max-w-[760px] flex-col gap-5">
          {/* Workspace */}
          <section className="rounded-[8px] border border-border bg-surface p-4">
            <h2 className="mb-3 text-[13px] font-semibold text-fg">工作区根目录</h2>
            <FormField
              label="当前 Windsys For You 路径"
              description="必须包含 catalog/appx-catalog.yaml 与 catalog/packs-catalog.yaml；修改后自动记住为下次启动默认路径。"
            >
              <PathInput
                value={s.catalog?.repoRoot || ''}
                readOnly
                placeholder="尚未选择有效工作区"
                onBrowse={pickWs}
                browseLabel="切换目录…"
                onReveal={revealWs}
              />
            </FormField>
            {!s.workspaceValid && (
              <AlertBanner tone="warning" className="mt-3">
                未检测到有效工作区，请点击「切换目录…」指向仓库根目录。
              </AlertBanner>
            )}
          </section>

          {/* Toolchain diagnostics */}
          <section className="rounded-[8px] border border-border bg-surface overflow-hidden">
            <div className="flex flex-wrap items-center justify-between gap-2 border-b border-border px-4 py-3">
              <h2 className="text-[13px] font-semibold text-fg">工具链健康检查</h2>
              <div className="flex items-center gap-2">
                {missingAutoIds.length > 0 && (
                  <Button
                    size="sm"
                    variant="primary"
                    disabled={toolsTaskRunning}
                    onClick={() => downloadTools(missingAutoIds)}
                  >
                    {toolsTaskRunning ? (
                      <progress aria-label="正在下载工具" className="loading-spinner" />
                    ) : (
                      <Download className="h-3.5 w-3.5" />
                    )}
                    {toolsTaskRunning ? '下载中…' : '一键下载缺失工具'}
                  </Button>
                )}
                <Button size="sm" variant="secondary" onClick={() => s.reloadCatalog()}>
                  重新检测
                </Button>
              </div>
            </div>
            {hasAnyMissing && (
              <div className="border-b border-border px-4 py-3">
                <AlertBanner
                  tone={missingBlocking ? 'danger' : 'warning'}
                  action={
                    toolsTaskRunning ? (
                      <Button size="sm" variant="outline" onClick={() => s.setActiveView('tasks')}>
                        查看日志
                      </Button>
                    ) : undefined
                  }
                >
                  {missingBlocking
                    ? '缺少必需的核心构建工具（7-Zip 或 oscdimg），请在下方一键下载便携版或导入本地可执行文件。'
                    : !tools?.wimlib
                    ? '未检测到便携版 wimlib（约 1.4 MB）：缺失时 ESD 压缩将回退较慢的原生 DISM，建议点击「一键下载」。'
                    : !tools?.wshubBuilt
                    ? '可选组件 WSHub 未就绪，仅影响启用「WSHub 部署面板」的构建配置。'
                    : '未完整覆盖离线补充包 WindsysTools+.zip：Win32Calc、DirectX 9 及部分离线工具箱软件缺失，解压覆盖至工作流根目录后点击「重新检测」即可解锁。'}
                </AlertBanner>
              </div>
            )}
            <div className="divide-y divide-border">
              {toolRows.map((tr) => (
                <div key={tr.id} className="flex flex-wrap items-center justify-between gap-3 px-4 py-2.5">
                  <div className="flex min-w-0 flex-1 items-center gap-2.5">
                    {tr.ok ? (
                      <CheckCircle2 className="h-4 w-4 shrink-0 text-success" strokeWidth={1.75} />
                    ) : (
                      <AlertTriangle className="h-4 w-4 shrink-0 text-warning" strokeWidth={1.75} />
                    )}
                    <div className="min-w-0">
                      <div className="text-[13px] font-medium text-fg">{tr.name}</div>
                      <div className="text-[11.5px] text-fg-secondary">{tr.note}</div>
                    </div>
                  </div>
                  <div className="flex shrink-0 flex-wrap items-center justify-end gap-1.5">
                    {tr.ok ? (
                      <Badge variant="success">已就绪</Badge>
                    ) : (
                      <>
                        {tr.id === 'wimlib' && (
                          <>
                            <Button
                              size="sm"
                              variant="primary"
                              disabled={toolsTaskRunning}
                              onClick={() => downloadTools(['wimlib'])}
                            >
                              {toolsTaskRunning ? (
                                <progress aria-label="正在下载 wimlib" className="loading-spinner" />
                              ) : (
                                <Download className="h-3.5 w-3.5" />
                              )}
                              一键下载 (~1.4 MB)
                            </Button>
                            <Button
                              size="sm"
                              variant="outline"
                              onClick={() => importTool('wimlib', 'wimlib-imagex.exe')}
                            >
                              <Upload className="h-3.5 w-3.5" />
                              导入…
                            </Button>
                          </>
                        )}
                        {tr.id === '7zip' && (
                          <>
                            <Button
                              size="sm"
                              variant="primary"
                              disabled={toolsTaskRunning}
                              onClick={() => downloadTools(['7zip'])}
                            >
                              {toolsTaskRunning ? (
                                <progress aria-label="正在下载 7-Zip" className="loading-spinner" />
                              ) : (
                                <Download className="h-3.5 w-3.5" />
                              )}
                              一键下载便携版
                            </Button>
                            <Button
                              size="sm"
                              variant="outline"
                              onClick={() => importTool('7zip', '7z.exe')}
                            >
                              <Upload className="h-3.5 w-3.5" />
                              导入…
                            </Button>
                          </>
                        )}
                        {tr.id === 'oscdimg' && (
                          <>
                            <Button
                              size="sm"
                              variant="secondary"
                              onClick={() => importTool('oscdimg', 'oscdimg.exe')}
                            >
                              <Upload className="h-3.5 w-3.5" />
                              导入 oscdimg.exe…
                            </Button>
                            <Button
                              size="sm"
                              variant="outline"
                              onClick={() =>
                                studioApi.openExternalUrl(
                                  'https://learn.microsoft.com/zh-cn/windows-hardware/get-started/adk-install'
                                )
                              }
                            >
                              <ExternalLink className="h-3.5 w-3.5" />
                              获取 Windows ADK
                            </Button>
                          </>
                        )}
                        {tr.id === 'wshub' && (
                          <Button size="sm" variant="outline" onClick={revealWshubDir}>
                            <FolderOpen className="h-3.5 w-3.5" />
                            打开目录
                          </Button>
                        )}
                        {tr.id === 'windsystoolsplus' && (
                          <>
                            <Button size="sm" variant="outline" onClick={revealWs}>
                              <FolderOpen className="h-3.5 w-3.5" aria-hidden="true" />
                              打开目录
                            </Button>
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
                              前往 Release 下载
                            </Button>
                          </>
                        )}
                        <Badge variant={tr.optional ? 'warning' : 'danger'}>
                          {tr.id === 'windsystoolsplus'
                            ? wtPlus?.state === 'partial'
                              ? '部分缺失'
                              : '未安装'
                            : tr.optional
                            ? '推荐'
                            : '缺失'}
                        </Badge>
                      </>
                    )}
                  </div>
                </div>
              ))}
            </div>
          </section>

          {/* Appearance & desktop prefs */}
          <section className="rounded-[8px] border border-border bg-surface p-4">
            <h2 className="mb-3 text-[13px] font-semibold text-fg">外观与桌面行为</h2>
            <div className="flex flex-col gap-3.5">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div>
                  <div className="text-[13px] font-medium text-fg">界面主题</div>
                  <div className="text-[11.5px] text-fg-secondary">
                    调整应用主题
                  </div>
                </div>
                <div className="box-border inline-flex h-[32px] items-stretch gap-[2px] rounded-[7px] border border-border bg-subtle p-[2px]">
                  {themeOptions.map(({ mode, label, icon: Icon }) => (
                    <button
                      key={mode}
                      type="button"
                      onClick={() => s.setTheme(mode)}
                      className={`inline-flex h-full items-center gap-1.5 whitespace-nowrap rounded-[5px] border px-2.5 text-[12px] font-medium leading-none cursor-pointer transition-[background-color,border-color,color,box-shadow] duration-120 focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-inset focus-visible:ring-primary/80 ${
                        s.prefs.theme === mode
                          ? 'border-border/90 bg-surface text-fg shadow-[0_1px_2px_rgb(0_0_0/0.14)]'
                          : 'border-transparent text-fg-secondary hover:text-fg'
                      }`}
                    >
                      <Icon className="h-3.5 w-3.5" />
                      {label}
                    </button>
                  ))}
                </div>
              </div>

              <div className="flex items-center justify-between gap-3 border-t border-border pt-3">
                <div>
                  <div className="text-[13px] font-medium text-fg">长任务完成时发送系统通知</div>
                  <div className="text-[11.5px] text-fg-secondary">
                    窗口未聚焦时弹出 Windows 原生完成 / 失败通知
                  </div>
                </div>
                <Switch
                  checked={s.prefs.notificationsEnabled}
                  onCheckedChange={(v) => s.updatePrefs({ notificationsEnabled: v })}
                />
              </div>

              <div className="flex items-center justify-between gap-3 border-t border-border pt-3">
                <div>
                  <div className="text-[13px] font-medium text-fg">默认双轨保存配置快照</div>
                  <div className="text-[11.5px] text-fg-secondary">
                    构建时同时输出旁路 <code>.profile.yaml</code> 与镜像内 <code>Windsys_Profile.yaml</code>
                  </div>
                </div>
                <div className="flex items-center gap-4 text-[12px] text-fg-secondary">
                  <label className="flex items-center gap-1.5 cursor-pointer">
                    <Switch
                      checked={s.prefs.saveProfileSidecar}
                      onCheckedChange={(v) => s.updatePrefs({ saveProfileSidecar: v })}
                    />
                    旁路文件
                  </label>
                  <label className="flex items-center gap-1.5 cursor-pointer">
                    <Switch
                      checked={s.prefs.embedProfileInImage}
                      onCheckedChange={(v) => s.updatePrefs({ embedProfileInImage: v })}
                    />
                    写入镜像
                  </label>
                </div>
              </div>
            </div>
          </section>

          {/* Network proxy */}
          <section className="rounded-[8px] border border-border bg-surface p-4">
            <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
              <h2 className="text-[13px] font-semibold text-fg">网络代理</h2>
              <Button
                type="button"
                size="sm"
                variant="secondary"
                disabled={detectingProxy}
                onClick={() => refreshProxyDiag()}
              >
                {detectingProxy ? (
                  <progress aria-label="正在检测代理" className="loading-spinner" />
                ) : (
                  <RefreshCw className="h-3.5 w-3.5" aria-hidden="true" />
                )}
                重新检测
              </Button>
            </div>

            <div className="flex flex-col gap-3.5">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div>
                  <div className="text-[13px] font-medium text-fg">代理模式</div>
                  <div className="text-[11.5px] text-fg-secondary">
                    自动检测支持 Windows 系统代理、PAC 与环境变量
                  </div>
                </div>
                <fieldset className="m-0 border-0 p-0">
                  <legend className="sr-only">网络代理模式</legend>
                  <div className="box-border inline-flex h-[32px] items-stretch gap-[2px] rounded-[7px] border border-border bg-subtle p-[2px]">
                    {(
                      [
                        { mode: 'auto', label: '自动检测', icon: Globe },
                        { mode: 'manual', label: '手动指定', icon: SlidersHorizontal },
                        { mode: 'direct', label: '直连', icon: Ban },
                      ] as const
                    ).map(({ mode, label, icon: Icon }) => {
                      const active = proxyMode === mode;
                      return (
                        <label
                          key={mode}
                          className={`relative inline-flex h-full items-center gap-1.5 whitespace-nowrap rounded-[5px] border px-2.5 text-[12px] font-medium leading-none cursor-pointer transition-[background-color,border-color,color,box-shadow] duration-120 has-[:focus-visible]:outline-none has-[:focus-visible]:ring-1 has-[:focus-visible]:ring-inset has-[:focus-visible]:ring-primary/80 ${
                            active
                              ? 'border-border/90 bg-surface text-fg shadow-[0_1px_2px_rgb(0_0_0/0.14)]'
                              : 'border-transparent text-fg-secondary hover:text-fg'
                          }`}
                        >
                          <input
                            type="radio"
                            name="proxyMode"
                            value={mode}
                            checked={active}
                            onChange={() => selectProxyMode(mode)}
                            className="sr-only"
                          />
                          <Icon className="h-3.5 w-3.5" aria-hidden="true" />
                          {label}
                        </label>
                      );
                    })}
                  </div>
                </fieldset>
              </div>

              <div
                role="status"
                aria-live="polite"
                className="flex flex-wrap items-center justify-between gap-2 rounded-[6px] border border-border bg-subtle/60 px-3 py-2 text-[12px]"
              >
                {(() => {
                  const eff = proxyDiag?.effective;
                  const sourceMeta =
                    eff?.source === 'windows_system'
                      ? { label: 'Windows 系统代理', variant: 'success' as const }
                      : eff?.source === 'windows_pac'
                      ? { label: 'PAC 自动代理', variant: 'success' as const }
                      : eff?.source === 'env'
                      ? { label: '环境变量', variant: 'success' as const }
                      : eff?.source === 'manual' && eff.url
                      ? { label: '手动代理', variant: 'info' as const }
                      : eff?.source === 'manual'
                      ? { label: '配置无效', variant: 'danger' as const }
                      : { label: '直连', variant: 'neutral' as const };
                  return (
                    <>
                      <div className="flex min-w-0 flex-wrap items-center gap-2">
                        {eff?.url ? (
                          <CheckCircle2 className="h-3.5 w-3.5 shrink-0 text-success" aria-hidden="true" />
                        ) : eff?.source === 'manual' ? (
                          <AlertTriangle className="h-3.5 w-3.5 shrink-0 text-danger" aria-hidden="true" />
                        ) : (
                          <Globe className="h-3.5 w-3.5 shrink-0 text-fg-muted" aria-hidden="true" />
                        )}
                        <span className="text-fg-secondary">当前生效：</span>
                        <Badge variant={sourceMeta.variant}>{sourceMeta.label}</Badge>
                        {eff?.url ? (
                          <code className="font-mono text-[11.5px] text-fg">{eff.url}</code>
                        ) : (
                          <span className="text-[11.5px] text-fg-muted">
                            {eff ? eff.detail : detectingProxy ? '正在检测…' : '等待检测'}
                          </span>
                        )}
                      </div>
                      {proxyDiag?.systemProxyRaw && !proxyDiag.systemProxyEnabled && proxyMode === 'auto' && (
                        <span className="text-[11px] text-fg-muted">
                          系统代理开关已关闭，曾记录 <code className="font-mono">{proxyDiag.systemProxyRaw}</code>
                        </span>
                      )}
                    </>
                  );
                })()}
              </div>

              {proxyMode === 'manual' && (
                <FormField
                  label="HTTP/HTTPS 代理地址"
                  htmlFor="defaultProxyInput"
                  description="示例：http://127.0.0.1:7897 或 127.0.0.1:10809，暂不支持 SOCKS 协议"
                >
                  <Input
                    id="defaultProxyInput"
                    type="text"
                    inputMode="url"
                    autoCorrect="off"
                    autoCapitalize="none"
                    spellCheck={false}
                    aria-invalid={Boolean(proxyError)}
                    aria-describedby="proxyInputHelp"
                    value={proxyDraft}
                    onChange={(e) => {
                      const v = e.target.value;
                      setProxyDraft(v);
                      s.setProxyOverride(v);
                      if (proxyError) {
                        setProxyError(validateManualProxyInput(v));
                      }
                      if (proxyTimerRef.current !== null) {
                        window.clearTimeout(proxyTimerRef.current);
                      }
                      proxyTimerRef.current = window.setTimeout(() => {
                        proxyTimerRef.current = null;
                        s.updatePrefs({ defaultProxy: v });
                      }, 400);
                    }}
                    onBlur={() => commitProxyPref(proxyDraft)}
                    placeholder="http://127.0.0.1:7897"
                    className="max-w-[360px] font-mono text-[12px]"
                  />
                  <div id="proxyInputHelp" className="mt-1 text-[11px]" role="status" aria-live="polite">
                    {proxyError ? (
                      <span className="text-danger">{proxyError}</span>
                    ) : (
                      <span className="text-fg-muted">留空时将回退为自动检测</span>
                    )}
                  </div>
                </FormField>
              )}

              {proxyDiag &&
                proxyDiag.localCandidates.length > 0 &&
                (proxyMode === 'manual' || (proxyMode === 'auto' && !proxyDiag.effective.url)) && (
                  <div className="flex flex-col gap-2 border-t border-border pt-3">
                    <div className="text-[11.5px] text-fg-secondary">
                      {proxyMode === 'auto'
                        ? '检测到本机存在监听中的代理端口。可在代理软件中开启「系统代理」以自动生效，或点击下方端口填入手动代理：'
                        : '检测到本机正在监听的常用代理端口，点击可直接填入：'}
                    </div>
                    <div className="flex flex-wrap gap-2">
                      {proxyDiag.localCandidates.map((cand) => (
                        <button
                          key={cand.url}
                          type="button"
                          onClick={() => applyCandidateProxy(cand.url)}
                          className="inline-flex min-h-[28px] items-center gap-1.5 rounded-[6px] border border-border bg-subtle px-2.5 py-1 text-[11.5px] text-fg cursor-pointer transition-colors hover:border-border-strong hover:bg-hover focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-primary/80"
                        >
                          <code className="font-mono">{cand.url}</code>
                          <span className="text-fg-muted">{cand.label}</span>
                        </button>
                      ))}
                    </div>
                  </div>
                )}
            </div>
          </section>

          {/* About */}
          <section className="flex flex-col gap-2.5 rounded-[8px] border border-border bg-surface p-4 text-[12px] text-fg-secondary">
            <div className="flex flex-wrap items-center justify-between gap-3">
              <div className="flex min-w-0 flex-wrap items-center gap-2">
                <strong className="text-[13px] text-fg">Windsys Studio · Windsys For You</strong>
                {s.appVersion && (
                  <Badge variant="neutral" className="font-mono tabular-nums">
                    v{s.appVersion}
                  </Badge>
                )}
                {s.appUpdateStatus === 'checking' && (
                  <span className="inline-flex items-center gap-1.5 text-[11.5px] text-fg-muted">
                    <progress aria-label="正在检查程序更新" className="loading-spinner" />
                    检查更新中…
                  </span>
                )}
                {s.appUpdate?.hasUpdate && s.appUpdateStatus !== 'checking' && (
                  <>
                    <Badge variant="info" className="font-mono tabular-nums">
                      发现新版本 v{s.appUpdate.latestAppVersion}
                    </Badge>
                    {s.prefs.ignoredAppUpdateVersion === s.appUpdate.latestAppVersion && (
                      <Badge variant="neutral">已忽略弹窗</Badge>
                    )}
                  </>
                )}
                {s.appUpdateStatus === 'up_to_date' && (
                  <Badge variant="success">已是最新版本</Badge>
                )}
                {s.appUpdateStatus === 'error' && (
                  <Badge variant="warning">
                    {/频率限制|rate limit|HTTP 403|HTTP 429/i.test(s.appUpdateError || '')
                      ? '频次受限'
                      : '访问受限'}
                  </Badge>
                )}
              </div>
              <div className="flex shrink-0 flex-wrap items-center gap-2">
                {s.appUpdate?.hasUpdate && (
                  <Button
                    size="sm"
                    variant="primary"
                    onClick={() => s.setAppUpdateDialogOpen(true)}
                  >
                    查看更新详情
                  </Button>
                )}
                <Button
                  size="sm"
                  variant="secondary"
                  disabled={s.appUpdateStatus === 'checking'}
                  onClick={() => void s.checkAppUpdate({ silent: false })}
                >
                  <RefreshCw className="h-3.5 w-3.5" aria-hidden="true" />
                  检查更新
                </Button>
                {s.catalog?.repoRoot && (
                  <Button size="sm" variant="ghost" onClick={revealWs}>
                    <FolderOpen className="h-3.5 w-3.5" aria-hidden="true" />
                    打开仓库
                  </Button>
                )}
              </div>
            </div>
            {s.appUpdate?.hasUpdate && (
              <div className="text-[11.5px] text-fg-secondary">
                最新 Release：{s.appUpdate.releaseName || s.appUpdate.releaseTag}，本地{' '}
                <code className="font-mono text-fg">v{s.appUpdate.currentVersion}</code> → 在线{' '}
                <code className="font-mono text-primary">v{s.appUpdate.latestAppVersion}</code>
              </div>
            )}
            {s.appUpdateStatus === 'error' && (
              <div className="text-[11.5px] text-fg-muted">
                {/频率限制|rate limit|HTTP 403|HTTP 429/i.test(s.appUpdateError || '')
                  ? 'GitHub 接口触发频率限制，请稍后点击「检查更新」重试。'
                  : '无法连接 GitHub 获取更新，可在上方「网络代理」中配置代理后点击「检查更新」重试。'}
              </div>
            )}
            <div className="border-t border-border pt-2 text-[11.5px] text-fg-muted">
              Made with ❤️ as a tribute to Windsys Project & Whatk
            </div>
          </section>
        </div>
      </div>
    </div>
  );
}
