import * as React from 'react';
import { ContextMenu as Menu } from 'radix-ui';
import { ChevronRight } from 'lucide-react';
import { cn } from '@/lib/utils';

const ContextMenu = Menu.Root;
const ContextMenuTrigger = Menu.Trigger;
const ContextMenuSub = Menu.Sub;

const panel = 'z-50 min-w-44 rounded-lg border bg-card p-1 shadow-lg data-[state=open]:animate-in data-[state=open]:fade-in-0 data-[state=open]:zoom-in-95';
const item = 'flex cursor-pointer items-center gap-2 rounded-md px-2 py-1.5 text-[13px] outline-none select-none data-[disabled]:pointer-events-none data-[disabled]:opacity-50 data-[highlighted]:bg-muted [&_svg]:size-4 [&_svg]:text-muted-foreground';

function ContextMenuContent({ className, ...props }: React.ComponentProps<typeof Menu.Content>) {
  return <Menu.Portal><Menu.Content className={cn(panel, className)} {...props} /></Menu.Portal>;
}

function ContextMenuItem({ className, destructive, shortcut, children, ...props }: React.ComponentProps<typeof Menu.Item> & { destructive?: boolean; shortcut?: string }) {
  return (
    <Menu.Item className={cn(item, destructive && 'text-destructive data-[highlighted]:bg-destructive/5 [&_svg]:text-destructive', className)} {...props}>
      {children}
      {shortcut && <span className="ml-auto pl-4 text-[11px] text-muted-foreground">{shortcut}</span>}
    </Menu.Item>
  );
}

function ContextMenuSubTrigger({ className, children, ...props }: React.ComponentProps<typeof Menu.SubTrigger>) {
  return (
    <Menu.SubTrigger className={cn(item, 'data-[state=open]:bg-muted', className)} {...props}>
      {children}
      <ChevronRight className="ml-auto size-3.5!" />
    </Menu.SubTrigger>
  );
}

function ContextMenuSubContent({ className, ...props }: React.ComponentProps<typeof Menu.SubContent>) {
  return <Menu.Portal><Menu.SubContent className={cn(panel, 'max-h-72 overflow-y-auto', className)} {...props} /></Menu.Portal>;
}

function ContextMenuSeparator({ className, ...props }: React.ComponentProps<typeof Menu.Separator>) {
  return <Menu.Separator className={cn('my-1 h-px bg-border', className)} {...props} />;
}

function ContextMenuLabel({ className, ...props }: React.ComponentProps<typeof Menu.Label>) {
  return <Menu.Label className={cn('px-2 py-1 text-[11px] text-muted-foreground', className)} {...props} />;
}

export {
  ContextMenu, ContextMenuTrigger, ContextMenuContent, ContextMenuItem, ContextMenuSub, ContextMenuSubTrigger,
  ContextMenuSubContent, ContextMenuSeparator, ContextMenuLabel,
};
