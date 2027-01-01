import * as React from 'react';
import { Copy, ExternalLink, FolderOpen, UploadCloud } from 'lucide-react';
import { studioApi } from '../../../api/bridge';
import { useStudio } from '../../../store/studioStore';
import { copyToClipboard } from '../../../lib/utils';
import {
  AlertBanner,
  Badge,
  Button,
  Dialog,
  DialogBody,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  FormField,
  Input,
  PathInput,
} from '../../ui';

export function ReplaceSoftwareDialog() {
  const s = useStudio();
  const target = s.replaceTarget;

  const packMeta =
    target?.kind === 'pack'
      ? s.catalog?.packs.packs.find((p) => p.id === target.id) || null
      : null;
  const toolMeta =
    target?.kind === 'toolbox'
      ? s.catalog?.toolbox.tools.find((t) => t.id === target.id) || null
      : null;

  const updateKey = target ? `${target.kind}:${target.id}` : '';
  const updateState = updateKey ? s.updateStatusMap[updateKey] : undefined;

  const [sourcePath, setSourcePath] = React.useState('');
  const [silentArgs, setSilentArgs] = React.useState('');
  const [note, setNote] = React.useState('');
  const [error, setError] = React.useState('');
  const [busy, setBusy] = React.useState(false);

  const manualUrl =
    packMeta?.manualDownloadUrl ||
    toolMeta?.manualDownloadUrl ||
    updateState?.manualDownloadUrl ||
    toolMeta?.pageUrl ||
    toolMeta?.downloadUrl ||
    '';

  const detectFileDefaults = React.useCallback(
    async (filePath: string) => {
      setSourcePath(filePath);
      setError('');
      setNote('');
      if (!target) return;

      const lower = filePath.toLowerCase();
      if (target.kind === 'toolbox') {
        try {
          const info = await studioApi.inspectImportFile(filePath);
          if (info.IsDirectory) {
            setNote('已选择便携目录：替换后请点击工具箱顶栏「本地重打包」生成新工具箱包。');
          } else if (lower.endsWith('.zip') || lower.endsWith('.7z')) {
            setNote('检测到压缩归档：将自动解压至本地工具缓存，替换后请点击「本地重打包」。');
          } else {
            setNote(info.SignatureNote || '已选择工具文件：替换后请点击工具箱顶栏「本地重打包」。');
          }
        } catch {
          setNote('已选择本地路径：替换后请点击工具箱顶栏「本地重打包」。');
        }
        return;
      }

      if (!packMeta) return;
      if (lower.endsWith('.7z') || lower.endsWith('.pack')) {
        setNote('检测到 .7z / .pack 归档：将验证是否包含 @@Pack@@\\Config.ini 并直接替换。');
        setSilentArgs('');
        return;
      }
      if (lower.endsWith('.msi')) {
        const defMsi = packMeta.msiArgs || '/qn /norestart';
        setSilentArgs(defMsi);
        setNote('Windows Installer (.msi)：将自动生成 GBK install_msi.cmd 静默封装。');
        return;
      }
      if (packMeta.id === 'chrome' && lower.endsWith('.exe')) {
        setSilentArgs(packMeta.silentArgs || '/silent /install');
        setNote('Google Chrome Standalone 离线安装包：已预填官方静默参数。');
        return;
      }
      if (packMeta.id === 'vcredist') {
        setSilentArgs('/ai9 /gm2');
        setNote('Visual C++ AIO 运行库：将保持默认 /ai9 /gm2 安装模式（可在详情中切换完整全家桶）。');
        return;
      }
      if (packMeta.silentArgs || packMeta.exeFallbackArgs) {
        setSilentArgs(packMeta.silentArgs || packMeta.exeFallbackArgs || '');
      }
      try {
        const info = await studioApi.inspectImportFile(filePath);
        setNote(info.SignatureNote);
        if (!packMeta.silentArgs && !packMeta.exeFallbackArgs && info.SuggestedSilentArgs) {
          setSilentArgs(info.SuggestedSilentArgs);
        }
      } catch {
        // Keep manual entry
      }
    },
    [packMeta, target]
  );

  React.useEffect(() => {
    if (!target) {
      setSourcePath('');
      setSilentArgs('');
      setNote('');
      setError('');
      return;
    }
    if (target.initialPath) {
      detectFileDefaults(target.initialPath);
    } else {
      setSourcePath('');
      setNote('');
      setError('');
      if (packMeta) {
        setSilentArgs(packMeta.silentArgs || packMeta.msiArgs || packMeta.exeFallbackArgs || '');
      } else {
        setSilentArgs('');
      }
    }
  }, [detectFileDefaults, packMeta, target]);

  const title = packMeta?.name || toolMeta?.name || target?.id || '';
  const isPack = target?.kind === 'pack';

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!target) return;
    if (!sourcePath.trim()) {
      setError('请先选择本地安装包或文件夹。');
      return;
    }
    setBusy(true);
    setError('');
    try {
      if (target.kind === 'pack') {
        const res = await studioApi.replaceCorePack({
          packId: target.id,
          sourcePath: sourcePath.trim(),
          silentArgs: silentArgs.trim() || undefined,
        });
        s.markItemReplaced('pack', target.id, res.file);
        await s.reloadCatalog();
        s.setReplaceTarget(null);
        s.notify(`已封装并替换：${res.file}`, 'success');
      } else {
        const res = await studioApi.replaceToolboxTool({
          toolId: target.id,
          sourcePath: sourcePath.trim(),
        });
        s.markItemReplaced('toolbox', target.id, res.file);
        await s.reloadCatalog();
        s.setReplaceTarget(null);
        s.notify(`已更新本地工具缓存：${title}（请点击「本地重打包」生成新工具箱包）`, 'success');
      }
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(false);
    }
  };

  return (
    <Dialog open={Boolean(target)} onOpenChange={(o) => !o && !busy && s.setReplaceTarget(null)}>
      <DialogContent
        className="w-[min(560px,92vw)]"
        onInteractOutside={(e) => busy && e.preventDefault()}
        onEscapeKeyDown={(e) => busy && e.preventDefault()}
      >
        <DialogHeader>
          <DialogTitle className="flex items-center gap-2">
            <span>{isPack ? '替换核心软件 / 运行库文件' : '手动替换工具箱文件'}</span>
            <Badge variant={isPack ? 'primary' : 'info'}>
              {isPack ? 'WTDR.Pack' : '工具箱缓存'}
            </Badge>
          </DialogTitle>
          <DialogDescription>
            目标组件：{title}（<code className="text-[11px]">{target?.id}</code>）
          </DialogDescription>
        </DialogHeader>

        {target && (
          <form onSubmit={handleSubmit} className="flex min-h-0 flex-1 flex-col overflow-hidden">
            <DialogBody>
              {(target.errorHint || updateState?.error) && (
                <AlertBanner tone="danger" title="自动更新未能完成：">
                  <div className="break-words">{target.errorHint || updateState?.error}</div>
                  <div className="mt-1 text-[11.5px]">
                    请从官方页面手动下载安装包后在此处选择，工作流会自动完成重新封装。
                  </div>
                </AlertBanner>
              )}

              {manualUrl && manualUrl.startsWith('https://') && (
                <div className="flex flex-wrap items-center justify-between gap-2 rounded-[7px] border border-border bg-subtle px-3 py-2">
                  <div className="min-w-0 flex-1">
                    <div className="text-[11.5px] font-medium text-fg">官方手动下载链接</div>
                    <div className="truncate font-mono text-[11px] text-fg-muted">{manualUrl}</div>
                  </div>
                  <div className="flex shrink-0 items-center gap-1.5">
                    <Button
                      size="sm"
                      variant="ghost"
                      onClick={async () => {
                        const ok = await copyToClipboard(manualUrl);
                        s.notify(ok ? '已复制下载链接' : '复制失败', ok ? 'success' : 'danger');
                      }}
                    >
                      <Copy className="h-3.5 w-3.5" />
                      复制
                    </Button>
                    <Button
                      size="sm"
                      variant="secondary"
                      onClick={async () => {
                        try {
                          await studioApi.openExternalUrl(manualUrl);
                        } catch (err) {
                          s.notify(String(err), 'danger');
                        }
                      }}
                    >
                      <ExternalLink className="h-3.5 w-3.5" />
                      打开下载页
                    </Button>
                  </div>
                </div>
              )}

              <FormField
                label={
                  isPack
                    ? '选择新的安装文件（支持 .exe / .msi / .zip / 已封装 WTDR .7z）'
                    : '选择新的工具文件或文件夹（支持 .exe / .msi / .bat / .cmd / .zip / .7z / 文件夹）'
                }
                description={
                  isPack
                    ? '提示：也可直接从资源管理器拖入安装包到此窗口，不会跳转至导入向导。'
                    : '提示：也可直接从资源管理器拖入工具文件或便携目录到此窗口，不会跳转至导入向导。'
                }
              >
                <PathInput
                  value={sourcePath}
                  onChange={setSourcePath}
                  placeholder={
                    isPack
                      ? packMeta?.id === 'chrome'
                        ? '例如 ChromeStandaloneSetup64.exe 或企业版 .msi'
                        : '选择 .exe / .msi / .zip 或 WTDR .7z 文件'
                      : '选择更新后的便携目录、压缩包、脚本或 .exe / .msi'
                  }
                  extra={
                    <div className="flex shrink-0 items-center gap-1.5">
                      <Button
                        size="md"
                        variant="secondary"
                        onClick={async () => {
                          const exts = isPack
                            ? ['exe', 'msi', 'zip', '7z']
                            : ['exe', 'msi', 'bat', 'cmd', 'zip', '7z'];
                          const f = await studioApi.pickFile('选择本地更新包', exts);
                          if (f) await detectFileDefaults(f);
                        }}
                      >
                        <UploadCloud className="h-3.5 w-3.5" />
                        选文件…
                      </Button>
                      {!isPack && (
                        <Button
                          size="md"
                          variant="secondary"
                          onClick={async () => {
                            const d = await studioApi.pickDirectory('选择便携工具目录');
                            if (d) {
                              setSourcePath(d);
                              setNote('已选择便携目录：替换后请点击工具箱顶栏「本地重打包」。');
                            }
                          }}
                        >
                          <FolderOpen className="h-3.5 w-3.5" />
                          选目录…
                        </Button>
                      )}
                    </div>
                  }
                />
              </FormField>

              {isPack && packMeta && packMeta.id !== 'vcredist' && !sourcePath.toLowerCase().endsWith('.7z') && (
                <FormField
                  label="静默安装参数"
                  htmlFor="replaceSilentArgs"
                  description={
                    packMeta.id === 'chrome'
                      ? 'Standalone .exe 默认 /silent /install；企业版 .msi 默认 /qn /norestart'
                      : '留空将按目录规则或自动探测的安装器类型填充'
                  }
                >
                  <Input
                    id="replaceSilentArgs"
                    value={silentArgs}
                    onChange={(e) => setSilentArgs(e.target.value)}
                    placeholder="/silent /install 或 /qn /norestart"
                    className="font-mono text-[12px]"
                  />
                </FormField>
              )}

              {note && <AlertBanner tone="info">{note}</AlertBanner>}
              {error && <AlertBanner tone="danger">{error}</AlertBanner>}
            </DialogBody>

            <DialogFooter>
              <Button variant="secondary" disabled={busy} onClick={() => s.setReplaceTarget(null)}>
                取消
              </Button>
              <Button type="submit" variant="primary" loading={busy}>
                {isPack ? '封装并替换' : '更新本地缓存'}
              </Button>
            </DialogFooter>
          </form>
        )}
      </DialogContent>
    </Dialog>
  );
}
