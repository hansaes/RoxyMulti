import * as React from 'react';
import { toast } from 'sonner';
import {
  ArrowUp, ClipboardCopy, Copy, Dices, FolderKanban, MapPinned, Pencil, Play, Power, RotateCcw, Star, StarOff, Trash2,
  Waypoints, Wifi,
} from 'lucide-react';
import {
  ContextMenu, ContextMenuContent, ContextMenuItem, ContextMenuLabel, ContextMenuSeparator, ContextMenuSub,
  ContextMenuSubContent, ContextMenuSubTrigger, ContextMenuTrigger,
} from '@/components/ui/context-menu';
import {
  DropdownMenuItem, DropdownMenuLabel, DropdownMenuSeparator, DropdownMenuSub, DropdownMenuSubContent, DropdownMenuSubTrigger,
} from '@/components/ui/dropdown-menu';
import { api, useProfileAction } from '@/lib/api';
import { proxyLabel } from '@/lib/format';
import { useUi } from '@/lib/store';
import type { Profile } from '@/lib/types';
import { ConfirmDialog } from './confirm';

// 右键菜单和「⋯」下拉菜单共用同一套菜单项，只是渲染组件不同
interface MenuKit {
  Item: React.ComponentType<{ onSelect?: (e: Event) => void; disabled?: boolean; destructive?: boolean; className?: string; children?: React.ReactNode }>;
  Separator: React.ComponentType;
  Label: React.ComponentType<{ className?: string; children?: React.ReactNode }>;
  Sub: React.ComponentType<{ children?: React.ReactNode }>;
  SubTrigger: React.ComponentType<{ children?: React.ReactNode }>;
  SubContent: React.ComponentType<{ children?: React.ReactNode }>;
}

const contextKit: MenuKit = {
  Item: ContextMenuItem, Separator: ContextMenuSeparator, Label: ContextMenuLabel,
  Sub: ContextMenuSub, SubTrigger: ContextMenuSubTrigger, SubContent: ContextMenuSubContent,
};

export const dropdownKit: MenuKit = {
  Item: DropdownMenuItem, Separator: DropdownMenuSeparator, Label: DropdownMenuLabel,
  Sub: DropdownMenuSub, SubTrigger: DropdownMenuSubTrigger, SubContent: DropdownMenuSubContent,
};

async function copy(text: string, what: string) {
  await navigator.clipboard.writeText(text);
  toast.success(`已复制${what}`);
}

/**
 * 行右键菜单。右键的行属于多选集合时，对所有选中的窗口批量操作；否则只作用于该行。
 */
export function RowContextMenu({ p, trash, projects, children }: { p: Profile; trash: boolean; projects: string[]; children: React.ReactNode }) {
  const selected = useUi((s) => s.selected);
  const batch = selected.size > 1 && selected.has(p.id);
  const ids = batch ? [...selected] : [p.id];
  const [confirm, setConfirm] = React.useState(false);

  return (
    <>
      <ContextMenu>
        <ContextMenuTrigger asChild>{children}</ContextMenuTrigger>
        <ContextMenuContent className="w-52">
          {trash
            ? <TrashItems ids={ids} batch={batch} onDelete={() => setConfirm(true)} />
            : batch
              ? <BatchItems ids={ids} projects={projects} />
              : <SingleItems p={p} projects={projects} kit={contextKit} />}
        </ContextMenuContent>
      </ContextMenu>
      {trash && <PurgeConfirm ids={ids} open={confirm} onOpenChange={setConfirm} />}
    </>
  );
}

function MoveToProject({ ids, projects, kit: M }: { ids: string[]; projects: string[]; kit: MenuKit }) {
  const move = useProfileAction((project: string) => api.update(ids, { project }), { success: (p) => `已移至「${p}」` });
  return (
    <M.Sub>
      <M.SubTrigger><FolderKanban />移至项目</M.SubTrigger>
      <M.SubContent>
        {projects.map((pj) => <M.Item key={pj} onSelect={() => move.mutate(pj)}>{pj}</M.Item>)}
      </M.SubContent>
    </M.Sub>
  );
}

