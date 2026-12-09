import * as React from 'react';
import { AlertTriangle, AppWindow, ArrowDown, ArrowUp, ArrowUpDown, Ellipsis, Loader2, Power, RotateCcw, Star, Wifi } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { Checkbox } from '@/components/ui/checkbox';
import { DropdownMenu, DropdownMenuContent, DropdownMenuTrigger } from '@/components/ui/dropdown-menu';
import { Skeleton } from '@/components/ui/badge';
import { Tooltip } from '@/components/ui/tooltip';
import { api, useProfileAction } from '@/lib/api';
import { formatTime, timeAgo } from '@/lib/format';
import { useUi, type SortKey } from '@/lib/store';
import { cn } from '@/lib/utils';
import type { Profile } from '@/lib/types';
import { OsBadge, ProxyIndicator, timezoneMismatch } from './common';
import { ProjectCell, RemarkCell, TagsCell } from './cells';
import { RowContextMenu, SingleItems, dropdownKit } from './row-context-menu';

function SortHead({ k, children }: { k: SortKey; children: React.ReactNode }) {
  const sort = useUi((s) => s.sort);
  const toggle = useUi((s) => s.toggleSort);
  const active = sort.key === k;
  const Icon = !active ? ArrowUpDown : sort.desc ? ArrowDown : ArrowUp;
  return (
    <button onClick={() => toggle(k)} className={cn('inline-flex cursor-pointer items-center gap-1 hover:text-foreground', active && 'text-foreground')}>
      {children}<Icon className={cn('size-3.5', !active && 'opacity-40')} />
    </button>
  );
}

export function ProfilesTable({ rows, loading, allTags, projects, trash }: {
  rows: Profile[]; loading: boolean; allTags: string[]; projects: string[]; trash: boolean;
}) {
  const selected = useUi((s) => s.selected);
  const setSelected = useUi((s) => s.setSelected);
  const allChecked = rows.length > 0 && rows.every((r) => selected.has(r.id));
  const someChecked = rows.some((r) => selected.has(r.id));

  return (
    <div className="min-h-0 flex-1 overflow-auto">
      <table className="w-full min-w-[1240px] table-fixed border-separate border-spacing-0 text-[13px]">
        <thead className="sticky top-0 z-10 bg-[#f7f8fa] text-left text-xs font-medium text-[#4e5969] [&_th]:h-10 [&_th]:border-b [&_th]:px-3 [&_th]:font-medium">
          <tr>
            <th className="w-11 pl-4!">
              <Checkbox
                checked={allChecked ? true : someChecked ? 'indeterminate' : false}
                onCheckedChange={(v) => setSelected(v ? rows.map((r) => r.id) : [])}
                aria-label="全选"
              />
            </th>
            <th className="w-20"><SortHead k="seq">编号</SortHead></th>
            <th className="w-24">环境</th>
            <th className="min-w-44"><SortHead k="name">窗口名称</SortHead></th>
            <th className="w-32">操作</th>
            <th className="w-28">备注</th>
            <th className="w-28">标签</th>
            <th className="w-28">项目</th>
            <th className="w-40">出口 IP</th>
            <th className="w-40"><SortHead k="lastOpenedAt">最后打开</SortHead></th>
            <th className="w-20 text-center">其他</th>
          </tr>
        </thead>
        <tbody>
          {loading
            ? Array.from({ length: 6 }, (_, i) => (
              <tr key={i}><td colSpan={11} className="border-b px-4 py-3.5"><Skeleton className="h-6 w-full" /></td></tr>
            ))
            : rows.map((p) => <Row key={p.id} p={p} allTags={allTags} projects={projects} trash={trash} />)}
        </tbody>
      </table>
    </div>
  );
}

