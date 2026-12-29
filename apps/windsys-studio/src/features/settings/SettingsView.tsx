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
} from 'lucide-react';
import { studioApi } from '../../api/bridge';
import { useStudio } from '../../store/studioStore';
import type { ThemeMode } from '../../types';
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
  const proxyDraftRef = React.useRef(proxyDraft);
  proxyDraftRef.current = proxyDraft;
  const prefsProxyRef = React.useRef(s.prefs.defaultProxy || '');
  prefsProxyRef.current = s.prefs.defaultProxy || '';
  const updatePrefsRef = React.useRef(s.updatePrefs);
  updatePrefsRef.current = s.updatePrefs;
  const proxyTimerRef = React.useRef<number | null>(null);

  React.useEffect(() => {
    setProxyDraft(s.prefs.defaultProxy || '');
  }, [s.prefs.defaultProxy]);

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
    (v: string) => {
      if (proxyTimerRef.current !== null) {
        window.clearTimeout(proxyTimerRef.current);
        proxyTimerRef.current = null;
      }
      if (v !== s.prefs.defaultProxy) {
        s.updatePrefs({ defaultProxy: v });
      }
    },
    [s]
  );

  const tools = s.catalog?.tools;
  const proxy = s.proxyOverride.trim() || s.prefs.defaultProxy.trim() || undefined;
  const toolsTaskRunning = s.tasks.some(
    (t) => t.status === 'running' && (t.kind === 'update_tools' || t.kind === 'update_all')
  );
  const missingAutoIds = [
    !tools?.sevenZip ? '7zip' : null,
    !tools?.wimlib ? 'wimlib' : null,
  ].filter((x): x is '7zip' | 'wimlib' => Boolean(x));
  const missingBlocking = Boolean(tools && (!tools.sevenZip || !tools.oscdimg));
  const hasAnyMissing = Boolean(
    tools && (!tools.sevenZip || !tools.oscdimg || !tools.wimlib || !tools.wshubBuilt)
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
                    : '可选组件 WSHub 未就绪，仅影响启用「WSHub 部署面板」的构建配置。'}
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
                        <Badge variant={tr.optional ? 'warning' : 'danger'}>
                          {tr.optional ? '推荐' : '缺失'}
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
            <h2 className="mb-3 text-[13px] font-semibold text-fg">网络代理默认设置</h2>
            <FormField
              label="默认 HTTP/HTTPS 代理（用于在线更新软件与工具箱）"
              htmlFor="defaultProxyInput"
              description="留空表示直连。"
            >
              <Input
                id="defaultProxyInput"
                value={proxyDraft}
                onChange={(e) => {
                  const v = e.target.value;
                  setProxyDraft(v);
                  s.setProxyOverride(v);
                  if (proxyTimerRef.current !== null) {
                    window.clearTimeout(proxyTimerRef.current);
                  }
                  proxyTimerRef.current = window.setTimeout(() => {
                    proxyTimerRef.current = null;
                    s.updatePrefs({ defaultProxy: v });
                  }, 400);
                }}
                onBlur={() => commitProxyPref(proxyDraft)}
                placeholder="如 http://127.0.0.1:7890"
                className="max-w-[360px] font-mono text-[12px]"
              />
            </FormField>
          </section>

          {/* About */}
          <section className="flex items-center justify-between gap-4 rounded-[8px] border border-border bg-surface px-4 py-3 text-[12px] text-fg-secondary">
            <div className="flex flex-wrap items-center gap-2">
              <strong className="text-fg">Windsys Studio · Windsys For You</strong>
              {s.appVersion && (
                <Badge variant="neutral" className="font-mono tabular-nums">
                  v{s.appVersion}
                </Badge>
              )}
              <span className="text-border-strong">·</span>
              <span>Made with ❤️ as a tribute to Windsys Project & Whatk</span>
            </div>
            {s.catalog?.repoRoot && (
              <Button size="sm" variant="ghost" onClick={revealWs}>
                <FolderOpen className="h-3.5 w-3.5" />
                打开仓库
              </Button>
            )}
          </section>
        </div>
      </div>
    </div>
  );
}
