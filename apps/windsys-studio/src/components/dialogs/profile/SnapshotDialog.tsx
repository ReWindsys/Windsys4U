import * as React from 'react';
import { FileCode2, Disc3 } from 'lucide-react';
import { useStudio } from '../../../store/studioStore';
import { mergeProfileWithDefaults, resolveEeaMode } from '../../../lib/validation';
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
} from '../../ui';

export function SnapshotDialog() {
  const s = useStudio();
  const cand = s.snapshotCandidate;

  if (!cand) return null;

  const d = cand.data;
  const keepCount = Array.isArray(d.appx?.keepList) ? d.appx.keepList.length : 0;
  const enabledPacks = Object.entries(d.packs || {}).filter(
    ([k, v]) => k !== 'customPacks' && Boolean((v as { enabled?: boolean })?.enabled)
  ).length;
  const outs = [d.output?.iso && 'ISO', d.output?.esd && 'ESD', d.output?.wim && 'WIM']
    .filter(Boolean)
    .join(' + ');

  const applySnapshot = () => {
    const safeMerged = mergeProfileWithDefaults(d, s.profileData);
    s.replaceProfileData(safeMerged, true);
    s.setSnapshotCandidate(null);
    s.notify('已载入配置快照作为当前起点（缺失字段已按默认值补全，请核对后 Ctrl+S 保存）', 'success');
  };

  return (
    <Dialog open={Boolean(cand)} onOpenChange={(o) => !o && s.setSnapshotCandidate(null)}>
      <DialogContent className="w-[min(520px,92vw)]">
        <DialogHeader>
          <DialogTitle className="flex items-center gap-2">
            {cand.origin === 'embedded_image' ? (
              <Disc3 className="h-4 w-4 text-primary" />
            ) : (
              <FileCode2 className="h-4 w-4 text-primary" />
            )}
            <span>载入历史配置快照</span>
          </DialogTitle>
          <DialogDescription>
            来源：{cand.path || cand.label}
          </DialogDescription>
        </DialogHeader>
        <DialogBody>
          <div className="grid grid-cols-2 gap-2.5 rounded-[8px] border border-border bg-subtle p-3 text-[12px]">
            <div>
              <span className="text-fg-muted">配置代号：</span>
              <span className="font-semibold text-fg">{d.meta?.code || '—'}</span>
            </div>
            <div>
              <span className="text-fg-muted">目标版本：</span>
              <span className="font-mono text-fg">{d.source?.editionName || '—'}</span>
            </div>
            <div>
              <span className="text-fg-muted">卷数与输出：</span>
              <span className="text-fg tabular-nums">
                {d.volumes?.length || 0} 卷 · {outs || '—'}
              </span>
            </div>
            <div>
              <span className="text-fg-muted">UWP 保留：</span>
              <span className="text-fg tabular-nums">{keepCount} 项</span>
            </div>
            <div>
              <span className="text-fg-muted">欧盟 / EEA 区域：</span>
              {(() => {
                const m = resolveEeaMode(d.eeaRegion);
                return (
                  <Badge variant={m === 'eea' ? 'info' : m === 'edge_only' ? 'warning' : 'neutral'}>
                    {m === 'eea'
                      ? `已启用 (${d.eeaRegion.country})`
                      : m === 'edge_only'
                      ? '仅卸 Edge'
                      : '关闭'}
                  </Badge>
                );
              })()}
            </div>
            <div>
              <span className="text-fg-muted">启用核心包：</span>
              <span className="text-fg tabular-nums">{enabledPacks} 个</span>
            </div>
          </div>
          <AlertBanner tone="warning">
            载入后将替换当前内存中的配置内容（标记为未保存），不会修改内置只读模板或磁盘上的{' '}
            <code>profiles/{s.profileName}.yaml</code>；核对无误后保存会自动写入自定义分支。
          </AlertBanner>
        </DialogBody>
        <DialogFooter>
          <Button variant="secondary" autoFocus onClick={() => s.setSnapshotCandidate(null)}>
            取消
          </Button>
          <Button variant="primary" onClick={applySnapshot}>
            载入为当前配置起点
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
