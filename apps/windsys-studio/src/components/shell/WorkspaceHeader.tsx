import * as React from 'react';
import { PanelRight } from 'lucide-react';
import { cn } from '../../lib/utils';
import { Button, Tooltip, TooltipContent, TooltipTrigger } from '../ui';

export function WorkspaceHeader({
  title,
  badge,
  centerSlot,
  actions,
  showInspectorToggle,
  inspectorOpen,
  onToggleInspector,
}: {
  title: string;
  badge?: React.ReactNode;
  centerSlot?: React.ReactNode;
  actions?: React.ReactNode;
  showInspectorToggle?: boolean;
  inspectorOpen?: boolean;
  onToggleInspector?: () => void;
}) {
  return (
    <header className="flex h-[46px] shrink-0 items-center justify-between gap-3 border-b border-border bg-surface px-4">
      <div className="flex min-w-0 items-center gap-2.5">
        <h1 className="truncate text-[15px] font-semibold tracking-[-0.01em] text-fg">{title}</h1>
        {badge}
      </div>

      {centerSlot && <div className="flex shrink-0 items-center">{centerSlot}</div>}

      <div className="flex shrink-0 items-center gap-1.5">
        {actions}
        {showInspectorToggle && onToggleInspector && (
          <Tooltip>
            <TooltipTrigger asChild>
              <Button
                size="icon"
                variant={inspectorOpen ? 'secondary' : 'ghost'}
                onClick={onToggleInspector}
                aria-label={inspectorOpen ? '收起详情检查器' : '展开详情检查器'}
                className={cn(inspectorOpen && 'text-primary border-primary/35')}
              >
                <PanelRight className="h-4 w-4" strokeWidth={1.75} />
              </Button>
            </TooltipTrigger>
            <TooltipContent>
              {inspectorOpen ? '收起详情检查器 (Ctrl+I)' : '展开详情检查器 (Ctrl+I)'}
            </TooltipContent>
          </Tooltip>
        )}
      </div>
    </header>
  );
}
