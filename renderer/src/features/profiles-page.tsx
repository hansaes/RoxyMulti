import * as React from 'react';
import { toast } from 'sonner';
import {
  AppWindow, ChevronDown, Download, Filter, FolderKanban, FolderOpen, LayoutList, LayoutTemplate, Play, Plus, Power,
  RefreshCw, RotateCcw, Search, SlidersHorizontal, Star, Trash2, Upload, Waypoints, Wifi,
} from 'lucide-react';
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuLabel, DropdownMenuSeparator, DropdownMenuTrigger } from '@/components/ui/dropdown-menu';
import { Button } from '@/components/ui/button';
import { Input, Label } from '@/components/ui/input';
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/popover';
import { Select } from '@/components/ui/select';
import { Tabs, TabsList, TabsTrigger } from '@/components/ui/tabs';
import { Tooltip } from '@/components/ui/tooltip';
import { api, useAppState, useProfileAction } from '@/lib/api';
import { useUi, type ListTab, type ProxyFilter } from '@/lib/store';
import { cn } from '@/lib/utils';
import type { Profile } from '@/lib/types';
import { EmptyState } from './common';
import { ConfirmDialog } from './confirm';
import { ProjectPicker } from './cells';
import { ProfilesTable } from './profiles-table';
import { CreateDialog, templateOptions } from './create-dialog';
import { TemplatesDialog } from './templates-dialog';
import { EditSheet } from './edit-sheet';
import { BatchProxyDialog } from './batch-proxy-dialog';

function matchProxy(p: Profile, f: ProxyFilter) {
  if (f === 'all') return true;
  if (f === 'none') return !p.proxy.enabled;
  if (f === 'unchecked') return !p.ipInfo;
  return f === 'ok' ? !!p.ipInfo?.ok : p.ipInfo?.ok === false;
}

