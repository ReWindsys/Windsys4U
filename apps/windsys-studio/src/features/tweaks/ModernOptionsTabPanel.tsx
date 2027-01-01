import * as React from 'react';
import { ChevronRight } from 'lucide-react';
import { useStudio } from '../../store/studioStore';
import { cn } from '../../lib/utils';
import {
  isWindows10Build,
  parseWindowsBuildNumber,
  validateTargetReleaseVersion,
} from '../../lib/validation';
import type { ProfileData } from '../../types';
import {
  AlertBanner,
  Badge,
  Button,
  Collapsible,
  CollapsibleContent,
  CollapsibleTrigger,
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
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from '../../components/ui';

interface ModernOptionsTabPanelProps {
  profileData: ProfileData;
}

export function ModernOptionsTabPanel({ profileData: p }: ModernOptionsTabPanelProps) {
  const s = useStudio();
  const [win11OnlyOpen, setWin11OnlyOpen] = React.useState(false);
  const h = (id: string) => s.helpFor(id);
  const buildVer = s.sourceScanResult?.buildVer;
  const detectedBuild = parseWindowsBuildNumber(buildVer);
  const isWin10 = isWindows10Build(buildVer);

  const ltscVerCheck = validateTargetReleaseVersion(
    p.likeLtsc.pauseFeatureUpdates,
    p.likeLtsc.targetReleaseVersion || ''
  );
  const disableRecallPolicy =
    p.securityAndTweaks.disableRecall !== undefined
      ? Boolean(p.securityAndTweaks.disableRecall)
      : true;
  const recallMismatch = !isWin10 && Boolean(p.features.removeRecall) !== disableRecallPolicy;

  const wrapWin10Tooltip = (node: React.ReactElement, label: string) =>
    isWin10 ? (
      <Tooltip>
        <TooltipTrigger asChild>
          <div tabIndex={0} className="opacity-55 focus:outline-none">
            {node}
          </div>
        </TooltipTrigger>
        <TooltipContent side="top" className="max-w-[320px] leading-relaxed">
          当前源镜像为 Windows 10（Build {detectedBuild}），「{label}」仅适用于 Windows 11，构建时自动忽略并保留原配置值。
        </TooltipContent>
      </Tooltip>
    ) : (
      node
    );

  const sudoField = wrapWin10Tooltip(
    <FormField
      label="原生 Windows 11 sudo 模式"
      labelExtra={isWin10 ? <Badge variant="neutral">仅 Win11</Badge> : undefined}
      help={h('builtinSudoMode')}
    >
      <Select
        disabled={isWin10}
        value={p.features.builtinSudoMode}
        onValueChange={(v) => {
          if (isWin10) return;
          s.mutateProfile((d) => { d.features.builtinSudoMode = v; });
        }}
      >
        <SelectTrigger><SelectValue /></SelectTrigger>
        <SelectContent>
          <SelectItem value="inline">inline（当前终端内联运行，推荐）</SelectItem>
          <SelectItem value="disableInput">disableInput（禁用输入新会话）</SelectItem>
          <SelectItem value="newWindow">newWindow（弹出新窗口）</SelectItem>
          <SelectItem value="off">off（保持关闭）</SelectItem>
        </SelectContent>
      </Select>
    </FormField>,
    '原生 Windows 11 sudo 模式'
  );

  const recallRow = wrapWin10Tooltip(
    <div className="flex items-center justify-between gap-4 px-3.5 py-2.5">
      <div>
        <div className="flex items-center gap-1.5 text-[13px] font-medium text-fg">
          <span>离线禁用 Windows Recall 可选特性</span>
          {isWin10 && <Badge variant="neutral">仅 Win11</Badge>}
          <HelpTip help={h('removeRecall')} />
        </div>
        <div className="text-[11.5px] text-fg-secondary">
          DISM 离线禁用 AI 屏幕记忆快照功能，防止未来更新挂载。
        </div>
      </div>
      <Switch
        disabled={isWin10}
        checked={p.features.removeRecall}
        onCheckedChange={(v) => {
          if (isWin10) return;
          s.mutateProfile((d) => { d.features.removeRecall = v; });
        }}
      />
    </div>,
    '离线禁用 Windows Recall 可选特性'
  );

  const win11BypassRows = [
    {
      id: 'bypassHardware',
      label: '双端 LabConfig 硬件绕过',
      desc: '同时写入 boot.wim 卷 2 与 install.wim，兼容旧硬件与虚拟机。',
      checked: p.bypass.hardwareChecks,
      set: (v: boolean) => s.mutateProfile((d) => { d.bypass.hardwareChecks = v; }),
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
  ];

  const renderBypassRow = (r: {
    id: string;
    label: string;
    desc: string;
    checked: boolean;
    set: (v: boolean) => void;
    win11Only?: boolean;
  }) => {
    const content = (
      <div className="flex items-center justify-between gap-4 px-4 py-3 hover:bg-hover/35">
        <div>
          <div className="flex items-center gap-1.5 text-[13px] font-medium text-fg">
            <span>{r.label}</span>
            {r.win11Only && isWin10 && <Badge variant="neutral">仅 Win11</Badge>}
            <HelpTip help={h(r.id)} />
          </div>
          <div className="text-[11.5px] text-fg-secondary">{r.desc}</div>
        </div>
        <Switch
          disabled={Boolean(r.win11Only && isWin10)}
          checked={r.checked}
          onCheckedChange={(v) => {
            if (r.win11Only && isWin10) return;
            r.set(v);
          }}
        />
      </div>
    );
    return (
      <div key={r.id}>
        {r.win11Only ? wrapWin10Tooltip(content, r.label) : content}
      </div>
    );
  };

  return (
    <TabsContent value="modern" className="animate-view-enter mx-auto flex max-w-[920px] flex-col gap-4 focus:outline-none">
      {isWin10 && (
        <AlertBanner tone="info" title={`检测到 Windows 10 源镜像（Build ${detectedBuild}）：`}>
          仅适用于 Windows 11 的选项（原生 sudo、Recall 与 Win11 硬件要求绕过）已自动置灰并折叠收纳；原配置值保留不变，切回 Win11 镜像后自动恢复。
        </AlertBanner>
      )}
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
          {!isWin10 && sudoField}
          <FormField
            label="类 LTSC 锁定版本号（留空自动探测）"
            htmlFor="ltscVer"
            help={h('likeLtscTargetVer')}
            error={ltscVerCheck.valid ? undefined : ltscVerCheck.error}
            description={
              !p.likeLtsc.pauseFeatureUpdates
                ? '开启下方「类 LTSC：锁定当前大版本」后生效'
                : isWin10
                ? 'Windows 10 自动写入 ProductVersion = Windows 10（如 22H2）'
                : undefined
            }
          >
            <Input
              id="ltscVer"
              disabled={!p.likeLtsc.pauseFeatureUpdates}
              aria-invalid={!ltscVerCheck.valid}
              value={p.likeLtsc.targetReleaseVersion || ''}
              placeholder={isWin10 ? '如 22H2' : '如 25H2 / 26H2'}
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
          {!isWin10 && recallRow}
          <div className="flex items-center justify-between gap-4 px-3.5 py-2.5">
            <div>
              <div className="flex items-center gap-1.5 text-[13px] font-medium text-fg">
                <span>类 LTSC：锁定当前大版本</span>
                <HelpTip help={h('likeLtscPause')} />
              </div>
              <div className="text-[11.5px] text-fg-secondary">仅接收质量与安全补丁，不推送年度大版本更新。</div>
            </div>
            <Switch
              checked={p.likeLtsc.pauseFeatureUpdates}
              onCheckedChange={(v) => s.mutateProfile((d) => { d.likeLtsc.pauseFeatureUpdates = v; })}
            />
          </div>
        </div>
      </section>

      <section className="rounded-[8px] border border-border bg-surface divide-y divide-border overflow-hidden">
        <div className="px-4 py-2.5 text-[13.5px] font-semibold text-fg">硬件与安装绕过</div>
        {renderBypassRow({
          id: 'bypassBitLocker',
          label: '禁用 BitLocker 自动设备加密',
          desc: '防止系统全新安装自动加密系统盘丢失密钥。',
          checked: p.bypass.preventBitLockerAutoEncrypt,
          set: (v: boolean) => s.mutateProfile((d) => { d.bypass.preventBitLockerAutoEncrypt = v; }),
        })}
        {!isWin10 && win11BypassRows.map((r) => renderBypassRow({ ...r, win11Only: true }))}
      </section>

      {isWin10 && (
        <Collapsible
          open={win11OnlyOpen}
          onOpenChange={setWin11OnlyOpen}
          className="overflow-hidden rounded-[8px] border border-border bg-surface"
        >
          <CollapsibleTrigger className="flex w-full cursor-pointer items-center gap-1.5 bg-subtle px-4 py-2.5 text-[12.5px] font-medium text-fg-muted hover:bg-hover/60 hover:text-fg">
            <ChevronRight
              className={cn(
                'h-3.5 w-3.5 shrink-0 transition-transform duration-160',
                win11OnlyOpen && 'rotate-90'
              )}
              strokeWidth={2}
            />
            <span>当前 Win10 镜像不支持的 Win11 专属特性与绕过（已折叠 5 项）</span>
          </CollapsibleTrigger>
          <CollapsibleContent>
            <div className="divide-y divide-border border-t border-border">
              <div className="p-3.5">{sudoField}</div>
              {recallRow}
              {win11BypassRows.map((r) => renderBypassRow({ ...r, win11Only: true }))}
            </div>
          </CollapsibleContent>
        </Collapsible>
      )}
    </TabsContent>
  );
}