export function SingleItems({ p, projects, kit: M }: { p: Profile; projects: string[]; kit: MenuKit }) {
  const setEditing = useUi((s) => s.setEditing);
  const launch = useProfileAction(() => api.launch(p.id), { success: `「${p.name}」已启动`, error: '启动失败' });
  const close = useProfileAction(() => api.close(p.id));
  const check = useProfileAction(() => api.checkProfiles([p.id]), { error: '检测失败' });
  const fav = useProfileAction(() => api.update(p.id, { favorite: !p.favorite }), { success: p.favorite ? '已取消收藏' : '已收藏' });
  const dup = useProfileAction(() => api.duplicate(p.id, 1), { success: '已复制（指纹已重掷）' });
  const reroll = useProfileAction(() => api.regenerate(p.id), { success: '指纹已重新生成' });
  const align = useProfileAction(() => api.align(p.id), { success: '已按出口 IP 校准语言、时区与定位' });
  const toTrash = useProfileAction(() => api.trash([p.id]), { success: '已移入回收站' });
  const exp = async () => {
    try {
      const r = await api.exportProfiles([p.id]);
      if (!r.saved) return;
      toast.success('已导出', {
        description: r.sessions
          ? '含 Cookie、标签页与页面存储，导入后打开窗口即还原当前页面。文件内是登录凭据，请勿外传。'
          : r.warnings?.[0],
      });
    } catch (err) {
      toast.error(`导出失败：${(err as Error).message}`);
    }
  };
  const ip = p.ipInfo?.ok ? p.ipInfo.ip : '';
  const proxy = p.proxy.type === 'xray' ? p.proxy.link || '' : proxyLabel(p.proxy);

  return (
    <>
      <M.Label className="truncate">{p.name}</M.Label>
      {p.running
        ? <M.Item destructive onSelect={() => close.mutate(undefined)}><Power />关闭窗口</M.Item>
        : <M.Item onSelect={() => launch.mutate(undefined)}><Play />打开窗口</M.Item>}
      <M.Item onSelect={() => setEditing(p.id)}><Pencil />编辑</M.Item>
      <M.Item onSelect={() => check.mutate(undefined)}><Wifi />检测出口 IP</M.Item>
      <M.Item onSelect={() => fav.mutate(undefined)}>{p.favorite ? <StarOff /> : <Star />}{p.favorite ? '取消收藏' : '收藏'}</M.Item>
      <M.Separator />
      <M.Sub>
        <M.SubTrigger><ClipboardCopy />复制信息</M.SubTrigger>
        <M.SubContent>
          <M.Item onSelect={() => copy(p.name, '窗口名称')}>窗口名称</M.Item>
          <M.Item onSelect={() => copy(p.id, '窗口 ID')}>窗口 ID</M.Item>
          <M.Item disabled={!ip} onSelect={() => copy(ip, '出口 IP')}>出口 IP{ip && <span className="ml-auto pl-3 font-mono text-[11px] text-muted-foreground">{ip}</span>}</M.Item>
          <M.Item disabled={!proxy} onSelect={() => copy(proxy, '代理')}>代理地址</M.Item>
          <M.Item disabled={!p.running} onSelect={() => copy(`http://127.0.0.1:${p.port}`, '调试地址')}>调试地址（自动化用）</M.Item>
        </M.SubContent>
      </M.Sub>
      <MoveToProject ids={[p.id]} projects={projects} kit={M} />
      <M.Separator />
      <M.Item onSelect={() => dup.mutate(undefined)}><Copy />复制窗口</M.Item>
      <M.Item disabled={p.running} onSelect={() => reroll.mutate(undefined)}><Dices />重掷指纹</M.Item>
      <M.Item disabled={!p.ipInfo?.ok || p.running} onSelect={() => align.mutate(undefined)}><MapPinned />按出口 IP 校准</M.Item>
      <M.Item onSelect={exp}><ArrowUp />导出配置</M.Item>
      <M.Separator />
      <M.Item destructive onSelect={() => toTrash.mutate(undefined)}><Trash2 />删除</M.Item>
    </>
  );
}

