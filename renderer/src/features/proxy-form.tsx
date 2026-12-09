import * as React from 'react';
import { ClipboardPaste, Eye, EyeOff, Wifi } from 'lucide-react';
import { toast } from 'sonner';
import { Button } from '@/components/ui/button';
import { Field, Input, Textarea } from '@/components/ui/input';
import { Select } from '@/components/ui/select';
import { Switch } from '@/components/ui/switch';
import { api, useAppState } from '@/lib/api';
import { linkProtocol } from '@/lib/format';
import type { ProbeResult, Profile, ProxyConfig, Upstream } from '@/lib/types';
import { IpErrorCard, IpResultCard } from './common';

export function UpstreamField({ value, onChange }: { value: Upstream; onChange: (u: Upstream) => void }) {
  const systemProxy = useAppState().data?.systemProxy;
  return (
    <div className="space-y-2">
      <Field label="前置代理" hint="链式代理：浏览器 → 前置代理 → 目标代理 → 网站。目标代理需要翻墙才能连上时选「系统代理」。">
        <Select
          value={value.mode}
          onValueChange={(mode) => onChange({ ...value, mode: mode as Upstream['mode'] })}
          options={[
            { value: 'none', label: '无（直连目标代理）' },
            { value: 'system', label: `系统代理${systemProxy ? `（${systemProxy}）` : '（未开启）'}` },
            { value: 'custom', label: '自定义' },
          ]}
        />
      </Field>
      {value.mode === 'custom' && (
        <Input value={value.url} onChange={(e) => onChange({ ...value, url: e.target.value.trim() })} placeholder="http://127.0.0.1:10808、socks5://…，也可以是 vless:// 等分享链接" className="font-mono text-xs" />
      )}
    </div>
  );
}