export function ProfilesPage() {
  const { data, isLoading, isError, error, refetch, isFetching } = useAppState();
  const ui = useUi();
  const searchRef = React.useRef<HTMLInputElement>(null);
  const all = data?.profiles ?? [];

  // Ctrl+F 聚焦搜索
  React.useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'f') { e.preventDefault(); searchRef.current?.focus(); }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, []);

  const live = all.filter((p) => !p.deletedAt);
  const counts: Record<ListTab, number> = {
    all: live.length,
    favorite: live.filter((p) => p.favorite).length,
    running: live.filter((p) => p.running).length,
    trash: all.length - live.length,
  };
  const allTags = React.useMemo(() => Array.from(new Set(live.flatMap((p) => p.tags))).sort(), [live]);
  const projects = React.useMemo(() => Array.from(new Set(['默认项目', ...live.map((p) => p.project)])), [live]);

  const rows = React.useMemo(() => {
    const q = ui.search.trim().toLowerCase();
    const base = ui.tab === 'trash' ? all.filter((p) => p.deletedAt) : live.filter((p) =>
      (ui.tab === 'all' || (ui.tab === 'favorite' ? p.favorite : p.running)));
    const out = base.filter((p) => {
      if (ui.project && p.project !== ui.project) return false;
      if (ui.tag && !p.tags.includes(ui.tag)) return false;
      if (!matchProxy(p, ui.proxyFilter)) return false;
      if (!q) return true;
      const s = p.summary;
      return [String(p.seq), p.name, p.remark, p.project, ...p.tags, p.proxy.host, p.ipInfo?.ok ? p.ipInfo.ip : '', s?.timeZone, s?.language]
        .filter(Boolean).join(' ').toLowerCase().includes(q);
    });
    const { key, desc } = ui.sort;
    out.sort((a, b) => {
      const r = key === 'name' ? a.name.localeCompare(b.name, 'zh-CN', { numeric: true }) : (a[key] ?? 0) - (b[key] ?? 0);
      return desc ? -r : r;
    });
    return out;
  }, [all, live, ui.tab, ui.search, ui.project, ui.tag, ui.proxyFilter, ui.sort]);

  const selectedIds = rows.filter((r) => ui.selected.has(r.id)).map((r) => r.id);
  const filterCount = [ui.project, ui.tag, ui.proxyFilter !== 'all'].filter(Boolean).length;

  const checkAll = useProfileAction((ids: string[]) => api.checkProfiles(ids), {
    success: (_v, d) => {
      const list = Array.isArray(d) ? d : [];
      const bad = list.filter((p) => _v.includes(p.id) && p.ipInfo && !p.ipInfo.ok).length;
      return bad ? `检测完成，${bad} 个不可用` : '检测完成，全部可用';
    },
  });

  const exportSel = async () => {
    try {
      const r = await api.exportProfiles(selectedIds);
      if (!r.saved) return;
      toast.success(`已导出 ${r.count} 个窗口`, {
        description: r.sessions
          ? `${r.sessions} 个窗口带 Cookie、标签页与页面存储，导入后打开即还原当前页面。文件内含登录凭据，请勿外传。`
          : r.warnings?.[0],
      });
    } catch (err) {
      toast.error(`导出失败：${(err as Error).message}`);
    }
  };
  const importAction = useProfileAction(() => api.importProfiles(), {
    success: (_v, d) => {
      const r = d as { imported?: number; sessions?: number; warnings?: string[] };
      if (!r.imported) return undefined;
      if (r.warnings?.length) toast.error(r.warnings[0], { description: '其余窗口已正常导入' });
      return r.sessions
        ? `已导入 ${r.imported} 个窗口（${r.sessions} 个含登录状态，打开窗口自动还原）`
        : `已导入 ${r.imported} 个窗口`;
    },
    error: '导入失败',
  });

  return (
    <div className="flex h-full flex-col p-4">
      <div className="flex min-h-0 flex-1 flex-col overflow-hidden rounded-xl border bg-card shadow-[0_1px_2px_rgba(0,0,0,0.03)]">
        {/* 标签页 */}
        <div className="flex items-center justify-between px-4">
          <Tabs value={ui.tab} onValueChange={(v) => ui.setTab(v as ListTab)}>
            <TabsList className="border-b-0">
              <TabsTrigger value="all">全部窗口<Count n={counts.all} /></TabsTrigger>
              <TabsTrigger value="favorite"><Star />收藏<Count n={counts.favorite} /></TabsTrigger>
              <TabsTrigger value="running"><AppWindow />已打开<Count n={counts.running} active={counts.running > 0} /></TabsTrigger>
              <TabsTrigger value="trash"><Trash2 />回收站<Count n={counts.trash} /></TabsTrigger>
            </TabsList>
          </Tabs>
          <div className="flex items-center gap-1 text-[#4e5969]">
            <Tooltip content="导入配置"><Button size="icon-sm" variant="ghost" onClick={() => importAction.mutate(undefined)}><Download /></Button></Tooltip>
            <Tooltip content={selectedIds.length ? `导出选中的 ${selectedIds.length} 个` : '导出全部'}><Button size="icon-sm" variant="ghost" onClick={exportSel}><Upload /></Button></Tooltip>
            <Tooltip content="打开数据目录"><Button size="icon-sm" variant="ghost" onClick={() => api.openDataDir()}><FolderOpen /></Button></Tooltip>
          </div>
        </div>

        {/* 工具栏 */}
        <div className="flex flex-wrap items-center gap-2 border-y bg-card px-4 py-2.5">
          {ui.tab !== 'trash' && (
            <QuickCreate />
          )}
          <div className="relative w-60">
            <Search className="pointer-events-none absolute top-1/2 left-2.5 size-4 -translate-y-1/2 text-muted-foreground" />
            <Input ref={searchRef} value={ui.search} onChange={(e) => ui.setSearch(e.target.value)} placeholder="搜索 名称/备注/IP  Ctrl + F" className="pl-8" />
          </div>
          <FilterPopover projects={projects} tags={allTags} count={filterCount} />

          <div className="ml-auto flex items-center gap-2">
            {selectedIds.length > 0
              ? <BatchBar ids={selectedIds} trash={ui.tab === 'trash'} projects={projects} />
              : ui.tab === 'trash'
                ? <EmptyTrash ids={rows.map((r) => r.id)} />
                : (
                  <Button variant="outline" loading={checkAll.isPending} disabled={!rows.length} onClick={() => checkAll.mutate(rows.map((r) => r.id))}>
                    {!checkAll.isPending && <Wifi />}测试全部代理 IP
                  </Button>
                )}
            <Tooltip content="刷新">
              <Button variant="outline" size="icon" onClick={() => refetch()}><RefreshCw className={cn(isFetching && 'animate-spin')} /></Button>
            </Tooltip>
          </div>
        </div>

        {isError ? (
          <EmptyState icon={<LayoutList />} title="加载失败" desc={(error as Error).message} action={<Button variant="outline" onClick={() => refetch()}>重试</Button>} />
        ) : !isLoading && rows.length === 0 ? (
          <ListEmpty tab={ui.tab} filtered={!!ui.search || filterCount > 0} kernels={data?.kernels.length ?? 0} />
        ) : (
          <ProfilesTable rows={rows} loading={isLoading} allTags={allTags} projects={projects} trash={ui.tab === 'trash'} />
        )}

        <div className="flex items-center gap-3 border-t px-4 py-2 text-xs text-muted-foreground">
          <span>共 {rows.length} 个{selectedIds.length > 0 && `，已选 ${selectedIds.length} 个`}</span>
          <span className="ml-auto truncate">{data?.defaultKernelVersion ? `默认内核 ${data.defaultKernelVersion}` : '未检测到内核'}</span>
          <span>系统代理 {data?.systemProxy || '未开启'}</span>
        </div>
      </div>

      <CreateDialog projects={projects} tags={allTags} />
      <TemplatesDialog />
      <EditSheet projects={projects} />
      <BatchProxyDialog ids={selectedIds} />
    </div>
  );
}

