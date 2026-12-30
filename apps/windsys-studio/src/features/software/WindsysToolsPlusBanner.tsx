import { ExternalLink, RefreshCw } from 'lucide-react';
import { studioApi } from '../../api/bridge';
import type { WindsysToolsPlusStatus } from '../../types';
import { AlertBanner, Button } from '../../components/ui';

interface WindsysToolsPlusBannerProps {
  variant: 'packs' | 'toolbox';
  wtPlus: WindsysToolsPlusStatus;
  wtPlusUrl: string;
  onReload: () => void;
  onError: (msg: string) => void;
}

export function WindsysToolsPlusBanner({
  variant,
  wtPlus,
  wtPlusUrl,
  onReload,
  onError,
}: WindsysToolsPlusBannerProps) {
  const title =
    variant === 'packs'
      ? wtPlus.state === 'partial'
        ? 'WindsysTools+ 离线补充包不完整'
        : '未检测到 WindsysTools+ 离线补充包'
      : wtPlus.state === 'partial'
      ? '部分离线工具尚未补齐'
      : '未检测到 WindsysTools+ 离线补充包';

  return (
    <div className="px-3.5 pt-2.5">
      <AlertBanner
        tone="warning"
        title={title}
        action={
          <div className="flex shrink-0 flex-wrap items-center gap-1.5">
            <Button
              size="sm"
              variant="outline"
              onClick={async () => {
                try {
                  await studioApi.openExternalUrl(wtPlusUrl);
                } catch (err) {
                  onError(String(err));
                }
              }}
            >
              <ExternalLink className="h-3.5 w-3.5" aria-hidden="true" />
              打开 Release 下载页
            </Button>
            <Button size="sm" variant="secondary" onClick={onReload}>
              <RefreshCw className="h-3.5 w-3.5" aria-hidden="true" />
              重新检测
            </Button>
          </div>
        }
      >
        {variant === 'packs' ? (
          <>
            当前缺少 {wtPlus.missingPackIds.length} 个离线核心包与{' '}
            {wtPlus.missingToolboxIds.length} 项离线工具（{wtPlus.presentCount}/
            {wtPlus.totalCount} 就绪）。请下载 <code>WindsysTools+.zip</code> 并直接解压覆盖至工作流根目录以补全 <code>assets/</code>。
          </>
        ) : (
          <>
            缺失的 {wtPlus.missingToolboxIds.length} 项离线工具已置灰锁定（解压{' '}
            <code>WindsysTools+.zip</code> 至工作流根目录或手动替换文件后恢复可选）；可在线下载的工具仍可正常勾选。
          </>
        )}
      </AlertBanner>
    </div>
  );
}
