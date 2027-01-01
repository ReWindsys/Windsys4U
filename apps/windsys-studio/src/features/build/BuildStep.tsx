import * as React from 'react';
import {
  CheckCircle2,
  AlertTriangle,
  XCircle,
  Rocket,
  Copy,
  FolderOpen,
  ArrowUpRight,
  Square,
  Terminal,
} from 'lucide-react';
import { studioApi } from '../../api/bridge';
import { useStudio } from '../../store/studioStore';
import { copyToClipboard, formatTime, matchPackPattern } from '../../lib/utils';
import {
  expandDateTemplate,
  isWindows10Build,
  resolveEeaMode,
  resolveSourceTemplateVars,
  serializeProfileYamlPreview,
  validateHostname,
  validateTargetReleaseVersion,
} from '../../lib/validation';
import { WorkspaceHeader } from '../../components/shell/WorkspaceHeader';
import { InspectorPanel } from '../../components/shell/InspectorPanel';
import {
  AlertBanner,
  Badge,
  Button,
  CodeBlock,
  FormField,
  PathInput,
  SegmentedTabsList,
  SegmentedTabsTrigger,
  Switch,
  Tabs,
  TabsContent,
} from '../../components/ui';

function formatEtaSeconds(sec: number): string {
  if (!Number.isFinite(sec) || sec < 0) return '计算中…';
  const total = Math.max(0, Math.round(sec));
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  const pad = (n: number) => String(n).padStart(2, '0');
  return h > 0 ? `${h}:${pad(m)}:${pad(s)}` : `${pad(m)}:${pad(s)}`;
}

