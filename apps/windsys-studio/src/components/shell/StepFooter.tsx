import * as React from 'react';
import { ChevronLeft, ChevronRight, Save } from 'lucide-react';
import { useStudio } from '../../store/studioStore';
import type { NavView } from '../../types';
import { Button } from '../ui';

const ORDER: Array<{ key: NavView; label: string }> = [
  { key: 'source', label: '1. 源镜像与方案起点' },
  { key: 'deploy', label: '2. 镜像与部署' },
  { key: 'tweaks', label: '3. 系统特性与调优' },
  { key: 'appx', label: '4. 预装 UWP 应用' },
  { key: 'software', label: '5. 软件与工具箱' },
  { key: 'build', label: '6. 核验与构建' },
];

export function StepFooter() {
  const s = useStudio();
  const idx = ORDER.findIndex((x) => x.key === s.activeView);
  if (idx === -1) return null;

  const prev = idx > 0 ? ORDER[idx - 1] : null;
  const next = idx < ORDER.length - 1 ? ORDER[idx + 1] : null;

  return (
    <footer className="flex h-12 shrink-0 items-center justify-between gap-3 border-t border-border bg-shell px-4">
      <div className="flex items-center gap-2">
        {prev ? (
          <Button variant="secondary" size="md" onClick={() => s.setActiveView(prev.key)}>
            <ChevronLeft className="h-3.5 w-3.5" strokeWidth={1.75} />
            <span>上一步：{prev.label}</span>
          </Button>
        ) : (
          <span className="text-[11.5px] text-fg-muted">支持将 .iso / .yaml / 安装包直接拖入窗口</span>
        )}
      </div>

      <div className="flex items-center gap-2">
        {s.dirty && (
          <Button variant="outline" size="md" onClick={() => s.saveProfile()}>
            <Save className="h-3.5 w-3.5" strokeWidth={1.75} />
            <span>{s.isBuiltinProfile ? '保存为新分支' : '保存更改'}</span>
          </Button>
        )}
        {next && (
          <Button variant="primary" size="lg" onClick={() => s.setActiveView(next.key)}>
            <span>下一步：{next.label}</span>
            <ChevronRight className="h-3.5 w-3.5" strokeWidth={2} />
          </Button>
        )}
      </div>
    </footer>
  );
}
