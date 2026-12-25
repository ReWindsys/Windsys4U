import * as React from 'react';
import { FolderOpen, Search, X } from 'lucide-react';
import { cn } from '../../lib/utils';
import { Button } from './Button';

export const Input = React.forwardRef<
  HTMLInputElement,
  React.InputHTMLAttributes<HTMLInputElement>
>(({ className, ...props }, ref) => (
  <input
    ref={ref}
    className={cn(
      'h-8 w-full min-w-0 rounded-[6px] border border-border bg-subtle px-2.5 text-[13px] text-fg placeholder:text-fg-muted transition-colors duration-120 hover:border-border-strong focus:border-primary focus:outline-none focus-visible:outline-2 focus-visible:outline-primary focus-visible:outline-offset-0 disabled:opacity-50 aria-[invalid=true]:border-danger',
      className
    )}
    {...props}
  />
));
Input.displayName = 'Input';

export const Textarea = React.forwardRef<
  HTMLTextAreaElement,
  React.TextareaHTMLAttributes<HTMLTextAreaElement>
>(({ className, ...props }, ref) => (
  <textarea
    ref={ref}
    className={cn(
      'w-full min-w-0 resize-y rounded-[6px] border border-border bg-subtle px-2.5 py-2 text-[12.5px] leading-relaxed text-fg placeholder:text-fg-muted transition-colors duration-120 hover:border-border-strong focus:border-primary focus:outline-none disabled:opacity-50',
      className
    )}
    {...props}
  />
));
Textarea.displayName = 'Textarea';

export interface SearchInputProps
  extends Omit<React.InputHTMLAttributes<HTMLInputElement>, 'onChange'> {
  value: string;
  onChange: (value: string) => void;
}

export const SearchInput = React.forwardRef<HTMLInputElement, SearchInputProps>(
  ({ className, value, onChange, placeholder = '搜索…', ...props }, ref) => (
    <div className={cn('relative flex items-center min-w-0', className)}>
      <Search className="pointer-events-none absolute left-2.5 h-3.5 w-3.5 text-fg-muted" strokeWidth={1.75} />
      <input
        ref={ref}
        type="search"
        value={value}
        onChange={(e) => onChange(e.target.value)}
        placeholder={placeholder}
        className="h-8 w-full min-w-0 rounded-[6px] border border-border bg-subtle pl-8 pr-7 text-[12.5px] text-fg placeholder:text-fg-muted transition-colors duration-120 hover:border-border-strong focus:border-primary focus:outline-none [&::-webkit-search-cancel-button]:hidden"
        {...props}
      />
      {value && (
        <button
          type="button"
          onClick={() => onChange('')}
          aria-label="清除搜索"
          className="absolute right-1.5 flex h-5 w-5 items-center justify-center rounded-[4px] text-fg-muted hover:bg-hover hover:text-fg cursor-pointer"
        >
          <X className="h-3 w-3" strokeWidth={2} />
        </button>
      )}
    </div>
  )
);
SearchInput.displayName = 'SearchInput';

export interface PathInputProps {
  id?: string;
  value: string;
  onChange?: (value: string) => void;
  onKeyDown?: React.KeyboardEventHandler<HTMLInputElement>;
  readOnly?: boolean;
  placeholder?: string;
  onBrowse?: () => void;
  browseLabel?: string;
  onReveal?: () => void;
  extra?: React.ReactNode;
  className?: string;
}

export function PathInput({
  id,
  value,
  onChange,
  onKeyDown,
  readOnly,
  placeholder,
  onBrowse,
  browseLabel = '浏览…',
  onReveal,
  extra,
  className,
}: PathInputProps) {
  return (
    <div className={cn('flex items-center gap-1.5 min-w-0', className)}>
      <Input
        id={id}
        type="text"
        value={value}
        readOnly={readOnly}
        onChange={onChange ? (e) => onChange(e.target.value) : undefined}
        onKeyDown={onKeyDown}
        placeholder={placeholder}
        className={cn('flex-1 font-mono text-[12px]', readOnly && 'text-fg-secondary')}
      />
      {onBrowse && (
        <Button size="md" variant="secondary" onClick={onBrowse}>
          {browseLabel}
        </Button>
      )}
      {onReveal && value.trim() && (
        <Button size="iconMd" variant="secondary" onClick={onReveal} title="在资源管理器中打开" aria-label="在资源管理器中打开">
          <FolderOpen className="h-3.5 w-3.5" strokeWidth={1.75} />
        </Button>
      )}
      {extra}
    </div>
  );
}
