import * as React from 'react';
import { AlertTriangle, CheckCircle2, Info, XCircle, Copy, Check, X } from 'lucide-react';
import type { OptionHelpItem, ToastItem } from '../../types';
import { cn, copyToClipboard } from '../../lib/utils';
import { HelpTip } from './Popover';

export function AlertBanner({
  tone = 'info',
  title,
  children,
  action,
  className,
}: {
  tone?: 'info' | 'success' | 'warning' | 'danger';
  title?: string;
  children: React.ReactNode;
  action?: React.ReactNode;
  className?: string;
}) {
  const Icon =
    tone === 'success'
      ? CheckCircle2
      : tone === 'warning'
      ? AlertTriangle
      : tone === 'danger'
      ? XCircle
      : Info;
  const toneCls = {
    info: 'border-info/30 bg-info-soft text-fg',
    success: 'border-success/30 bg-success-soft text-fg',
    warning: 'border-warning/35 bg-warning-soft text-fg',
    danger: 'border-danger/35 bg-danger-soft text-fg',
  }[tone];
  const iconCls = {
    info: 'text-info',
    success: 'text-success',
    warning: 'text-warning',
    danger: 'text-danger',
  }[tone];

  return (
    <div
      role={tone === 'danger' || tone === 'warning' ? 'alert' : 'status'}
      className={cn(
        'flex items-start gap-2.5 rounded-[8px] border px-3 py-2.5 text-[12.5px] leading-snug',
        toneCls,
        className
      )}
    >
      <Icon className={cn('mt-0.5 h-4 w-4 shrink-0', iconCls)} strokeWidth={1.75} />
      <div className="min-w-0 flex-1">
        {title && <span className="font-semibold mr-1">{title}</span>}
        <span className="text-fg-secondary">{children}</span>
      </div>
      {action && <div className="shrink-0">{action}</div>}
    </div>
  );
}

export function KpiTile({
  label,
  value,
  sub,
  tone = 'neutral',
}: {
  label: string;
  value: string;
  sub?: string;
  tone?: 'neutral' | 'primary' | 'success';
}) {
  const valCls =
    tone === 'primary' ? 'text-primary' : tone === 'success' ? 'text-success' : 'text-fg';
  return (
    <div className="flex flex-col gap-0.5 rounded-[8px] border border-border bg-surface px-3.5 py-2.5 min-w-0">
      <span className="text-[11px] font-medium text-fg-muted">{label}</span>
      <strong className={cn('truncate text-[14.5px] font-semibold tabular-nums', valCls)}>
        {value}
      </strong>
      {sub && <span className="truncate text-[11.5px] text-fg-secondary tabular-nums">{sub}</span>}
    </div>
  );
}

export function EmptyState({
  icon,
  title,
  description,
  action,
  className,
}: {
  icon: React.ReactNode;
  title: string;
  description?: string;
  action?: React.ReactNode;
  className?: string;
}) {
  return (
    <div
      className={cn(
        'flex flex-col items-center justify-center gap-2 rounded-[8px] border border-dashed border-border-strong bg-subtle/50 px-6 py-10 text-center',
        className
      )}
    >
      <div className="text-fg-muted">{icon}</div>
      <div className="text-[13px] font-semibold text-fg">{title}</div>
      {description && <p className="max-w-[340px] text-[12px] text-fg-secondary">{description}</p>}
      {action && <div className="mt-2">{action}</div>}
    </div>
  );
}

export function ProgressBar({ active = true, className }: { active?: boolean; className?: string }) {
  if (!active) return null;
  return (
    <div className={cn('relative h-[2px] w-full overflow-hidden rounded-full bg-primary-soft', className)}>
      <div className="animate-indeterminate h-full w-1/3 rounded-full bg-primary" />
    </div>
  );
}