export function BuildStep() {
  const s = useStudio();
  const p = s.profileData;
  const [buildCmd, setBuildCmd] = React.useState('');
  const [rightTab, setRightTab] = React.useState('summary');
  const buildProgress = s.buildProgress;

  const noSidecar = !s.prefs.saveProfileSidecar;
  const noEmbed = !s.prefs.embedProfileInImage;

  React.useEffect(() => {
    if (!s.isTauri || !s.workspaceValid) return;
    studioApi
      .readBuildProgress()
      .then((snap) => {
        if (snap) s.setBuildProgress(snap);
      })
      .catch(() => {});
  }, [s.isTauri, s.workspaceValid]);

  React.useEffect(() => {
    if (!s.isTauri || !s.workspaceValid) return;
    studioApi
      .generateBuildCommand({
        profile: s.profileName,
        isoPath: s.sourceImagePath,
        outputDir: s.outputDir,
        noProfileSidecar: noSidecar,
        noEmbedProfile: noEmbed,
      })
      .then((res) => {
        setBuildCmd(res.command);
      })
      .catch(() => {});
  }, [noEmbed, noSidecar, s.isTauri, s.outputDir, s.profileName, s.sourceImagePath, s.workspaceValid]);

  if (!p) return null;

  const localNames = (s.catalog?.localPacks || []).map((x) => x.name);
  const localNamesLower = new Set(localNames.map((n) => n.toLowerCase()));
  const wtPlus = s.catalog?.windsysToolsPlus;
  const requiredPackIdSet = new Set((wtPlus?.requiredPackIds || []).map((x) => x.toLowerCase()));
  const toolboxMasterEnabled = Boolean(
    (p.packs.windsystool as { enabled?: boolean } | undefined)?.enabled
  );
  const enabledPacks = (s.catalog?.packs.packs || []).filter(
    (pk) => Boolean((p.packs[pk.id] as { enabled?: boolean } | undefined)?.enabled)
  );
  const missingCorePackItems = enabledPacks.filter(
    (pk) => !localNames.some((n) => matchPackPattern(n, pk.packFilePattern, pk.defaultPackFile))
  );
  const missingCorePacks = missingCorePackItems.map((pk) => pk.name);
  const missingRequiresWtPlus = missingCorePackItems.some((pk) =>
    requiredPackIdSet.has(pk.id.toLowerCase())
  );
  const customPackEntries = Array.isArray(p.packs.customPacks) ? p.packs.customPacks : [];
  const missingCustomPacks = customPackEntries
    .map((entry) =>
      typeof entry === 'string'
        ? { file: entry.trim(), label: entry.trim() }
        : { file: (entry.file || '').trim(), label: (entry.title || entry.file || entry.id || '').trim() }
    )
    .filter((x) => x.file && !localNamesLower.has(x.file.toLowerCase()))
    .map((x) => x.label || x.file);
  const missingPackLabels = [...missingCorePacks, ...missingCustomPacks];
  const totalEnabledPacks = enabledPacks.length + customPackEntries.length;
  const showWtPlusWarning = Boolean(
    wtPlus &&
      !wtPlus.installed &&
      (toolboxMasterEnabled || enabledPacks.some((pk) => requiredPackIdSet.has(pk.id.toLowerCase())))
  );

  const isStandaloneWimEsd = /\.(wim|esd)$/i.test(s.sourceImagePath.trim());
  const needsIso = Boolean(p.output.iso) && !isStandaloneWimEsd;
  const hasEffectiveOutput = needsIso || Boolean(p.output.esd) || Boolean(p.output.wim);
  const toolsOk = Boolean(s.catalog?.tools.sevenZip) && (!needsIso || Boolean(s.catalog?.tools.oscdimg));
  const wimlibOk = Boolean(s.catalog?.tools.wimlib);
  const toolsDownloading = s.tasks.some(
    (t) => t.status === 'running' && (t.kind === 'update_tools' || t.kind === 'update_all')
  );
  const proxy = s.effectiveProxyArg;
  const chromeOn = Boolean((p.packs['chrome'] as { enabled?: boolean } | undefined)?.enabled);
  const eeaMode = resolveEeaMode(p.eeaRegion);
  const edgeWarn =
    (eeaMode === 'edge_only' || (eeaMode === 'eea' && p.eeaRegion.uninstallEdge)) && !chromeOn;
  const hasSource = Boolean(s.sourceImagePath.trim());
  const isWin10 = isWindows10Build(s.sourceScanResult?.buildVer);
  const templateVars = resolveSourceTemplateVars(s.sourceScanResult, p);
  const previewImageName = expandDateTemplate(p.output.imageName || '', templateVars);
  const previewIsoLabel = expandDateTemplate(p.output.isoLabel || '', templateVars);
  const win11NamingRe = /(?<![a-z0-9])(win11|w11)(?![a-z0-9])/i;
  const hasWin11NamingOnWin10 =
    isWin10 &&
    (win11NamingRe.test(previewImageName) ||
      win11NamingRe.test(previewIsoLabel) ||
      p.volumes.some((v) => win11NamingRe.test(expandDateTemplate(v.nameTemplate || '', templateVars))) ||
      (p.deployUi.hostname.enabled &&
        win11NamingRe.test(expandDateTemplate(p.deployUi.hostname.name || '', templateVars))));
  const hostCheck = validateHostname(
    p.deployUi.hostname.enabled,
    p.deployUi.hostname.mode || 3,
    p.deployUi.hostname.name || '',
    templateVars
  );
  const ltscVerCheck = validateTargetReleaseVersion(
    p.likeLtsc.pauseFeatureUpdates,
    p.likeLtsc.targetReleaseVersion || ''
  );
  const canStartBuild =
    hasSource &&
    toolsOk &&
    hasEffectiveOutput &&
    missingPackLabels.length === 0 &&
    hostCheck.valid &&
    ltscVerCheck.valid;

  const checks: Array<{
    key: string;
    label: string;
    detail: string;
    state: 'ok' | 'warn' | 'block';
    actionLabel?: string;
    onAction?: () => void;
  }> = [
    {
      key: 'source',
      label: '源镜像已指定',
      detail: hasSource
        ? s.sourceScanResult
          ? `Build ${s.sourceScanResult.buildVer} (${s.sourceScanResult.selectedEdition})`
          : s.sourceImagePath
        : '尚未导入 .iso / .wim / .esd 源镜像',
      state: hasSource ? 'ok' : 'block',
      actionLabel: hasSource ? undefined : '去导入',
      onAction: () => s.setActiveView('source'),
    },
    {
      key: 'outputs',
      label: '输出格式至少启用一项',
      detail: hasEffectiveOutput
        ? [needsIso && 'ISO', p.output.esd && 'ESD', p.output.wim && 'WIM'].filter(Boolean).join(' + ')
        : isStandaloneWimEsd && p.output.iso
        ? '独立 .wim/.esd 源不支持直接封装 ISO，请同时启用 ESD 或 WIM 输出'
        : 'ISO / ESD / WIM 均已关闭，请至少开启一种输出格式',
      state: hasEffectiveOutput ? 'ok' : 'block',
      actionLabel: hasEffectiveOutput ? undefined : '去开启',
      onAction: () => {
        s.setDeployTab('output');
        s.setActiveView('deploy');
      },
    },
    {
      key: 'tools',
      label: '核心构建工具链',
      detail: toolsOk
        ? needsIso
          ? '7-Zip 与 oscdimg 已就绪'
          : '7-Zip 已就绪（当前无需封装 ISO，不强制 oscdimg）'
        : !s.catalog?.tools.sevenZip
        ? '缺少 7-Zip，无法解压与打包组件'
        : '已开启 ISO 输出但缺少 oscdimg.exe，无法封装引导 ISO',
      state: toolsOk ? 'ok' : 'block',
      actionLabel: toolsOk ? undefined : '检查环境',
      onAction: () => s.setActiveView('settings'),
    },
    {
      key: 'wimlib',
      label: 'wimlib 固实压缩引擎',
      detail: wimlibOk
        ? 'wimlib 已就绪（支持自适应多线程 64M 固实 ESD 压缩）'
        : '缺失 wimlib：ESD 压缩将回退较慢的原生 DISM（建议一键下载 ~1.4 MB）',
      state: wimlibOk ? 'ok' : 'warn',
      actionLabel: wimlibOk ? undefined : toolsDownloading ? '下载中…' : '一键下载',
      onAction: () => {
        if (!toolsDownloading) {
          s.runWorkflowTask('update_tools', proxy, ['wimlib']);
        }
      },
    },
    {
      key: 'packs',
      label: '启用软件包归档就绪',
      detail:
        missingPackLabels.length === 0
          ? `全部 ${totalEnabledPacks} 个已选软件包均在本地就绪`
          : `缺失：${missingPackLabels.join('、')}${
              missingRequiresWtPlus
                ? '（需解压 WindsysTools+.zip 至根目录，或在软件页取消勾选）'
                : ''
            }`,
      state: missingPackLabels.length === 0 ? 'ok' : 'block',
      actionLabel: missingPackLabels.length === 0 ? undefined : '去查看',
      onAction: () => {
        s.setSoftwareTab('packs');
        s.setActiveView('software');
      },
    },
    ...(showWtPlusWarning && wtPlus
      ? [
          {
            key: 'windsysToolsPlus',
            label: 'WindsysTools+ 离线补充包',
            detail: `未覆盖 WindsysTools+.zip，缺失 ${wtPlus.missingToolboxIds.length} 项离线工具（如 AIDA64、DiskGenius、CPU-Z 等打包时将跳过），可下载解压至根目录补全`,
            state: 'warn' as const,
            actionLabel: '去查看',
            onAction: () => {
              s.setSoftwareTab('toolbox');
              s.setActiveView('software');
            },
          },
        ]
      : []),
    {
      key: 'hostname',
      label: '主机名规则校验',
      detail: hostCheck.valid
        ? `合法（示例：${hostCheck.preview}）`
        : hostCheck.error || '主机名格式不合法',
      state: hostCheck.valid ? 'ok' : 'block',
      actionLabel: hostCheck.valid ? undefined : '去修改',
      onAction: () => {
        s.setDeployTab('ui');
        s.setActiveView('deploy');
      },
    },
    ...(p.likeLtsc.pauseFeatureUpdates
      ? [
          {
            key: 'ltscVersion',
            label: '类 LTSC 目标版本号校验',
            detail: ltscVerCheck.valid
              ? ltscVerCheck.normalized
                ? `已指定锁定版本 ${ltscVerCheck.normalized}`
                : '留空（构建时自动探测源镜像 DisplayVersion）'
              : ltscVerCheck.error || '版本号格式无效',
            state: ltscVerCheck.valid ? ('ok' as const) : ('block' as const),
            actionLabel: ltscVerCheck.valid ? undefined : '去修改',
            onAction: () => {
              s.setTweaksTab('modern');
              s.setActiveView('tweaks');
            },
          },
        ]
      : []),
    ...(hasWin11NamingOnWin10
      ? [
          {
            key: 'win10Naming',
            label: 'Win10 镜像命名与主机名前缀提示',
            detail: '当前源镜像为 Windows 10，但展开后的输出名、卷标、卷名或主机名前缀仍含 Win11 / W11，建议改用 ${os} / ${osShort}',
            state: 'warn' as const,
            actionLabel: '去修改',
            onAction: () => {
              s.setDeployTab('output');
              s.setActiveView('deploy');
            },
          },
        ]
      : []),
    {
      key: 'edge',
      label: '欧盟卸载 Edge 备用浏览器检查',
      detail: edgeWarn
        ? '已开启卸载 Edge 本体但未启用 Chrome'
        : '无浏览器缺失风险',
      state: edgeWarn ? 'warn' : 'ok',
      actionLabel: edgeWarn ? '去启用' : undefined,
      onAction: () => {
        s.setSoftwareTab('packs');
        s.setActiveView('software');
      },
    },
    {
      key: 'dirty',
      label: s.isBuiltinProfile ? '配置已落盘（内置模板只读）' : '当前分支已落盘',
      detail: s.dirty
        ? s.isBuiltinProfile
          ? `内置预设 ${s.profileName}.yaml 永久只读，点击构建或保存时将自动创建自定义分支`
          : `profiles/${s.profileName}.yaml 仍有未保存修改，建议先保存`
        : s.isBuiltinProfile
        ? `当前直接使用内置只读模板 profiles/${s.profileName}.yaml`
        : `profiles/${s.profileName}.yaml 已同步`,
      state: s.dirty ? 'warn' : 'ok',
      actionLabel: s.dirty ? (s.isBuiltinProfile ? '保存为分支' : '立即保存') : undefined,
      onAction: () => {
        s.saveProfile();
      },
    },
  ];

  const handleElevateBuild = async () => {
    if (!hasSource) {
      s.notify('请先在「1. 源镜像与方案起点」选择源镜像', 'warning');
      return;
    }
    const targetProfile = s.dirty ? await s.saveProfile() : s.profileName;
    if (!targetProfile) return;
    await s.startElevatedBuild({
      profile: targetProfile,
      isoPath: s.sourceImagePath.trim(),
      outputDir: s.outputDir.trim() || 'output',
      noProfileSidecar: noSidecar,
      noEmbedProfile: noEmbed,
    });
  };

  const openOutputDir = async () => {
    const raw = (buildProgress?.outputDir || s.outputDir).trim() || 'output';
    const clean = /^[A-Za-z]:$/.test(raw) ? `${raw.toUpperCase()}\\` : raw;
    const full =
      /^[A-Za-z]:[\\/]/.test(clean) || clean.startsWith('\\\\')
        ? clean
        : `${s.catalog?.repoRoot || ''}\\${clean.replace(/^\.[\\/]/, '')}`;
    try {
      await studioApi.revealInExplorer(full);
    } catch (err) {
      s.notify(`尚无输出目录或打开失败：${String(err)}`, 'warning');
    }
  };

  const outs = [p.output.iso && 'ISO', p.output.esd && 'ESD', p.output.wim && 'WIM']
    .filter(Boolean)
    .join(' + ');

  return (
    <div className="flex h-full min-h-0 flex-col">
      <WorkspaceHeader
        title="6. 核验与构建"
        showInspectorToggle
        inspectorOpen={s.inspectorOpen}
        onToggleInspector={() => s.setInspectorOpen(!s.inspectorOpen)}
        badge={
          canStartBuild ? (
            <Badge variant="success">可启动构建</Badge>
          ) : (
            <Badge variant="warning">待处理前提项</Badge>
          )
        }
      />

      <div className="flex min-h-0 flex-1 overflow-hidden">
        {/* Main left column */}
        <div className="flex-1 overflow-y-auto p-5">
          <div className="mx-auto flex max-w-[760px] flex-col gap-4">
            {/* Pre-flight checklist */}
            <section className="rounded-[8px] border border-border bg-surface overflow-hidden">
              <div className="border-b border-border px-4 py-2.5 text-[13.5px] font-semibold text-fg">
                构建前核验清单 (Pre-flight Checks)
              </div>
              <div className="divide-y divide-border">
                {checks.map((ck) => (
                  <div key={ck.key} className="flex items-center justify-between gap-3 px-4 py-2.5">
                    <div className="flex min-w-0 items-center gap-2.5">
                      {ck.state === 'ok' ? (
                        <CheckCircle2 className="h-4 w-4 shrink-0 text-success" strokeWidth={1.75} />
                      ) : ck.state === 'warn' ? (
                        <AlertTriangle className="h-4 w-4 shrink-0 text-warning" strokeWidth={1.75} />
                      ) : (
                        <XCircle className="h-4 w-4 shrink-0 text-danger" strokeWidth={1.75} />
                      )}
                      <div className="min-w-0">
                        <div className="text-[12.5px] font-medium text-fg">{ck.label}</div>
                        <div className="truncate text-[11.5px] text-fg-secondary">{ck.detail}</div>
                      </div>
                    </div>
                    {ck.actionLabel && ck.onAction && (
                      <Button size="sm" variant="outline" onClick={ck.onAction}>
                        {ck.actionLabel}
                        <ArrowUpRight className="h-3 w-3" />
                      </Button>
                    )}
                  </div>
                ))}
              </div>
            </section>

            {/* Build params & dual-track snapshots */}
            <section className="rounded-[8px] border border-border bg-surface p-4 flex flex-col gap-3.5">
              <h2 className="text-[13.5px] font-semibold text-fg">构建参数与配置快照</h2>

              <FormField label="已导入源镜像（由第 1 步统一管理）">
                <PathInput
                  value={s.sourceImagePath}
                  readOnly
                  placeholder="尚未导入源镜像"
                  extra={
                    <Button size="md" variant="secondary" onClick={() => s.setActiveView('source')}>
                      更改…
                    </Button>
                  }
                />
              </FormField>

              <FormField label="输出目录" htmlFor="buildOut">
                <PathInput
                  id="buildOut"
                  value={s.outputDir}
                  onChange={s.setOutputDir}
                  onBrowse={async () => {
                    const d = await studioApi.pickDirectory('选择镜像输出目录');
                    if (d) s.setOutputDir(d);
                  }}
                />
              </FormField>

              <div className="divide-y divide-border rounded-[6px] border border-border bg-subtle/40 overflow-hidden">
                <div className="flex items-center justify-between gap-3 px-3.5 py-2.5">
                  <div>
                    <div className="text-[12.5px] font-medium text-fg">
                      输出目录旁同步保存 <code>.profile.yaml</code>
                    </div>
                    <div className="text-[11.5px] text-fg-muted">
                      方便下次重装时直接查看、备份或拖回第 1 步载入
                    </div>
                  </div>
                  <Switch
                    checked={s.prefs.saveProfileSidecar}
                    onCheckedChange={(v) => s.updatePrefs({ saveProfileSidecar: v })}
                  />
                </div>
                <div className="flex items-center justify-between gap-3 px-3.5 py-2.5">
                  <div>
                    <div className="text-[12.5px] font-medium text-fg">
                      同时写入目标镜像内 (<code>Windsys_Profile.yaml</code>)
                    </div>
                    <div className="text-[11.5px] text-fg-muted">
                      写入 ISO 根目录与 <code>Windsys_Setup\</code>，仅留镜像也能一键回读历史配置
                    </div>
                  </div>
                  <Switch
                    checked={s.prefs.embedProfileInImage}
                    onCheckedChange={(v) => s.updatePrefs({ embedProfileInImage: v })}
                  />
                </div>
              </div>

              {/* Clean Action Bar */}
              <div className="flex flex-wrap items-center gap-2 border-t border-border pt-3.5">
                <Button
                  size="lg"
                  variant="primary"
                  disabled={!canStartBuild || Boolean(s.activeBuildTaskId)}
                  onClick={handleElevateBuild}
                >
                  <Rocket className="h-4 w-4" strokeWidth={1.75} />
                  {s.activeBuildTaskId ? '正在后台构建…' : '开始构建镜像 (UAC 提权)'}
                </Button>
                {s.activeBuildTaskId && (
                  <>
                    <Button
                      size="md"
                      variant="danger"
                      onClick={() => s.activeBuildTaskId && s.cancelTask(s.activeBuildTaskId)}
                    >
                      <Square className="h-3 w-3 fill-current" />
                      中止构建
                    </Button>
                    <Button
                      size="md"
                      variant="secondary"
                      onClick={() => {
                        if (s.activeBuildTaskId) s.setSelectedTaskId(s.activeBuildTaskId);
                        s.setActiveView('tasks');
                      }}
                    >
                      <Terminal className="h-3.5 w-3.5" />
                      查看实时日志
                    </Button>
                  </>
                )}
                <Button
                  size="md"
                  variant="outline"
                  onClick={async () => {
                    const ok = await copyToClipboard(buildCmd);
                    s.notify(ok ? '已复制构建命令' : '复制失败', ok ? 'success' : 'danger');
                  }}
                >
                  <Copy className="h-3.5 w-3.5" />
                  复制构建命令
                </Button>
                <Button
                  size="md"
                  variant="ghost"
                  onClick={() => {
                    s.setSoftwareTab('packs');
                    s.setActiveView('software');
                  }}
                >
                  前往软件与工具箱更新
                  <ArrowUpRight className="h-3.5 w-3.5" />
                </Button>
              </div>
            </section>

            {/* Live build progress & ETA telemetry card */}
            {buildProgress ? (
              <section
                role="status"
                aria-live="polite"
                className="flex flex-col gap-2.5 rounded-[8px] border border-border bg-surface p-4"
              >
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div className="flex items-center gap-2">
                    <span className="text-[13.5px] font-semibold text-fg">
                      {buildProgress.state === 'running'
                        ? '构建进度与预计剩余时间'
                        : buildProgress.state === 'completed'
                        ? '最近一次构建已完成'
                        : '最近一次构建失败'}
                    </span>
                    <Badge
                      variant={
                        buildProgress.state === 'running'
                          ? 'info'
                          : buildProgress.state === 'completed'
                          ? 'success'
                          : 'danger'
                      }
                    >
                      {buildProgress.overallPercent.toFixed(1)}%
                    </Badge>
                  </div>
                  <div className="flex items-center gap-3 font-mono text-[11.5px] text-fg-secondary tabular-nums">
                    <span>已耗时 {formatEtaSeconds(buildProgress.elapsedSec)}</span>
                    {buildProgress.state === 'running' && (
                      <span>预计剩余 {formatEtaSeconds(buildProgress.etaSec)}</span>
                    )}
                    <Button size="sm" variant="secondary" onClick={openOutputDir}>
                      <FolderOpen className="h-3.5 w-3.5" />
                      打开输出目录
                    </Button>
                  </div>
                </div>

                <progress
                  className="studio-progress"
                  aria-label="镜像构建总进度"
                  max={100}
                  value={Math.max(0, Math.min(100, buildProgress.overallPercent))}
                />

                <div className="flex flex-wrap items-center justify-between gap-2 text-[12px]">
                  <span className="font-medium text-fg">
                    [{buildProgress.stageIndex}/{buildProgress.stageTotal}] {buildProgress.stageName}
                  </span>
                  <span className="truncate font-mono text-[11px] text-fg-muted">
                    输出目录：{buildProgress.outputDir}
                  </span>
                </div>

                {buildProgress.detail && (
                  <div className="truncate font-mono text-[11.5px] text-fg-secondary">
                    {buildProgress.detail}
                  </div>
                )}

                {buildProgress.state === 'failed' && buildProgress.error && (
                  <AlertBanner tone="danger">{buildProgress.error}</AlertBanner>
                )}

                {buildProgress.state === 'completed' && buildProgress.outputs && buildProgress.outputs.length > 0 && (
                  <div className="divide-y divide-border rounded-[6px] border border-border bg-subtle/40 text-[11.5px]">
                    {buildProgress.outputs.map((out) => (
                      <div key={out.path} className="flex items-center justify-between gap-2 px-3 py-1.5 font-mono">
                        <span className="truncate text-fg">{out.path}</span>
                        <span className="shrink-0 text-fg-muted tabular-nums">{out.sizeGb.toFixed(2)} GB</span>
                      </div>
                    ))}
                  </div>
                )}
              </section>
            ) : s.uacHandoff ? (
              <AlertBanner
                tone="success"
                title="已在管理员窗口启动构建"
                action={
                  <Button size="sm" variant="secondary" onClick={openOutputDir}>
                    <FolderOpen className="h-3.5 w-3.5" />
                    打开输出目录
                  </Button>
                }
              >
                启动时间 {formatTime(s.uacHandoff.startedAt)} · 配置 <code>{s.uacHandoff.profileName}.yaml</code> ·
                输出目录 <code>{s.uacHandoff.outputDir}</code>
                {s.uacHandoff.expectedSidecar && ' · 将同步生成 .profile.yaml'}
                {s.uacHandoff.expectedEmbed && ' · 将封装镜像内配置快照'}。
              </AlertBanner>
            ) : null}
          </div>
        </div>

        {/* Right live summary / YAML / CLI inspector */}
        <InspectorPanel
          open={s.inspectorOpen}
          title="配置摘要与预览"
          wide
          onClose={() => s.setInspectorOpen(false)}
        >
          <Tabs value={rightTab} onValueChange={setRightTab} className="flex flex-col gap-3">
            <SegmentedTabsList className="w-full justify-start">
              <SegmentedTabsTrigger value="summary" className="flex-1">构建摘要</SegmentedTabsTrigger>
              <SegmentedTabsTrigger value="yaml" className="flex-1">YAML</SegmentedTabsTrigger>
              <SegmentedTabsTrigger value="cli" className="flex-1">CLI 命令</SegmentedTabsTrigger>
            </SegmentedTabsList>

            <TabsContent value="summary" className="flex flex-col gap-2.5 text-[12px] focus:outline-none">
              {[
                [
                  '当前方案',
                  `${s.profileName}.yaml ${
                    s.isBuiltinProfile
                      ? '(内置只读)'
                      : s.baseProfile
                      ? `(分支 · 基于 ${s.baseProfile})`
                      : '(分支)'
                  }`,
                ],
                ['输出格式', outs || '未启用'],
                ['输出预览', previewImageName || '—'],
                ['压缩等级', `${p.output.compress || 'max'} · 线程 ${p.output.threads ?? 'auto'}`],
                ['镜像卷数', `${p.volumes.length} 卷`],
                ['Recall 特性', isWin10 ? 'Win10 不适用（已跳过）' : p.features.removeRecall ? '离线禁用' : '保留'],
                ['原生 sudo', isWin10 ? 'Win10 不适用（已跳过）' : p.features.builtinSudoMode],
                [
                  '欧盟 / EEA 区域',
                  eeaMode === 'eea'
                    ? `${p.eeaRegion.country}（${p.eeaRegion.uninstallEdge ? '卸Edge' : '留Edge'}）`
                    : eeaMode === 'edge_only'
                    ? '仅卸 Edge'
                    : '关闭',
                ],
                ['类 LTSC 锁定', p.likeLtsc.pauseFeatureUpdates ? (ltscVerCheck.normalized ? `启用（${ltscVerCheck.normalized}）` : '启用（自动探测）') : '关闭'],
                ['启用软件包', `${totalEnabledPacks} 个（缺 ${missingPackLabels.length} 个）`],
                ['旁路快照', noSidecar ? '关闭' : '开启 (.profile.yaml)'],
                ['内嵌快照', noEmbed ? '关闭' : '开启 (Windsys_Profile.yaml)'],
              ].map(([k, v]) => (
                <div key={k} className="flex items-center justify-between gap-2 border-b border-border/60 pb-1.5">
                  <span className="shrink-0 text-fg-muted">{k}</span>
                  <span className="truncate font-medium text-fg tabular-nums" title={v}>{v}</span>
                </div>
              ))}
            </TabsContent>

            <TabsContent value="yaml" className="focus:outline-none">
              <CodeBlock
                code={
                  s.dirty || !s.profileYaml
                    ? serializeProfileYamlPreview(p, s.baseProfile)
                    : s.profileYaml
                }
                maxHeight="calc(100vh - 230px)"
                copyLabel="复制 YAML"
              />
            </TabsContent>

            <TabsContent value="cli" className="flex flex-col gap-3 focus:outline-none">
              <div>
                <div className="mb-1.5 text-[11.5px] font-semibold text-fg-secondary">CLI 构建命令</div>
                <CodeBlock code={buildCmd || '加载中…'} maxHeight="260px" />
              </div>
              <p className="text-[11.5px] text-fg-muted">
                核心引擎由 Rust (<code>windsys-core</code>) 原生驱动；<code>Build.ps1</code> 与 <code>Update-Packs.ps1</code> 仍作为薄封装入口兼容旧命令行。
              </p>
            </TabsContent>
          </Tabs>
        </InspectorPanel>
      </div>
    </div>
  );
}
