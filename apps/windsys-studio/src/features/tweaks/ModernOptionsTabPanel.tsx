import { useStudio } from '../../store/studioStore';
import { validateTargetReleaseVersion } from '../../lib/validation';
import type { ProfileData } from '../../types';
import {
  AlertBanner,
  Button,
  FormField,
  HelpTip,
  Input,
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
  Switch,
  TabsContent,
} from '../../components/ui';

interface ModernOptionsTabPanelProps {
  profileData: ProfileData;
}

export function ModernOptionsTabPanel({ profileData: p }: ModernOptionsTabPanelProps) {
  const s = useStudio();
  const h = (id: string) => s.helpFor(id);
  const ltscVerCheck = validateTargetReleaseVersion(
    p.likeLtsc.pauseFeatureUpdates,
    p.likeLtsc.targetReleaseVersion || ''
  );
  const disableRecallPolicy =
    p.securityAndTweaks.disableRecall !== undefined
      ? Boolean(p.securityAndTweaks.disableRecall)
      : true;
  const recallMismatch = Boolean(p.features.removeRecall) !== disableRecallPolicy;

  return (
    <TabsContent value="modern" className="animate-view-enter mx-auto flex max-w-[920px] flex-col gap-4 focus:outline-none">
      {recallMismatch && (
        <AlertBanner
          tone="info"
          title="Recall 两处设置不一致："
          action={
            <Button
              size="sm"
              variant="secondary"
              onClick={() => {
                const target = Boolean(p.features.removeRecall);
                s.mutateProfile((d) => {
                  d.securityAndTweaks.disableRecall = target;
                });
                s.notify(`已同步策略项 disableRecall 为${target ? '开启' : '关闭'}`, 'success');
              }}
            >
              一键同步策略项
            </Button>
          }
        >
          当前「离线禁用 Recall 可选特性」为{p.features.removeRecall ? '开启' : '关闭'}，而「安全、隐私与调优」中的 WindowsAI 策略 <code>disableRecall</code> 为{disableRecallPolicy ? '开启' : '关闭'}。
        </AlertBanner>
      )}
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
  );
}