// 窗口代理编辑 + 检测 + 校准
export function ProxyForm({ value, onChange, profile, onAlign }: {
  value: ProxyConfig; onChange: (p: ProxyConfig) => void; profile?: Profile; onAlign?: () => void;
}) {
  const [paste, setPaste] = React.useState('');
  const [showPass, setShowPass] = React.useState(false);
  const [testing, setTesting] = React.useState(false);
  const [result, setResult] = React.useState<{ ok: true; data: ProbeResult } | { ok: false; error: string } | null>(null);
  const set = (patch: Partial<ProxyConfig>) => onChange({ ...value, ...patch });

  const applyPaste = async () => {
    const parsed = await api.parseProxy(paste);
    if (!parsed) return toast.error('无法识别，支持 vless/vmess/trojan/ss 分享链接、http://user:pass@host:port、socks5://host:port、host:port:user:pass');
    onChange({ ...value, link: '', linkName: '', ...parsed, enabled: true });
    setPaste('');
    toast.success(parsed.type === 'xray' ? `已识别 ${linkProtocol(parsed.link)} 节点：${parsed.linkName}` : '已识别代理');
  };

  const test = async () => {
    setTesting(true);
    setResult(null);
    try {
      setResult({ ok: true, data: await api.probe({ mode: 'profile', proxy: value }) });
    } catch (err) {
      setResult({ ok: false, error: (err as Error).message });
    } finally {
      setTesting(false);
    }
  };

  return (
    <div className="space-y-4">
      <div className="flex items-center justify-between rounded-lg bg-muted px-3 py-2.5">
        <div>
          <div className="text-[13px] font-medium">使用代理</div>
          <div className="text-xs text-muted-foreground">关闭时浏览器跟随系统代理</div>
        </div>
        <Switch checked={value.enabled} onCheckedChange={(enabled) => set({ enabled })} />
      </div>

      <div className="flex gap-2">
        <Input value={paste} onChange={(e) => setPaste(e.target.value)} onKeyDown={(e) => e.key === 'Enter' && paste && applyPaste()} placeholder="粘贴代理或节点链接自动识别：vless://…、socks5://user:pass@1.2.3.4:1080" />
        <Button variant="outline" disabled={!paste.trim()} onClick={applyPaste}><ClipboardPaste />识别</Button>
      </div>

      <Field label="类型">
        <Select
          value={value.type}
          onValueChange={(type) => set({ type: type as ProxyConfig['type'], enabled: true })}
          options={[{ value: 'http', label: 'HTTP' }, { value: 'socks5', label: 'SOCKS5' }, { value: 'xray', label: '节点链接（VLESS / VMess / Trojan / SS）' }]}
        />
      </Field>

      {value.type === 'xray' ? (
        <LinkFields value={value} onChange={onChange} />
      ) : (
      <>
      <div className="grid grid-cols-[1fr_110px] gap-3">
        <Field label="主机"><Input value={value.host} onChange={(e) => set({ host: e.target.value.trim(), enabled: true })} placeholder="1.2.3.4" /></Field>
        <Field label="端口"><Input value={value.port} onChange={(e) => set({ port: e.target.value.replace(/\D/g, '') })} placeholder="1080" /></Field>
      </div>
      <div className="grid grid-cols-2 gap-3">
        <Field label="账号"><Input value={value.username} onChange={(e) => set({ username: e.target.value })} placeholder="可选" /></Field>
        <Field label="密码">
          <div className="relative">
            <Input type={showPass ? 'text' : 'password'} value={value.password} onChange={(e) => set({ password: e.target.value })} placeholder="可选" className="pr-8" />
            <button type="button" onClick={() => setShowPass((v) => !v)} className="absolute top-1/2 right-2 -translate-y-1/2 cursor-pointer text-muted-foreground hover:text-foreground">
              {showPass ? <EyeOff className="size-4" /> : <Eye className="size-4" />}
            </button>
          </div>
        </Field>
      </div>
      </>
      )}

      <UpstreamField value={value.upstream} onChange={(upstream) => set({ upstream })} />

      <label className="flex cursor-pointer items-start justify-between gap-3 rounded-lg border px-3 py-2.5">
        <div>
          <div className="text-[13px] font-medium">启动前检测并按 IP 校准</div>
          <div className="text-xs text-muted-foreground">每次打开窗口先测出口 IP，自动对齐语言、时区和地理位置；代理不通则不启动</div>
        </div>
        <Switch checked={value.autoAlign} onCheckedChange={(autoAlign) => set({ autoAlign })} />
      </label>

      <div className="space-y-2">
        <Button variant="outline" className="w-full" loading={testing} disabled={value.type === 'xray' ? !value.link : !value.host || !value.port} onClick={test}>
          {!testing && <Wifi />}{testing ? '检测中…' : '检测代理'}
        </Button>
        {result?.ok && (
          <IpResultCard
            info={result.data}
            route={result.data.route}
            action={profile && onAlign && result.data.timezone !== profile.summary?.timeZone
              ? <Button size="sm" variant="soft" onClick={onAlign}>按此 IP 校准</Button> : undefined}
          />
        )}
        {result && !result.ok && <IpErrorCard error={result.error} />}
      </div>
    </div>
  );
}

// 分享链接：粘贴后由主进程解析出节点名、地址，启动时用 Xray 承载
function LinkFields({ value, onChange }: { value: ProxyConfig; onChange: (p: ProxyConfig) => void }) {
  const update = async (link: string) => {
    const parsed = link.trim() ? await api.parseProxy(link.trim()) : null;
    onChange(parsed?.type === 'xray' ? { ...value, ...parsed, enabled: true } : { ...value, link, linkName: '', host: '', port: '' });
  };
  return (
    <div className="space-y-2">
      <Field label="节点链接" hint="由内置的 Xray 内核承载，支持 REALITY / Vision / WS / gRPC / XHTTP 等传输">
        <Textarea value={value.link || ''} onChange={(e) => update(e.target.value)} className="min-h-20 font-mono text-xs break-all" placeholder="vless://uuid@host:443?security=reality&…#节点名" />
      </Field>
      {value.link && (
        value.host ? (
          <div className="flex items-center gap-2 rounded-md bg-muted px-2.5 py-1.5 text-xs">
            <span className="rounded bg-primary-soft px-1.5 py-0.5 font-medium text-primary">{linkProtocol(value.link)}</span>
            <span className="truncate font-medium">{value.linkName}</span>
            <span className="ml-auto shrink-0 font-mono text-muted-foreground">{value.host}:{value.port}</span>
          </div>
        ) : <div className="text-xs text-destructive">链接无法识别</div>
      )}
    </div>
  );
}
