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
      '构建期临时写入爱尔兰 DeviceRegion=68 以便 SYSTEM 部署期卸载 Edge，卸载后尝试移除临时值；不写入 Oobe.xml、不同步用户区域、不锁定 6 项 EEA 关联调优。',
  },
  {
    value: 'eea',
    title: '完整欧盟 / EEA 区域合规模式',
    badge: { label: '欧盟权益', variant: 'info' },
    description:
      '写入选定 EEA 国家 DeviceRegion 以启用 Windows 数字市场法权益，联动锁定 6 项 EEA 关联调优，并可按需同步用户区域与卸载 Edge。',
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
  const showSyncGeoWarn = isEeaFull && !p.eeaRegion.syncUserGeo;

  const setEeaMode = (next: EeaRegionMode) => {
    s.mutateProfile((d) => {
      const prev = resolveEeaMode(d.eeaRegion);
      d.eeaRegion.mode = next;
      d.eeaRegion.enabled = next === 'eea';
      if (next === 'eea' && prev !== 'eea') {
        // Default syncUserGeo=true when switching into full EEA so NewAccount OOBE keeps EEA rights
        d.eeaRegion.syncUserGeo = true;
      }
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
          构建阶段会临时写入爱尔兰 <code>DeviceRegion=68</code>，在 SYSTEM 部署期调用官方卸载程序移除 Edge 本体（严格保留{' '}
          <code>EdgeWebView2</code>），随后尝试删除该临时属性；实际是否被目标系统 <code>UCPD</code> 驱动拦截将在{' '}
          <code>WindsysModernOpt.log</code> 如实记录。此模式不写入 <code>Oobe.xml</code>，也不锁定 6 项 EEA 关联调优。
        </AlertBanner>
      )}

      {showSyncGeoWarn && (
        <AlertBanner tone="warning" title="新建账户卷风险提示：">
          已关闭「同步默认 / 当前用户区域为欧盟」。实测在新建账户（NewAccount）卷的中文 OOBE 选择中国大陆后，系统会将{' '}
          <code>DeviceRegion</code> 重置为 <code>45</code>（中国）且在线脚本修改会被 <code>UCPD</code> 拦截，导致 EEA 权益失效；建议重新开启同步用户区域。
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
              <span>同步默认 / 当前用户区域为欧盟</span>
              <HelpTip help={h('eeaSyncGeo')} />
            </div>
            <div className="text-[11.5px] text-fg-secondary">
              同步 OOBE 地区预选与用户区域，新建账户保留 EEA 权益建议开启（显示语言与时区不变）
            </div>
          </div>
          <Switch
            disabled={!isEeaFull}
            checked={isEeaFull ? p.eeaRegion.syncUserGeo : false}
            onCheckedChange={(v) => s.mutateProfile((d) => { d.eeaRegion.syncUserGeo = v; })}
          />
        </div>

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
