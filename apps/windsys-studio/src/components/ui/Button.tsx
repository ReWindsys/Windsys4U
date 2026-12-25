import * as React from 'react';
import { cva, type VariantProps } from 'class-variance-authority';
import { Loader2 } from 'lucide-react';
import { cn } from '../../lib/utils';

const buttonVariants = cva(
  'inline-flex shrink-0 items-center justify-center gap-1.5 whitespace-nowrap rounded-[6px] font-medium transition-[background-color,border-color,color,opacity,transform] duration-120 ease-[cubic-bezier(0.2,0,0,1)] cursor-pointer select-none disabled:pointer-events-none disabled:opacity-50 active:scale-[0.985]',
  {
    variants: {
      variant: {
        primary:
          'bg-primary text-white border border-transparent hover:bg-primary-hover',
        secondary:
          'bg-subtle text-fg border border-border hover:bg-hover hover:border-border-strong',
        outline:
          'bg-transparent text-fg border border-border-strong hover:bg-hover',
        ghost:
          'bg-transparent text-fg-secondary border border-transparent hover:bg-hover hover:text-fg',
        danger:
          'bg-danger-soft text-danger border border-danger/30 hover:border-danger/60',
        dangerSolid:
          'bg-danger text-white border border-transparent hover:opacity-92',
      },
      size: {
        sm: 'h-7 px-2.5 text-[12px]',
        md: 'h-8 px-3 text-[13px]',
        lg: 'h-[34px] px-3.5 text-[13px] font-semibold',
        icon: 'h-7 w-7 p-0',
        iconMd: 'h-8 w-8 p-0',
      },
    },
    defaultVariants: {
      variant: 'secondary',
      size: 'md',
    },
  }
);

export interface ButtonProps
  extends React.ButtonHTMLAttributes<HTMLButtonElement>,
    VariantProps<typeof buttonVariants> {
  loading?: boolean;
}

export const Button = React.forwardRef<HTMLButtonElement, ButtonProps>(
  ({ className, variant, size, loading, disabled, children, type = 'button', ...props }, ref) => (
    <button
      ref={ref}
      type={type}
      disabled={disabled || loading}
      className={cn(buttonVariants({ variant, size }), className)}
      {...props}
    >
      {loading && <Loader2 className="h-3.5 w-3.5 animate-spin shrink-0" />}
      {children}
    </button>
  )
);
Button.displayName = 'Button';
