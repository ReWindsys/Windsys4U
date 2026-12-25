import * as React from 'react';
import { Maximize2, X, Trash2, Square } from 'lucide-react';
import { useStudio } from '../../store/studioStore';
import { cn } from '../../lib/utils';
import { Badge, Button } from '../ui';

export function TempLogDrawer() {
  const s = useStudio();
  const scrollRef = React.useRef<HTMLDivElement>(null);
  const task =
    s.tasks.find((t) => t.id === s.selectedTaskId) ||
    s.tasks.find((t) => t.status === 'running') ||
    s.tasks[0];

  React.useEffect(() => {
    if (s.tempLogDrawerOpen && scrollRef.current) {
      scrollRef.current.scrollTop = scrollRef.current.scrollHeight;
    }
  }, [s.tempLogDrawerOpen, task?.lines.length]);

  if (!s.tempLogDrawerOpen || s.activeView === 'tasks') return null;

  return (
    <section
      aria-label="临时日志抽屉"
      className="animate-drawer-up flex h-[230px] shrink-0 flex-col border-t border-border-strong bg-surface"
    >
      <div className="flex h-8 shrink-0 items-center justify-between gap-2 border-b border-border bg-shell px-3">
        <div className="flex min-w-0 items-center gap-2">
          <span className="text-[11.5px] font-semibold text-fg">实时日志预览</span>
          {task && (
            <>
              <span className="truncate text-[11.5px] text-fg-secondary">{task.label}</span>
              <Badge
                variant={
                  task.status === 'running'
                    ? 'primary'
                    : task.status === 'completed'
                    ? 'success'
                    : task.status === 'failed'
                    ? 'danger'
                    : 'warning'
                }
              >
                {task.status === 'running'
                  ? '运行中'
                  : task.status === 'completed'
                  ? '已完成'
                  : task.status === 'failed'
                  ? `失败 (${task.exitCode ?? '?'})`
                  : '已中止'}
              </Badge>
            </>
          )}
        </div>
        <div className="flex items-center gap-1">
          {task && task.status === 'running' && task.kind !== 'scan_image' && (
            <Button
              size="sm"
              variant="danger"
              onClick={() => s.cancelTask(task.id)}
              className="h-6 px-2 text-[11px]"
            >
              <Square className="h-2.5 w-2.5 fill-current" />
              中止
            </Button>
          )}
          {task && (
            <Button
              size="icon"
              variant="ghost"
              aria-label="清空日志"
              title="清空当前日志"
              onClick={() => s.clearTaskLogs(task.id)}
              className="h-6 w-6"
            >
              <Trash2 className="h-3.5 w-3.5" />
            </Button>
          )}
          <Button
            size="sm"
            variant="ghost"
            onClick={() => {
              if (task) s.setSelectedTaskId(task.id);
              s.setTempLogDrawerOpen(false);
              s.setActiveView('tasks');
            }}
            className="h-6 px-2 text-[11px]"
          >
            <Maximize2 className="h-3 w-3" />
            全屏日志
          </Button>
          <Button
            size="icon"
            variant="ghost"
            aria-label="关闭临时日志抽屉"
            onClick={() => s.setTempLogDrawerOpen(false)}
            className="h-6 w-6"
          >
            <X className="h-3.5 w-3.5" />
          </Button>
        </div>
      </div>

      <div
        ref={scrollRef}
        role="log"
        aria-live="polite"
        className="selectable flex-1 overflow-y-auto bg-terminal-bg px-3 py-2 font-mono text-[11.5px] leading-relaxed text-terminal-fg"
      >
        {!task || task.lines.length === 0 ? (
          <div className="text-fg-muted">暂无日志输出。</div>
        ) : (
          task.lines.map((ln, idx) => (
            <div
              key={idx}
              className={cn(
                'whitespace-pre-wrap break-words',
                ln.stream === 'stderr' && 'text-red-300',
                ln.stream === 'system' && 'text-sky-300 font-medium'
              )}
            >
              {ln.line}
            </div>
          ))
        )}
      </div>
    </section>
  );
}