export function CodeBlock({
  code,
  className,
  maxHeight = '280px',
  copyLabel = '复制',
}: {
  code: string;
  className?: string;
  maxHeight?: string;
  copyLabel?: string;
}) {
  const [copied, setCopied] = React.useState(false);
  const handleCopy = async () => {
    const ok = await copyToClipboard(code);
    if (ok) {
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1500);
    }
  };
  return (
    <div className={cn('overflow-hidden rounded-[8px] border border-border bg-terminal-bg text-terminal-fg', className)}>
      <div className="flex items-center justify-end border-b border-white/10 bg-white/[0.03] px-2.5 py-1.5">
        <button
          type="button"
          onClick={handleCopy}
          className="inline-flex h-6 items-center gap-1 rounded-[5px] border border-white/15 bg-white/10 px-2 text-[11px] font-medium text-white/90 hover:bg-white/20 cursor-pointer transition-colors"
        >
          {copied ? <Check className="h-3 w-3 text-emerald-400" /> : <Copy className="h-3 w-3" />}
          {copied ? '已复制' : copyLabel}
        </button>
      </div>
      <pre
        style={{ maxHeight }}
        className="overflow-auto p-3 text-[12px] leading-relaxed font-mono whitespace-pre-wrap break-all"
      >
        <code>{code}</code>
      </pre>
    </div>
  );
}

export function FormField({
  label,
  labelExtra,
  htmlFor,
  help,
  description,
  error,
  children,
  className,
}: {
  label: string;
  labelExtra?: React.ReactNode;
  htmlFor?: string;
  help?: Partial<OptionHelpItem>;
  description?: string;
  error?: string;
  children: React.ReactNode;
  className?: string;
}) {
  return (
    <div className={cn('flex flex-col gap-1.5 min-w-0', className)}>
      <div className="flex items-center gap-1.5">
        <label htmlFor={htmlFor} className="text-[12px] font-medium text-fg-secondary">
          {label}
        </label>
        {labelExtra}
        <HelpTip help={help} />
      </div>
      {children}
      {description && !error && <p className="text-[11.5px] text-fg-muted">{description}</p>}
      {error && <p className="text-[11.5px] text-danger">{error}</p>}
    </div>
  );
}

function ToastCard({
  item,
  onDismiss,
  closeButtonRef,
}: {
  item: ToastItem;
  onDismiss: (id: string, fromUser?: boolean) => void;
  closeButtonRef: (el: HTMLButtonElement | null) => void;
}) {
  const [paused, setPaused] = React.useState(false);
  const timerRef = React.useRef<number | null>(null);
  const duration = item.durationMs ?? 2800;

  React.useEffect(() => {
    if (paused) {
      if (timerRef.current !== null) {
        window.clearTimeout(timerRef.current);
        timerRef.current = null;
      }
      return;
    }
    timerRef.current = window.setTimeout(() => {
      timerRef.current = null;
      onDismiss(item.id, false);
    }, duration);
    return () => {
      if (timerRef.current !== null) {
        window.clearTimeout(timerRef.current);
        timerRef.current = null;
      }
    };
  }, [duration, item.id, onDismiss, paused]);

  const toneCls =
    item.tone === 'success'
      ? 'border-success/45'
      : item.tone === 'warning'
      ? 'border-warning/45'
      : item.tone === 'danger'
      ? 'border-danger/45'
      : 'border-border-strong';
  const Icon =
    item.tone === 'success'
      ? CheckCircle2
      : item.tone === 'warning'
      ? AlertTriangle
      : item.tone === 'danger'
      ? XCircle
      : Info;
  const iconCls =
    item.tone === 'success'
      ? 'text-success'
      : item.tone === 'warning'
      ? 'text-warning'
      : item.tone === 'danger'
      ? 'text-danger'
      : 'text-primary';

  return (
    <div
      onMouseEnter={() => setPaused(true)}
      onMouseLeave={() => setPaused(false)}
      onFocusCapture={() => setPaused(true)}
      onBlurCapture={(e) => {
        if (!e.currentTarget.contains(e.relatedTarget as Node | null)) {
          setPaused(false);
        }
      }}
      className={cn(
        'popover-shadow animate-drawer-up pointer-events-auto flex max-w-[min(390px,calc(100vw-2rem))] items-start gap-2 rounded-[8px] border bg-elevated px-3 py-2 text-[12.5px] text-fg',
        toneCls
      )}
    >
      <Icon className={cn('mt-0.5 h-4 w-4 shrink-0', iconCls)} strokeWidth={1.75} />
      <div className="min-w-0 flex-1 break-words font-medium leading-snug">
        {item.message}
        {item.action && (
          <button
            type="button"
            onClick={() => {
              item.action?.onClick();
              onDismiss(item.id, true);
            }}
            className="ml-2 inline-flex items-center rounded-[4px] border border-border-strong bg-subtle px-1.5 py-0.5 text-[11px] font-medium text-primary hover:bg-hover cursor-pointer align-middle"
          >
            {item.action.label}
          </button>
        )}
      </div>
      <button
        ref={closeButtonRef}
        type="button"
        aria-label="关闭提示"
        onClick={() => onDismiss(item.id, true)}
        className="mt-0.5 flex h-5 w-5 shrink-0 items-center justify-center rounded-[4px] text-fg-muted hover:bg-hover hover:text-fg cursor-pointer"
      >
        <X className="h-3.5 w-3.5" strokeWidth={1.75} />
      </button>
    </div>
  );
}

