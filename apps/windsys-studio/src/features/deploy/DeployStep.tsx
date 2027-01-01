import * as React from 'react';
import { AlertCircle, Eye, Plus, Trash2 } from 'lucide-react';
import { studioApi } from '../../api/bridge';
import { useStudio } from '../../store/studioStore';
import {
  expandDateTemplate,
  normalizeOutDateConfig,
  resolveSourceTemplateVars,
  validateHostname,
} from '../../lib/validation';
import { WorkspaceHeader } from '../../components/shell/WorkspaceHeader';
import {
  AlertBanner,
  Badge,
  Button,
  Checkbox,
  CollapsibleGroup,
  FormField,
  HelpTip,
  Input,
  PathInput,
  SegmentedTabsList,
  SegmentedTabsTrigger,
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
  Switch,
  Tabs,
  TabsContent,
  Textarea,
} from '../../components/ui';

export function DeployStep() {
  const s = useStudio();
  const [customThreadsOpen, setCustomThreadsOpen] = React.useState(false);
  const p = s.profileData;
  if (!p) return null;

  const PRESET_THREADS = ['auto', '2', '4', '8', '12', '16'];
  const rawThreadVal =
    p.output.threads === undefined ||
    p.output.threads === null ||
    String(p.output.threads).trim() === ''
      ? 'auto'
      : String(p.output.threads).trim();
  const isCustomThreads = customThreadsOpen || !PRESET_THREADS.includes(rawThreadVal);
  const selectThreadVal = isCustomThreads ? 'custom' : rawThreadVal;

  const h = (id: string) => s.helpFor(id);
  const outDate = normalizeOutDateConfig(p.deployUi.outDate);
  const templateVars = resolveSourceTemplateVars(s.sourceScanResult, p);
  const hostVal = validateHostname(
    p.deployUi.hostname.enabled,
    p.deployUi.hostname.mode || 3,
    p.deployUi.hostname.name || '',
    templateVars
  );
  const previewImageName = expandDateTemplate(p.output.imageName || '', templateVars);
  const previewIsoLabel = expandDateTemplate(p.output.isoLabel || '', templateVars);
  const hostUsesToken = (p.deployUi.hostname.name || '').includes('${');

  const updateOutDate = (patch: Partial<typeof outDate>) =>
    s.mutateProfile((d) => {
      d.deployUi.outDate = { ...normalizeOutDateConfig(d.deployUi.outDate), ...patch };
    });

  const handlePreviewOutDate = async () => {
    try {
      const expandedCode = expandDateTemplate(p.meta.code || 'Standard');
      const vars = { code: expandedCode };
      await studioApi.previewOutDateDialog({
        mode: outDate.mode,
        expireDays: outDate.expireDays,
        fixedDate: outDate.fixedDate,
        title: expandDateTemplate(outDate.title, vars),
        message: expandDateTemplate(outDate.message, vars),
        actionUrl: outDate.actionUrl,
        actionButtonText: outDate.actionButtonText,
        countdownSeconds: outDate.countdownSeconds,
        code: expandedCode,
        version: expandDateTemplate(p.meta.version || '', vars),
        website: p.meta.website || '',
      });
    } catch (err) {
      s.notify(`预览失败：${String(err)}`, 'danger');
    }
  };

  const pickWallpaper = async () => {
    const f = await studioApi.pickFile('选择自定义桌面壁纸', ['jpg', 'jpeg', 'bmp']);
    if (f) s.mutateProfile((d) => { d.deployUi.wallpaper = f; });
  };

  const pickLockScreenWallpaper = async () => {
    const f = await studioApi.pickFile('选择自定义锁屏壁纸', ['jpg', 'jpeg']);
    if (f) s.mutateProfile((d) => { d.deployUi.lockScreenWallpaper = f; });
  };

  const pickDriversDir = async () => {
    const dir = await studioApi.pickDirectory('选择驱动目录');
    if (dir) s.mutateProfile((d) => { d.drivers.path = dir; });
  };

  return (
    <Tabs value={s.deployTab} onValueChange={s.setDeployTab} className="flex h-full min-h-0 flex-col">
      <WorkspaceHeader
        title="2. 镜像与部署"
        centerSlot={
          <SegmentedTabsList>
            <SegmentedTabsTrigger value="meta">元信息与多卷</SegmentedTabsTrigger>
            <SegmentedTabsTrigger value="ui">部署视觉与交互</SegmentedTabsTrigger>
            <SegmentedTabsTrigger value="output">输出格式与驱动</SegmentedTabsTrigger>
          </SegmentedTabsList>
        }
      />

      <div className="flex-1 overflow-y-auto p-5">
        <div className="mx-auto max-w-[960px]">
          {/* Sub-tab 1: Meta & Multi-volume */}
          <TabsContent value="meta" className="animate-view-enter flex flex-col gap-4 focus:outline-none">
            <section className="rounded-[8px] border border-border bg-surface p-4">
              <h2 className="mb-3 text-[13.5px] font-semibold text-fg">镜像元信息</h2>
              <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                <FormField label="配置代号 (meta.code)" htmlFor="metaCode">
                  <Input
                    id="metaCode"
                    value={p.meta.code}
                    onChange={(e) => s.mutateProfile((d) => { d.meta.code = e.target.value.trim(); })}
                  />
                </FormField>
                <FormField label="版本模板 (meta.version)" htmlFor="metaVer">
                  <Input
                    id="metaVer"
                    value={p.meta.version}
                    onChange={(e) => s.mutateProfile((d) => { d.meta.version = e.target.value.trim(); })}
                  />
                </FormField>
                <FormField label="站点信息 (可选，写入 Windsys.ini)" htmlFor="metaWeb">
                  <Input
                    id="metaWeb"
                    value={p.meta.website || ''}
                    placeholder="留空表示本地自建"
                    onChange={(e) => s.mutateProfile((d) => { d.meta.website = e.target.value.trim(); })}
                  />
                </FormField>
                <FormField label="注册组织" htmlFor="metaOrg">
                  <Input
                    id="metaOrg"
                    value={p.meta.registeredOrganization}
                    onChange={(e) => s.mutateProfile((d) => { d.meta.registeredOrganization = e.target.value.trim(); })}
                  />
                </FormField>
              </div>
              <CollapsibleGroup
                title="高级应答文件信息 (unattend.xml)"
                defaultOpen={false}
                className="mt-4 overflow-hidden rounded-[6px] border border-border"
              >
                <div className="grid grid-cols-1 gap-3 bg-surface p-3.5 sm:grid-cols-3">
                  <FormField label="注册所有者 (meta.registeredOwner)" htmlFor="metaOwner" help={h('metaRegisteredOwner')}>
                    <Input
                      id="metaOwner"
                      value={p.meta.registeredOwner || ''}
                      placeholder="WindowsUser"
                      autoCorrect="off"
                      autoCapitalize="none"
                      spellCheck={false}
                      onChange={(e) => s.mutateProfile((d) => { d.meta.registeredOwner = e.target.value.trim(); })}
                    />
                  </FormField>
                  <FormField label="默认时区 (meta.timeZone)" htmlFor="metaTimeZone" help={h('metaTimeZone')}>
                    <Input
                      id="metaTimeZone"
                      list="winTimeZones"
                      value={p.meta.timeZone || ''}
                      placeholder="China Standard Time"
                      autoCorrect="off"
                      autoCapitalize="none"
                      spellCheck={false}
                      onChange={(e) => s.mutateProfile((d) => { d.meta.timeZone = e.target.value.trim(); })}
                    />
                    <datalist id="winTimeZones">
                      <option value="China Standard Time" />
                      <option value="UTC" />
                      <option value="Taipei Standard Time" />
                      <option value="Singapore Standard Time" />
                      <option value="Tokyo Standard Time" />
                      <option value="Korea Standard Time" />
                      <option value="Pacific Standard Time" />
                      <option value="Eastern Standard Time" />
                      <option value="GMT Standard Time" />
                      <option value="W. Europe Standard Time" />
                    </datalist>
                  </FormField>
                  <FormField label="默认工作组 (meta.workgroup)" htmlFor="metaWorkgroup" help={h('metaWorkgroup')}>
                    <Input
                      id="metaWorkgroup"
                      value={p.meta.workgroup || ''}
                      placeholder="WORKGROUP"
                      autoCorrect="off"
                      autoCapitalize="none"
                      spellCheck={false}
                      onChange={(e) => s.mutateProfile((d) => { d.meta.workgroup = e.target.value.trim(); })}
                    />
                  </FormField>
                </div>
              </CollapsibleGroup>
            </section>

            <section className="rounded-[8px] border border-border bg-surface overflow-hidden">
              <div className="flex items-center justify-between border-b border-border px-4 py-2.5">
                <div className="flex items-center gap-2">
                  <h2 className="text-[13.5px] font-semibold text-fg">多卷配置</h2>
                  <Badge variant="neutral">{p.volumes.length} 卷</Badge>
                </div>
                <Button
                  size="sm"
                  variant="secondary"
                  onClick={() =>
                    s.mutateProfile((d) => {
                      const n = d.volumes.length + 1;
                      d.volumes.push({
                        key: `Custom${n}`,
                        inherit: true,
                        enableAdminUser: false,
                        skipOobe: false,
                        customUser: '',
                        adminGroup: false,
                        nameTemplate: `Custom${n}|自定义卷 (\${code}_\${buildver})`,
                        descTemplate: `Custom${n}|自定义卷 (\${code}_\${buildver})`,
                      });
                    })
                  }
                >
                  <Plus className="h-3.5 w-3.5" />
                  新增卷
                </Button>
              </div>

              <div className="overflow-x-auto">
                <table className="w-full border-collapse text-left text-[12.5px]">
                  <thead className="bg-subtle text-[11px] font-semibold text-fg-muted border-b border-border whitespace-nowrap">
                    <tr>
                      <th className="w-10 px-3 py-2">#</th>
                      <th className="w-32 px-2 py-2">卷 Key</th>
                      <th className="w-20 px-2 py-2 text-center">继承前卷</th>
                      <th className="w-24 px-2 py-2 text-center">Admin 账户</th>
                      <th className="w-24 px-2 py-2 text-center">跳过 OOBE</th>
                      <th className="px-2 py-2">卷名称模板</th>
                      <th className="w-12 px-2 py-2" />
                    </tr>
                  </thead>
                  <tbody className="divide-y divide-border">
                    {p.volumes.map((v, idx) => (
                      <tr key={idx} className="hover:bg-hover/45">
                        <td className="px-3 py-2 font-mono text-[11.5px] text-fg-muted tabular-nums">
                          {idx + 1}
                        </td>
                        <td className="px-2 py-2">
                          <Input
                            value={v.key}
                            aria-label={`卷 ${idx + 1} Key`}
                            className="h-7 font-mono text-[12px]"
                            onChange={(e) =>
                              s.mutateProfile((d) => {
                                d.volumes[idx].key = e.target.value;
                              })
                            }
                          />
                        </td>
                        <td className="px-2 py-2 text-center">
                          {idx === 0 ? (
                            <Badge variant="info">基础</Badge>
                          ) : (
                            <Checkbox
                              checked={v.inherit}
                              aria-label={`卷 ${idx + 1} 继承前卷`}
                              onCheckedChange={(c) =>
                                s.mutateProfile((d) => {
                                  d.volumes[idx].inherit = c === true;
                                })
                              }
                            />
                          )}
                        </td>
                        <td className="px-2 py-2 text-center">
                          <Checkbox
                            checked={v.enableAdminUser}
                            aria-label={`卷 ${idx + 1} 启用 Administrator`}
                            onCheckedChange={(c) =>
                              s.mutateProfile((d) => {
                                d.volumes[idx].enableAdminUser = c === true;
                              })
                            }
                          />
                        </td>
                        <td className="px-2 py-2 text-center">
                          <Checkbox
                            checked={v.skipOobe}
                            aria-label={`卷 ${idx + 1} 跳过 OOBE`}
                            onCheckedChange={(c) =>
                              s.mutateProfile((d) => {
                                d.volumes[idx].skipOobe = c === true;
                              })
                            }
                          />
                        </td>
                        <td className="px-2 py-2">
                          <Input
                            value={v.nameTemplate}
                            aria-label={`卷 ${idx + 1} 名称模板`}
                            className="h-7 text-[12px]"
                            onChange={(e) =>
                              s.mutateProfile((d) => {
                                const prevName = d.volumes[idx].nameTemplate;
                                const prevDesc = d.volumes[idx].descTemplate;
                                d.volumes[idx].nameTemplate = e.target.value;
                                if (!prevDesc || prevDesc === prevName) {
                                  d.volumes[idx].descTemplate = e.target.value;
                                }
                              })
                            }
                          />
                        </td>
                        <td className="px-2 py-2 text-right">
                          {p.volumes.length > 1 && (
                            <Button
                              size="icon"
                              variant="ghost"
                              aria-label={`删除卷 ${idx + 1}`}
                              className="text-danger hover:bg-danger-soft"
                              onClick={() =>
                                s.mutateProfile((d) => {
                                  d.volumes.splice(idx, 1);
                                })
                              }
                            >
                              <Trash2 className="h-3.5 w-3.5" />
                            </Button>
                          )}
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
              <div className="border-t border-border bg-subtle/40 px-4 py-2 text-[11.5px] text-fg-muted">
                支持动态变量：<code>{'${os}'}</code>（Win10/Win11）、<code>{'${osShort}'}</code>（W10/W11）、
                <code>{'${arch}'}</code>、<code>{'${editionShort}'}</code>、<code>{'${code}'}</code>、
                <code>{'${buildver}'}</code>、<code>{'${date(YYMMDD)}'}</code>
                {p.volumes[0] && (
                  <div className="mt-1 truncate font-mono text-[11px] text-fg-secondary" title={expandDateTemplate(p.volumes[0].nameTemplate || '', templateVars)}>
                    卷 1 展开预览：{expandDateTemplate(p.volumes[0].nameTemplate || '', templateVars)}
                  </div>
                )}
              </div>
            </section>
          </TabsContent>

          {/* Sub-tab 2: Deploy UI */}
          <TabsContent value="ui" className="animate-view-enter flex flex-col gap-4 focus:outline-none">
            <section className="rounded-[8px] border border-border bg-surface divide-y divide-border overflow-hidden">
              {[
                {
                  id: 'wshub',
                  label: '启用 WSHub',
                  desc: '复刻原版界面的 Tauri v2 组件，如果关闭在OOBE过程中将不显示信息面板。',
                  checked: p.deployUi.wshub,
                  badge: (
                    <Badge variant={s.catalog?.tools.wshubBuilt ? 'success' : 'warning'}>
                      {s.catalog?.tools.wshubBuilt ? '已编译' : '未编译'}
                    </Badge>
                  ),
                  set: (v: boolean) => s.mutateProfile((d) => { d.deployUi.wshub = v; }),
                },
                {
                  id: 'outDateWarning',
                  label: '启用 OutDate 过期弹窗',
                  desc: '部署阶段弹出可自定义文案与链接的时效提醒窗',
                  checked: p.deployUi.outDateWarning,
                  set: (v: boolean) => s.mutateProfile((d) => {
                    d.deployUi.outDateWarning = v;
                    if (v && !d.deployUi.outDate) {
                      d.deployUi.outDate = normalizeOutDateConfig(null);
                    }
                  }),
                },
                {
                  id: 'oobeBlackTheme',
                  label: '部署背景使用深色风格',
                  desc: 'WTDR 深色部署进度界面，不影响装好后的系统主题。',
                  checked: p.deployUi.oobeBlackTheme,
                  set: (v: boolean) => s.mutateProfile((d) => { d.deployUi.oobeBlackTheme = v; }),
                },
                {
                  id: 'driveLetterRestore',
                  label: '启用盘符自动理顺 / 恢复',
                  desc: '读取 DriveLetterNote 生成的记录文件还原盘符顺序。',
                  checked: p.deployUi.driveLetterRestore,
                  set: (v: boolean) => s.mutateProfile((d) => { d.deployUi.driveLetterRestore = v; }),
                },
                {
                  id: 'osUpdateHook',
                  label: '接管大版本覆盖升级 (OSUpdate)',
                  desc: '跨版本就地升级后自动重新应用 ModernOpt 与标记软件包。',
                  checked: p.deployUi.osUpdateHook,
                  set: (v: boolean) => s.mutateProfile((d) => { d.deployUi.osUpdateHook = v; }),
                },
                {
                  id: 'cleanupSetupDir',
                  label: '首启桌面后清理 C:\\Windsys_Setup',
                  desc: '保持目标系统盘整洁，清理安装临时目录残留。',
                  checked: p.deployUi.cleanupSetupDir,
                  set: (v: boolean) => s.mutateProfile((d) => { d.deployUi.cleanupSetupDir = v; }),
                },
              ].map((row) => (
                <div key={row.id} className="flex items-center justify-between gap-4 px-4 py-3 hover:bg-hover/35">
                  <div className="min-w-0">
                    <div className="flex items-center gap-1.5">
                      <span className="text-[13px] font-medium text-fg">{row.label}</span>
                      {row.badge}
                      <HelpTip help={h(row.id)} />
                    </div>
                    <div className="text-[11.5px] text-fg-secondary">{row.desc}</div>
                  </div>
                  <Switch checked={row.checked} onCheckedChange={row.set} aria-label={row.label} />
                </div>
              ))}
            </section>

            {/* Inline custom OutDate editor */}
            {p.deployUi.outDateWarning && (
              <section className="rounded-[8px] border border-border bg-surface p-4">
                <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
                  <div>
                    <h2 className="text-[13.5px] font-semibold text-fg">OutDate 过期弹窗自定义设置</h2>
                    <p className="text-[11.5px] text-fg-muted">
                      支持变量：<code>{'${buildDate}'}</code>、<code>{'${elapsedDays}'}</code>、
                      <code>{'${expireDays}'}</code>、<code>{'${code}'}</code>、<code>{'${version}'}</code>
                    </p>
                  </div>
                  <Button size="sm" variant="secondary" onClick={handlePreviewOutDate}>
                    <Eye className="h-3.5 w-3.5" />
                    预览弹窗
                  </Button>
                </div>

                <div className="grid grid-cols-1 gap-3 sm:grid-cols-3">
                  <FormField label="触发方式">
                    <Select
                      value={outDate.mode}
                      onValueChange={(v) =>
                        updateOutDate({ mode: v === 'fixed_date' ? 'fixed_date' : 'days_after_build' })
                      }
                    >
                      <SelectTrigger><SelectValue /></SelectTrigger>
                      <SelectContent>
                        <SelectItem value="days_after_build">构建后超过 N 天</SelectItem>
                        <SelectItem value="fixed_date">超过指定截止日期</SelectItem>
                      </SelectContent>
                    </Select>
                  </FormField>

                  {outDate.mode === 'days_after_build' ? (
                    <FormField label="过期天数" htmlFor="odDays">
                      <Input
                        id="odDays"
                        type="number"
                        min={1}
                        max={3650}
                        value={outDate.expireDays}
                        onChange={(e) =>
                          updateOutDate({ expireDays: Math.max(1, parseInt(e.target.value, 10) || 180) })
                        }
                      />
                    </FormField>
                  ) : (
                    <FormField label="截止日期 (YYYY-MM-DD)" htmlFor="odDate">
                      <Input
                        id="odDate"
                        type="date"
                        value={outDate.fixedDate}
                        onChange={(e) => updateOutDate({ fixedDate: e.target.value })}
                      />
                    </FormField>
                  )}

                  <FormField label="自动关闭倒计时（秒，0 为手动）" htmlFor="odCountdown">
                    <Input
                      id="odCountdown"
                      type="number"
                      min={0}
                      max={300}
                      value={outDate.countdownSeconds}
                      onChange={(e) =>
                        updateOutDate({ countdownSeconds: Math.max(0, parseInt(e.target.value, 10) || 0) })
                      }
                    />
                  </FormField>

                  <FormField label="弹窗标题" htmlFor="odTitle" className="sm:col-span-3">
                    <Input
                      id="odTitle"
                      value={outDate.title}
                      onChange={(e) => updateOutDate({ title: e.target.value })}
                    />
                  </FormField>

                  <FormField label="提示正文" htmlFor="odMessage" className="sm:col-span-3">
                    <Textarea
                      id="odMessage"
                      rows={3}
                      value={outDate.message}
                      onChange={(e) => updateOutDate({ message: e.target.value })}
                    />
                  </FormField>

                  <FormField label="跳转链接（可选，留空回退站点）" htmlFor="odUrl" className="sm:col-span-2">
                    <Input
                      id="odUrl"
                      type="url"
                      value={outDate.actionUrl}
                      placeholder="https://example.com/releases"
                      className="font-mono text-[12px]"
                      onChange={(e) => updateOutDate({ actionUrl: e.target.value })}
                    />
                  </FormField>
                  <FormField label="跳转按钮文字" htmlFor="odBtnText">
                    <Input
                      id="odBtnText"
                      value={outDate.actionButtonText}
                      onChange={(e) => updateOutDate({ actionButtonText: e.target.value })}
                    />
                  </FormField>
                </div>
              </section>
            )}

            <section className="rounded-[8px] border border-border bg-surface p-4">
              <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
                <h2 className="text-[13.5px] font-semibold text-fg">主机名、UAC 与壁纸</h2>
                <label className="flex items-center gap-2 text-[12px] text-fg-secondary cursor-pointer">
                  <Switch
                    checked={p.deployUi.hostname.enabled}
                    onCheckedChange={(v) => s.mutateProfile((d) => { d.deployUi.hostname.enabled = v; })}
                  />
                  启用自动修改主机名
                </label>
              </div>
              <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                <FormField
                  label={
                    p.deployUi.hostname.mode === 1
                      ? `固定主机名（1–15 位，当前 ${hostVal.length}/15）`
                      : p.deployUi.hostname.mode === 3
                      ? `主机名前缀（1–7 位，当前 ${hostVal.length}/7）`
                      : '主机名（模式 2 自动生成，无需填写）'
                  }
                  htmlFor="hostName"
                >
                  <Input
                    id="hostName"
                    value={p.deployUi.hostname.name || ''}
                    disabled={!p.deployUi.hostname.enabled || p.deployUi.hostname.mode === 2}
                    maxLength={32}
                    autoCorrect="off"
                    autoCapitalize="none"
                    spellCheck={false}
                    aria-invalid={!hostVal.valid}
                    aria-describedby="hostNameHelp"
                    onChange={(e) => s.mutateProfile((d) => { d.deployUi.hostname.name = e.target.value; })}
                    className="font-mono"
                  />
                  <div id="hostNameHelp" className="mt-1 flex flex-col gap-0.5 text-[11px]" role="status" aria-live="polite">
                    {!hostVal.valid ? (
                      <span className="flex items-center gap-1 text-danger">
                        <AlertCircle className="h-3.5 w-3.5 shrink-0" aria-hidden={true} />
                        <span>{hostVal.error}</span>
                      </span>
                    ) : (
                      <span className="text-fg-muted">
                        支持 <code>{'${osShort}'}</code>；仅允许 <code>A-Z a-z 0-9 -</code>。
                        {hostUsesToken && hostVal.resolvedName && (
                          <>
                            当前展开：<code className="text-fg-secondary">{hostVal.resolvedName}</code> ·{' '}
                          </>
                        )}
                        示例：<code className="text-fg-secondary">{hostVal.preview}</code>
                      </span>
                    )}
                  </div>
                </FormField>
                <FormField label="主机名模式" help={h('hostnameMode')}>
                  <Select
                    value={String(p.deployUi.hostname.mode || 3)}
                    onValueChange={(v) => s.mutateProfile((d) => { d.deployUi.hostname.mode = parseInt(v, 10) || 3; })}
                  >
                    <SelectTrigger><SelectValue /></SelectTrigger>
                    <SelectContent>
                      <SelectItem value="1">1 - 固定自定义名</SelectItem>
                      <SelectItem value="2">2 - 年月日随机数</SelectItem>
                      <SelectItem value="3">3 - 前缀-年月日随机数（满15位）</SelectItem>
                    </SelectContent>
                  </Select>
                </FormField>
                <FormField label="UAC 等级" help={h('uacLevel')}>
                  <Select
                    value={String(p.deployUi.uacLevel || 2)}
                    onValueChange={(v) => s.mutateProfile((d) => { d.deployUi.uacLevel = parseInt(v, 10) || 2; })}
                  >
                    <SelectTrigger><SelectValue /></SelectTrigger>
                    <SelectContent>
                      <SelectItem value="1">1 - 关闭（不推荐）</SelectItem>
                      <SelectItem value="2">2 - 低（通知不降暗桌面，推荐）</SelectItem>
                      <SelectItem value="3">3 - 中（系统默认）</SelectItem>
                      <SelectItem value="4">4 - 高</SelectItem>
                    </SelectContent>
                  </Select>
                </FormField>
                <FormField label="自定义桌面壁纸（.jpg / .bmp）" htmlFor="uiWallpaper" help={h('desktopWallpaper')}>
                  <PathInput
                    id="uiWallpaper"
                    value={p.deployUi.wallpaper || ''}
                    placeholder="留空保持系统默认壁纸"
                    onChange={(v) => s.mutateProfile((d) => { d.deployUi.wallpaper = v; })}
                    onBrowse={pickWallpaper}
                    extra={
                      p.deployUi.wallpaper ? (
                        <Button
                          size="md"
                          variant="ghost"
                          onClick={() => s.mutateProfile((d) => { d.deployUi.wallpaper = ''; })}
                        >
                          清空
                        </Button>
                      ) : undefined
                    }
                  />
                </FormField>
                <FormField label="自定义锁屏壁纸（.jpg）" htmlFor="uiLockScreenWallpaper" help={h('lockScreenWallpaper')}>
                  <PathInput
                    id="uiLockScreenWallpaper"
                    value={p.deployUi.lockScreenWallpaper || ''}
                    placeholder="留空保持系统默认锁屏"
                    onChange={(v) => s.mutateProfile((d) => { d.deployUi.lockScreenWallpaper = v; })}
                    onBrowse={pickLockScreenWallpaper}
                    extra={
                      p.deployUi.lockScreenWallpaper ? (
                        <Button
                          size="md"
                          variant="ghost"
                          onClick={() => s.mutateProfile((d) => { d.deployUi.lockScreenWallpaper = ''; })}
                        >
                          清空
                        </Button>
                      ) : undefined
                    }
                  />
                </FormField>
                {p.deployUi.uacLevel === 1 && Boolean(p.securityAndTweaks.filterAdminToken ?? true) && (
                  <AlertBanner tone="info" title="跨页关联提示：" className="sm:col-span-2">
                    当前 UAC 等级设为 <code>1（关闭 / EnableLUA=0）</code>，这会使第 3 步中「为内置 Administrator 启用管理员批准模式 (<code>filterAdminToken=1</code>)」失效，部分现代应用与商店可能无法在内置 Administrator 下启动。
                  </AlertBanner>
                )}
              </div>
            </section>
          </TabsContent>

          {/* Sub-tab 3: Output & Drivers */}
          <TabsContent value="output" className="animate-view-enter flex flex-col gap-4 focus:outline-none">
            <section className="rounded-[8px] border border-border bg-surface p-4">
              <h2 className="mb-3 text-[13.5px] font-semibold text-fg">镜像输出格式</h2>
              <div className="grid grid-cols-1 gap-3 sm:grid-cols-3">
                <FormField label="输出文件名模板" htmlFor="outName" className="sm:col-span-2">
                  <Input
                    id="outName"
                    value={p.output.imageName}
                    className="font-mono text-[12px]"
                    onChange={(e) => s.mutateProfile((d) => { d.output.imageName = e.target.value.trim(); })}
                  />
                  <div className="mt-1 truncate font-mono text-[11px] text-fg-muted" title={previewImageName}>
                    展开预览：{previewImageName || '—'}
                  </div>
                </FormField>
                <FormField label="ESD 压缩等级">
                  <Select
                    value={p.output.compress || 'max'}
                    onValueChange={(v) => s.mutateProfile((d) => { d.output.compress = v; })}
                  >
                    <SelectTrigger><SelectValue /></SelectTrigger>
                    <SelectContent>
                      <SelectItem value="max">max（LZMS 极限压缩）</SelectItem>
                      <SelectItem value="fast">fast（LZMS:20 快速固实）</SelectItem>
                      <SelectItem value="none">none（无固实 / 非固实 LZX）</SelectItem>
                    </SelectContent>
                  </Select>
                </FormField>
                <FormField label="ISO 卷标模板（最长 32 字符）" htmlFor="outLabel" className="sm:col-span-2">
                  <Input
                    id="outLabel"
                    value={p.output.isoLabel}
                    className="font-mono text-[12px]"
                    onChange={(e) => s.mutateProfile((d) => { d.output.isoLabel = e.target.value.trim(); })}
                  />
                  <div className="mt-1 truncate font-mono text-[11px] text-fg-muted" title={previewIsoLabel}>
                    展开预览：{previewIsoLabel || '—'}（{previewIsoLabel.length}/32）
                  </div>
                </FormField>
                <FormField label="压缩线程数" help={h('outputThreads')}>
                  <div className="flex items-center gap-1.5">
                    <Select
                      value={selectThreadVal}
                      onValueChange={(v) => {
                        if (v === 'auto') {
                          setCustomThreadsOpen(false);
                          s.mutateProfile((d) => { d.output.threads = 'auto'; });
                        } else if (v === 'custom') {
                          setCustomThreadsOpen(true);
                          if (rawThreadVal === 'auto') {
                            s.mutateProfile((d) => { d.output.threads = 6; });
                          }
                        } else {
                          setCustomThreadsOpen(false);
                          s.mutateProfile((d) => { d.output.threads = parseInt(v, 10); });
                        }
                      }}
                    >
                      <SelectTrigger className="flex-1"><SelectValue /></SelectTrigger>
                      <SelectContent>
                        <SelectItem value="auto">auto（按内存与 CPU 自适应）</SelectItem>
                        <SelectItem value="2">2 线程（低占用）</SelectItem>
                        <SelectItem value="4">4 线程</SelectItem>
                        <SelectItem value="8">8 线程</SelectItem>
                        <SelectItem value="12">12 线程</SelectItem>
                        <SelectItem value="16">16 线程</SelectItem>
                        <SelectItem value="custom">自定义…</SelectItem>
                      </SelectContent>
                    </Select>
                    {isCustomThreads && (
                      <Input
                        type="number"
                        min={1}
                        max={128}
                        aria-label="自定义压缩线程数"
                        value={rawThreadVal === 'auto' ? 6 : rawThreadVal}
                        className="w-[72px] shrink-0 font-mono text-[12px] tabular-nums"
                        onChange={(e) => {
                          const n = Math.max(1, Math.min(128, parseInt(e.target.value, 10) || 1));
                          s.mutateProfile((d) => { d.output.threads = n; });
                        }}
                      />
                    )}
                  </div>
                </FormField>
              </div>
              <div className="mt-4 flex flex-wrap gap-6 border-t border-border pt-3 text-[12.5px]">
                <label className="flex items-center gap-2 cursor-pointer">
                  <Switch
                    checked={p.output.iso}
                    onCheckedChange={(v) => s.mutateProfile((d) => { d.output.iso = v; })}
                  />
                  输出可启动 ISO（UEFI + BIOS）
                </label>
                <label className="flex items-center gap-2 cursor-pointer">
                  <Switch
                    checked={p.output.esd}
                    onCheckedChange={(v) => s.mutateProfile((d) => { d.output.esd = v; })}
                  />
                  输出独立 ESD 镜像
                </label>
                <label className="flex items-center gap-2 cursor-pointer">
                  <Switch
                    checked={p.output.wim}
                    onCheckedChange={(v) => s.mutateProfile((d) => { d.output.wim = v; })}
                  />
                  输出独立 WIM 镜像
                </label>
              </div>
              <div className="mt-3 flex items-center justify-between gap-4 rounded-[6px] border border-border bg-subtle/50 px-3.5 py-2.5">
                <div>
                  <div className="flex items-center gap-1.5 text-[12.5px] font-medium text-fg">
                    <span>优化重压缩 WIM 镜像 (output.optimizeWim)</span>
                    <HelpTip help={h('optimizeWim')} />
                  </div>
                  <div className="text-[11.5px] text-fg-secondary">
                    输出 .wim 或 ISO 内置 WIM 时执行 wimlib optimize --recompress；仅输出 ESD 时构建引擎自动跳过。
                  </div>
                </div>
                <Switch
                  checked={Boolean(p.output.optimizeWim)}
                  aria-label="优化重压缩 WIM 镜像"
                  onCheckedChange={(v) => s.mutateProfile((d) => { d.output.optimizeWim = v; })}
                />
              </div>
            </section>

            <section className="rounded-[8px] border border-border bg-surface p-4">
              <h2 className="mb-3 text-[13.5px] font-semibold text-fg">离线驱动注入</h2>
              <FormField label="驱动目录 (drivers.path)" htmlFor="drvPath">
                <PathInput
                  id="drvPath"
                  value={p.drivers.path}
                  onChange={(v) => s.mutateProfile((d) => { d.drivers.path = v; })}
                  onBrowse={pickDriversDir}
                  browseLabel="选择目录…"
                />
              </FormField>
              <div className="mt-4 divide-y divide-border rounded-[6px] border border-border overflow-hidden">
                {[
                  {
                    id: 'drvInstall',
                    label: '注入驱动到 install.wim',
                    desc: '将驱动预置到目标系统驱动仓库。',
                    checked: p.drivers.injectToInstallWim,
                    set: (v: boolean) => s.mutateProfile((d) => { d.drivers.injectToInstallWim = v; }),
                  },
                  {
                    id: 'drvBoot',
                    label: '注入驱动到 boot.wim 卷 2',
                    desc: '解决 Intel VMD / RAID 安装界面找不到硬盘问题。',
                    checked: p.drivers.injectToBootWim,
                    set: (v: boolean) => s.mutateProfile((d) => { d.drivers.injectToBootWim = v; }),
                  },
                  {
                    id: 'drvIso',
                    label: '复制驱动到 ISO\\drivers',
                    desc: '便于 PE 维护环境手动浏览加载驱动。',
                    checked: p.drivers.copyToIso,
                    set: (v: boolean) => s.mutateProfile((d) => { d.drivers.copyToIso = v; }),
                  },
                ].map((r) => (
                  <div key={r.id} className="flex items-center justify-between gap-4 px-3.5 py-2.5">
                    <div>
                      <div className="flex items-center gap-1.5 text-[12.5px] font-medium text-fg">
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
          </TabsContent>
        </div>
      </div>
    </Tabs>
  );
}