// 快速创建：按默认模板一键建一个窗口；下拉里可按任意模板创建或进入高级创建
function QuickCreate() {
  const { data } = useAppState();
  const ui = useUi();
  const templates = data?.templates ?? [];
  const def = templates.find((t) => t.isDefault);
  const create = useProfileAction((tplId: string) => {
    const t = templates.find((x) => x.id === tplId);
    return api.create(templateOptions('', t));
  }, { success: (id) => `已创建窗口${templates.find((t) => t.id === id) ? `（模板：${templates.find((t) => t.id === id)!.name}）` : ''}`, error: '创建失败' });

  return (
    <div className="flex">
      <Tooltip content={def ? `按默认模板「${def.name}」创建 1 个窗口` : '创建 1 个窗口'}>
        <Button variant="soft" className="rounded-r-none" loading={create.isPending} onClick={() => create.mutate(def?.id ?? '')}>{!create.isPending && <Plus />}快速创建</Button>
      </Tooltip>
      <DropdownMenu>
        <DropdownMenuTrigger asChild>
          <Button variant="soft" size="icon" className="-ml-px rounded-l-none"><ChevronDown /></Button>
        </DropdownMenuTrigger>
        <DropdownMenuContent align="start" className="w-56">
          <DropdownMenuItem onSelect={() => ui.openCreate()}><SlidersHorizontal />批量 / 高级创建…</DropdownMenuItem>
          <DropdownMenuSeparator />
          <DropdownMenuLabel>按模板创建</DropdownMenuLabel>
          {templates.length === 0 && <div className="px-2 py-1.5 text-xs text-muted-foreground">还没有模板</div>}
          {templates.map((t) => (
            <DropdownMenuItem key={t.id} onSelect={() => ui.openCreate(t.id)}>
              <LayoutTemplate /><span className="flex-1 truncate">{t.name}</span>{t.isDefault && <Star className="size-3.5! text-[#ffb400]!" fill="currentColor" />}
            </DropdownMenuItem>
          ))}
          <DropdownMenuSeparator />
          <DropdownMenuItem onSelect={() => ui.setTemplatesOpen(true)}><LayoutTemplate />管理模板…</DropdownMenuItem>
        </DropdownMenuContent>
      </DropdownMenu>
    </div>
  );
}

