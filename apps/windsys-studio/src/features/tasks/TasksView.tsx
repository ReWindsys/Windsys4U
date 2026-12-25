import * as React from 'react';
import {
  CheckCircle2,
  XCircle,
  Loader2,
  Square,
  Copy,
  Trash2,
  Terminal,
  Circle,
} from 'lucide-react';
import { useStudio } from '../../store/studioStore';
import { cn, copyToClipboard, formatDuration, formatTime } from '../../lib/utils';
import { WorkspaceHeader } from '../../components/shell/WorkspaceHeader';
import {
  Badge,
  Button,
  ContextMenu,
  ContextMenuContent,
  ContextMenuItem,
  ContextMenuSeparator,
  ContextMenuTrigger,
  EmptyState,
  SearchInput,
  SegmentedTabsList,
  SegmentedTabsTrigger,
  Switch,
  Tabs,
} from '../../components/ui';

export function TasksView() {
  const s = useStudio();
  const [streamFilter, setStreamFilter] = React.useState<'all' | 'stdout' | 'stderr' | 'system'>('all');
  const [query, setQuery] = React.useState('');
  const [autoScroll, setAutoScroll] = React.useState(true);
  const logBoxRef = React.useRef<HTMLDivElement>(null);

  const selected =
    s.tasks.find((t) => t.id === s.selectedTaskId) || s.tasks[0] || null;

  const filteredLines = React.useMemo(() => {
    if (!selected) return [];
    const q = query.trim().toLowerCase();
    return selected.lines.filter((ln) => {
      if (streamFilter !== 'all' && ln.stream !== streamFilter) return false;
      if (q && !ln.line.toLowerCase().includes(q)) return false;
      return true;
    });
  }, [selected, streamFilter, query]);

  React.useEffect(() => {
    if (autoScroll && logBoxRef.current) {
      logBoxRef.current.scrollTop = logBoxRef.current.scrollHeight;
    }
  }, [autoScroll, filteredLines.length]);

  const handleCopyAll = async () => {
    const txt = filteredLines.map((l) => l.line).join('\n');
    const ok = await copyToClipboard(txt);
    s.notify(ok ? `已复制 ${filteredLines.length} 行日志` : '复制失败', ok ? 'success' : 'danger');
  };

  return (
    <div className="flex h-full min-h-0 flex-col">
      <WorkspaceHeader
        title="任务与日志"
        badge={
          s.activeTaskId ? (
            <Badge variant="primary">运行中</Badge>
          ) : (
            <Badge variant="neutral">{s.tasks.length} 条记录</Badge>
          )
        }
        actions={
          selected && (
            <>
              {selected.status === 'running' && selected.kind !== 'scan_image' && (
                <Button size="sm" variant="danger" onClick={() => s.cancelTask(selected.id)}>
                  <Square className="h-3 w-3 fill-current" />
                  中止任务
                </Button>
              )}
              <Button size="sm" variant="secondary" onClick={handleCopyAll}>
                <Copy className="h-3.5 w-3.5" />
                复制全部
              </Button>
              <Button size="sm" variant="ghost" onClick={() => s.clearTaskLogs(selected.id)}>
                <Trash2 className="h-3.5 w-3.5" />
                清空
              </Button>
            </>
          )
        }
      />

      <div className="flex min-h-0 flex-1 overflow-hidden">
        {/* Left task history list */}
        <div className="flex w-[240px] shrink-0 flex-col border-r border-border bg-shell/40">
          <div className="border-b border-border px-3 py-2 text-[11px] font-semibold uppercase tracking-[0.04em] text-fg-muted">
            会话任务历史
          </div>
          <div className="flex-1 overflow-y-auto p-1.5">
            {s.tasks.length === 0 ? (
              <div className="px-2 py-6 text-center text-[12px] text-fg-muted">
                尚未执行任务
              </div>
            ) : (
              s.tasks.map((t) => {
                const active = selected?.id === t.id;
                const dur = t.endedAt ? formatDuration(t.endedAt - t.startedAt) : '进行中';
                return (
                  <button
                    key={t.id}
                    type="button"
                    onClick={() => s.setSelectedTaskId(t.id)}
                    className={cn(
                      'mb-0.5 flex w-full flex-col gap-0.5 rounded-[6px] px-2.5 py-2 text-left cursor-pointer transition-colors',
                      active ? 'bg-primary-soft text-fg' : 'hover:bg-hover text-fg-secondary'
                    )}
                  >
                    <div className="flex items-center gap-1.5">
                      {t.status === 'running' ? (
                        <Loader2 className="h-3.5 w-3.5 shrink-0 animate-spin text-primary" />
                      ) : t.status === 'completed' ? (
                        <CheckCircle2 className="h-3.5 w-3.5 shrink-0 text-success" />
                      ) : t.status === 'failed' ? (
                        <XCircle className="h-3.5 w-3.5 shrink-0 text-danger" />
                      ) : (
                        <Circle className="h-3.5 w-3.5 shrink-0 text-warning" />
                      )}
                      <span className={cn('truncate text-[12.5px]', active ? 'font-semibold' : 'font-medium')}>
                        {t.label}
                      </span>
                    </div>
                    <div className="flex items-center justify-between pl-5 text-[10.5px] text-fg-muted tabular-nums">
                      <span>{formatTime(t.startedAt)}</span>
                      <span>{dur}</span>
                    </div>
                  </button>
                );
              })
            )}
          </div>
        </div>

        {/* Right full-height console */}
        <div className="flex min-w-0 flex-1 flex-col">
          <div className="flex min-h-[44px] shrink-0 flex-wrap items-center justify-between gap-2 border-b border-border bg-surface px-3 py-1.5">
            <Tabs value={streamFilter} onValueChange={(v) => setStreamFilter(v as typeof streamFilter)}>
              <SegmentedTabsList>
                <SegmentedTabsTrigger value="all">全部</SegmentedTabsTrigger>
                <SegmentedTabsTrigger value="stdout">标准输出</SegmentedTabsTrigger>
                <SegmentedTabsTrigger value="stderr">错误 (stderr)</SegmentedTabsTrigger>
                <SegmentedTabsTrigger value="system">系统事件</SegmentedTabsTrigger>
              </SegmentedTabsList>
            </Tabs>

            <div className="flex items-center gap-3">
              <SearchInput
                value={query}
                onChange={setQuery}
                placeholder="筛选日志关键词…"
                className="w-[200px]"
              />
              <label className="flex items-center gap-1.5 text-[12px] text-fg-secondary cursor-pointer">
                <Switch checked={autoScroll} onCheckedChange={setAutoScroll} />
                自动滚底
              </label>
            </div>
          </div>

          {!selected ? (
            <div className="flex flex-1 items-center justify-center p-6">
              <EmptyState
                icon={<Terminal className="h-8 w-8" strokeWidth={1.5} />}
                title="暂无运行记录"
                description="在步骤 1 扫描源镜像，或在步骤 5 检查更新、在线更新与重打包工具箱后，这里会实时汇聚完整日志。"
              />
            </div>
          ) : (
            <ContextMenu>
              <ContextMenuTrigger asChild>
                <div
                  ref={logBoxRef}
                  role="log"
                  aria-live="polite"
                  className="selectable flex-1 overflow-y-auto bg-terminal-bg px-4 py-3 font-mono text-[12px] leading-[1.55] text-terminal-fg"
                >
                  {filteredLines.length === 0 ? (
                    <div className="text-fg-muted">当前筛选条件下没有日志行。</div>
                  ) : (
                    filteredLines.map((ln, i) => (
                      <div
                        key={i}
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
              </ContextMenuTrigger>
              <ContextMenuContent>
                <ContextMenuItem
                  onSelect={() => {
                    const sel = window.getSelection()?.toString() || '';
                    if (sel) copyToClipboard(sel);
                    else handleCopyAll();
                  }}
                >
                  <Copy className="h-3.5 w-3.5" />
                  复制选中文本 / 全部
                </ContextMenuItem>
                <ContextMenuItem onSelect={handleCopyAll}>
                  <Copy className="h-3.5 w-3.5" />
                  复制全部可见日志
                </ContextMenuItem>
                <ContextMenuSeparator />
                <ContextMenuItem onSelect={() => setStreamFilter('stderr')}>
                  仅看错误 (stderr)
                </ContextMenuItem>
                <ContextMenuItem onSelect={() => setStreamFilter('all')}>
                  显示全部级别
                </ContextMenuItem>
                <ContextMenuSeparator />
                <ContextMenuItem danger onSelect={() => s.clearTaskLogs(selected.id)}>
                  <Trash2 className="h-3.5 w-3.5" />
                  清空当前任务日志
                </ContextMenuItem>
              </ContextMenuContent>
            </ContextMenu>
          )}
        </div>
      </div>
    </div>
  );
}
