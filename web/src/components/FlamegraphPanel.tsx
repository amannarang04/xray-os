import { Activity } from 'lucide-react';
import { useXrayStore } from '../store/xrayStore';
import { SchedSlice } from '../types/telemetry';

function colorForTask(slice: SchedSlice): {
  bar: string;
  dot: string;
  text: string;
} {
  if (slice.name === 'wm_desktop') {
    return { bar: 'bg-cyan-400', dot: 'bg-cyan-400', text: 'text-cyan-300' };
  }
  if (slice.name === 'bg_telemetry') {
    return { bar: 'bg-emerald-400', dot: 'bg-emerald-400', text: 'text-emerald-300' };
  }
  if (slice.name === 'cpu_hog') {
    // Alternate amber/rose if multiple hogs are active
    return slice.pid % 2 === 1
      ? { bar: 'bg-amber-500', dot: 'bg-amber-500', text: 'text-amber-300' }
      : { bar: 'bg-rose-500', dot: 'bg-rose-500', text: 'text-rose-300' };
  }
  return { bar: 'bg-slate-600', dot: 'bg-slate-500', text: 'text-slate-400' };
}

export function FlamegraphPanel() {
  const latestSched = useXrayStore((s) => s.latestSched);
  const schedSamples = useXrayStore((s) => s.schedSamples);

  const slices = latestSched?.slices ?? [];
  const totalTicks = slices.reduce((acc, s) => acc + s.ticks, 0);
  const idleTicks = slices
    .filter((s) => s.name === 'idle')
    .reduce((acc, s) => acc + s.ticks, 0);
  const cpuLoadPct =
    totalTicks > 0 ? Math.round(((totalTicks - idleTicks) / totalTicks) * 100) : 0;

  return (
    <div className="rounded-lg border border-zinc-800/90 bg-[#080b11] p-3">
      <div className="mb-2 flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-2">
          <Activity className="h-3.5 w-3.5 text-cyan-400" />
          <span className="font-mono text-[11px] font-semibold tracking-wider text-zinc-200">
            CPU SCHEDULER FLAMEGRAPH
          </span>
        </div>

        <div className="flex items-center gap-2 font-mono text-[10px]">
          <span className="rounded border border-zinc-800 bg-[#05070b] px-1.5 py-0.5 text-zinc-300 tabular-nums">
            CS/s:{' '}
            <span className="font-semibold text-cyan-300">
              {latestSched ? latestSched.cs_per_sec : '--'}
            </span>
          </span>
          <span className="rounded border border-zinc-800 bg-[#05070b] px-1.5 py-0.5 text-zinc-300 tabular-nums">
            Load:{' '}
            <span
              className={`font-semibold ${
                cpuLoadPct >= 85 ? 'text-amber-300' : 'text-emerald-300'
              }`}
            >
              {latestSched ? `${cpuLoadPct}%` : '--'}
            </span>
          </span>
        </div>
      </div>

      {/* Horizontal Stacked Execution Bar */}
      <div className="mb-2 h-4 w-full overflow-hidden rounded border border-zinc-800 bg-[#05070b] flex">
        {totalTicks === 0 ? (
          <div className="flex h-full w-full items-center justify-center font-mono text-[9px] text-zinc-600">
            Waiting for 250ms sched_sample...
          </div>
        ) : (
          slices.map((s) => {
            if (s.ticks === 0) return null;
            const pct = (s.ticks / totalTicks) * 100;
            const colors = colorForTask(s);
            return (
              <div
                key={s.pid}
                style={{ width: `${pct}%` }}
                title={`PID ${s.pid} (${s.name}): ${s.ticks}/${totalTicks} ticks (${pct.toFixed(1)}%)`}
                className={`${colors.bar} h-full border-r border-black/40 last:border-r-0 transition-all duration-200`}
              />
            );
          })
        )}
      </div>

      {/* Per-Task Legend */}
      {slices.length > 0 && (
        <div className="mb-2.5 flex flex-wrap gap-2 font-mono text-[10px]">
          {slices.map((s) => {
            const pct = totalTicks > 0 ? Math.round((s.ticks / totalTicks) * 100) : 0;
            const colors = colorForTask(s);
            const isActive = latestSched?.active_pid === s.pid;
            return (
              <div
                key={s.pid}
                className={`inline-flex items-center gap-1.5 rounded border px-1.5 py-0.5 ${
                  isActive
                    ? 'border-zinc-700 bg-zinc-900'
                    : 'border-zinc-800/70 bg-[#05070b]'
                }`}
              >
                <span className={`h-2 w-2 rounded-sm ${colors.dot}`} />
                <span className={colors.text}>
                  #{s.pid} {s.name}
                </span>
                <span className="text-zinc-500 tabular-nums">{pct}%</span>
              </div>
            );
          })}
        </div>
      )}

      {/* Rolling 30-Sample Mini Timeline */}
      <div>
        <div className="mb-1 flex items-center justify-between font-mono text-[9px] text-zinc-500">
          <span>ROLLING 30-SAMPLE TIMELINE (7.5s)</span>
          <span>250ms / col</span>
        </div>
        <div className="grid h-10 grid-cols-30 items-end gap-[2px] rounded border border-zinc-800/80 bg-[#05070b] p-1">
          {Array.from({ length: 30 }).map((_, idx) => {
            const offset = 30 - schedSamples.length;
            const sample = idx >= offset ? schedSamples[idx - offset] : null;
            if (!sample) {
              return (
                <div
                  key={idx}
                  className="h-full w-full rounded-[1px] bg-zinc-900/50"
                />
              );
            }
            const sum = sample.slices.reduce((a, b) => a + b.ticks, 0) || 1;
            return (
              <div
                key={sample.seq}
                title={`ticks=${sample.ticks} cs=${sample.cs_per_sec}/s`}
                className="flex h-full w-full flex-col-reverse overflow-hidden rounded-[1px] bg-zinc-900"
              >
                {sample.slices.map((s) => {
                  if (s.ticks === 0) return null;
                  const hPct = (s.ticks / sum) * 100;
                  const colors = colorForTask(s);
                  return (
                    <div
                      key={s.pid}
                      style={{ height: `${hPct}%` }}
                      className={`${colors.bar} w-full`}
                    />
                  );
                })}
              </div>
            );
          })}
        </div>
      </div>
    </div>
  );
}
