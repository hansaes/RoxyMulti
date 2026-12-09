import * as React from 'react';
import { toast } from 'sonner';
import { CheckCircle2, Copy, Globe, House, ListChecks, Loader2, Radar, Server, XCircle } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { Field, Input, Textarea } from '@/components/ui/input';
import { api, useAppState } from '@/lib/api';
import { latencyTone } from '@/lib/format';
import { cn } from '@/lib/utils';
import type { ProbeRequest, ProbeResult, Upstream } from '@/lib/types';
import { IpErrorCard, IpResultCard } from './common';
import { UpstreamField } from './proxy-form';

type Outcome = { ok: true; data: ProbeResult } | { ok: false; error: string };

async function run(req: ProbeRequest): Promise<Outcome> {
  try { return { ok: true, data: await api.probe(req) }; } catch (err) { return { ok: false, error: (err as Error).message }; }
}

export function ProbePage() {
  return (
    <div className="h-full overflow-y-auto p-4">
      <div className="mx-auto max-w-5xl space-y-4">
        <div>
          <h2 className="flex items-center gap-2 text-base font-semibold"><Radar className="size-5 text-primary" />IP 探查</h2>
          <p className="mt-0.5 text-xs text-muted-foreground">查看本机与系统代理的出口，单个或批量检测代理是否可用、出口在哪、延迟多少</p>
        </div>
        <div className="grid grid-cols-2 gap-4">
          <QuickCard icon={<House />} title="本机直连" desc="不经过任何代理的真实出口" req={{ mode: 'direct' }} />
          <SystemCard />
        </div>
        <SingleProbe />
        <BatchProbe />
      </div>
    </div>
  );
}

function Section({ title, icon, children, extra }: { title: string; icon: React.ReactNode; children: React.ReactNode; extra?: React.ReactNode }) {
  return (
    <section className="rounded-xl border bg-card">
      <div className="flex items-center justify-between border-b px-4 py-3">
        <h3 className="flex items-center gap-2 text-[13px] font-semibold [&_svg]:size-4 [&_svg]:text-muted-foreground">{icon}{title}</h3>
        {extra}
      </div>
      <div className="p-4">{children}</div>
    </section>
  );
}

function QuickCard({ icon, title, desc, req, disabled }: { icon: React.ReactNode; title: string; desc: string; req: ProbeRequest; disabled?: boolean }) {
  const [busy, setBusy] = React.useState(false);
  const [out, setOut] = React.useState<Outcome | null>(null);
  const go = async () => { setBusy(true); setOut(await run(req)); setBusy(false); };
  return (
    <Section title={title} icon={icon} extra={<Button size="sm" variant="outline" loading={busy} disabled={disabled} onClick={go}>检测</Button>}>
      {out?.ok ? <IpResultCard info={out.data} route={out.data.route} className="border-0 p-0" />
        : out ? <IpErrorCard error={out.error} />
          : <div className="py-6 text-center text-xs text-muted-foreground">{desc}</div>}
    </Section>
  );
}

function SystemCard() {
  const sys = useAppState().data?.systemProxy;
  return <QuickCard icon={<Server />} title={`系统代理${sys ? ` · ${sys}` : ''}`} desc={sys ? '未设置代理的窗口实际走这里' : '系统代理未开启'} req={{ mode: 'system' }} disabled={!sys} />;
}

function SingleProbe() {
  const [value, setValue] = React.useState('');
  const [upstream, setUpstream] = React.useState<Upstream>({ mode: 'none', url: '' });
  const [busy, setBusy] = React.useState(false);
  const [out, setOut] = React.useState<Outcome | null>(null);
  const go = async () => { setBusy(true); setOut(null); setOut(await run({ mode: 'string', value, upstream })); setBusy(false); };
  return (
    <Section title="检测单个代理" icon={<Globe />}>
      <div className="grid grid-cols-[1fr_300px] gap-4">
        <div className="space-y-3">
          <Field label="代理地址" hint="支持 vless/vmess/trojan/ss 节点链接、http://user:pass@host:port、socks5://host:port、host:port:user:pass">
            <div className="flex gap-2">
              <Input value={value} onChange={(e) => setValue(e.target.value)} onKeyDown={(e) => e.key === 'Enter' && value.trim() && go()} placeholder="socks5://user:pass@1.2.3.4:1080" className="font-mono text-xs" />
              <Button loading={busy} disabled={!value.trim()} onClick={go}>检测</Button>
            </div>
          </Field>
          {out?.ok && <IpResultCard info={out.data} route={out.data.route} />}
          {out && !out.ok && <IpErrorCard error={out.error} />}
        </div>
        <UpstreamField value={upstream} onChange={setUpstream} />
      </div>
    </Section>
  );
}

