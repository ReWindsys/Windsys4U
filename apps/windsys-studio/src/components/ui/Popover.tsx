import * as React from 'react';
import * as PopoverPrimitive from '@radix-ui/react-popover';
import { HelpCircle } from 'lucide-react';
import type { OptionHelpItem } from '../../types';
import { cn } from '../../lib/utils';

export const Popover = PopoverPrimitive.Root;
export const PopoverTrigger = PopoverPrimitive.Trigger;

export const PopoverContent = React.forwardRef<
  React.ComponentRef<typeof PopoverPrimitive.Content>,
  React.ComponentPropsWithoutRef<typeof PopoverPrimitive.Content>
>(({ className, align = 'center', sideOffset = 6, ...props }, ref) => (
  <PopoverPrimitive.Portal>
    <PopoverPrimitive.Content
      ref={ref}
      align={align}
      sideOffset={sideOffset}
      className={cn(
        'popover-shadow animate-fade-in z-50 w-[min(340px,88vw)] rounded-[8px] border border-border-strong bg-elevated p-3 text-[12px] leading-relaxed text-fg outline-none',
        className
      )}
      {...props}
    />
  </PopoverPrimitive.Portal>
));
PopoverContent.displayName = 'PopoverContent';

export function HelpTip({ help }: { help?: Partial<OptionHelpItem> }) {
  if (!help || (!help.what && !help.recommended && !help.notes)) return null;
  return (
    <Popover>
      <PopoverTrigger asChild>
        <button
          type="button"
          aria-label={`查看「${help.title || '选项'}」说明`}
          className="inline-flex h-4 w-4 shrink-0 items-center justify-center rounded-full text-fg-muted hover:bg-hover hover:text-primary cursor-pointer transition-colors duration-120"
        >
          <HelpCircle className="h-3.5 w-3.5" strokeWidth={1.75} />
        </button>
      </PopoverTrigger>
      <PopoverContent align="start">
        {help.title && (
          <div className="mb-1.5 text-[12.5px] font-semibold text-primary">{help.title}</div>
        )}
        {help.what && (
          <p className="mb-1.5 text-fg-secondary">
            <strong className="font-semibold text-fg">这是什么：</strong>
            {help.what}
          </p>
        )}
        {help.recommended && (
          <p className="mb-1.5 text-fg-secondary">
            <strong className="font-semibold text-fg">推荐设置：</strong>
            {help.recommended}
          </p>
        )}
        {help.notes && (
          <p className="text-fg-secondary">
            <strong className="font-semibold text-fg">注意事项：</strong>
            {help.notes}
          </p>
        )}
      </PopoverContent>
    </Popover>
  );
}
