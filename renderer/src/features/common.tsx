import * as React from 'react';
import { AlertTriangle, CircleCheck, CircleX, Globe, MapPin, Network, Route, Timer } from 'lucide-react';
import { Badge } from '@/components/ui/badge';
import { Tooltip } from '@/components/ui/tooltip';
import { cn } from '@/lib/utils';
import { formatTime, latencyTone, proxyLabel } from '@/lib/format';
import type { IpInfo, Profile } from '@/lib/types';

export function WindowsLogo({ className }: { className?: string }) {
  return (
    <svg viewBox="0 0 16 16" className={className} fill="currentColor" aria-hidden>
      <path d="M0 2.2 6.5 1.3v6.2H0zM7.3 1.2 16 0v7.5H7.3zM0 8.4h6.5v6.3L0 13.8zM7.3 8.4H16V16l-8.7-1.2z" />
    </svg>
  );
}

export function OsBadge({ os }: { os?: string }) {
  const mac = os === 'macOS';
  return (
    <Tooltip content={os || '未知系统'}>
      <span className={cn('grid size-7 place-items-center rounded-md border bg-card', mac ? 'text-[#1d2129]' : 'text-[#1677ff]')}>
        {mac ? <span className="text-[9px] leading-none font-bold">mac</span> : <WindowsLogo className="size-3.5" />}
      </span>
    </Tooltip>
  );
}

// 出口时区与指纹时区不一致时，网站很容易识别出代理
export function timezoneMismatch(p: Profile) {
  return !!(p.ipInfo?.ok && p.summary && p.ipInfo.timezone && p.ipInfo.timezone !== p.summary.timeZone);
}

export function ProxyIndicator({ profile }: { profile: Profile }) {
  const info = profile.ipInfo;
  const tone = !info ? 'bg-[#c9cdd4]' : info.ok ? 'bg-success' : 'bg-destructive';
  const via = profile.proxy.enabled ? proxyLabel(profile.proxy) : '未设置代理（跟随系统代理）';
  const content = (
    <div className="space-y-0.5">
      <div>{via}</div>
      {profile.proxy.enabled && profile.proxy.upstream.mode !== 'none' && <div className="text-white/70">前置：{profile.proxy.upstream.mode === 'system' ? '系统代理' : profile.proxy.upstream.url}</div>}
      {info?.ok && <div className="text-white/70">{info.ip} · {[info.country, info.city].filter(Boolean).join(' ')} · {info.ms}ms</div>}
      {info && !info.ok && <div className="text-[#ff9a9a]">{info.error}</div>}
      {!info && <div className="text-white/70">尚未检测</div>}
    </div>
  );
  return (
    <Tooltip content={content}>
      <span className="relative grid size-7 place-items-center rounded-md border bg-card">
        {info?.ok && info.countryCode
          ? <span className="text-[10px] font-semibold tracking-tight text-[#4e5969]">{info.countryCode}</span>
          : <Globe className={cn('size-4', profile.proxy.enabled ? 'text-[#4e5969]' : 'text-[#c9cdd4]')} />}
        <span className={cn('absolute -top-0.5 -right-0.5 size-2 rounded-full ring-2 ring-card', tone)} />
      </span>
    </Tooltip>
  );
}

export function IpResultCard({ info, route, checkedAt, profile, className, action }: {
  info: IpInfo; route?: string; checkedAt?: number; profile?: Profile; className?: string; action?: React.ReactNode;
}) {
  const mismatch = profile && timezoneMismatch(profile);
  return (
    <div className={cn('rounded-lg border bg-card p-3.5', className)}>
      <div className="flex items-start justify-between gap-3">
        <div className="flex items-center gap-2.5">
          <span className="grid size-9 place-items-center rounded-lg bg-success/10 text-success"><CircleCheck className="size-5" /></span>
          <div>
            <div className="font-mono text-[15px] font-semibold">{info.ip}</div>
            <div className="text-xs text-muted-foreground">{[info.country, info.region, info.city].filter(Boolean).join(' · ')}</div>
          </div>
        </div>
        <div className="flex items-center gap-2">
          <span className={cn('flex items-center gap-1 text-xs font-medium', latencyTone(info.ms))}><Timer className="size-3.5" />{info.ms}ms</span>
          {action}
        </div>
      </div>
      <div className="mt-3 grid grid-cols-2 gap-x-4 gap-y-1.5 text-xs">
        <Kv icon={<Network />} k="运营商" v={info.org} />
        <Kv icon={<Globe />} k="时区" v={info.timezone} />
        <Kv icon={<MapPin />} k="坐标" v={info.lat != null ? `${info.lat}, ${info.lon}` : '—'} />
        {checkedAt ? <Kv icon={<Timer />} k="检测于" v={formatTime(checkedAt)} /> : <Kv icon={<Globe />} k="国家代码" v={info.countryCode} />}
        {route && <Kv className="col-span-2" icon={<Route />} k="链路" v={route} mono />}
      </div>
      {mismatch && profile?.summary && (
        <div className="mt-3 flex items-center gap-2 rounded-md bg-warning/10 px-2.5 py-1.5 text-xs text-warning">
          <AlertTriangle className="size-3.5 shrink-0" />
          指纹时区 {profile.summary.timeZone} 与出口时区 {info.timezone} 不一致
        </div>
      )}
    </div>
  );
}

export function IpErrorCard({ error, className }: { error: string; className?: string }) {
  return (
    <div className={cn('flex items-start gap-2.5 rounded-lg border border-destructive/25 bg-destructive/5 p-3.5', className)}>
      <CircleX className="mt-0.5 size-4 shrink-0 text-destructive" />
      <div className="min-w-0">
        <div className="text-[13px] font-medium text-destructive">检测失败</div>
        <div className="mt-0.5 text-xs break-all text-[#4e5969]">{error}</div>
      </div>
    </div>
  );
}

function Kv({ icon, k, v, mono, className }: { icon: React.ReactNode; k: string; v?: string | number; mono?: boolean; className?: string }) {
  return (
    <div className={cn('flex min-w-0 items-center gap-1.5 [&_svg]:size-3.5 [&_svg]:shrink-0 [&_svg]:text-muted-foreground', className)}>
      {icon}
      <span className="shrink-0 text-muted-foreground">{k}</span>
      <span className={cn('truncate text-foreground', mono && 'font-mono')}>{v || '—'}</span>
    </div>
  );
}

export function EmptyState({ icon, title, desc, action }: { icon: React.ReactNode; title: string; desc?: string; action?: React.ReactNode }) {
  return (
    <div className="flex flex-col items-center justify-center gap-2 py-20 text-center">
      <div className="grid size-12 place-items-center rounded-xl bg-muted text-muted-foreground [&_svg]:size-6">{icon}</div>
      <div className="mt-1 text-sm font-medium">{title}</div>
      {desc && <div className="max-w-sm text-xs text-muted-foreground">{desc}</div>}
      {action && <div className="mt-2">{action}</div>}
    </div>
  );
}

export function StatusBadge({ running }: { running: boolean }) {
  return running
    ? <Badge variant="success"><span className="size-1.5 animate-pulse rounded-full bg-success" />运行中</Badge>
    : <Badge>已停止</Badge>;
}
