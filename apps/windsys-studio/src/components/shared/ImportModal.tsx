import * as React from 'react';
import { studioApi } from '../../api/bridge';
import { useStudio } from '../../store/studioStore';
import { cn, formatBytes, getPathLeaf } from '../../lib/utils';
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
} from '../ui';

type ImportMode =
  | 'portable_toolbox'
  | 'silent_install'
  | 'manual_installer'
  | 'replace_core_pack';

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

export function ImportModal() {
  const s = useStudio();
  const info = s.importInspection;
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
  const [silentArgs, setSilentArgs] = React.useState('/S');
  const [firstDesktop, setFirstDesktop] = React.useState(false);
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
    const guessed = !info.IsDirectory ? guessCorePackId(info.Path) : null;
    const onPacksTab = s.activeView === 'software' && s.softwareTab === 'packs';
    if (guessed && replaceablePacks.some((pk) => pk.id === guessed)) {
      setMode('replace_core_pack');
      setTargetPackId(guessed);
      applyPackSilentDefault(guessed, info.Path);
    } else if (!info.IsDirectory && onPacksTab && /\.(exe|msi|7z)$/i.test(info.Path)) {
      setMode('replace_core_pack');
      const fallbackId = replaceablePacks[0]?.id || 'chrome';
      setTargetPackId(fallbackId);
      applyPackSilentDefault(fallbackId, info.Path);
    } else {
      setMode(info.SuggestedMode);
      setSilentArgs(info.SuggestedSilentArgs || '/S');
    }
    setName(info.SuggestedName);
    setId(info.SuggestedId);
    setCategory('custom');
    setTargetExe(info.CandidateExes[0] || '');
    setFirstDesktop(false);
    setOsUpdate(false);
    setDesc('');
    setError('');
  }, [applyPackSilentDefault, info, replaceablePacks, s.activeView, s.softwareTab]);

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
      const impRes = await studioApi.importCustomSoftware({
        sourcePath: info.Path,
        mode,
        name: name.trim(),
        id: id.trim() || undefined,
        category: mode === 'silent_install' ? undefined : category,
        targetExe: targetExe.trim() || undefined,
        silentArgs: silentArgs.trim() || undefined,
        firstDesktop,
        osUpdate,
        profileName: undefined,
        description: desc.trim() || undefined,
      });
      s.setImportInspection(null);
      await s.reloadCatalog();
      if (mode === 'silent_install' && impRes.File) {
        s.mutateProfile((d) => {
          const existing = (d.packs.customPacks || []).filter((e) => {
            const f = typeof e === 'string' ? e : e.file;
            return f.toLowerCase() !== impRes.File!.toLowerCase();
          });
          existing.push({
            id: impRes.Id,
            file: impRes.File!,
            title: name.trim(),
            firstDesktop,
            osUpdate,
          });
          d.packs.customPacks = existing;
        });
        const savedName = await s.saveProfile();
        if (!savedName) {
          s.notify('静默安装包已导入，但自动保存分支失败，请手动保存', 'warning');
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

  return (
    <Dialog open={Boolean(info)} onOpenChange={(o) => !o && !busy && s.setImportInspection(null)}>
      <DialogContent
        className="w-[min(600px,92vw)]"
        onInteractOutside={(e) => busy && e.preventDefault()}
        onEscapeKeyDown={(e) => busy && e.preventDefault()}
      >
        <DialogHeader>
          <DialogTitle>导入或替换本地软件 / 安装包</DialogTitle>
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

              <div className="flex flex-col gap-1.5">
                <span className="text-[12px] font-semibold text-fg-secondary">选择处理方式</span>
                <RadioGroup
                  value={mode}
                  onValueChange={(v) => setMode(v as ImportMode)}
                  className="gap-1.5"
                >
                  {[
                    ...(info.IsDirectory
                      ? []
                      : [
                          {
                            value: 'replace_core_pack' as ImportMode,
                            title: '替换现有核心软件 / 运行库组件 (WTDR.Pack)',
                            desc: '自动重封装为 GBK 标准包并覆盖目标组件（如 Chrome Standalone / 企业版 MSI、VC++、7-Zip）。',
                          },
                        ]),
                    {
                      value: 'portable_toolbox' as ImportMode,
                      title: '便携工具 → 加入 WindsysTool 工具箱',
                      desc: '解压/复制到 assets/toolbox-custom/ 并生成开始菜单快捷方式。',
                    },
                    {
                      value: 'silent_install' as ImportMode,
                      title: '自动静默安装包 → 封装为新增 WTDR.Pack',
                      desc: `生成带 %~dp0 install.cmd 的标准 *_Pack.7z 并挂入 ${s.profileName}。`,
                    },
                    {
                      value: 'manual_installer' as ImportMode,
                      title: '原样放入工具箱（装机后手动安装）',
                      desc: '不执行静默安装，原样打包并生成快捷方式，适合参数复杂的安装器。',
                    },
                  ].map((opt) => (
                    <label
                      key={opt.value}
                      className={cn(
                        'flex cursor-pointer items-start gap-2.5 rounded-[7px] border px-3 py-2 transition-colors',
                        mode === opt.value
                          ? 'border-primary/50 bg-primary-soft'
                          : 'border-border bg-subtle hover:bg-hover'
                      )}
                    >
                      <RadioGroupItem value={opt.value} className="mt-0.5" />
                      <div className="min-w-0">
                        <div className="text-[12.5px] font-semibold text-fg">{opt.title}</div>
                        <div className="text-[11.5px] text-fg-secondary">{opt.desc}</div>
                      </div>
                    </label>
                  ))}
                </RadioGroup>
              </div>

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
                          ? 'Standalone .exe 默认 /silent /install；企业版 .msi 默认 /qn /norestart'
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
                    <FormField label="唯一 ID（英文/数字/连字符）" htmlFor="impId">
                      <Input
                        id="impId"
                        value={id}
                        onChange={(e) => setId(e.target.value)}
                        pattern="[a-zA-Z0-9_-]+"
                        className="font-mono text-[12px]"
                      />
                    </FormField>
                    {/* Only show toolbox category when adding to WindsysTool; meaningless for WTDR.Pack */}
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
                    <FormField
                      label="主程序 / 安装包文件"
                      className={cn(!isToolboxMode && 'sm:col-span-2')}
                    >
                      {info.CandidateExes.length > 0 ? (
                        <Select value={targetExe} onValueChange={setTargetExe}>
                          <SelectTrigger><SelectValue placeholder="选择主程序" /></SelectTrigger>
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
                          value={targetExe}
                          onChange={(e) => setTargetExe(e.target.value)}
                          placeholder="如 app.exe"
                        />
                      )}
                    </FormField>
                  </div>

                  {mode === 'silent_install' && (
                    <div className="flex flex-col gap-2.5 rounded-[8px] border border-border bg-subtle p-3">
                      <FormField label="静默安装参数" htmlFor="impSilentArgs">
                        <Input
                          id="impSilentArgs"
                          value={silentArgs}
                          onChange={(e) => setSilentArgs(e.target.value)}
                          placeholder="/qn /norestart 或 /S"
                          className="font-mono text-[12px]"
                        />
                      </FormField>
                      <div className="flex flex-wrap gap-4">
                        <label className="flex items-center gap-2 text-[12px] text-fg-secondary cursor-pointer">
                          <Checkbox checked={firstDesktop} onCheckedChange={(c) => setFirstDesktop(c === true)} />
                          首次进入桌面后安装（推荐大型 MSI）
                        </label>
                        <label className="flex items-center gap-2 text-[12px] text-fg-secondary cursor-pointer">
                          <Checkbox checked={osUpdate} onCheckedChange={(c) => setOsUpdate(c === true)} />
                          大版本覆盖升级时重新应用
                        </label>
                      </div>
                    </div>
                  )}

                  <FormField label="简短描述（可选）" htmlFor="impDesc">
                    <Input
                      id="impDesc"
                      value={desc}
                      onChange={(e) => setDesc(e.target.value)}
                      placeholder="方便日后识别"
                    />
                  </FormField>
                </>
              )}

              {error && <AlertBanner tone="danger">{error}</AlertBanner>}
            </DialogBody>
            <DialogFooter>
              <Button variant="secondary" disabled={busy} onClick={() => s.setImportInspection(null)}>
                取消
              </Button>
              <Button type="submit" variant="primary" loading={busy}>
                {isReplaceMode ? '封装并替换' : '确认导入'}
              </Button>
            </DialogFooter>
          </form>
        )}
      </DialogContent>
    </Dialog>
  );
}