const Row = React.memo(function Row({ p, allTags, projects, trash }: { p: Profile; allTags: string[]; projects: string[]; trash: boolean }) {
  const checked = useUi((s) => s.selected.has(p.id));
  const toggle = useUi((s) => s.toggleSelect);
  const setEditing = useUi((s) => s.setEditing);

  const launch = useProfileAction(() => api.launch(p.id), { success: (_v, d) => ('already' in d && d.already ? '窗口已在运行' : `「${p.name}」已启动`), error: '启动失败' });
  const close = useProfileAction(() => api.close(p.id));
  const fav = useProfileAction(() => api.update(p.id, { favorite: !p.favorite }));
  const check = useProfileAction(() => api.checkProfiles([p.id]), { error: '检测失败' });

  return (
    <RowContextMenu p={p} trash={trash} projects={projects}>
    <tr className={cn('group transition-colors hover:bg-[#f7f8fa] data-[state=open]:bg-[#f2f3f5] [&>td]:h-14 [&>td]:border-b [&>td]:px-3', checked && 'bg-primary-soft/60 hover:bg-primary-soft')}>
      <td className="pl-4!"><Checkbox checked={checked} onCheckedChange={() => toggle(p.id)} aria-label="选择" /></td>
      <td className="font-mono text-xs text-[#4e5969]">{String(p.seq).padStart(3, '0')}</td>
      <td>
        <div className="flex items-center">
          <OsBadge os={p.summary?.os} />
          <span className="w-3 border-t border-dashed border-[#c9cdd4]" />
          <ProxyIndicator profile={p} />
        </div>
      </td>
      <td className="max-w-0">
        <div className="flex items-center gap-1.5">
          <button onClick={() => setEditing(p.id)} className="cursor-pointer truncate font-medium hover:text-primary">{p.name}</button>
          {!trash && (
            <button onClick={() => fav.mutate(undefined)} className={cn('shrink-0 cursor-pointer rounded p-0.5 transition-opacity hover:bg-muted', p.favorite ? 'text-[#ffb400]' : 'text-muted-foreground opacity-0 group-hover:opacity-100')} aria-label="收藏">
              <Star className="size-3.5" fill={p.favorite ? 'currentColor' : 'none'} />
            </button>
          )}
        </div>
        {p.running && <div className="mt-0.5 font-mono text-[11px] text-muted-foreground">PID {p.pid} · 调试端口 {p.port}</div>}
      </td>
      <td>
        {trash ? <RestoreButton id={p.id} /> : p.running ? (
          <Button size="sm" variant="destructive-outline" loading={close.isPending} onClick={() => close.mutate(undefined)}><Power />关闭窗口</Button>
        ) : (
          <Button size="sm" variant="outline" className="text-primary" loading={launch.isPending} onClick={() => launch.mutate(undefined)}>
            {!launch.isPending && <AppWindow className="text-primary" />}{launch.isPending ? '启动中' : '打开窗口'}
          </Button>
        )}
      </td>
      <td className="max-w-0"><RemarkCell profile={p} /></td>
      <td className="max-w-0"><TagsCell profile={p} allTags={allTags} /></td>
      <td className="max-w-0"><ProjectCell profile={p} projects={projects} /></td>
      <td><IpCell p={p} checking={check.isPending} /></td>
      <td>
        <Tooltip content={p.lastOpenedAt ? timeAgo(p.lastOpenedAt) : undefined}>
          <span className="font-mono text-xs text-[#4e5969]">{formatTime(p.lastOpenedAt)}</span>
        </Tooltip>
      </td>
      <td>
        <div className="flex items-center justify-center gap-0.5">
          <Tooltip content="检测出口 IP">
            <Button size="icon-sm" variant="ghost" className="text-[#4e5969]" disabled={check.isPending} onClick={() => check.mutate(undefined)}>
              {check.isPending ? <Loader2 className="animate-spin" /> : <Wifi />}
            </Button>
          </Tooltip>
          <MoreMenu p={p} trash={trash} projects={projects} />
        </div>
      </td>
    </tr>
    </RowContextMenu>
  );
});

function IpCell({ p, checking }: { p: Profile; checking: boolean }) {
  const info = p.ipInfo;
  if (checking) return <span className="flex items-center gap-1.5 text-xs text-muted-foreground"><Loader2 className="size-3.5 animate-spin" />检测中</span>;
  if (!info) return <span className="text-xs text-muted-foreground">未检测</span>;
  if (!info.ok) {
    return (
      <Tooltip content={info.error}>
        <span className="inline-flex items-center gap-1 text-xs text-destructive"><AlertTriangle className="size-3.5" />不可用</span>
      </Tooltip>
    );
  }
  const mismatch = timezoneMismatch(p);
  return (
    <Tooltip content={<div>{info.org}<br />{info.timezone}{mismatch && <><br /><span className="text-[#ffb35c]">指纹时区 {p.summary?.timeZone}，与出口不一致</span></>}</div>}>
      <div className="min-w-0 leading-tight">
        <div className="flex items-center gap-1 font-mono text-xs">
          {info.ip}
          {mismatch && <AlertTriangle className="size-3.5 text-warning" />}
        </div>
        <div className="truncate text-[11px] text-muted-foreground">{[info.country, info.city].filter(Boolean).join(' · ')} · {info.ms}ms</div>
      </div>
    </Tooltip>
  );
}

function RestoreButton({ id }: { id: string }) {
  const restore = useProfileAction(() => api.restore([id]), { success: '已恢复' });
  return <Button size="sm" variant="outline" loading={restore.isPending} onClick={() => restore.mutate(undefined)}><RotateCcw />恢复</Button>;
}

function MoreMenu({ p, trash, projects }: { p: Profile; trash: boolean; projects: string[] }) {
  if (trash) return null;
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button size="icon-sm" variant="ghost" className="text-[#4e5969]"><Ellipsis /></Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end" className="w-52">
        <SingleItems p={p} projects={projects} kit={dropdownKit} />
      </DropdownMenuContent>
    </DropdownMenu>
  );
}