function Count({ n, active }: { n: number; active?: boolean }) {
  return <span className={cn('rounded-full px-1.5 text-[11px] leading-4 font-normal', active ? 'bg-success/10 text-success' : 'bg-muted text-muted-foreground')}>{n}</span>;
}

function FilterPopover({ projects, tags, count }: { projects: string[]; tags: string[]; count: number }) {
  const ui = useUi();
  return (
    <Popover>
      <PopoverTrigger asChild>
        <Button variant="ghost" className={cn(count > 0 && 'text-primary')}><Filter />筛选{count > 0 && <span className="rounded-full bg-primary px-1.5 text-[11px] text-white">{count}</span>}</Button>
      </PopoverTrigger>
      <PopoverContent align="start" className="w-64 space-y-3">
        <div className="space-y-1.5"><Label>项目</Label>
          <Select value={ui.project || '_'} onValueChange={(v) => ui.setFilters({ project: v === '_' ? '' : v })}
            options={[{ value: '_', label: '全部项目' }, ...projects.map((p) => ({ value: p, label: p }))]} />
        </div>
        <div className="space-y-1.5"><Label>标签</Label>
          <Select value={ui.tag || '_'} onValueChange={(v) => ui.setFilters({ tag: v === '_' ? '' : v })}
            options={[{ value: '_', label: '全部标签' }, ...tags.map((t) => ({ value: t, label: t }))]} />
        </div>
        <div className="space-y-1.5"><Label>代理状态</Label>
          <Select value={ui.proxyFilter} onValueChange={(v) => ui.setFilters({ proxyFilter: v as ProxyFilter })}
            options={[
              { value: 'all', label: '全部' }, { value: 'ok', label: '检测可用' }, { value: 'fail', label: '检测失败' },
              { value: 'unchecked', label: '未检测' }, { value: 'none', label: '未设置代理' },
            ]} />
        </div>
        <Button variant="outline" size="sm" className="w-full" disabled={count === 0} onClick={() => ui.setFilters({ project: '', tag: '', proxyFilter: 'all' })}>重置筛选</Button>
      </PopoverContent>
    </Popover>
  );
}

