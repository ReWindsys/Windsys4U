import * as React from 'react';
import { FolderOpen, Terminal, CheckCircle2, XCircle, Loader2, Circle } from 'lucide-react';
import { studioApi } from '../../api/bridge';
import { useStudio } from '../../store/studioStore';
import { cn } from '../../lib/utils';

export function StatusBar() {
  const s = useStudio();
  const runningTask = s.tasks.find((t) => t.status === 'running' && t.kind !== 'scan_image');
  const latestTask = runningTask || s.tasks[0];

  const handleOpenWs = async () => {
    const root = s.catalog?.repoRoot;
    if (!root) {
      s.setActiveView('settings');
      return;
    }
    try {
      await studioApi.revealInExplorer(root);
    } catch {
      s.setActiveView('settings');
    }
  };

  return (
    <div className="flex h-[26px] shrink-0 items-center justify-between gap-3 border-t border-border bg-shell px-3 text-[11px] text-fg-secondary">
      {/* Left: workspace path */}
      <button
        type="button"
        onClick={handleOpenWs}
        className="flex min-w-0 items-center gap-1.5 truncate hover:text-fg cursor-pointer"
        title="点击在资源管理器中打开工作目录"
      >
        <FolderOpen className="h-3 w-3 shrink-0 text-fg-muted" strokeWidth={1.75} />
        <span className="truncate font-mono text-[10.5px]">
          {s.catalog?.repoRoot || '未配置工作区'}
        </span>
      </button>

      {/* Center: dirty sync state */}
      <div className="hidden shrink-0 items-center gap-1.5 sm:flex">
        <span
          className={cn(
            'h-1.5 w-1.5 rounded-full',
            s.dirty ? 'bg-warning' : 'bg-success'
          )}
        />
        <span className={s.dirty ? 'text-warning font-medium' : 'text-fg-muted'}>
          {s.dirty
            ? s.isBuiltinProfile
              ? '内置模板已修改 · Ctrl+S 自动保存为分支'
              : '有未保存更改 (Ctrl+S)'
            : s.isBuiltinProfile
            ? '内置只读模板'
            : '分支已同步'}
        </span>
      </div>

      {/* Right: task status + temp drawer trigger */}
      <div className="flex shrink-0 items-center gap-2">
        {latestTask ? (
          <button
            type="button"
            onClick={() => {
              s.setSelectedTaskId(latestTask.id);
              s.setActiveView('tasks');
            }}
            className="flex max-w-[300px] items-center gap-1.5 truncate rounded-[4px] px-1.5 py-0.5 hover:bg-hover hover:text-fg cursor-pointer"
            title={latestTask.lastLine || latestTask.label}
          >
            {latestTask.status === 'running' ? (
              <Loader2 className="h-3 w-3 shrink-0 animate-spin text-primary" />
            ) : latestTask.status === 'completed' ? (
              <CheckCircle2 className="h-3 w-3 shrink-0 text-success" />
            ) : latestTask.status === 'failed' ? (
              <XCircle className="h-3 w-3 shrink-0 text-danger" />
            ) : (
              <Circle className="h-3 w-3 shrink-0 text-warning" />
            )}
            <span className="truncate font-medium">{latestTask.label}</span>
            {latestTask.lastLine && (
              <span className="hidden truncate text-fg-muted md:inline">
                · {latestTask.lastLine}
              </span>
            )}
          </button>
        ) : (
          <span className="text-fg-muted">就绪</span>
        )}
        <button
          type="button"
          onClick={() => s.setTempLogDrawerOpen(!s.tempLogDrawerOpen)}
          title="临时日志抽屉 (Ctrl+J)"
          className={cn(
            'flex items-center gap-1 rounded-[4px] px-1.5 py-0.5 cursor-pointer transition-colors',
            s.tempLogDrawerOpen
              ? 'bg-primary-soft text-primary font-medium'
              : 'text-fg-muted hover:bg-hover hover:text-fg'
          )}
        >
          <Terminal className="h-3 w-3" strokeWidth={1.75} />
          <span>日志</span>
        </button>
      </div>
    </div>
  );
}
