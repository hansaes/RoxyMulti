import { LayoutGrid, Radar } from 'lucide-react';
import { Tooltip } from '@/components/ui/tooltip';
import { useAppState } from '@/lib/api';
import { useUi, type Page } from '@/lib/store';
import { cn } from '@/lib/utils';
import { ProfilesPage } from '@/features/profiles-page';
import { ProbePage } from '@/features/probe-page';

const NAV: { key: Page; label: string; icon: typeof LayoutGrid }[] = [
  { key: 'profiles', label: '窗口', icon: LayoutGrid },
  { key: 'probe', label: 'IP 探查', icon: Radar },
];

export default function App() {
  const page = useUi((s) => s.page);
  const setPage = useUi((s) => s.setPage);
  const running = useAppState().data?.profiles.filter((p) => p.running && !p.deletedAt).length ?? 0;

  return (
    <div className="flex h-full">
      <aside className="flex w-[72px] shrink-0 flex-col items-center gap-1 border-r bg-card py-3">
        <div className="mb-3 grid size-9 place-items-center rounded-xl bg-gradient-to-br from-[#1677ff] to-[#7b61ff] text-sm font-bold text-white shadow-sm">R</div>
        {NAV.map(({ key, label, icon: Icon }) => (
          <Tooltip key={key} content={label} side="right">
            <button
              onClick={() => setPage(key)}
              className={cn(
                'relative flex w-14 cursor-pointer flex-col items-center gap-1 rounded-lg py-2 text-[11px] transition-colors',
                page === key ? 'bg-primary-soft text-primary' : 'text-[#4e5969] hover:bg-muted',
              )}
            >
              <Icon className="size-5" />
              {label}
              {key === 'profiles' && running > 0 && <span className="absolute top-1 right-2 min-w-4 rounded-full bg-success px-1 text-[10px] leading-4 text-white">{running}</span>}
            </button>
          </Tooltip>
        ))}
      </aside>
      <main className="min-w-0 flex-1">
        {/* 两页都保持挂载，切换时保留检测结果与筛选状态 */}
        <div className={cn('h-full', page !== 'profiles' && 'hidden')}><ProfilesPage /></div>
        <div className={cn('h-full', page !== 'probe' && 'hidden')}><ProbePage /></div>
      </main>
    </div>
  );
}
