import * as React from 'react';
import { GitBranch, Trash2 } from 'lucide-react';
import { isBuiltinProfileName, useStudio } from '../../../store/studioStore';
import { isSafeProfileName } from '../../../lib/validation';
import {
  AlertBanner,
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
} from '../../ui';

export function RenameBranchDialog() {
  const s = useStudio();
  const [name, setName] = React.useState('');
  const [err, setErr] = React.useState('');
  const [busy, setBusy] = React.useState(false);

  React.useEffect(() => {
    if (s.renameProfileOpen) {
      setName(s.profileName);
      setErr('');
    }
  }, [s.profileName, s.renameProfileOpen]);

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    const clean = name.trim().replace(/\.yaml$/i, '');
    if (!isSafeProfileName(clean)) {
      setErr('无效的分支名称（仅允许字母、数字、点、下划线和连字符，不能以点开头/结尾或使用 CON/NUL 等系统保留名）。');
      return;
    }
    if (isBuiltinProfileName(clean)) {
      setErr('不能使用内置只读预设名称（pro-standard / pro-ltsc-like）。');
      return;
    }
    if (clean === s.profileName) {
      s.setRenameProfileOpen(false);
      return;
    }
    setBusy(true);
    setErr('');
    const ok = await s.renameCurrentProfile(clean);
    setBusy(false);
    if (ok) s.setRenameProfileOpen(false);
  };

  return (
    <Dialog open={s.renameProfileOpen} onOpenChange={(o) => !busy && s.setRenameProfileOpen(o)}>
      <DialogContent className="w-[min(440px,92vw)]">
        <DialogHeader>
          <DialogTitle className="flex items-center gap-2">
            <GitBranch className="h-4 w-4 text-primary" />
            <span>重命名自定义分支</span>
          </DialogTitle>
          <DialogDescription>
            将 <code>profiles/{s.profileName}.yaml</code> 重命名，来源血缘注释会完整保留。
          </DialogDescription>
        </DialogHeader>
        <form onSubmit={handleSubmit} className="flex min-h-0 flex-1 flex-col overflow-hidden">
          <DialogBody>
            <FormField label="新分支名称（无需填写 .yaml 后缀）" htmlFor="renameBranchInput">
              <Input
                id="renameBranchInput"
                value={name}
                onChange={(e) => setName(e.target.value)}
                autoFocus
                placeholder="如 pro-standard-workstation"
                className="font-mono text-[12.5px]"
              />
            </FormField>
            {err && <AlertBanner tone="danger">{err}</AlertBanner>}
          </DialogBody>
          <DialogFooter>
            <Button variant="secondary" disabled={busy} onClick={() => s.setRenameProfileOpen(false)}>
              取消
            </Button>
            <Button type="submit" variant="primary" loading={busy}>
              确认重命名
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}

export function DeleteBranchDialog() {
  const s = useStudio();
  const [busy, setBusy] = React.useState(false);

  const handleConfirm = async () => {
    setBusy(true);
    const ok = await s.deleteCurrentProfile();
    setBusy(false);
    if (ok) s.setDeleteProfileOpen(false);
  };

  return (
    <Dialog open={s.deleteProfileOpen} onOpenChange={(o) => !busy && s.setDeleteProfileOpen(o)}>
      <DialogContent className="w-[min(440px,92vw)]">
        <DialogHeader>
          <DialogTitle className="flex items-center gap-2">
            <Trash2 className="h-4 w-4 text-danger" />
            <span>删除自定义分支？</span>
          </DialogTitle>
          <DialogDescription>
            此操作将永久删除本地文件 <code>profiles/{s.profileName}.yaml</code>。
          </DialogDescription>
        </DialogHeader>
        <DialogBody>
          <AlertBanner tone="warning">
            删除后不可撤销；内置只读预设（<code>pro-standard.yaml</code>、<code>pro-ltsc-like.yaml</code>）不受任何影响，删除后将自动切回
            {s.baseProfile ? `来源模板 ${s.baseProfile}.yaml` : '默认模板 pro-standard.yaml'}。
          </AlertBanner>
        </DialogBody>
        <DialogFooter>
          <Button variant="secondary" autoFocus disabled={busy} onClick={() => s.setDeleteProfileOpen(false)}>
            取消
          </Button>
          <Button variant="danger" loading={busy} onClick={handleConfirm}>
            确认删除分支
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