function BatchBar({ ids, trash, projects }: { ids: string[]; trash: boolean; projects: string[] }) {
  const ui = useUi();
  const [confirm, setConfirm] = React.useState(false);
  const clear = () => ui.setSelected([]);
  const launch = useProfileAction(() => api.launchBatch(ids), {
    success: (_v, d) => {
      const bad = 'results' in d ? (d.results as { ok: boolean; error: string | null }[]).filter((r) => !r.ok) : [];
      if (bad.length) { toast.error(`${bad.length} 个启动失败`, { description: bad[0].error ?? undefined }); return undefined; }
      return `已启动 ${ids.length} 个窗口`;
    },
  });
  const close = useProfileAction(() => api.close(ids), { success: `已关闭 ${ids.length} 个窗口` });
  const check = useProfileAction(() => api.checkProfiles(ids), { success: '检测完成' });
  const move = useProfileAction((project: string) => api.update(ids, { project }), { success: (p) => `已移至「${p}」` });
  const toTrash = useProfileAction(() => api.trash(ids), { success: `已移入回收站` });
  const restore = useProfileAction(() => api.restore(ids), { success: '已恢复' });
  const remove = useProfileAction(() => api.remove(ids), { success: '已彻底删除' });

  return (
    <div className="flex items-center gap-1.5 animate-in fade-in-0 slide-in-from-right-2">
      <span className="mr-1 text-xs text-muted-foreground">已选 <b className="text-primary">{ids.length}</b> 个</span>
      {trash ? (
        <>
          <Button variant="outline" loading={restore.isPending} onClick={() => restore.mutate(undefined, { onSuccess: clear })}><RotateCcw />恢复</Button>
          <Button variant="destructive-outline" onClick={() => setConfirm(true)}><Trash2 />彻底删除</Button>
        </>
      ) : (
        <>
          <Button variant="outline" loading={launch.isPending} onClick={() => launch.mutate(undefined)}>{!launch.isPending && <Play />}打开</Button>
          <Button variant="outline" loading={close.isPending} onClick={() => close.mutate(undefined)}>{!close.isPending && <Power />}关闭</Button>
          <Button variant="outline" loading={check.isPending} onClick={() => check.mutate(undefined)}>{!check.isPending && <Wifi />}检测 IP</Button>
          <Button variant="outline" onClick={() => ui.setBatchProxyOpen(true)}><Waypoints />设置代理</Button>
          <ProjectPicker projects={projects} onChange={(p) => move.mutate(p)}>
            <Button variant="outline"><FolderKanban />移至项目</Button>
          </ProjectPicker>
          <Button variant="destructive-outline" loading={toTrash.isPending} onClick={() => toTrash.mutate(undefined, { onSuccess: clear })}>{!toTrash.isPending && <Trash2 />}删除</Button>
        </>
      )}
      <ConfirmDialog
        open={confirm} onOpenChange={setConfirm} title="彻底删除" confirmText="彻底删除" loading={remove.isPending}
        desc={<>将永久删除选中的 {ids.length} 个窗口及其 Cookie、缓存等本地数据，无法恢复。</>}
        onConfirm={() => remove.mutate(undefined, { onSuccess: () => { setConfirm(false); clear(); } })}
      />
    </div>
  );
}

function EmptyTrash({ ids }: { ids: string[] }) {
  const [open, setOpen] = React.useState(false);
  const remove = useProfileAction(() => api.remove(ids), { success: '回收站已清空' });
  return (
    <>
      <Button variant="destructive-outline" disabled={!ids.length} onClick={() => setOpen(true)}><Trash2 />清空回收站</Button>
      <ConfirmDialog
        open={open} onOpenChange={setOpen} title="清空回收站" confirmText="清空" loading={remove.isPending}
        desc={<>将永久删除回收站中的 {ids.length} 个窗口及其本地数据，无法恢复。</>}
        onConfirm={() => remove.mutate(undefined, { onSuccess: () => setOpen(false) })}
      />
    </>
  );
}

function ListEmpty({ tab, filtered, kernels }: { tab: ListTab; filtered: boolean; kernels: number }) {
  const openCreate = useUi((s) => s.openCreate);
  if (filtered) return <EmptyState icon={<Search />} title="没有匹配的窗口" desc="换个关键词，或重置筛选条件" />;
  if (tab === 'trash') return <EmptyState icon={<Trash2 />} title="回收站是空的" desc="删除的窗口会先放在这里，可随时恢复" />;
  if (tab === 'favorite') return <EmptyState icon={<Star />} title="还没有收藏" desc="鼠标移到窗口名称上，点星标即可收藏" />;
  if (tab === 'running') return <EmptyState icon={<AppWindow />} title="没有正在运行的窗口" />;
  if (!kernels) return <EmptyState icon={<LayoutList />} title="未检测到内核" desc="请先在 RoxyBrowser 官方客户端中下载任意版本内核" />;
  return <EmptyState icon={<LayoutList />} title="还没有窗口" desc="数量不限，可一次批量创建，并为每个窗口分配不同代理" action={<Button onClick={() => openCreate()}><Plus />新建窗口</Button>} />;
}
