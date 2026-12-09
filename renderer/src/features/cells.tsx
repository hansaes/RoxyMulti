import * as React from 'react';
import { Check, FilePen, FolderKanban, Plus, Tag, X } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { Input, Textarea } from '@/components/ui/input';
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/popover';
import { Tooltip } from '@/components/ui/tooltip';
import { api, useProfileAction } from '@/lib/api';
import { cn } from '@/lib/utils';
import type { Profile } from '@/lib/types';

export function RemarkCell({ profile }: { profile: Profile }) {
  const [open, setOpen] = React.useState(false);
  const [text, setText] = React.useState(profile.remark);
  const save = useProfileAction((remark: string) => api.update(profile.id, { remark }), { success: '备注已保存' });
  React.useEffect(() => { if (open) setText(profile.remark); }, [open, profile.remark]);
  return (
    <Popover open={open} onOpenChange={setOpen}>
      <Tooltip content={profile.remark ? <span className="whitespace-pre-wrap">{profile.remark}</span> : '添加备注'}>
        <PopoverTrigger asChild>
          <button className={cn('flex max-w-full cursor-pointer items-center gap-1.5 rounded-md px-1.5 py-1 text-left transition-colors hover:bg-muted', profile.remark ? 'text-[#4e5969]' : 'text-muted-foreground')}>
            <FilePen className="size-4 shrink-0" />
            {profile.remark && <span className="truncate text-xs">{profile.remark}</span>}
          </button>
        </PopoverTrigger>
      </Tooltip>
      <PopoverContent className="w-72">
        <Textarea autoFocus value={text} onChange={(e) => setText(e.target.value)} placeholder="账号、用途、注意事项…" className="min-h-24" />
        <div className="mt-2 flex justify-end gap-2">
          <Button size="sm" variant="outline" onClick={() => setOpen(false)}>取消</Button>
          <Button size="sm" loading={save.isPending} onClick={() => save.mutate(text.trim(), { onSuccess: () => setOpen(false) })}>保存</Button>
        </div>
      </PopoverContent>
    </Popover>
  );
}

// 标签/项目共用的「已有项 + 新建」选择器
function TokenPicker({ options, value, multi, placeholder, onChange }: {
  options: string[]; value: string[]; multi: boolean; placeholder: string; onChange: (v: string[]) => void;
}) {
  const [input, setInput] = React.useState('');
  const list = Array.from(new Set([...options, ...value])).filter((o) => o.toLowerCase().includes(input.trim().toLowerCase()));
  const toggle = (o: string) => {
    if (!multi) return onChange([o]);
    onChange(value.includes(o) ? value.filter((x) => x !== o) : [...value, o]);
  };
  const add = () => {
    const v = input.trim();
    if (!v) return;
    if (!value.includes(v)) onChange(multi ? [...value, v] : [v]);
    setInput('');
  };
  return (
    <div className="space-y-2">
      <div className="flex gap-1.5">
        <Input autoFocus value={input} placeholder={placeholder} onChange={(e) => setInput(e.target.value)} onKeyDown={(e) => e.key === 'Enter' && add()} />
        <Button size="icon" variant="outline" onClick={add} disabled={!input.trim()}><Plus /></Button>
      </div>
      <div className="max-h-48 space-y-0.5 overflow-y-auto">
        {list.length === 0 && <div className="py-3 text-center text-xs text-muted-foreground">回车创建「{input.trim()}」</div>}
        {list.map((o) => (
          <button key={o} onClick={() => toggle(o)} className="flex w-full cursor-pointer items-center justify-between rounded-md px-2 py-1.5 text-[13px] hover:bg-muted">
            <span className="truncate">{o}</span>
            {value.includes(o) && <Check className="size-4 text-primary" />}
          </button>
        ))}
      </div>
    </div>
  );
}

export function TagsCell({ profile, allTags }: { profile: Profile; allTags: string[] }) {
  const save = useProfileAction((tags: string[]) => api.update(profile.id, { tags }));
  return (
    <Popover>
      <PopoverTrigger asChild>
        <button className="flex max-w-full cursor-pointer flex-wrap items-center gap-1 rounded-md p-1 transition-colors hover:bg-muted">
          {profile.tags.length === 0
            ? <span className="grid size-6 place-items-center rounded-full bg-muted text-muted-foreground"><Tag className="size-3.5" /></span>
            : profile.tags.slice(0, 2).map((t) => <span key={t} className="max-w-20 truncate rounded bg-primary-soft px-1.5 py-0.5 text-[11px] text-primary">{t}</span>)}
          {profile.tags.length > 2 && <span className="text-[11px] text-muted-foreground">+{profile.tags.length - 2}</span>}
        </button>
      </PopoverTrigger>
      <PopoverContent className="w-60">
        {profile.tags.length > 0 && (
          <div className="mb-2 flex flex-wrap gap-1">
            {profile.tags.map((t) => (
              <span key={t} className="inline-flex items-center gap-0.5 rounded bg-primary-soft py-0.5 pr-0.5 pl-1.5 text-[11px] text-primary">
                {t}
                <button className="cursor-pointer rounded p-0.5 hover:bg-primary/10" onClick={() => save.mutate(profile.tags.filter((x) => x !== t))}><X className="size-3" /></button>
              </span>
            ))}
          </div>
        )}
        <TokenPicker multi options={allTags} value={profile.tags} placeholder="输入标签" onChange={(tags) => save.mutate(tags)} />
      </PopoverContent>
    </Popover>
  );
}

export function ProjectPicker({ projects, value, onChange, children }: { projects: string[]; value?: string; onChange: (p: string) => void; children: React.ReactNode }) {
  const [open, setOpen] = React.useState(false);
  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger asChild>{children}</PopoverTrigger>
      <PopoverContent className="w-60" align="start">
        <TokenPicker multi={false} options={projects} value={value ? [value] : []} placeholder="新建项目" onChange={([p]) => { if (p) { onChange(p); setOpen(false); } }} />
      </PopoverContent>
    </Popover>
  );
}

export function ProjectCell({ profile, projects }: { profile: Profile; projects: string[] }) {
  const save = useProfileAction((project: string) => api.update(profile.id, { project }));
  return (
    <ProjectPicker projects={projects} value={profile.project} onChange={(p) => save.mutate(p)}>
      <button className="inline-flex max-w-full cursor-pointer items-center gap-1 rounded-md bg-muted px-2 py-1 text-xs text-[#4e5969] transition-colors hover:bg-[#e5e6eb]">
        <FolderKanban className="size-3.5 shrink-0" /><span className="truncate">{profile.project}</span>
      </button>
    </ProjectPicker>
  );
}
