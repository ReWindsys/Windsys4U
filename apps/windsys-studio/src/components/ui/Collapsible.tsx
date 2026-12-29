import * as React from 'react';
import * as CollapsiblePrimitive from '@radix-ui/react-collapsible';
import { ChevronRight } from 'lucide-react';
import { cn } from '../../lib/utils';

export const Collapsible = CollapsiblePrimitive.Root;
export const CollapsibleTrigger = CollapsiblePrimitive.Trigger;
export const CollapsibleContent = CollapsiblePrimitive.Content;

export function CollapsibleGroup({
  title,
  count,
  defaultOpen = true,
  open: controlledOpen,
  onOpenChange,
  extra,
  children,
  className,
}: {
  title: string;
  count?: number;
  defaultOpen?: boolean;
  open?: boolean;
  onOpenChange?: (open: boolean) => void;
  extra?: React.ReactNode;
  children: React.ReactNode;
  className?: string;
}) {
  const [internalOpen, setInternalOpen] = React.useState(defaultOpen);
  const open = controlledOpen !== undefined ? controlledOpen : internalOpen;
  const setOpen = (next: boolean) => {
    if (controlledOpen === undefined) setInternalOpen(next);
    onOpenChange?.(next);
  };
  return (
    <Collapsible open={open} onOpenChange={setOpen} className={cn('min-w-0 shrink-0', className)}>
      <div className="flex items-center justify-between gap-2 px-3 py-1.5 bg-subtle border-y border-border first:border-t-0">
        <CollapsibleTrigger className="flex items-center gap-1.5 text-[11.5px] font-semibold uppercase tracking-[0.03em] text-fg-secondary hover:text-fg cursor-pointer">
          <ChevronRight
            className={cn(
              'h-3.5 w-3.5 shrink-0 text-fg-muted transition-transform duration-160 ease-[cubic-bezier(0.2,0,0,1)]',
              open && 'rotate-90'
            )}
            strokeWidth={2}
          />
          <span>{title}</span>
          {typeof count === 'number' && (
            <span className="ml-1 rounded-full bg-hover px-1.5 py-px text-[10.5px] font-medium text-fg-muted tabular-nums">
              {count}
            </span>
          )}
        </CollapsibleTrigger>
        {extra}
      </div>
      <CollapsibleContent>{children}</CollapsibleContent>
    </Collapsible>
  );
}
