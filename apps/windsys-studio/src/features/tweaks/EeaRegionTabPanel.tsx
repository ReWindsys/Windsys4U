import { ArrowRight } from 'lucide-react';
import { useStudio } from '../../store/studioStore';
import { cn } from '../../lib/utils';
import { formatEeaCountryLabel, type EeaCountryMeta } from '../../lib/validation';
import type { ProfileData, TweakItem } from '../../types';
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
import { EEA_AUTO_BENEFITS, preEeaTweaksCache } from './tweaksConstants';

interface EeaRegionTabPanelProps {
  profileData: ProfileData;
  tweaks: TweakItem[];
  activeEeaCountries: readonly EeaCountryMeta[];
  activeEeaLinkedIds: readonly string[];
  onJumpToEeaBenefits: () => void;
}

export function EeaRegionTabPanel({
  profileData: p,
  tweaks,
  activeEeaCountries,
  activeEeaLinkedIds,
  onJumpToEeaBenefits,
}: EeaRegionTabPanelProps) {
  const s = useStudio();
  const h = (id: string) => s.helpFor(id);
  const chromeEnabled = Boolean((p.packs['chrome'] as { enabled?: boolean } | undefined)?.enabled);
  const showEdgeWarn = p.eeaRegion.enabled && p.eeaRegion.uninstallEdge && !chromeEnabled;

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
          你已勾选「卸载 Edge 本体」但尚未启用 Google Chrome，建议先启用作为备用浏览器。
        </AlertBanner>
      )}

      <section className="rounded-[8px] border border-border bg-surface divide-y divide-border overflow-hidden">
        <div className="flex items-center justify-between gap-4 px-4 py-3">
          <div>
            <div className="flex items-center gap-1.5 text-[13px] font-medium text-fg">
              <span>启用欧盟 / EEA 区域合规模式</span>
              <Badge variant="info">欧盟权益</Badge>
              <HelpTip help={h('eeaEnabled')} />
            </div>
            <div className="text-[11.5px] text-fg-secondary">
              写入 DeviceRegion 注册表，启用Windows在欧盟区域内允许的功能。
            </div>
          </div>
          <Switch
            checked={p.eeaRegion.enabled}
            onCheckedChange={(v) => {
              const cacheKey = s.profileName;
              if (v) {
                const snap: Record<string, boolean> = {};
                for (const id of activeEeaLinkedIds) {
                  const meta = tweaks.find((item) => item.id === id);
                  snap[id] =
                    p.securityAndTweaks[id] !== undefined
                      ? Boolean(p.securityAndTweaks[id])
                      : Boolean(meta?.defaultValue);
                }
                preEeaTweaksCache.set(cacheKey, snap);
                s.mutateProfile((d) => {
                  d.eeaRegion.enabled = true;
                  for (const id of activeEeaLinkedIds) {
                    d.securityAndTweaks[id] = true;
                  }
                });
              } else {
                const snap = preEeaTweaksCache.get(cacheKey);
                preEeaTweaksCache.delete(cacheKey);
                s.mutateProfile((d) => {
                  d.eeaRegion.enabled = false;
                  if (snap) {
                    for (const id of activeEeaLinkedIds) {
                      d.securityAndTweaks[id] = snap[id];
                    }
                  }
                });
              }
            }}
          />
        </div>

        <div
          className={cn(
            'flex items-center justify-between gap-4 px-4 py-3',
            !p.eeaRegion.enabled && 'opacity-60'
          )}
        >
          <div>
            <div className="flex items-center gap-1.5 text-[13px] font-medium text-fg">
              <span>同步默认 / 当前用户区域为欧盟</span>
              <HelpTip help={h('eeaSyncGeo')} />
            </div>
            <div className="text-[11.5px] text-fg-secondary">
              同步 OOBE 地区预选与用户区域，显示语言与时区不受影响
            </div>
          </div>
          <Switch
            disabled={!p.eeaRegion.enabled}
            checked={p.eeaRegion.syncUserGeo}
            onCheckedChange={(v) => s.mutateProfile((d) => { d.eeaRegion.syncUserGeo = v; })}
          />
        </div>

        <div
          className={cn(
            'flex items-center justify-between gap-4 px-4 py-3',
            !p.eeaRegion.enabled && 'opacity-60'
          )}
        >
          <div>
            <div className="flex items-center gap-1.5 text-[13px] font-medium text-fg">
              <span>部署后卸载 Edge 本体</span>
              <Badge variant="warning">保留 WebView2</Badge>
              <HelpTip help={h('eeaUninstallEdge')} />
            </div>
            <div className="text-[11.5px] text-fg-secondary">
              开启EEA合规模式后调用官方卸载器移除浏览器本体，保留 EdgeWebView2 运行时。
            </div>
          </div>
          <Switch
            disabled={!p.eeaRegion.enabled}
            checked={p.eeaRegion.uninstallEdge}
            onCheckedChange={(v) => s.mutateProfile((d) => { d.eeaRegion.uninstallEdge = v; })}
          />
        </div>

        <div className={cn('px-4 py-3', !p.eeaRegion.enabled && 'opacity-60')}>
          <FormField label="目标 EEA 国家 / 地区 (GeoID)" help={h('eeaCountry')} className="max-w-[380px]">
            <Select
              disabled={!p.eeaRegion.enabled}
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
            <h2 className="text-[13.5px] font-semibold text-fg">开启 EEA 后自动生效的系统权益</h2>
            <Badge variant={p.eeaRegion.enabled ? 'success' : 'neutral'}>
              {p.eeaRegion.enabled ? '当前配置已启用' : '开启上方模式后生效'}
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
          以下权益由 Windows 11 按 <code>DeviceRegion</code> 自动生效；锁屏小组件、搜索亮点、更新推广页、Windows 备份与资源管理器云端推荐等 6 项已单独归入「安全、隐私与调优 → EEA 权益关联项」，开启 EEA 时同步锁定开启，关闭 EEA 时可按需单独开关。
        </p>
        <ul
          role="list"
          className={cn(
            'divide-y divide-border/70 transition-opacity duration-150',
            !p.eeaRegion.enabled && 'opacity-80'
          )}
        >
          {EEA_AUTO_BENEFITS.map(({ id, title, description, Icon }) => (
            <li key={id} className="flex items-start gap-3 px-4 py-3">
              <span
                className={cn(
                  'mt-0.5 flex h-6 w-6 shrink-0 items-center justify-center rounded-[6px]',
                  p.eeaRegion.enabled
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
