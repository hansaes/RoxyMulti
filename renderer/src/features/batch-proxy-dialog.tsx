import * as React from 'react';
import { Button } from '@/components/ui/button';
import { Dialog, DialogBody, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import { Field, Textarea } from '@/components/ui/input';
import { Switch } from '@/components/ui/switch';
import { api, useProfileAction } from '@/lib/api';
import { useUi } from '@/lib/store';
import type { Upstream } from '@/lib/types';
import { UpstreamField } from './proxy-form';

// 一行一个代理，按顺序分给选中的窗口
export function BatchProxyDialog({ ids }: { ids: string[] }) {
  const open = useUi((s) => s.batchProxyOpen);
  const setOpen = useUi((s) => s.setBatchProxyOpen);
  const [text, setText] = React.useState('');
  const [upstream, setUpstream] = React.useState<Upstream>({ mode: 'none', url: '' });
  const [autoAlign, setAutoAlign] = React.useState(true);
  const lines = text.split('\n').map((s) => s.trim()).filter(Boolean);
  const assign = useProfileAction(() => api.assignProxies(ids, lines, upstream, autoAlign), { success: `已为 ${ids.length} 个窗口设置代理`, error: '设置失败' });

  React.useEffect(() => { if (open) setText(''); }, [open]);

  return (
    <Dialog open={open} onOpenChange={setOpen}>
      <DialogContent className="max-w-xl">
        <DialogHeader>
          <DialogTitle>批量设置代理</DialogTitle>
          <DialogDescription>为选中的 {ids.length} 个窗口分配代理，一行一个，按顺序分配{lines.length > 0 && lines.length < ids.length && '，不足时循环使用'}</DialogDescription>
        </DialogHeader>
        <DialogBody className="space-y-4">
          <Field label={`代理列表（${lines.length} 条）`} hint="支持 vless/vmess/trojan/ss 节点链接、http://user:pass@host:port、socks5://host:port、host:port:user:pass">
            <Textarea autoFocus value={text} onChange={(e) => setText(e.target.value)} className="min-h-36 font-mono text-xs" placeholder={'socks5://user:pass@1.2.3.4:1080\nhttp://5.6.7.8:8000\n9.9.9.9:3128:user:pass'} />
          </Field>
          <UpstreamField value={upstream} onChange={setUpstream} />
          <label className="flex cursor-pointer items-center justify-between rounded-lg border px-3 py-2.5">
            <span className="text-[13px]">启动前检测并按 IP 校准时区/语言</span>
            <Switch checked={autoAlign} onCheckedChange={setAutoAlign} />
          </label>
        </DialogBody>
        <DialogFooter>
          <Button variant="outline" onClick={() => setOpen(false)}>取消</Button>
          <Button loading={assign.isPending} disabled={!lines.length || !ids.length} onClick={() => assign.mutate(undefined, { onSuccess: () => setOpen(false) })}>应用</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
