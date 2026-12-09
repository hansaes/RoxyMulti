import * as React from 'react';
import { Dices, MapPinned, Wifi } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { DialogDescription, DialogFooter, DialogHeader, DialogTitle, Dialog, SheetContent } from '@/components/ui/dialog';
import { Field, Input, Textarea } from '@/components/ui/input';
import { Select } from '@/components/ui/select';
import { Switch } from '@/components/ui/switch';
import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/components/ui/tabs';
import { api, useAppState, useProfileAction } from '@/lib/api';
import { useUi } from '@/lib/store';
import type { Profile } from '@/lib/types';
import { IpErrorCard, IpResultCard, StatusBadge, timezoneMismatch } from './common';
import { ProxyForm } from './proxy-form';

type Form = Pick<Profile, 'name' | 'remark' | 'project' | 'kernelVersion' | 'startupParam' | 'windowWidth' | 'windowHeight' | 'startMaximized' | 'disableGpu' | 'ignoreCertErrors' | 'proxy' | 'checkPage'> & { urls: string };

const toForm = (p: Profile): Form => ({
  name: p.name, remark: p.remark, project: p.project, kernelVersion: p.kernelVersion, startupParam: p.startupParam,
  windowWidth: p.windowWidth, windowHeight: p.windowHeight, startMaximized: !!p.startMaximized, disableGpu: !!p.disableGpu,
  ignoreCertErrors: !!p.ignoreCertErrors, proxy: p.proxy, checkPage: p.checkPage !== false, urls: (p.startupUrls || []).join('\n'),
});

export function EditSheet({ projects }: { projects: string[] }) {
  const editingId = useUi((s) => s.editingId);
  const setEditing = useUi((s) => s.setEditing);
  const { data } = useAppState();
  const profile = data?.profiles.find((p) => p.id === editingId);
  return (
    <Dialog open={!!profile} onOpenChange={(v) => !v && setEditing(null)}>
      {profile && <EditBody key={profile.id} profile={profile} projects={projects} kernels={data?.kernels.map((k) => k.version) ?? []} onClose={() => setEditing(null)} />}
    </Dialog>
  );
}

