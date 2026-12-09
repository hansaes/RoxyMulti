import { create } from 'zustand';

export type Page = 'profiles' | 'probe';
export type ListTab = 'all' | 'favorite' | 'running' | 'trash';
export type SortKey = 'seq' | 'name' | 'lastOpenedAt';
export type ProxyFilter = 'all' | 'ok' | 'fail' | 'unchecked' | 'none';

interface UiState {
  page: Page;
  tab: ListTab;
  search: string;
  project: string;
  tag: string;
  proxyFilter: ProxyFilter;
  sort: { key: SortKey; desc: boolean };
  selected: Set<string>;
  editingId: string | null;
  createOpen: boolean;
  batchProxyOpen: boolean;
  templatesOpen: boolean;
  createTemplateId: string;
  setPage: (p: Page) => void;
  setTab: (t: ListTab) => void;
  setSearch: (s: string) => void;
  setFilters: (f: Partial<Pick<UiState, 'project' | 'tag' | 'proxyFilter'>>) => void;
  toggleSort: (k: SortKey) => void;
  toggleSelect: (id: string) => void;
  setSelected: (ids: string[]) => void;
  setEditing: (id: string | null) => void;
  setCreateOpen: (v: boolean) => void;
  setBatchProxyOpen: (v: boolean) => void;
  setTemplatesOpen: (v: boolean) => void;
  openCreate: (templateId?: string) => void;
}

export const useUi = create<UiState>((set) => ({
  page: 'profiles',
  tab: 'all',
  search: '',
  project: '',
  tag: '',
  proxyFilter: 'all',
  sort: { key: 'seq', desc: true },
  selected: new Set(),
  editingId: null,
  createOpen: false,
  batchProxyOpen: false,
  templatesOpen: false,
  createTemplateId: '',
  setPage: (page) => set({ page }),
  setTab: (tab) => set({ tab, selected: new Set() }),
  setSearch: (search) => set({ search }),
  setFilters: (f) => set(f),
  toggleSort: (key) => set((s) => ({ sort: { key, desc: s.sort.key === key ? !s.sort.desc : key !== 'name' } })),
  toggleSelect: (id) => set((s) => {
    const next = new Set(s.selected);
    if (next.has(id)) next.delete(id); else next.add(id);
    return { selected: next };
  }),
  setSelected: (ids) => set({ selected: new Set(ids) }),
  setEditing: (editingId) => set({ editingId }),
  setCreateOpen: (createOpen) => set({ createOpen }),
  setBatchProxyOpen: (batchProxyOpen) => set({ batchProxyOpen }),
  setTemplatesOpen: (templatesOpen) => set({ templatesOpen }),
  openCreate: (createTemplateId = '') => set({ createOpen: true, createTemplateId }),
}));
