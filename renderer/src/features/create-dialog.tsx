import * as React from 'react';
import { BookmarkPlus, Plus } from 'lucide-react';
import { toast } from 'sonner';
import { Button } from '@/components/ui/button';
import { Dialog, DialogBody, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import { Field, Input, Textarea } from '@/components/ui/input';
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/popover';
import { Select } from '@/components/ui/select';
import { Switch } from '@/components/ui/switch';
import { api, useAppState, useProfileAction, useSetTemplates } from '@/lib/api';
import { useUi } from '@/lib/store';
import type { CreateOptions, Template } from '@/lib/types';
import { UpstreamField } from './proxy-form';

interface Draft {
  name: string; count: number; kernelVersion: string; urls: string; project: string; tags: string; checkPage: boolean;
  windowWidth: number; windowHeight: number; proxies: string; upstream: CreateOptions['upstream'];
}

const splitLines = (s: string) => s.split('\n').map((x) => x.trim()).filter(Boolean);
const splitTags = (s: string) => s.split(/[,，\s]+/).filter(Boolean);

function fromTemplate(kernel: string, t?: Template): Draft {
  return {
    name: '', count: 1, kernelVersion: kernel, urls: (t?.urls ?? []).join('\n'), project: t?.project ?? '默认项目',
    tags: (t?.tags ?? []).join(' '), checkPage: t?.checkPage ?? true, windowWidth: 1280, windowHeight: 800,
    proxies: '', upstream: { mode: 'none', url: '' },
  };
}

export function toCreateOptions(d: Draft): CreateOptions {
  return {
    name: d.name, count: d.count, kernelVersion: d.kernelVersion, startUrls: splitLines(d.urls), checkPage: d.checkPage,
    windowWidth: d.windowWidth, windowHeight: d.windowHeight, project: d.project, tags: splitTags(d.tags), remark: '',
    proxies: splitLines(d.proxies), upstream: d.upstream,
  };
}

// 按模板直接创建一个窗口（快速创建）
export function templateOptions(kernel: string, t?: Template): CreateOptions {
  return toCreateOptions(fromTemplate(kernel, t));
}

export function CreateDialog({ projects }: { projects: string[]; tags: string[] }) {
  const open = useUi((s) => s.createOpen);
  const templateId = useUi((s) => s.createTemplateId);
  const setOpen = useUi((s) => s.setCreateOpen);
  const { data } = useAppState();
  const kernels = data?.kernels ?? [];
  const templates = data?.templates ?? [];
  const [tplId, setTplId] = React.useState('');
  const [form, setForm] = React.useState<Draft>(() => fromTemplate(''));

  React.useEffect(() => {
    if (!open) return;
    const t = templates.find((x) => x.id === templateId) ?? templates.find((x) => x.isDefault);
    setTplId(t?.id ?? '');
    setForm(fromTemplate(data?.defaultKernelVersion ?? '', t));
  }, [open]); // eslint-disable-line react-hooks/exhaustive-deps

  const set = (patch: Partial<Draft>) => setForm((f) => ({ ...f, ...patch }));
  const pickTemplate = (id: string) => {
    setTplId(id === '_' ? '' : id);
    const t = templates.find((x) => x.id === id);
    setForm((f) => ({ ...fromTemplate(f.kernelVersion, t), name: f.name, count: f.count, proxies: f.proxies, upstream: f.upstream }));
  };

  const proxies = splitLines(form.proxies);
  const create = useProfileAction((opts: CreateOptions) => api.create(opts), {
    success: (_v, d) => `已创建 ${'created' in d ? (d.created as string[]).length : ''} 个窗口`, error: '创建失败',
  });

  return (
    <Dialog open={open} onOpenChange={setOpen}>
      <DialogContent className="max-w-2xl">
        <DialogHeader>
          <DialogTitle>新建窗口</DialogTitle>
          <DialogDescription>每个窗口独立指纹与数据目录，数量不限</DialogDescription>
        </DialogHeader>
        <DialogBody className="grid grid-cols-2 gap-x-4 gap-y-3.5">
          <Field label="模板" className="col-span-2">
            <Select
              value={tplId || '_'}
              onValueChange={pickTemplate}
              options={[{ value: '_', label: '不使用模板' }, ...templates.map((t) => ({ value: t.id, label: `${t.name}${t.isDefault ? '（默认）' : ''}` }))]}
            />
          </Field>
          <Field label="名称前缀" hint="留空则自动编号"><Input autoFocus value={form.name} onChange={(e) => set({ name: e.target.value })} placeholder="如 shop-us" /></Field>
          <div className="grid grid-cols-2 gap-3">
            <Field label="数量"><Input type="number" min={1} max={500} value={form.count} onChange={(e) => set({ count: Math.max(1, Number(e.target.value) || 1) })} /></Field>
            <Field label="内核">
              <Select value={form.kernelVersion} onValueChange={(kernelVersion) => set({ kernelVersion })} options={kernels.map((k) => ({ value: k.version, label: k.version }))} placeholder="无可用内核" />
            </Field>
          </div>
          <Field label="项目">
            <Input list="project-options" value={form.project} onChange={(e) => set({ project: e.target.value })} />
            <datalist id="project-options">{projects.map((p) => <option key={p} value={p} />)}</datalist>
          </Field>
          <Field label="标签" hint="逗号或空格分隔"><Input value={form.tags} onChange={(e) => set({ tags: e.target.value })} placeholder="如 美区 主号" /></Field>
          <Field label="首次启动打开的页面（每行一个）" className="col-span-2" hint="之后再打开窗口会自动恢复上次的标签页">
            <Textarea value={form.urls} onChange={(e) => set({ urls: e.target.value })} className="min-h-16 font-mono text-xs" placeholder={'https://www.google.com\nhttps://mail.google.com'} />
          </Field>
          <label className="col-span-2 flex cursor-pointer items-center justify-between rounded-lg border px-3 py-2.5">
            <div>
              <div className="text-[13px] font-medium">启动时打开环境检测页</div>
              <div className="text-xs text-muted-foreground">自动检测出口 IP、IP 风险、时区/语言/WebRTC 一致性和常用平台连通性</div>
            </div>
            <Switch checked={form.checkPage} onCheckedChange={(checkPage) => set({ checkPage })} />
          </label>
          <Field label="窗口宽"><Input type="number" value={form.windowWidth} onChange={(e) => set({ windowWidth: Number(e.target.value) || 1280 })} /></Field>
          <Field label="窗口高"><Input type="number" value={form.windowHeight} onChange={(e) => set({ windowHeight: Number(e.target.value) || 800 })} /></Field>
          <Field
            label={`代理（每行一个，可选${proxies.length ? `，已填 ${proxies.length} 条` : ''}）`}
            className="col-span-2"
            hint={proxies.length > 0 && proxies.length < form.count ? '代理少于窗口数，将按顺序循环分配' : '支持 vless/vmess/trojan/ss 节点链接、http://user:pass@host:port、socks5://host:port、host:port:user:pass'}
          >
            <Textarea value={form.proxies} onChange={(e) => set({ proxies: e.target.value })} className="min-h-20 font-mono text-xs" placeholder={'socks5://user:pass@1.2.3.4:1080\n5.6.7.8:8000:user:pass'} />
          </Field>
          {proxies.length > 0 && <div className="col-span-2"><UpstreamField value={form.upstream} onChange={(upstream) => set({ upstream })} /></div>}
        </DialogBody>
        <DialogFooter className="justify-between">
          <SaveAsTemplate draft={form} onSaved={setTplId} />
          <div className="flex gap-2">
            <Button variant="outline" onClick={() => setOpen(false)}>取消</Button>
            <Button loading={create.isPending} disabled={!kernels.length} onClick={() => create.mutate(toCreateOptions(form), { onSuccess: () => setOpen(false) })}>
              {!create.isPending && <Plus />}创建 {form.count} 个窗口
            </Button>
          </div>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

function SaveAsTemplate({ draft, onSaved }: { draft: Draft; onSaved: (id: string) => void }) {
  const [open, setOpen] = React.useState(false);
  const [name, setName] = React.useState('');
  const setTemplates = useSetTemplates();
  const save = async () => {
    try {
      const list = await api.saveTemplate({ name, urls: splitLines(draft.urls), project: draft.project, tags: splitTags(draft.tags), checkPage: draft.checkPage });
      setTemplates(list);
      const created = list.find((t) => t.name === name.trim());
      if (created) onSaved(created.id);
      toast.success(`已保存模板「${name.trim()}」`);
      setOpen(false);
      setName('');
    } catch (e) {
      toast.error((e as Error).message);
    }
  };
  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger asChild><Button variant="ghost"><BookmarkPlus />存为模板</Button></PopoverTrigger>
      <PopoverContent align="start" className="w-64 space-y-2">
        <div className="text-xs text-muted-foreground">保存当前的启动页面、项目、标签和检测页设置</div>
        <Input autoFocus value={name} onChange={(e) => setName(e.target.value)} onKeyDown={(e) => e.key === 'Enter' && name.trim() && save()} placeholder="模板名称" />
        <Button size="sm" className="w-full" disabled={!name.trim()} onClick={save}>保存</Button>
      </PopoverContent>
    </Popover>
  );
}