function BatchItems({ ids, projects }: { ids: string[]; projects: string[] }) {
  const ui = useUi();
  const launch = useProfileAction(() => api.launchBatch(ids), {
    success: (_v, d) => {
      const bad = 'results' in d ? (d.results as { ok: boolean; error: string | null }[]).filter((r) => !r.ok) : [];
      if (bad.length) { toast.error(`${bad.length} 个启动失败`, { description: bad[0].error ?? undefined }); return undefined; }
      return `已启动 ${ids.length} 个窗口`;
    },
  });
  const close = useProfileAction(() => api.close(ids), { success: `已关闭 ${ids.length} 个窗口` });
  const check = useProfileAction(() => api.checkProfiles(ids), { success: '检测完成' });
  const fav = useProfileAction(() => api.update(ids, { favorite: true }), { success: `已收藏 ${ids.length} 个窗口` });
  const toTrash = useProfileAction(() => api.trash(ids), { success: '已移入回收站' });
  return (
    <>
      <ContextMenuLabel>已选 {ids.length} 个窗口</ContextMenuLabel>
      <ContextMenuItem onSelect={() => launch.mutate(undefined)}><Play />全部打开</ContextMenuItem>
      <ContextMenuItem onSelect={() => close.mutate(undefined)}><Power />全部关闭</ContextMenuItem>
      <ContextMenuItem onSelect={() => check.mutate(undefined)}><Wifi />检测出口 IP</ContextMenuItem>
      <ContextMenuItem onSelect={() => ui.setBatchProxyOpen(true)}><Waypoints />批量设置代理</ContextMenuItem>
      <ContextMenuItem onSelect={() => fav.mutate(undefined)}><Star />收藏</ContextMenuItem>
      <MoveToProject ids={ids} projects={projects} kit={contextKit} />
      <ContextMenuSeparator />
      <ContextMenuItem onSelect={() => ui.setSelected([])}>取消选择</ContextMenuItem>
      <ContextMenuItem destructive onSelect={() => toTrash.mutate(undefined, { onSuccess: () => ui.setSelected([]) })}><Trash2 />删除 {ids.length} 个</ContextMenuItem>
    </>
  );
}

function TrashItems({ ids, batch, onDelete }: { ids: string[]; batch: boolean; onDelete: () => void }) {
  const setSelected = useUi((s) => s.setSelected);
  const restore = useProfileAction(() => api.restore(ids), { success: '已恢复' });
  return (
    <>
      {batch && <ContextMenuLabel>已选 {ids.length} 个窗口</ContextMenuLabel>}
      <ContextMenuItem onSelect={() => restore.mutate(undefined, { onSuccess: () => setSelected([]) })}><RotateCcw />恢复</ContextMenuItem>
      <ContextMenuSeparator />
      <ContextMenuItem destructive onSelect={onDelete}><Trash2 />彻底删除</ContextMenuItem>
    </>
  );
}

function PurgeConfirm({ ids, open, onOpenChange }: { ids: string[]; open: boolean; onOpenChange: (v: boolean) => void }) {
  const setSelected = useUi((s) => s.setSelected);
  const remove = useProfileAction(() => api.remove(ids), { success: '已彻底删除' });
  return (
    <ConfirmDialog
      open={open} onOpenChange={onOpenChange} title="彻底删除" confirmText="彻底删除" loading={remove.isPending}
      desc={<>将永久删除 {ids.length} 个窗口及其 Cookie、缓存等本地数据，无法恢复。</>}
      onConfirm={() => remove.mutate(undefined, { onSuccess: () => { onOpenChange(false); setSelected([]); } })}
    />
  );
}
