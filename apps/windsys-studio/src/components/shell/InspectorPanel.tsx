import * as React from 'react';
import { X, Info } from 'lucide-react';
import { cn } from '../../lib/utils';
import { Button } from '../ui';

export function InspectorPanel({
  open,
  title = '详情检查器',
  onClose,
  children,
  wide = false,
}: {
  open: boolean;
  title?: string;
  onClose?: () => void;
  children: React.ReactNode;
  wide?: boolean;
}) {
  const [isNarrow, setIsNarrow] = React.useState(() =>
    typeof window !== 'undefined' ? window.innerWidth < 1120 : false
  );
  const [narrowOpen, setNarrowOpen] = React.useState(false);

  React.useEffect(() => {
    const mq = window.matchMedia('(max-width: 1119px)');
    const sync = () => {
      setIsNarrow(mq.matches);
      if (mq.matches) setNarrowOpen(false);
    };
    mq.addEventListener('change', sync);
    return () => mq.removeEventListener('change', sync);
  }, []);

  // Sync manual toggle clicks from header while narrow without forcing overlay open on resize
  const prevOpenRef = React.useRef(open);
  React.useEffect(() => {
    if (isNarrow && prevOpenRef.current !== open) {
      setNarrowOpen(open);
    }
    prevOpenRef.current = open;
  }, [isNarrow, open]);

  const effectiveOpen = isNarrow ? narrowOpen : open;
  if (!effectiveOpen) return null;

  const handleClose = () => {
    if (isNarrow) setNarrowOpen(false);
    onClose?.();
  };

  return (
    <>
      {/* Overlay backdrop visible only on narrow viewports (< 1120px) */}
      <div
        onClick={handleClose}
        className="fixed inset-0 z-30 bg-black/35 min-[1120px]:hidden"
        aria-hidden="true"
      />
      <aside
        aria-label={title}
        className={cn(
          'animate-fade-in flex flex-col border-l border-border bg-surface',
          'max-[1119px]:fixed max-[1119px]:inset-y-0 max-[1119px]:right-0 max-[1119px]:z-40 max-[1119px]:w-[min(340px,88vw)] max-[1119px]:shadow-2xl',
          wide
            ? 'min-[1120px]:w-[clamp(340px,38%,460px)] min-[1120px]:shrink-0'
            : 'min-[1120px]:w-[320px] min-[1120px]:shrink-0'
        )}
      >
        <div className="flex h-10 shrink-0 items-center justify-between border-b border-border px-3.5">
          <span className="truncate text-[12px] font-semibold text-fg-secondary">{title}</span>
          {onClose && (
            <Button
              size="icon"
              variant="ghost"
              aria-label="关闭详情检查器"
              onClick={handleClose}
              className="h-6 w-6"
            >
              <X className="h-3.5 w-3.5" strokeWidth={1.75} />
            </Button>
          )}
        </div>
        <div className="flex-1 overflow-y-auto p-3.5">
          {children || (
            <div className="flex h-full flex-col items-center justify-center gap-2 text-center text-fg-muted">
              <Info className="h-6 w-6 opacity-50" strokeWidth={1.5} />
              <span className="text-[12px]">在左侧列表中选中任意条目以查看详细说明与快捷操作。</span>
            </div>
          )}
        </div>
      </aside>
    </>
  );
}
