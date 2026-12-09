import { QueryClient, useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { toast } from 'sonner';
import type { AppState, Profile, Template } from './types';
import { tauriApi } from './bridge';

export const api = tauriApi;

export const queryClient = new QueryClient({
  defaultOptions: { queries: { refetchOnWindowFocus: true, retry: 1, staleTime: 1000 } },
});

const STATE_KEY = ['state'] as const;

// 运行状态靠轮询同步，内核窗口被手动关掉也能及时反映
export function useAppState() {
  return useQuery({ queryKey: STATE_KEY, queryFn: () => api.state(), refetchInterval: 3000 });
}

export function useSetProfiles() {
  const qc = useQueryClient();
  return (profiles: Profile[]) => qc.setQueryData<AppState>(STATE_KEY, (s) => (s ? { ...s, profiles } : s));
}

export function useSetTemplates() {
  const qc = useQueryClient();
  return (templates: Template[]) => qc.setQueryData<AppState>(STATE_KEY, (s) => (s ? { ...s, templates } : s));
}

type ProfilesResult = Profile[] | { profiles?: Profile[] };

// 所有返回最新列表的操作走同一套：成功即回写缓存，失败统一提示
export function useProfileAction<TVars>(
  fn: (vars: TVars) => Promise<ProfilesResult>,
  opts: { success?: string | ((vars: TVars, data: ProfilesResult) => string | undefined); error?: string } = {},
) {
  const setProfiles = useSetProfiles();
  return useMutation({
    mutationFn: fn,
    onSuccess: (data, vars) => {
      const list = Array.isArray(data) ? data : data.profiles;
      if (list) setProfiles(list);
      const msg = typeof opts.success === 'function' ? opts.success(vars, data) : opts.success;
      if (msg) toast.success(msg);
    },
    onError: (err: Error) => toast.error(opts.error ? `${opts.error}：${err.message}` : err.message),
  });
}
