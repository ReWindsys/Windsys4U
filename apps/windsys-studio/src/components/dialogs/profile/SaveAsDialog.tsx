import * as React from 'react';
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

export function SaveAsDialog() {
  const s = useStudio();
  const [name, setName] = React.useState('');
  const [err, setErr] = React.useState('');
  const [busy, setBusy] = React.useState(false);

  React.useEffect(() => {
    if (s.saveAsOpen) {
      const origin = s.baseProfile || s.profileName;
      setName(`${origin}-custom`);
      setErr('');
    }
  }, [s.baseProfile, s.saveAsOpen, s.profileName]);

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    const clean = name.trim().replace(/\.yaml$/i, '');
    if (!isSafeProfileName(clean)) {
      setErr('无效的配置名称（仅允许字母、数字、点、下划线和连字符，不能以点开头/结尾或使用 CON/NUL 等系统保留名）。');
      return;
    }
    if (isBuiltinProfileName(clean)) {
      setErr('不能覆盖内置只读预设（pro-standard / pro-ltsc-like），请换一个分支名称。');
      return;
    }
    setBusy(true);
    setErr('');
    const saved = await s.saveProfile(clean);
    setBusy(false);
    if (saved) s.setSaveAsOpen(false);
  };

  return (
    <Dialog open={s.saveAsOpen} onOpenChange={s.setSaveAsOpen}>
      <DialogContent className="w-[min(440px,92vw)]">
        <DialogHeader>
          <DialogTitle>另存为新分支</DialogTitle>
          <DialogDescription>
            将当前配置写入自定义分支 <code>profiles/&lt;名称&gt;.yaml</code>（内置模板永久保持不变）。
          </DialogDescription>
        </DialogHeader>
        <form onSubmit={handleSubmit} className="flex min-h-0 flex-1 flex-col overflow-hidden">
          <DialogBody>
            <FormField label="分支名称（无需填写 .yaml 后缀）" htmlFor="saveAsName">
              <Input
                id="saveAsName"
                value={name}
                onChange={(e) => setName(e.target.value)}
                autoFocus
                placeholder="如 win11-26h2-workstation"
                className="font-mono text-[12.5px]"
              />
            </FormField>
            {err && <AlertBanner tone="danger">{err}</AlertBanner>}
          </DialogBody>
          <DialogFooter>
            <Button variant="secondary" onClick={() => s.setSaveAsOpen(false)}>
              取消
            </Button>
            <Button type="submit" variant="primary" loading={busy}>
              确认保存分支
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