export function ToastStack({
  items,
  onDismiss,
}: {
  items: ToastItem[];
  onDismiss: (id: string) => void;
}) {
  const hostRef = React.useRef<HTMLDivElement | null>(null);
  const closeRefs = React.useRef<Record<string, HTMLButtonElement | null>>({});
  const lastAnnouncedIdRef = React.useRef<string | null>(null);
  const [liveText, setLiveText] = React.useState('');
  const supportsPopover = React.useMemo(
    () => typeof HTMLElement !== 'undefined' && 'popover' in HTMLElement.prototype,
    []
  );

  React.useEffect(() => {
    const el = hostRef.current as (HTMLDivElement & { showPopover?: () => void; hidePopover?: () => void }) | null;
    if (!supportsPopover || !el) return;
    try {
      if (items.length > 0) {
        if (!el.matches(':popover-open')) {
          el.showPopover?.();
        }
      } else if (el.matches(':popover-open')) {
        el.hidePopover?.();
      }
    } catch {
      // Ignore WebView transition edge cases when toggling manual popover
    }
  }, [items.length, supportsPopover]);

  React.useEffect(() => {
    const newest = items[items.length - 1];
    if (!newest || newest.id === lastAnnouncedIdRef.current) return;
    lastAnnouncedIdRef.current = newest.id;
    const announcement = newest.action ? `${newest.message}，有可用操作` : newest.message;
    const docWithNotify = document as Document & { ariaNotify?: (msg: string) => void };
    if (typeof docWithNotify.ariaNotify === 'function') {
      try {
        docWithNotify.ariaNotify(announcement);
        return;
      } catch {
        // Fallback to ARIA live region below
      }
    }
    setLiveText('');
    const raf = window.requestAnimationFrame(() => setLiveText(announcement));
    return () => window.cancelAnimationFrame(raf);
  }, [items]);

  const handleDismiss = React.useCallback(
    (id: string, fromUser = false) => {
      if (fromUser) {
        const idx = items.findIndex((it) => it.id === id);
        const curBtn = closeRefs.current[id];
        const hadFocus = Boolean(curBtn && curBtn.closest('div')?.contains(document.activeElement));
        if (hadFocus) {
          const nextItem = items[idx + 1] ?? items[idx - 1];
          if (nextItem) {
            window.requestAnimationFrame(() => {
              closeRefs.current[nextItem.id]?.focus();
            });
          }
        }
      }
      onDismiss(id);
    },
    [items, onDismiss]
  );

  return (
    <div role="region" aria-label="通知提示">
      <div className="sr-only" aria-live="polite" aria-atomic="true">
        {liveText}
      </div>
      <div
        ref={hostRef}
        {...(supportsPopover ? ({ popover: 'manual' } as Record<string, string>) : {})}
        className={cn(
          'pointer-events-none fixed inset-auto bottom-9 right-4 z-[60] m-0 max-w-[calc(100vw-2rem)] overflow-visible border-0 bg-transparent p-0',
          !supportsPopover && items.length === 0 && 'hidden'
        )}
      >
        {items.length > 0 && (
          <div className="flex flex-col items-end gap-2">
            {items.map((t) => (
              <ToastCard
                key={t.id}
                item={t}
                onDismiss={handleDismiss}
                closeButtonRef={(el) => {
                  closeRefs.current[t.id] = el;
                }}
              />
            ))}
          </div>
        )}
      </div>
    </div>
  );
}
