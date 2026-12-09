export type ProxyType = 'http' | 'socks5' | 'xray';
export type UpstreamMode = 'none' | 'system' | 'custom';

export interface Upstream { mode: UpstreamMode; url: string }

export interface ProxyConfig {
  enabled: boolean;
  type: ProxyType;
  host: string;
  port: string;
  username: string;
  password: string;
  /** type 为 xray 时的分享链接（vless/vmess/trojan/ss） */
  link?: string;
  linkName?: string;
  bypass: string;
  upstream: Upstream;
  autoAlign: boolean;
}

export interface IpInfo {
  ip: string;
  country: string;
  countryCode: string;
  region: string;
  city: string;
  org: string;
  timezone: string;
  lat: number;
  lon: number;
  ms: number;
}

export type ProfileIpInfo =
  | ({ ok: true; via: 'proxy' | 'system' | 'direct'; checkedAt: number } & IpInfo)
  | { ok: false; via: 'proxy' | 'system' | 'direct'; error: string; checkedAt: number };

export interface Summary {
  computerName: string;
  macAddress: string;
  timeZone: string;
  language: string;
  userAgent: string;
  screen: string;
  cores: number | null;
  memory: number | null;
  webgl: string;
  webglVendor: string;
  platform: string;
  os: string;
  osVersion: string;
  geo: string;
}

export interface Profile {
  id: string;
  seq: number;
  name: string;
  remark: string;
  tags: string[];
  project: string;
  favorite?: boolean;
  kernelVersion: string;
  build?: string;
  createdAt: number;
  lastOpenedAt?: number;
  deletedAt?: number;
  startupUrls: string[];
  checkPage?: boolean;
  startupParam: string;
  windowWidth: number;
  windowHeight: number;
  startMaximized?: boolean;
  disableGpu?: boolean;
  ignoreCertErrors?: boolean;
  proxy: ProxyConfig;
  ipInfo?: ProfileIpInfo;
  running: boolean;
  pid: number | null;
  port: number | null;
  startedAt: number | null;
  summary: Summary | null;
}

export interface Template {
  id: string;
  name: string;
  urls: string[];
  project: string;
  tags: string[];
  checkPage: boolean;
  isDefault: boolean;
}

export interface Kernel { version: string; build: string; exe: string }

export interface AppState {
  profiles: Profile[];
  kernels: Kernel[];
  defaultKernelVersion: string | null;
  dataRoot: string;
  systemProxy: string;
  templates: Template[];
}

export interface ProbeResult extends IpInfo { route: string }

export type ProbeRequest =
  | { mode: 'direct' }
  | { mode: 'system' }
  | { mode: 'string'; value: string; upstream: Upstream }
  | { mode: 'profile'; proxy: ProxyConfig };

export interface CreateOptions {
  name: string;
  count: number;
  kernelVersion: string;
  startUrls: string[];
  checkPage: boolean;
  windowWidth: number;
  windowHeight: number;
  project: string;
  tags: string[];
  remark: string;
  proxies: string[];
  upstream: Upstream;
}

export interface Api {
  state(): Promise<AppState>;
  create(opts: CreateOptions): Promise<{ created: string[]; profiles: Profile[] }>;
  update(ids: string | string[], patch: Partial<Profile>): Promise<Profile[]>;
  fingerprint(id: string): Promise<Record<string, unknown> | null>;
  regenerate(id: string): Promise<Profile[]>;
  align(id: string): Promise<Profile[]>;
  trash(ids: string[]): Promise<Profile[]>;
  restore(ids: string[]): Promise<Profile[]>;
  remove(ids: string[]): Promise<Profile[]>;
  duplicate(id: string, count: number): Promise<Profile[]>;
  launch(id: string): Promise<{ id: string; pid?: number; already?: boolean; profiles: Profile[] }>;
  launchBatch(ids: string[]): Promise<{ results: { id: string; ok: boolean; error: string | null }[]; profiles: Profile[] }>;
  close(ids: string | string[]): Promise<Profile[]>;
  closeAll(): Promise<Profile[]>;
  assignProxies(ids: string[], lines: string[], upstream: Upstream, autoAlign: boolean): Promise<Profile[]>;
  checkProfiles(ids: string[]): Promise<Profile[]>;
  probe(req: ProbeRequest): Promise<ProbeResult>;
  parseProxy(str: string): Promise<Pick<ProxyConfig, 'type' | 'host' | 'port' | 'username' | 'password' | 'link' | 'linkName'> | null>;
  openDataDir(): Promise<void>;
  exportProfiles(ids: string[]): Promise<{ saved: boolean; count?: number; sessions?: number; warnings?: string[] }>;
  importProfiles(): Promise<{ imported: number; sessions?: number; profiles?: Profile[]; warnings?: string[] }>;
  openExternal(url: string): Promise<void>;
  saveTemplate(tpl: Partial<Template>): Promise<Template[]>;
  deleteTemplate(id: string): Promise<Template[]>;
}