interface BatchRow { line: string; state: 'pending' | 'running' | 'done'; out?: Outcome }

function BatchProbe() {
  const [text, setText] = React.useState('');
  const [upstream, setUpstream] = React.useState<Upstream>({ mode: 'none', url: '' });
  const [rows, setRows] = React.useState<BatchRow[]>([]);
  const busy = rows.some((r) => r.state !== 'done');
  const okRows = rows.filter((r) => r.out?.ok);

  const go = async () => {
    const lines = Array.from(new Set(text.split('\n').map((s) => s.trim()).filter(Boolean)));
    const next: BatchRow[] = lines.map((line) => ({ line, state: 'pending' }));
    setRows(next);
    let i = 0;
    // 4 路并发，兼顾速度与 IP 查询接口的频率限制
    const worker = async () => {
      while (i < lines.length) {
        const k = i++;
        setRows((r) => r.map((x, j) => (j === k ? { ...x, state: 'running' } : x)));
        const out = await run({ mode: 'string', value: lines[k], upstream });
        setRows((r) => r.map((x, j) => (j === k ? { ...x, state: 'done', out } : x)));
      }
    };
    await Promise.all(Array.from({ length: Math.min(4, lines.length) }, worker));
  };

  const copyOk = async () => {
    await navigator.clipboard.writeText(okRows.map((r) => r.line).join('\n'));
    toast.success(`已复制 ${okRows.length} 条可用代理`);
  };

  return (
    <Section
      title="批量检测"
      icon={<ListChecks />}
      extra={rows.length > 0 && !busy && (
        <div className="flex items-center gap-3 text-xs">
          <span className="text-success">可用 {okRows.length}</span>
          <span className="text-destructive">失败 {rows.length - okRows.length}</span>
          <Button size="sm" variant="outline" disabled={!okRows.length} onClick={copyOk}><Copy />复制可用</Button>
        </div>
      )}
    >
      <div className="grid grid-cols-[1fr_300px] gap-4">
        <div className="space-y-2">
          <Textarea value={text} onChange={(e) => setText(e.target.value)} className="min-h-32 font-mono text-xs" placeholder={'一行一个代理\nsocks5://user:pass@1.2.3.4:1080\n5.6.7.8:8000:user:pass'} />
          <Button loading={busy} disabled={!text.trim()} onClick={go}>开始检测</Button>
        </div>
        <UpstreamField value={upstream} onChange={setUpstream} />
      </div>
      {rows.length > 0 && (
        <div className="mt-4 overflow-hidden rounded-lg border">
          <table className="w-full text-xs [&_td]:border-t [&_td]:px-3 [&_td]:py-2 [&_th]:px-3 [&_th]:py-2 [&_th]:text-left [&_th]:font-medium">
            <thead className="bg-[#f7f8fa] text-[#4e5969]"><tr><th className="w-10">状态</th><th>代理</th><th>出口 IP</th><th>位置</th><th>时区</th><th className="w-20 text-right">延迟</th></tr></thead>
            <tbody>
              {rows.map((r, idx) => (
                <tr key={idx}>
                  <td>{r.state !== 'done' ? <Loader2 className={cn('size-4 text-muted-foreground', r.state === 'running' && 'animate-spin')} />
                    : r.out?.ok ? <CheckCircle2 className="size-4 text-success" /> : <XCircle className="size-4 text-destructive" />}</td>
                  <td className="max-w-56 truncate font-mono" title={r.line}>{r.line}</td>
                  {r.out?.ok ? (
                    <>
                      <td className="font-mono">{r.out.data.ip}</td>
                      <td>{[r.out.data.country, r.out.data.city].filter(Boolean).join(' · ')}</td>
                      <td>{r.out.data.timezone}</td>
                      <td className={cn('text-right font-medium', latencyTone(r.out.data.ms))}>{r.out.data.ms}ms</td>
                    </>
                  ) : (
                    <td colSpan={4} className="max-w-0 truncate text-destructive" title={r.out && !r.out.ok ? r.out.error : ''}>{r.out && !r.out.ok ? r.out.error : r.state === 'running' ? '检测中…' : '等待中'}</td>
                  )}
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </Section>
  );
}