function EditBody({ profile, projects, kernels, onClose }: { profile: Profile; projects: string[]; kernels: string[]; onClose: () => void }) {
  const [form, setForm] = React.useState(() => toForm(profile));
  const [tab, setTab] = React.useState('basic');
  const set = (patch: Partial<Form>) => setForm((f) => ({ ...f, ...patch }));

  const save = useProfileAction(() => {
    const { urls, ...rest } = form;
    return api.update(profile.id, { ...rest, name: rest.name.trim() || profile.name, startupUrls: urls.split('\n').map((s) => s.trim()).filter(Boolean) });
  }, { success: profile.running ? '已保存，重启窗口后生效' : '已保存', error: '保存失败' });
  const align = useProfileAction(() => api.align(profile.id), { success: '已按出口 IP 校准语言、时区与定位' });
  const reroll = useProfileAction(() => api.regenerate(profile.id), { success: '指纹已重新生成' });
  const check = useProfileAction(() => api.checkProfiles([profile.id]), { error: '检测失败' });

  // 校准依赖已保存的出口信息，代理改动先落盘再检测
  const saveThenAlign = () => save.mutate(undefined, {
    onSuccess: () => check.mutate(undefined, { onSuccess: () => align.mutate(undefined) }),
  });

  const s = profile.summary;
  return (
    <SheetContent>
      <DialogHeader>
        <div className="flex items-center gap-2">
          <DialogTitle className="truncate">{profile.name}</DialogTitle>
          <StatusBadge running={profile.running} />
        </div>
        <DialogDescription className="font-mono">#{String(profile.seq).padStart(3, '0')} · {profile.id} · 内核 {profile.kernelVersion}</DialogDescription>
      </DialogHeader>

      <Tabs value={tab} onValueChange={setTab} className="flex min-h-0 flex-1 flex-col">
        <TabsList className="px-3">
          <TabsTrigger value="basic">基础设置</TabsTrigger>
          <TabsTrigger value="proxy">代理</TabsTrigger>
          <TabsTrigger value="fp">指纹与出口</TabsTrigger>
        </TabsList>
        <div className="min-h-0 flex-1 overflow-y-auto px-5 py-4">
          <TabsContent value="basic" className="grid grid-cols-2 gap-x-4 gap-y-3.5">
            <Field label="名称"><Input value={form.name} onChange={(e) => set({ name: e.target.value })} /></Field>
            <Field label="项目">
              <Input list="edit-projects" value={form.project} onChange={(e) => set({ project: e.target.value })} />
              <datalist id="edit-projects">{projects.map((p) => <option key={p} value={p} />)}</datalist>
            </Field>
            <Field label="备注" className="col-span-2"><Textarea value={form.remark} onChange={(e) => set({ remark: e.target.value })} className="min-h-16" /></Field>
            <Field label="首次启动打开的页面（每行一个）" className="col-span-2" hint="窗口打开过之后，再次启动会自动恢复上次的标签页"><Textarea value={form.urls} onChange={(e) => set({ urls: e.target.value })} className="min-h-16 font-mono text-xs" /></Field>
            <Field label="窗口宽"><Input type="number" value={form.windowWidth} onChange={(e) => set({ windowWidth: Number(e.target.value) || 1280 })} /></Field>
            <Field label="窗口高"><Input type="number" value={form.windowHeight} onChange={(e) => set({ windowHeight: Number(e.target.value) || 800 })} /></Field>
            <Field label="内核版本"><Select value={form.kernelVersion} onValueChange={(kernelVersion) => set({ kernelVersion })} options={kernels.map((k) => ({ value: k, label: k }))} /></Field>
            <Field label="附加启动参数" hint="分号分隔"><Input value={form.startupParam} onChange={(e) => set({ startupParam: e.target.value })} placeholder="--disable-features=..." className="font-mono text-xs" /></Field>
            <div className="col-span-2 divide-y rounded-lg border">
              <ToggleRow label="启动时打开环境检测页" checked={!!form.checkPage} onChange={(checkPage) => set({ checkPage })} />
              <ToggleRow label="启动时最大化" checked={!!form.startMaximized} onChange={(startMaximized) => set({ startMaximized })} />
              <ToggleRow label="禁用 GPU 加速" checked={!!form.disableGpu} onChange={(disableGpu) => set({ disableGpu })} />
              <ToggleRow label="忽略证书错误" checked={!!form.ignoreCertErrors} onChange={(ignoreCertErrors) => set({ ignoreCertErrors })} />
            </div>
          </TabsContent>

          <TabsContent value="proxy">
            <ProxyForm value={form.proxy} onChange={(proxy) => set({ proxy })} profile={profile} onAlign={saveThenAlign} />
          </TabsContent>

          <TabsContent value="fp" className="space-y-4">
            <div className="space-y-2">
              <div className="flex items-center justify-between">
                <span className="text-xs font-medium text-muted-foreground">出口 IP（按已保存的代理）</span>
                <Button size="sm" variant="outline" loading={check.isPending} onClick={() => check.mutate(undefined)}>{!check.isPending && <Wifi />}重新检测</Button>
              </div>
              {profile.ipInfo?.ok
                ? <IpResultCard info={profile.ipInfo} checkedAt={profile.ipInfo.checkedAt} profile={profile} />
                : profile.ipInfo ? <IpErrorCard error={profile.ipInfo.error} />
                  : <div className="rounded-lg border border-dashed py-6 text-center text-xs text-muted-foreground">尚未检测</div>}
            </div>

            <div className="flex gap-2">
              <Button variant={timezoneMismatch(profile) ? 'default' : 'outline'} className="flex-1" disabled={!profile.ipInfo?.ok || profile.running} loading={align.isPending} onClick={() => align.mutate(undefined)}>
                {!align.isPending && <MapPinned />}按出口 IP 校准
              </Button>
              <Button variant="outline" className="flex-1" disabled={profile.running} loading={reroll.isPending} onClick={() => reroll.mutate(undefined)}>{!reroll.isPending && <Dices />}重掷指纹</Button>
            </div>
            {profile.running && <p className="text-xs text-muted-foreground">窗口运行中，关闭后才能修改指纹。</p>}

            {s && (
              <dl className="grid grid-cols-[96px_1fr] gap-x-3 gap-y-2 rounded-lg border p-3.5 text-xs [&_dd]:min-w-0 [&_dd]:break-all [&_dt]:text-muted-foreground">
                <dt>系统</dt><dd>{s.os === 'Windows' ? (parseInt(s.osVersion, 10) >= 13 ? 'Windows 11' : 'Windows 10') : `${s.os} ${s.osVersion}`}</dd>
                <dt>User-Agent</dt><dd className="font-mono">{s.userAgent}</dd>
                <dt>时区</dt><dd>{s.timeZone}</dd>
                <dt>语言</dt><dd>{s.language}</dd>
                <dt>地理位置</dt><dd className="font-mono">{s.geo}</dd>
                <dt>屏幕</dt><dd>{s.screen}</dd>
                <dt>CPU / 内存</dt><dd>{s.cores} 核 / {s.memory} GB</dd>
                <dt>WebGL 厂商</dt><dd>{s.webglVendor}</dd>
                <dt>WebGL 渲染器</dt><dd>{s.webgl}</dd>
                <dt>计算机名</dt><dd className="font-mono">{s.computerName}</dd>
                <dt>MAC</dt><dd className="font-mono">{s.macAddress}</dd>
              </dl>
            )}
          </TabsContent>
        </div>
      </Tabs>

      <DialogFooter>
        <Button variant="outline" onClick={onClose}>关闭</Button>
        <Button loading={save.isPending} onClick={() => save.mutate(undefined)}>保存配置</Button>
      </DialogFooter>
    </SheetContent>
  );
}

function ToggleRow({ label, checked, onChange }: { label: string; checked: boolean; onChange: (v: boolean) => void }) {
  return (
    <label className="flex cursor-pointer items-center justify-between px-3 py-2.5 text-[13px]">
      {label}<Switch checked={checked} onCheckedChange={onChange} />
    </label>
  );
}
