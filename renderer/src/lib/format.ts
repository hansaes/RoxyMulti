import type { ProxyConfig } from './types';

export function formatTime(ts?: number | null) {
  if (!ts) return '—';
  const d = new Date(ts);
  const p = (n: number) => String(n).padStart(2, '0');
  return `${d.getFullYear()}/${p(d.getMonth() + 1)}/${p(d.getDate())} ${p(d.getHours())}:${p(d.getMinutes())}:${p(d.getSeconds())}`;
}

export function timeAgo(ts?: number | null) {
  if (!ts) return '';
  const s = Math.round((Date.now() - ts) / 1000);
  if (s < 60) return '刚刚';
  if (s < 3600) return `${Math.floor(s / 60)} 分钟前`;
  if (s < 86400) return `${Math.floor(s / 3600)} 小时前`;
  return `${Math.floor(s / 86400)} 天前`;
}

export function proxyLabel(p?: ProxyConfig) {
  if (!p || !p.enabled || !p.host) return '';
  if (p.type === 'xray') return `${linkProtocol(p.link)} ${p.linkName || `${p.host}:${p.port}`}`;
  return `${p.type.toUpperCase()} ${p.host}:${p.port}`;
}

export function linkProtocol(link?: string) {
  return (/^([a-z0-9]+):\/\//i.exec(link || '')?.[1] || 'link').toUpperCase();
}

export function upstreamLabel(p?: ProxyConfig, systemProxy?: string) {
  const up = p?.upstream;
  if (!up || up.mode === 'none') return '';
  return up.mode === 'system' ? `系统代理 ${systemProxy || ''}`.trim() : up.url;
}

export function latencyTone(ms: number) {
  if (ms < 800) return 'text-success';
  if (ms < 2000) return 'text-warning';
  return 'text-destructive';
}
