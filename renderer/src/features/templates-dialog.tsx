import * as React from 'react';
import { LayoutTemplate, Plus, Star, Trash2 } from 'lucide-react';
import { toast } from 'sonner';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import { Field, Input, Textarea } from '@/components/ui/input';
import { Switch } from '@/components/ui/switch';
import { api, useAppState, useSetTemplates } from '@/lib/api';
import { useUi } from '@/lib/store';
import { cn } from '@/lib/utils';
import type { Template } from '@/lib/types';
import { EmptyState } from './common';

const blank = (): Template => ({ id: '', name: '', urls: [], project: '默认项目', tags: [], checkPage: true, isDefault: false });

export function TemplatesDialog() {
  const open = useUi((s) => s.templatesOpen);
  const setOpen = useUi((s) => s.setTemplatesOpen);
  const templates = useAppState().data?.templates ?? [];
  const setTemplates = useSetTemplates();
  const [cur, setCur] = React.useState<Template>(blank);
  const [urls, setUrls] = React.useState('');
  const [tags, setTags] = React.useState('');
  const [busy, setBusy] = React.useState(false);

  const select = (t: Template) => { setCur(t); setUrls(t.urls.join('\n')); setTags(t.tags.join(' ')); };
  React.useEffect(() => { if (open) select(templates[0] ?? blank()); }, [open]); // eslint-disable-line react-hooks/exhaustive-deps

  const save = async () => {
    setBusy(true);
    try {
      const list = await api.saveTemplate({ ...cur, urls: urls.split('\n'), tags: tags.split(/[,，\s]+/).filter(Boolean) });
      setTemplates(list);
      select(list.find((t) => t.id === cur.id) ?? list[list.length - 1]);
      toast.success('模板已保存');
    } catch (e) {
      toast.error((e as Error).message);
    } finally {
      setBusy(false);
    }
  };
  const remove = async () => {
    const list = await api.deleteTemplate(cur.id);
    setTemplates(list);
    select(list[0] ?? blank());
    toast.success('模板已删除');
  };

  return (
    <Dialog open={open} onOpenChange={setOpen}>
      <DialogContent className="max-w-3xl">
        <DialogHeader>
          <DialogTitle>窗口模板</DialogTitle>
          <DialogDescription>模板决定新窗口首次打开的页面、所属项目、标签，以及是否打开环境检测页。默认模板用于「快速创建」。</DialogDescription>
        </DialogHeader>
        <div className="grid min-h-[380px] grid-cols-[220px_1fr]">
          <div className="flex flex-col border-r p-2">
            <div className="flex-1 space-y-0.5 overflow-y-auto">
              {templates.length === 0 && <EmptyState icon={<LayoutTemplate />} title="暂无模板" />}
              {templates.map((t) => (
                <button key={t.id} onClick={() => select(t)} className={cn('flex w-full cursor-pointer items-center justify-between rounded-md px-2.5 py-2 text-left text-[13px] hover:bg-muted', cur.id === t.id && 'bg-primary-soft text-primary hover:bg-primary-soft')}>
                  <span className="truncate">{t.name}</span>
                  {t.isDefault && <Star className="size-3.5 shrink-0 text-[#ffb400]" fill="currentColor" />}
                </button>
              ))}
            </div>
            <Button variant="outline" size="sm" className="mt-2" onClick={() => select(blank())}><Plus />新建模板</Button>
          </div>
          <div className="space-y-3.5 overflow-y-auto px-5 py-4">
            <Field label="模板名称"><Input value={cur.name} onChange={(e) => setCur({ ...cur, name: e.target.value })} placeholder="如 美区电商" /></Field>
            <Field label="首次启动打开的页面（每行一个）" hint="之后再打开窗口会自动恢复上次的标签页">
              <Textarea value={urls} onChange={(e) => setUrls(e.target.value)} className="min-h-28 font-mono text-xs" placeholder={'https://www.amazon.com\nhttps://sellercentral.amazon.com'} />
            </Field>
            <div className="grid grid-cols-2 gap-3">
              <Field label="项目"><Input value={cur.project} onChange={(e) => setCur({ ...cur, project: e.target.value })} /></Field>
              <Field label="标签" hint="逗号或空格分隔"><Input value={tags} onChange={(e) => setTags(e.target.value)} /></Field>
            </div>
            <div className="divide-y rounded-lg border">
              <label className="flex cursor-pointer items-center justify-between px-3 py-2.5 text-[13px]">启动时打开环境检测页<Switch checked={cur.checkPage} onCheckedChange={(checkPage) => setCur({ ...cur, checkPage })} /></label>
              <label className="flex cursor-pointer items-center justify-between px-3 py-2.5 text-[13px]">设为默认模板（快速创建使用）<Switch checked={cur.isDefault} onCheckedChange={(isDefault) => setCur({ ...cur, isDefault })} /></label>
            </div>
          </div>
        </div>
        <DialogFooter className="justify-between">
          <Button variant="destructive-outline" disabled={!cur.id} onClick={remove}><Trash2 />删除</Button>
          <Button loading={busy} disabled={!cur.name.trim()} onClick={save}>{cur.id ? '保存修改' : '创建模板'}</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
