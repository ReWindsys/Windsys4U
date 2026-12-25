import * as React from 'react';
import { AlertTriangle, CheckCircle2, Info, XCircle, Copy, Check } from 'lucide-react';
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
  htmlFor,
  help,
  description,
  error,
  children,
  className,
}: {
  label: string;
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
        <HelpTip help={help} />
      </div>
      {children}
      {description && !error && <p className="text-[11.5px] text-fg-muted">{description}</p>}
      {error && <p className="text-[11.5px] text-danger">{error}</p>}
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
  if (!items.length) return null;
  return (
    <div
      aria-live="polite"
      className="pointer-events-none fixed bottom-9 right-4 z-[60] flex flex-col gap-2"
    >
      {items.map((t) => {
        const toneCls =
          t.tone === 'success'
            ? 'border-success/45'
            : t.tone === 'warning'
            ? 'border-warning/45'
            : t.tone === 'danger'
            ? 'border-danger/45'
            : 'border-border-strong';
        const Icon =
          t.tone === 'success'
            ? CheckCircle2
            : t.tone === 'warning'
            ? AlertTriangle
            : t.tone === 'danger'
            ? XCircle
            : Info;
        const iconCls =
          t.tone === 'success'
            ? 'text-success'
            : t.tone === 'warning'
            ? 'text-warning'
            : t.tone === 'danger'
            ? 'text-danger'
            : 'text-primary';

        return (
          <div
            key={t.id}
            onClick={() => onDismiss(t.id)}
            className={cn(
              'popover-shadow animate-drawer-up pointer-events-auto flex max-w-[380px] items-center gap-2 rounded-[8px] border bg-elevated px-3 py-2 text-[12.5px] font-medium text-fg cursor-pointer',
              toneCls
            )}
          >
            <Icon className={cn('h-4 w-4 shrink-0', iconCls)} strokeWidth={1.75} />
            <span className="min-w-0 break-words">{t.message}</span>
          </div>
        );
      })}
    </div>
  );
}
