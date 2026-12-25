import * as React from 'react';
import { Disc3, FileCode2, ScanSearch, Trash2, UploadCloud, Sparkles } from 'lucide-react';
import { studioApi } from '../../api/bridge';
import { useStudio } from '../../store/studioStore';
import { WorkspaceHeader } from '../../components/shell/WorkspaceHeader';
import {
  AlertBanner,
  Badge,
  Button,
  CollapsibleGroup,
  FormField,
  HelpTip,
  Input,
  KpiTile,
  PathInput,
  ProgressBar,
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '../../components/ui';

export function SourceStep() {
  const s = useStudio();
  const p = s.profileData;
  const scan = s.sourceScanResult;

  const trimmedSource = s.sourceImagePath.trim();
  const normPath = (v: string) => v.trim().replace(/[\\/]+$/, '').toLowerCase();
  const needsManualScan =
    Boolean(trimmedSource) && normPath(trimmedSource) !== normPath(scan?.sourcePath || '');

  const pickImage = async () => {
    const f = await studioApi.pickFile('选择源 Windows 11 镜像', ['iso', 'wim', 'esd']);
    if (!f) return;
    s.setSourceImagePath(f);
    s.setSourceScanResult(null);
    await s.scanSourceImage({ path: f });
  };

  const pickSnapshot = async () => {
    const f = await studioApi.pickFile('选择历史配置快照 (.yaml)', ['yaml', 'yml']);
    if (!f) return;
    await s.openSnapshotFile(f);
  };

  return (
    <div className="flex h-full min-h-0 flex-col">
      <WorkspaceHeader
        title="1. 源镜像与方案起点"
        badge={<Badge variant="info">免管理员 · 只读免挂载</Badge>}
      />

      <div className="flex-1 overflow-y-auto p-5">
        <div className="mx-auto flex max-w-[920px] flex-col gap-4">
          {/* Source Image Card */}
          <section className="rounded-[8px] border border-border bg-surface p-4">
            <div className="mb-3 flex items-center gap-2">
              <Disc3 className="h-4 w-4 text-primary" strokeWidth={1.75} />
              <h2 className="text-[13.5px] font-semibold text-fg">导入源 Windows 11 镜像</h2>
              <HelpTip help={s.helpFor('appxImageScan')} />
            </div>

            <div className="mb-3 flex items-center gap-3.5 rounded-[8px] border border-dashed border-border-strong bg-subtle px-4 py-3">
              <UploadCloud className="h-6 w-6 shrink-0 text-primary" strokeWidth={1.6} />
              <div className="min-w-0 flex-1">
                <div className="text-[12.5px] font-medium text-fg">
                  将原版 <code>.iso</code> / <code>.wim</code> / <code>.esd</code> 拖入窗口任意位置
                </div>
                <div className="text-[11.5px] text-fg-muted">
                  只读解析构建版本、架构、源卷列表与预装 UWP 应用（若为历史成品镜像，同时探测内嵌配置快照）。
                </div>
              </div>
              <Button variant="secondary" size="sm" onClick={pickImage}>
                选择镜像…
              </Button>
            </div>

            <FormField
              label="源镜像路径（支持 .iso / .wim / .esd 或已挂载盘符如 G:，回车读取）"
              htmlFor="sourcePathInput"
            >
              <PathInput
                id="sourcePathInput"
                value={s.sourceImagePath}
                onChange={(v) => {
                  s.setSourceImagePath(v);
                }}
                onKeyDown={(e) => {
                  if (e.key === 'Enter' && trimmedSource && !s.scanningSource) {
                    e.preventDefault();
                    s.scanSourceImage();
                  }
                }}
                placeholder="例如 D:\Downloads\Win11_25H2_zh-CN_x64.iso 或 G:"
                extra={
                  <>
                    {(needsManualScan || s.scanningSource) && (
                      <Button
                        variant="primary"
                        size="md"
                        loading={s.scanningSource}
                        onClick={() => s.scanSourceImage()}
                      >
                        <ScanSearch className="h-3.5 w-3.5" strokeWidth={1.75} />
                        {s.scanningSource ? '读取中…' : '读取'}
                      </Button>
                    )}
                    {(s.sourceImagePath || scan) && (
                      <Button
                        variant="ghost"
                        size="iconMd"
                        title="清除源镜像"
                        aria-label="清除源镜像"
                        onClick={() => {
                          s.setSourceImagePath('');
                          s.setSourceScanResult(null);
                          s.notify('已清除源镜像');
                        }}
                      >
                        <Trash2 className="h-3.5 w-3.5" />
                      </Button>
                    )}
                  </>
                }
              />
            </FormField>

            {s.scanningSource && <ProgressBar className="mt-3" />}
          </section>

          {/* Scanned Metadata & Edition Picker */}
          <section className="rounded-[8px] border border-border bg-surface p-4">
            <h2 className="mb-3 text-[13.5px] font-semibold text-fg">镜像信息与源卷选择</h2>
            {scan ? (
              <div className="flex flex-col gap-3">
                <div className="grid grid-cols-2 gap-2.5 sm:grid-cols-4">
                  <KpiTile
                    label="构建版本"
                    value={`Build ${scan.buildVer}`}
                    sub={scan.arch}
                    tone="primary"
                  />
                  <KpiTile
                    label="当前选中卷"
                    value={`[${scan.selectedIndex}] ${scan.selectedEdition || 'Unknown'}`}
                    sub={`共 ${scan.editions.length} 个卷`}
                  />
                  <KpiTile
                    label="实测预装 UWP"
                    value={`${scan.totalFound} 项`}
                    sub={`新发现 ${scan.unknownPackages.length} · 过滤 ${scan.frameworkCount} 框架`}
                    tone="success"
                  />
                  <KpiTile
                    label="扫描引擎与耗时"
                    value={scan.scanner}
                    sub={`${scan.elapsedMs} ms（只读）`}
                  />
                </div>

                {scan.editions.length > 0 && (
                  <FormField label="选择要作为定制基准的源卷版本">
                    <Select
                      value={String(scan.selectedIndex)}
                      onValueChange={async (val) => {
                        const idx = parseInt(val, 10) || 1;
                        await s.scanSourceImage({ imageIndex: idx });
                      }}
                    >
                      <SelectTrigger>
                        <SelectValue />
                      </SelectTrigger>
                      <SelectContent>
                        {scan.editions.map((ed) => (
                          <SelectItem key={ed.index} value={String(ed.index)}>
                            [{ed.index}] {ed.editionId || 'Unknown'} · {ed.buildVer} ({ed.arch}) {ed.name}
                          </SelectItem>
                        ))}
                      </SelectContent>
                    </Select>
                  </FormField>
                )}

                {p && (
                  <CollapsibleGroup title="高级：手动指定源卷索引与版本名" defaultOpen={false} className="rounded-[6px] border border-border overflow-hidden">
                    <div className="grid grid-cols-1 gap-3 p-3 sm:grid-cols-2">
                      <FormField label="源卷索引 (source.editionIndex)" htmlFor="srcIndex">
                        <Input
                          id="srcIndex"
                          type="number"
                          min={1}
                          value={p.source.editionIndex || 1}
                          onChange={(e) =>
                            s.mutateProfile((draft) => {
                              draft.source.editionIndex = parseInt(e.target.value, 10) || 1;
                            })
                          }
                        />
                      </FormField>
                      <FormField label="优先匹配版本名 (source.editionName)" htmlFor="srcEdition">
                        <Input
                          id="srcEdition"
                          value={p.source.editionName || ''}
                          placeholder="如 Professional"
                          onChange={(e) =>
                            s.mutateProfile((draft) => {
                              draft.source.editionName = e.target.value.trim();
                            })
                          }
                        />
                      </FormField>
                    </div>
                  </CollapsibleGroup>
                )}
              </div>
            ) : p ? (
              <div className="flex flex-col gap-3">
                <p className="text-[12px] text-fg-secondary">
                  导入并扫描镜像后将自动读取版本、卷列表与真实预装 UWP；你也可以提前指定默认匹配策略：
                </p>
                <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                  <FormField label="默认源卷索引 (source.editionIndex)" htmlFor="srcIndexInit">
                    <Input
                      id="srcIndexInit"
                      type="number"
                      min={1}
                      value={p.source.editionIndex || 1}
                      onChange={(e) =>
                        s.mutateProfile((draft) => {
                          draft.source.editionIndex = parseInt(e.target.value, 10) || 1;
                        })
                      }
                    />
                  </FormField>
                  <FormField label="优先匹配版本名 (source.editionName)" htmlFor="srcEditionInit">
                    <Input
                      id="srcEditionInit"
                      value={p.source.editionName || ''}
                      placeholder="如 Professional"
                      onChange={(e) =>
                        s.mutateProfile((draft) => {
                          draft.source.editionName = e.target.value.trim();
                        })
                      }
                    />
                  </FormField>
                </div>
              </div>
            ) : null}
          </section>

          {/* Baseline Profile / Dual-track Snapshot Loader */}
          <section className="rounded-[8px] border border-border bg-surface p-4">
            <div className="mb-2.5 flex items-center gap-2">
              <FileCode2 className="h-4 w-4 text-primary" strokeWidth={1.75} />
              <h2 className="text-[13.5px] font-semibold text-fg">配置起点与历史快照复用</h2>
            </div>

            {scan?.hasEmbeddedProfile && (
              <AlertBanner
                tone="success"
                title="检测到镜像内嵌配置快照！"
                className="mb-3"
                action={
                  <Button size="sm" variant="primary" onClick={() => s.openEmbeddedSnapshot()}>
                    <Sparkles className="h-3.5 w-3.5" />
                    预览并载入
                  </Button>
                }
              >
                当前扫描的镜像中包含上次构建写入的 <code>Windsys_Profile.yaml</code>，可直接作为本次定制起点。
              </AlertBanner>
            )}

            <div className="grid grid-cols-1 gap-2.5 sm:grid-cols-3">
              <div className="flex flex-col justify-between rounded-[7px] border border-primary/40 bg-primary-soft/60 p-3">
                <div>
                  <div className="text-[12.5px] font-semibold text-fg">
                    {s.isBuiltinProfile ? '基于内置模板开始' : '继续编辑当前分支'}
                  </div>
                  <div className="mt-1 text-[11.5px] text-fg-secondary">
                    当前加载：<code>{s.profileName}.yaml</code>
                    {s.isBuiltinProfile
                      ? '（内置只读，作出修改并保存会自动生成新分支）。'
                      : s.baseProfile
                      ? `（基于 ${s.baseProfile}，可在左侧栏切换或管理分支）。`
                      : '（自定义分支，可在左侧栏切换或管理）。'}
                  </div>
                </div>
                <Badge variant="primary" className="mt-2.5 self-start">
                  当前启用
                </Badge>
              </div>

              <div className="flex flex-col justify-between rounded-[7px] border border-border bg-subtle p-3">
                <div>
                  <div className="text-[12.5px] font-semibold text-fg">导入历史 .profile.yaml</div>
                  <div className="mt-1 text-[11.5px] text-fg-secondary">
                    读取上次构建输出目录旁保留的配置快照文件（亦支持直接拖入窗口）。
                  </div>
                </div>
                <Button size="sm" variant="secondary" className="mt-2.5 self-start" onClick={pickSnapshot}>
                  选择快照文件…
                </Button>
              </div>

              <div className="flex flex-col justify-between rounded-[7px] border border-border bg-subtle p-3">
                <div>
                  <div className="text-[12.5px] font-semibold text-fg">从成品镜像内嵌快照读取</div>
                  <div className="mt-1 text-[11.5px] text-fg-secondary">
                    {scan?.hasEmbeddedProfile
                      ? '已检测到内嵌快照，可点击下方按钮预览载入。'
                      : '若源镜像是由本工作流构建且开启了内嵌快照，扫描后可自动识别。'}
                  </div>
                </div>
                <Button
                  size="sm"
                  variant={scan?.hasEmbeddedProfile ? 'primary' : 'outline'}
                  disabled={!scan?.hasEmbeddedProfile}
                  className="mt-2.5 self-start"
                  onClick={() => s.openEmbeddedSnapshot()}
                >
                  读取内嵌快照
                </Button>
              </div>
            </div>
          </section>
        </div>
      </div>
    </div>
  );
}
