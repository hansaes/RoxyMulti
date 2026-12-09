import { invoke } from '@tauri-apps/api/core';
import type { Api } from './types';

// 后台命令出错时返回字符串，统一包成 Error 方便界面读 err.message
async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(cmd, args);
  } catch (err) {
    throw new Error(typeof err === 'string' ? err : ((err as { message?: string })?.message ?? String(err)));
  }
}

export const tauriApi: Api = {
  state: () => call('state'),
  create: (opts) => call('profile_create', { opts }),
  update: (ids, patch) => call('profile_update', { ids, patch }),
  fingerprint: (id) => call('profile_fingerprint', { id }),
  regenerate: (id) => call('profile_regenerate', { id }),
  align: (id) => call('profile_align', { id }),
  trash: (ids) => call('profile_trash', { ids }),
  restore: (ids) => call('profile_restore', { ids }),
  remove: (ids) => call('profile_delete', { ids }),
  duplicate: (id, count) => call('profile_duplicate', { id, count }),
  launch: (id) => call('profile_launch', { id }),
  launchBatch: (ids) => call('profile_launch_batch', { ids }),
  close: (ids) => call('profile_close', { ids }),
  closeAll: () => call('profile_close_all'),
  assignProxies: (ids, lines, upstream, autoAlign) => call('profile_assign_proxies', { ids, lines, upstream, autoAlign }),
  checkProfiles: (ids) => call('proxy_check_profiles', { ids }),
  probe: (req) => call('proxy_probe', { req }),
  parseProxy: (value) => call('proxy_parse', { value }),
  openDataDir: () => call('open_data_dir'),
  exportProfiles: (ids) => call('export_profiles', { ids }),
  importProfiles: () => call('import_profiles'),
  openExternal: (url) => call('open_external', { url }),
  saveTemplate: (tpl) => call('template_save', { tpl }),
  deleteTemplate: (id) => call('template_delete', { id }),
};
