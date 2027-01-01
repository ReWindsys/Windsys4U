import * as React from 'react';
import { studioApi } from '../../../api/bridge';
import { useStudio } from '../../../store/studioStore';
import { cn, formatBytes, getPathLeaf } from '../../../lib/utils';
import type { PackRunTiming } from '../../../types';
import {
  AlertBanner,
  Button,
  Checkbox,
  Dialog,
  DialogBody,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  FormField,
  Input,
  RadioGroup,
  RadioGroupItem,
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '../../ui';

type ImportMode =
  | 'import_wtdr_pack'
  | 'silent_install'
  | 'replace_core_pack'
  | 'portable_toolbox'
  | 'manual_installer';

const SCRIPT_OR_APPX_KINDS = new Set(['script_cmd', 'script_ps1', 'reg_file', 'appx_package']);

function guessCorePackId(filePath: string): string | null {
  const leaf = getPathLeaf(filePath).toLowerCase();
  if (leaf.includes('chrome')) return 'chrome';
  if (leaf.includes('visualcppredist') || leaf.includes('vcredist')) return 'vcredist';
  if (/^7z\d*-x64\.exe$|^7zip/i.test(leaf)) return '7zip';
  if (leaf.includes('openhashtab')) return 'openhashtab';
  if (leaf.includes('imageglass')) return 'imageglass';
  if (leaf.includes('potplayer')) return 'potplayer';
  if (leaf.includes('directx')) return 'directx9';
  return null;
}

function formatInternalTiming(raw?: string): string {
  const val = (raw || '').trim();
  if (val === '1') return '仅系统部署期';
  if (val === '2') return '仅首次进入桌面';
  return '部署期与桌面期均可';
}

function getArgsPlaceholder(kind: string): string {
  if (kind === 'msi') return '/qn /norestart';
  if (kind === 'appx_package') return '-WSET_Provisioned';
  if (kind === 'script_cmd' || kind === 'script_ps1') return '留空表示无参数';
  return '留空表示无参数，例如 /S 或 /VERYSILENT';
}

export function ImportModal() {
  const s = useStudio();
  const info = s.importInspection;
  const intent = s.importIntent;
  const replaceablePacks = React.useMemo(
    () => (s.catalog?.packs.packs || []).filter((pk) => pk.id !== 'windsystool'),
    [s.catalog?.packs.packs]
  );

  const [mode, setMode] = React.useState<ImportMode>('portable_toolbox');
  const [targetPackId, setTargetPackId] = React.useState('chrome');
  const [name, setName] = React.useState('');
  const [id, setId] = React.useState('');
  const [category, setCategory] = React.useState('custom');
  const [targetExe, setTargetExe] = React.useState('');
  const [silentArgs, setSilentArgs] = React.useState('');
  const [runTiming, setRunTiming] = React.useState<PackRunTiming>('deploy');
  const [hideWindow, setHideWindow] = React.useState(true);
  const [noWait, setNoWait] = React.useState(false);
  const [osUpdate, setOsUpdate] = React.useState(false);
  const [desc, setDesc] = React.useState('');
  const [error, setError] = React.useState('');
  const [busy, setBusy] = React.useState(false);

  const applyPackSilentDefault = React.useCallback(
    (packId: string, filePath: string) => {
      const meta = replaceablePacks.find((x) => x.id === packId);
      if (!meta) return;
      const lower = filePath.toLowerCase();
      if (lower.endsWith('.msi')) {
        setSilentArgs(meta.msiArgs || '/qn /norestart');
      } else if (packId === 'vcredist') {
        setSilentArgs('/ai9 /gm2');
      } else if (meta.silentArgs || meta.exeFallbackArgs) {
        setSilentArgs(meta.silentArgs || meta.exeFallbackArgs || '');
      }
    },
    [replaceablePacks]
  );

  React.useEffect(() => {
    if (!info) return;
    const isScriptOrAppx = SCRIPT_OR_APPX_KINDS.has(info.Kind);
    const guessed = !info.IsDirectory && !isScriptOrAppx ? guessCorePackId(info.Path) : null;
    const onPacksTab = s.activeView === 'software' && s.softwareTab === 'packs';

    if (info.IsWtdrPack) {
      setMode('import_wtdr_pack');
      setSilentArgs('');
      setRunTiming('pack_default');
    } else if (intent === 'wtdr_pack') {
      setMode(info.SuggestedMode);
      setSilentArgs(info.SuggestedSilentArgs || '');
      setRunTiming(info.SuggestedRunTiming || 'deploy');
    } else if (isScriptOrAppx) {
      setMode('silent_install');
      setSilentArgs(info.SuggestedSilentArgs || '');
      setRunTiming(
        info.SuggestedRunTiming === 'desktop' ? 'desktop' : 'deploy'
      );
    } else if (guessed && replaceablePacks.some((pk) => pk.id === guessed)) {
      setMode('replace_core_pack');
      setTargetPackId(guessed);
      applyPackSilentDefault(guessed, info.Path);
      setRunTiming('deploy');
    } else if (!info.IsDirectory && onPacksTab && /\.(exe|msi)$/i.test(info.Path)) {
      setMode('silent_install');
      setSilentArgs(info.SuggestedSilentArgs || '');
      setRunTiming(
        info.SuggestedRunTiming === 'desktop' ? 'desktop' : 'deploy'
      );
    } else {
      setMode(info.SuggestedMode);
      setSilentArgs(info.SuggestedSilentArgs || '');
      setRunTiming(
        info.SuggestedRunTiming === 'desktop' || info.SuggestedRunTiming === 'pack_default'
          ? info.SuggestedRunTiming
          : 'deploy'
      );
    }

    setName(info.SuggestedName);
    setId(info.SuggestedId);
    setCategory('custom');
    setTargetExe(info.CandidateExes[0] || '');
    setHideWindow(info.SuggestedHideWindow ?? true);
    setNoWait(info.SuggestedNoWait ?? false);
    setOsUpdate(false);
    setDesc('');
    setError('');
  }, [applyPackSilentDefault, info, intent, replaceablePacks, s.activeView, s.softwareTab]);

  const handleModeChange = (next: ImportMode) => {
    setMode(next);
    if (next === 'import_wtdr_pack') {
      setRunTiming('pack_default');
    } else if (next === 'silent_install' && runTiming === 'pack_default') {
      setRunTiming(info?.SuggestedRunTiming === 'desktop' ? 'desktop' : 'deploy');
    }
  };

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!info) return;
    setBusy(true);
    setError('');
    try {
      if (mode === 'replace_core_pack') {
        const res = await studioApi.replaceCorePack({
          packId: targetPackId,
          sourcePath: info.Path,
          silentArgs: silentArgs.trim() || undefined,
        });
        s.markItemReplaced('pack', targetPackId, res.file);
        s.setImportInspection(null);
        await s.reloadCatalog();
        s.notify(`已封装并替换核心包：${res.file}`, 'success');
        return;
      }

      if (!name.trim()) {
        setError('请填写显示名称。');
        setBusy(false);
        return;
      }

      const isPackMode = mode === 'import_wtdr_pack' || mode === 'silent_install';
      const effectiveTiming: PackRunTiming =
        mode === 'import_wtdr_pack'
          ? runTiming
          : runTiming === 'desktop'
          ? 'desktop'
          : 'deploy';
      const effectiveFirstDesktop =
        effectiveTiming === 'desktop' ||
        (effectiveTiming === 'pack_default' && info.WtdrPackMeta?.runTiming?.trim() === '2');

      const impRes = await studioApi.importCustomSoftware({
        sourcePath: info.Path,
        mode,
        name: name.trim(),
        id: id.trim() || undefined,
        category: isPackMode ? undefined : category,
        targetExe: mode === 'import_wtdr_pack' ? undefined : targetExe.trim() || undefined,
        silentArgs: mode === 'silent_install' ? silentArgs.trim() : undefined,
        firstDesktop: isPackMode ? effectiveFirstDesktop : undefined,
        osUpdate: isPackMode ? osUpdate : undefined,
        runTiming: isPackMode ? effectiveTiming : undefined,
        hideWindow: mode === 'silent_install' ? hideWindow : undefined,
        noWait: mode === 'silent_install' ? noWait : undefined,
        profileName: undefined,
        description: desc.trim() || undefined,
      });
      s.setImportInspection(null);
      await s.reloadCatalog();
      if (isPackMode && impRes.File) {
        const savedTiming = impRes.RunTiming || effectiveTiming;
        const savedFirstDesktop = impRes.FirstDesktop ?? effectiveFirstDesktop;
        s.mutateProfile((d) => {
          const existing = (d.packs.customPacks || []).filter((entry) => {
            const f = typeof entry === 'string' ? entry : entry.file;
            const eid = typeof entry === 'string' ? '' : entry.id || '';
            return (
              f.toLowerCase() !== impRes.File!.toLowerCase() &&
              (!impRes.Id || eid.toLowerCase() !== impRes.Id.toLowerCase())
            );
          });
          existing.push({
            id: impRes.Id,
            file: impRes.File!,
            title: name.trim(),
            runTiming: savedTiming,
            firstDesktop: savedFirstDesktop,
            osUpdate,
          });
          d.packs.customPacks = existing;
        });
        const savedName = await s.saveProfile();
        if (!savedName) {
          s.notify('软件包已导入，但自动保存配置分支失败，请手动保存', 'warning');
        } else {
          s.notify(
            mode === 'import_wtdr_pack'
              ? `已导入自定义 WTDR.Pack：${impRes.File}`
              : `已封装并挂入自定义任务：${impRes.File}`,
            'success'
          );
        }
      } else {
        s.notify('本地软件已导入并同步目录', 'success');
      }
    } catch (err) {
      setError(`操作失败：${String(err)}`);
    } finally {
      setBusy(false);
    }
  };

  const isToolboxMode = mode === 'portable_toolbox' || mode === 'manual_installer';
  const isReplaceMode = mode === 'replace_core_pack';
  const isWtdrPackMode = mode === 'import_wtdr_pack';
  const isSilentTaskMode = mode === 'silent_install';
  const isScriptOrAppx = info ? SCRIPT_OR_APPX_KINDS.has(info.Kind) : false;
  const isRegFile = info?.Kind === 'reg_file';
  const invalidWtdrPick = Boolean(info && intent === 'wtdr_pack' && !info.IsWtdrPack);

  const modeOptions: Array<{ value: ImportMode; title: string; desc: string; disabled?: boolean }> =
    React.useMemo(() => {
      if (!info) return [];
      const list: Array<{ value: ImportMode; title: string; desc: string; disabled?: boolean }> = [];
      if (info.IsWtdrPack || intent === 'wtdr_pack') {
        list.push({
          value: 'import_wtdr_pack',
          title: '原样导入自定义 WTDR.Pack',
          desc: '直接保留原压缩包不重压缩，校验后缀并支持覆盖执行时机与升级重应用。',
          disabled: !info.IsWtdrPack,
        });
      }
      if (!info.IsDirectory && !isScriptOrAppx) {
        list.push({
          value: 'replace_core_pack',
          title: '替换现有核心软件或运行库组件',
          desc: '重封装为标准 WTDR.Pack 并覆盖目标组件，如 Chrome、VC++、7-Zip。',
        });
      }
      list.push({
        value: 'silent_install',
        title: '封装为 WTDR.Pack 自动执行任务',
        desc: `自动生成独立启动脚本并挂入 ${s.profileName}，支持 .exe、.msi、.cmd、.bat、.ps1、.reg 与 .msix。`,
      });
      if (!info.IsWtdrPack && !isScriptOrAppx) {
        list.push({
          value: 'portable_toolbox',
          title: '便携工具加入 WindsysTool 工具箱',
          desc: '解压或复制到 assets/toolbox-custom/ 并生成开始菜单快捷方式。',
        });
        list.push({
          value: 'manual_installer',
          title: '原样放入工具箱供手动安装',
          desc: '不执行静默安装，装机后通过快捷方式手动双击运行。',
        });
      }
      return list;
    }, [info, intent, isScriptOrAppx, s.profileName]);

  const packMeta = info?.WtdrPackMeta;

  return (
    <Dialog open={Boolean(info)} onOpenChange={(o) => !o && !busy && s.setImportInspection(null)}>
      <DialogContent
        className="w-[min(640px,94vw)]"
        onInteractOutside={(e) => busy && e.preventDefault()}
        onEscapeKeyDown={(e) => busy && e.preventDefault()}
      >
        <DialogHeader>
          <DialogTitle>
            {intent === 'wtdr_pack'
              ? '导入自定义 WTDR.Pack'
              : '导入可执行文件或替换组件'}
          </DialogTitle>
          <DialogDescription>
            {info ? `${info.SignatureNote} · ${formatBytes(info.SizeBytes)}` : ''}
          </DialogDescription>
        </DialogHeader>
        {info && (
          <form onSubmit={handleSubmit} className="flex min-h-0 flex-1 flex-col overflow-hidden">
            <DialogBody>
              <AlertBanner tone="info">
                路径：<code className="text-[11.5px] break-all">{info.Path}</code>
              </AlertBanner>

              {invalidWtdrPick && (
                <AlertBanner tone="warning" title="未检测到 WTDR.Pack 配置">
                  该文件不含 <code>@@Pack@@\Config.ini</code>，无法按 WTDR.Pack 原样导入；请切换为下方其他处理方式。
                </AlertBanner>
              )}

              {info.HasVbsWarning && (
                <AlertBanner tone="warning" title="检测到 .vbs 脚本文件">
                  Win11 24H2 起微软已弃用 VBScript，相关任务可能无法执行。确认来源可靠并接受兼容风险后再继续导入。
                </AlertBanner>
              )}

              <fieldset className="flex flex-col gap-1.5">
                <legend className="mb-1 text-[12px] font-semibold text-fg-secondary">
                  选择处理方式
                </legend>
                <RadioGroup
                  value={mode}
                  onValueChange={(v) => handleModeChange(v as ImportMode)}
                  className="gap-1.5"
                >
                  {modeOptions.map((opt) => (
                    <label
                      key={opt.value}
                      className={cn(
                        'flex items-start gap-2.5 rounded-[7px] border px-3 py-2 transition-colors',
                        opt.disabled
                          ? 'cursor-not-allowed border-border/60 bg-subtle/50 opacity-60'
                          : mode === opt.value
                          ? 'cursor-pointer border-primary/50 bg-primary-soft'
                          : 'cursor-pointer border-border bg-subtle hover:bg-hover'
                      )}
                    >
                      <RadioGroupItem value={opt.value} disabled={opt.disabled} className="mt-0.5" />
                      <div className="min-w-0">
                        <div className="text-[12.5px] font-semibold text-fg">{opt.title}</div>
                        <div className="text-[11.5px] text-fg-secondary">{opt.desc}</div>
                      </div>
                    </label>
                  ))}
                </RadioGroup>
              </fieldset>

              {isWtdrPackMode && packMeta && (
                <div className="flex flex-col gap-1.5 rounded-[8px] border border-border bg-subtle p-3 text-[11.5px]">
                  <div className="font-semibold text-fg">包内 Config.ini 预览</div>
                  <div className="grid grid-cols-1 gap-x-4 gap-y-1 sm:grid-cols-2 text-fg-secondary">
                    <div>
                      包标题：<span className="text-fg">{packMeta.title || '未填写'}</span>
                    </div>
                    <div>
                      包内时机：<span className="text-fg">{formatInternalTiming(packMeta.runTiming)}</span>
                    </div>
                    <div>
                      适用系统：<span className="text-fg">{packMeta.sys || '不限'}</span>
                    </div>
                    <div>
                      架构限制：<span className="text-fg">{packMeta.arch || '不限'}</span>
                    </div>
                    <div className="sm:col-span-2">
                      释放路径：<code className="text-fg">{packMeta.applyPath || '系统盘根目录'}</code>
                    </div>
                  </div>
                  {(packMeta.beforeTasks.length > 0 || packMeta.afterTasks.length > 0) && (
                    <div className="mt-1 flex flex-col gap-0.5 border-t border-border/70 pt-2 font-mono text-[11px] text-fg-muted">
                      {packMeta.beforeTasks.slice(0, 3).map((t, idx) => (
                        <div key={`b-${idx}`} className="truncate">
                          应用前 {idx + 1}: {t}
                        </div>
                      ))}
                      {packMeta.afterTasks.slice(0, 3).map((t, idx) => (
                        <div key={`a-${idx}`} className="truncate">
                          应用后 {idx + 1}: {t}
                        </div>
                      ))}
                    </div>
                  )}
                </div>
              )}

              {isReplaceMode ? (
                <div className="flex flex-col gap-3 rounded-[8px] border border-border bg-subtle p-3">
                  <FormField label="要替换的目标核心组件">
                    <Select
                      value={targetPackId}
                      onValueChange={(val) => {
                        setTargetPackId(val);
                        applyPackSilentDefault(val, info.Path);
                      }}
                    >
                      <SelectTrigger className="bg-surface">
                        <SelectValue />
                      </SelectTrigger>
                      <SelectContent>
                        {replaceablePacks.map((pk) => (
                          <SelectItem key={pk.id} value={pk.id}>
                            {pk.name}
                          </SelectItem>
                        ))}
                      </SelectContent>
                    </Select>
                  </FormField>

                  {targetPackId !== 'vcredist' && !info.Path.toLowerCase().endsWith('.7z') && (
                    <FormField
                      label="静默安装参数"
                      htmlFor="impReplaceArgs"
                      description={
                        targetPackId === 'chrome'
                          ? 'Standalone 安装包默认 /silent /install；企业版 MSI 默认 /qn /norestart'
                          : '留空将按目录规则填充'
                      }
                    >
                      <Input
                        id="impReplaceArgs"
                        value={silentArgs}
                        onChange={(e) => setSilentArgs(e.target.value)}
                        placeholder="/silent /install 或 /qn /norestart"
                        className="bg-surface font-mono text-[12px]"
                      />
                    </FormField>
                  )}
                </div>
              ) : (
                <>
                  <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                    <FormField label="显示名称 *" htmlFor="impName">
                      <Input id="impName" value={name} onChange={(e) => setName(e.target.value)} required />
                    </FormField>
                    <FormField label="唯一 ID" htmlFor="impId">
                      <Input
                        id="impId"
                        value={id}
                        onChange={(e) => setId(e.target.value)}
                        pattern="[a-zA-Z0-9_-]+"
                        className="font-mono text-[12px]"
                      />
                    </FormField>
                    {isToolboxMode && (
                      <FormField label="工具箱分类">
                        <Select value={category} onValueChange={setCategory}>
                          <SelectTrigger><SelectValue /></SelectTrigger>
                          <SelectContent>
                            <SelectItem value="custom">自定义工具</SelectItem>
                            <SelectItem value="system">系统维护</SelectItem>
                            <SelectItem value="file">文件工具</SelectItem>
                            <SelectItem value="network">网络工具</SelectItem>
                            <SelectItem value="disk">磁盘与启动盘</SelectItem>
                            <SelectItem value="hardware">硬件检测</SelectItem>
                            <SelectItem value="driver">驱动管理</SelectItem>
                          </SelectContent>
                        </Select>
                      </FormField>
                    )}
                    {!isWtdrPackMode && (
                      <FormField
                        label="主程序或脚本文件"
                        htmlFor="impTargetFile"
                        className={cn(!isToolboxMode && 'sm:col-span-2')}
                      >
                        {info.CandidateExes.length > 0 ? (
                          <Select value={targetExe} onValueChange={setTargetExe}>
                            <SelectTrigger id="impTargetFile"><SelectValue placeholder="选择主文件" /></SelectTrigger>
                            <SelectContent>
                              {info.CandidateExes.map((exe) => (
                                <SelectItem key={exe} value={exe}>
                                  {exe}
                                </SelectItem>
                              ))}
                            </SelectContent>
                          </Select>
                        ) : (
                          <Input
                            id="impTargetFile"
                            value={targetExe}
                            onChange={(e) => setTargetExe(e.target.value)}
                            placeholder="如 tool.exe 或 run.cmd"
                          />
                        )}
                      </FormField>
                    )}
                  </div>

                  {(isWtdrPackMode || isSilentTaskMode) && (
                    <div className="flex flex-col gap-3 rounded-[8px] border border-border bg-subtle p-3">
                      <FormField
                        label="执行时机"
                        htmlFor="impRunTiming"
                        description={
                          isWtdrPackMode
                            ? '可遵循包内 RunTiming，也可强制覆盖到部署期或桌面期'
                            : '修改 Defender 或受保护系统组件建议选部署期；大型 MSI 建议选桌面期'
                        }
                      >
                        <Select
                          value={runTiming}
                          onValueChange={(v) => setRunTiming(v as PackRunTiming)}
                        >
                          <SelectTrigger id="impRunTiming" className="bg-surface">
                            <SelectValue />
                          </SelectTrigger>
                          <SelectContent>
                            {isWtdrPackMode && (
                              <SelectItem value="pack_default">
                                遵循包内配置 — {formatInternalTiming(packMeta?.runTiming)}
                              </SelectItem>
                            )}
                            <SelectItem value="deploy">系统部署期 — OOBE 前 SYSTEM 权限</SelectItem>
                            <SelectItem value="desktop">首次进入桌面期 — OOBE 后当前用户</SelectItem>
                          </SelectContent>
                        </Select>
                      </FormField>

                      {isSilentTaskMode && !isRegFile && (
                        <FormField
                          label="运行参数"
                          htmlFor="impSilentArgs"
                          description={
                            info.Kind === 'script_ps1'
                              ? '将自动通过完整路径 powershell.exe -NoProfile -ExecutionPolicy Bypass 调用'
                              : info.Kind === 'appx_package'
                              ? '默认 -WSET_Provisioned 执行全局预置安装'
                              : '无参数程序请保持留空'
                          }
                        >
                          <Input
                            id="impSilentArgs"
                            value={silentArgs}
                            onChange={(e) => setSilentArgs(e.target.value)}
                            placeholder={getArgsPlaceholder(info.Kind)}
                            className="bg-surface font-mono text-[12px]"
                          />
                        </FormField>
                      )}

                      {isSilentTaskMode && isRegFile && (
                        <div className="text-[11.5px] text-fg-secondary">
                          自动通过 <code>reg.exe import</code> 导入当前注册表文件，无需额外参数。
                        </div>
                      )}

                      <div className="flex flex-wrap gap-x-5 gap-y-2">
                        {isSilentTaskMode && (
                          <>
                            <label className="flex min-h-6 cursor-pointer items-center gap-2 text-[12px] text-fg-secondary">
                              <Checkbox
                                checked={hideWindow}
                                onCheckedChange={(c) => setHideWindow(c === true)}
                              />
                              隐藏运行窗口
                            </label>
                            <label className="flex min-h-6 cursor-pointer items-center gap-2 text-[12px] text-fg-secondary">
                              <Checkbox
                                checked={noWait}
                                onCheckedChange={(c) => setNoWait(c === true)}
                              />
                              不等待执行完成
                            </label>
                          </>
                        )}
                        <label className="flex min-h-6 cursor-pointer items-center gap-2 text-[12px] text-fg-secondary">
                          <Checkbox
                            checked={osUpdate}
                            onCheckedChange={(c) => setOsUpdate(c === true)}
                          />
                          大版本覆盖升级时重新应用
                        </label>
                      </div>
                    </div>
                  )}

                  <FormField label="简短描述" htmlFor="impDesc">
                    <Input
                      id="impDesc"
                      value={desc}
                      onChange={(e) => setDesc(e.target.value)}
                      placeholder="可选，方便日后识别"
                    />
                  </FormField>
                </>
              )}

              {error && (
                <div role="alert" aria-live="polite">
                  <AlertBanner tone="danger">{error}</AlertBanner>
                </div>
              )}
            </DialogBody>
            <DialogFooter>
              <Button
                type="button"
                variant="secondary"
                disabled={busy}
                onClick={() => s.setImportInspection(null)}
              >
                取消
              </Button>
              <Button type="submit" variant="primary" loading={busy}>
                {isReplaceMode
                  ? '封装并替换'
                  : isWtdrPackMode
                  ? '导入软件包'
                  : '确认导入'}
              </Button>
            </DialogFooter>
          </form>
        )}
      </DialogContent>
    </Dialog>
  );
}
