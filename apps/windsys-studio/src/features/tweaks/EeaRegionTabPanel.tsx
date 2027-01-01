import { ArrowRight } from 'lucide-react';
import { useStudio } from '../../store/studioStore';
import { cn } from '../../lib/utils';
import { formatEeaCountryLabel, resolveEeaMode, type EeaCountryMeta, type EeaRegionMode } from '../../lib/validation';
import type { ProfileData } from '../../types';
import {
  AlertBanner,
  Badge,
  Button,
  FormField,
  HelpTip,
  Select,
  SelectContent,
  SelectGroup,
  SelectItem,
  SelectLabel,
  SelectSeparator,
  SelectTrigger,
  SelectValue,
  Switch,
  TabsContent,
} from '../../components/ui';
import { EEA_AUTO_BENEFITS } from './tweaksConstants';

interface EeaRegionTabPanelProps {
  profileData: ProfileData;
  activeEeaCountries: readonly EeaCountryMeta[];
  onJumpToEeaBenefits: () => void;
}

const EEA_MODE_OPTIONS: ReadonlyArray<{
  value: EeaRegionMode;
  title: string;
  badge?: { label: string; variant: 'neutral' | 'warning' | 'info' };
  description: string;
}> = [
  {
    value: 'off',
    title: '关闭（保持常规区域）',
    badge: { label: '默认', variant: 'neutral' },
    description: '不写入欧盟 DeviceRegion，不卸载 Microsoft Edge，也不锁定 6 项 EEA 关联调优。',
  },
  {
    value: 'edge_only',
    title: '仅卸载 Edge 本体（不保留 EEA 权益）',
    badge: { label: '保留 WebView2', variant: 'warning' },
    description:
      '构建期临时写入欧盟地区码，以便部署期卸载 Edge，卸载后将自动恢复默认值。此模式下不锁定 EEA 关联调优，可按需自行开启。',
  },
  {
    value: 'eea',
    title: '完整欧盟 / EEA 区域合规模式',
    badge: { label: '欧盟权益', variant: 'info' },
    description:
      '写入选定 EEA 国家 DeviceRegion 以启用 Windows 数字市场法权益，强制同步用户区域与 OOBE 预选地区，联动锁定 6 项 EEA 关联调优，并可按需卸载 Edge。',
  },
];

export function EeaRegionTabPanel({
  profileData: p,
  activeEeaCountries,
  onJumpToEeaBenefits,
}: EeaRegionTabPanelProps) {
  const s = useStudio();
  const h = (id: string) => s.helpFor(id);
  const mode = resolveEeaMode(p.eeaRegion);
  const isEeaFull = mode === 'eea';
  const isEdgeOnly = mode === 'edge_only';
  const willUninstallEdge = isEdgeOnly || (isEeaFull && p.eeaRegion.uninstallEdge);
  const chromeEnabled = Boolean((p.packs['chrome'] as { enabled?: boolean } | undefined)?.enabled);
  const showEdgeWarn = willUninstallEdge && !chromeEnabled;

  const setEeaMode = (next: EeaRegionMode) => {
    s.mutateProfile((d) => {
      d.eeaRegion.mode = next;
      d.eeaRegion.enabled = next === 'eea';
      // Always lock user Geo sync to true in full EEA mode (and false otherwise)
      d.eeaRegion.syncUserGeo = next === 'eea';
    });
  };

  return (
    <TabsContent value="eea" className="animate-view-enter mx-auto flex max-w-[920px] flex-col gap-4 focus:outline-none">
      {showEdgeWarn && (
        <AlertBanner
          tone="warning"
          title="缺少备用浏览器："
          action={
            <Button
              size="sm"
              variant="secondary"
              onClick={() => {
                s.mutateProfile((d) => {
                  if (!d.packs['chrome'] || typeof d.packs['chrome'] !== 'object') d.packs['chrome'] = {};
                  (d.packs['chrome'] as { enabled: boolean }).enabled = true;
                });
                s.notify('已在第 5 步启用 Google Chrome', 'success');
              }}
            >
              一键启用 Chrome
            </Button>
          }
        >
          当前模式将卸载 Edge 本体但尚未启用 Google Chrome，建议先启用作为备用浏览器。
        </AlertBanner>
      )}

      {isEdgeOnly && (
        <AlertBanner tone="info" title="仅卸载 Edge 模式：">
          仅在构建阶段会临时写入爱尔兰 <code>DeviceRegion=68</code>，在 Sysprep 部署期调用官方卸载程序移除 Edge 本体（严格保留{' '}
          <code>EdgeWebView2</code>），卸载完成后自动移除该临时属性以恢复系统默认区域。此模式不写入 <code>Oobe.xml</code>，也不锁定 6 项 EEA 关联调优。
        </AlertBanner>
      )}

      {isEeaFull && (
        <AlertBanner tone="info" title="完整欧盟 / EEA 模式：">
          已强制同步 OOBE 预选与默认 / 当前用户区域为{' '}
          <code>{formatEeaCountryLabel(p.eeaRegion.country, activeEeaCountries)}</code>（显示语言与时区保持不变）。
          <strong>
            在首次开机 OOBE「选择国家/地区」页面时，请务必保留预选的欧盟国家/地区不变（切勿手动改回中国）
          </strong>
          —— 这是保留欧盟 / EEA 权益生效的关键；若在 OOBE 中改回中国，系统会将 <code>DeviceRegion</code> 重置并被{' '}
          <code>UCPD</code> 拦截，导致 EEA 权益失效。
        </AlertBanner>
      )}

      <section className="rounded-[8px] border border-border bg-surface divide-y divide-border overflow-hidden">
        <fieldset className="m-0 border-0 p-0">
          <legend className="flex w-full items-center gap-1.5 border-b border-border px-4 py-3 text-[13px] font-semibold text-fg">
            <span>欧盟 / EEA 区域与 Edge 卸载模式</span>
            <HelpTip help={h('eeaMode')} />
          </legend>
          <div className="divide-y divide-border/70">
            {EEA_MODE_OPTIONS.map((opt) => {
              const selected = mode === opt.value;
              const inputId = `eea-mode-${opt.value}`;
              const descId = `eea-mode-${opt.value}-desc`;
              return (
                <div
                  key={opt.value}
                  className={cn(
                    'flex items-start gap-3 px-4 py-3 transition-colors duration-120',
                    selected ? 'bg-primary-soft/55' : 'hover:bg-hover/40'
                  )}
                >
                  <input
                    id={inputId}
                    type="radio"
                    name="eea-mode"
                    value={opt.value}
                    checked={selected}
                    aria-describedby={descId}
                    onChange={() => setEeaMode(opt.value)}
                    className="mt-0.5 h-4 w-4 shrink-0 cursor-pointer accent-primary focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-primary"
                  />
                  <label htmlFor={inputId} className="min-w-0 flex-1 cursor-pointer">
                    <span className="flex flex-wrap items-center gap-1.5 text-[13px] font-medium text-fg">
                      <span>{opt.title}</span>
                      {opt.badge && (
                        <Badge variant={selected && opt.value === 'off' ? 'neutral' : opt.badge.variant}>
                          {opt.badge.label}
                        </Badge>
                      )}
                      {selected && <Badge variant="success">当前已选</Badge>}
                    </span>
                    <span id={descId} className="mt-0.5 block text-[11.5px] leading-relaxed text-fg-secondary">
                      {opt.description}
                    </span>
                  </label>
                </div>
              );
            })}
          </div>
        </fieldset>

        <div
          className={cn(
            'flex items-center justify-between gap-4 px-4 py-3',
            !isEeaFull && 'opacity-60'
          )}
        >
          <div>
            <div className="flex items-center gap-1.5 text-[13px] font-medium text-fg">
              <span>部署后卸载 Edge 本体</span>
              <Badge variant="warning">保留 WebView2</Badge>
              <HelpTip help={h('eeaUninstallEdge')} />
            </div>
            <div className="text-[11.5px] text-fg-secondary">
              {isEdgeOnly
                ? '已由上方「仅卸载 Edge 本体」模式自动启用；部署期卸载后保留 EdgeWebView2 运行时。'
                : '在完整 EEA 合规模式下调用官方卸载器移除浏览器本体，保留 EdgeWebView2 运行时。'}
            </div>
          </div>
          <Switch
            disabled={!isEeaFull}
            checked={isEdgeOnly ? true : isEeaFull ? p.eeaRegion.uninstallEdge : false}
            onCheckedChange={(v) => s.mutateProfile((d) => { d.eeaRegion.uninstallEdge = v; })}
          />
        </div>

        <div className={cn('px-4 py-3', !isEeaFull && 'opacity-60')}>
          <FormField label="目标 EEA 国家 / 地区 (GeoID)" help={h('eeaCountry')} className="max-w-[380px]">
            <Select
              disabled={!isEeaFull}
              value={p.eeaRegion.country}
              onValueChange={(v) => s.mutateProfile((d) => { d.eeaRegion.country = v; })}
            >
              <SelectTrigger><SelectValue /></SelectTrigger>
              <SelectContent>
                <SelectGroup>
                  <SelectLabel>欧盟成员国（27 国）</SelectLabel>
                  {activeEeaCountries.filter((c) => c.group === 'eu').map((c) => (
                    <SelectItem key={c.code} value={c.code}>
                      {formatEeaCountryLabel(c.code, activeEeaCountries)}
                    </SelectItem>
                  ))}
                </SelectGroup>
                <SelectSeparator />
                <SelectGroup>
                  <SelectLabel>EEA 非欧盟成员国（3 国）</SelectLabel>
                  {activeEeaCountries.filter((c) => c.group === 'efta').map((c) => (
                    <SelectItem key={c.code} value={c.code}>
                      {formatEeaCountryLabel(c.code, activeEeaCountries)}
                    </SelectItem>
                  ))}
                </SelectGroup>
              </SelectContent>
            </Select>
          </FormField>
        </div>
      </section>

      <section className="overflow-hidden rounded-[8px] border border-border bg-surface">
        <div className="flex flex-wrap items-center justify-between gap-2 border-b border-border px-4 py-3">
          <div className="flex flex-wrap items-center gap-2">
            <h2 className="text-[13.5px] font-semibold text-fg">开启完整 EEA 后自动生效的系统权益</h2>
            <Badge variant={isEeaFull ? 'success' : 'neutral'}>
              {isEeaFull
                ? '当前配置已启用'
                : isEdgeOnly
                ? '仅卸载 Edge 模式不保留以下权益'
                : '选择完整 EEA 模式后生效'}
            </Badge>
          </div>
          <Button
            type="button"
            size="sm"
            variant="secondary"
            onClick={onJumpToEeaBenefits}
          >
            <span>查看 EEA 权益关联项</span>
            <ArrowRight className="h-3.5 w-3.5" strokeWidth={1.75} aria-hidden={true} />
          </Button>
        </div>
        <p className="border-b border-border/70 bg-subtle px-4 py-2 text-[11.5px] leading-relaxed text-fg-secondary">
          以下权益由 Windows 11 按 <code>DeviceRegion</code> 自动生效；锁屏小组件、搜索亮点、更新推广页、Windows 备份与资源管理器云端推荐等 6 项已单独归入「安全、隐私与调优 → EEA 权益关联项」，仅在完整 EEA 模式下联动锁定开启，关闭或「仅卸载 Edge」模式下可按需单独开关。
        </p>
        <ul
          role="list"
          className={cn(
            'divide-y divide-border/70 transition-opacity duration-150',
            !isEeaFull && 'opacity-70'
          )}
        >
          {EEA_AUTO_BENEFITS.map(({ id, title, description, Icon }) => (
            <li key={id} className="flex items-start gap-3 px-4 py-3">
              <span
                className={cn(
                  'mt-0.5 flex h-6 w-6 shrink-0 items-center justify-center rounded-[6px]',
                  isEeaFull
                    ? 'bg-primary-soft text-primary'
                    : 'bg-hover text-fg-muted'
                )}
              >
                <Icon className="h-3.5 w-3.5" strokeWidth={1.75} aria-hidden={true} />
              </span>
              <div className="min-w-0 flex-1">
                <div className="text-[12.5px] font-medium text-fg">{title}</div>
                <p className="mt-0.5 text-[11.5px] leading-relaxed text-fg-secondary">
                  {description}
                </p>
              </div>
            </li>
          ))}
        </ul>
      </section>
    </TabsContent>
  );
}
