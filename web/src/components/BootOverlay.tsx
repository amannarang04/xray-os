import { CheckCircle2, Cpu, Loader2 } from 'lucide-react';
import { useXrayStore } from '../store/xrayStore';

function formatMb(bytes: number): string {
  return (bytes / (1024 * 1024)).toFixed(1);
}

export function BootOverlay() {
  const bootProgress = useXrayStore((s) => s.bootProgress);
  const { stage, percent, statusText, bytesLoaded, bytesTotal } = bootProgress;

  // Let OsViewport's error panel handle error state cleanly without overlap
  if (stage === 'error') {
    return null;
  }

  const isReady = stage === 'ready';
  const step1Done =
    stage === 'booting_vm' || stage === 'ready' || percent >= 25;
  const step2Done = stage === 'booting_vm' || stage === 'ready';
  const step3Done = stage === 'ready';

  const steps = [
    {
      label: 'Fetch v86.wasm & BIOS ROMs',
      done: step1Done,
      active: stage === 'fetching_assets' && !step1Done,
    },
    {
      label: 'Load Multiboot2 kernel.iso',
      done: step2Done,
      active: stage === 'fetching_assets' && step1Done && !step2Done,
    },
    {
      label: 'Boot 32-bit Rust Kernel & Map 1024x768 Framebuffer',
      done: step3Done,
      active: stage === 'booting_vm',
    },
  ];

  return (
    <div
      aria-hidden={isReady}
      className={`absolute inset-0 z-20 flex items-center justify-center bg-[#090b10]/95 p-6 backdrop-blur-sm transition-opacity duration-300 ${
        isReady ? 'pointer-events-none opacity-0' : 'opacity-100'
      }`}
      style={{
        backgroundImage:
          'radial-gradient(rgba(34, 211, 238, 0.08) 1px, transparent 1px)',
        backgroundSize: '20px 20px',
      }}
    >
      <div className="w-full max-w-md rounded-xl border border-zinc-800 bg-[#070a10]/95 p-5 font-mono shadow-[0_0_40px_rgba(0,0,0,0.9)] ring-1 ring-cyan-500/10">
        {/* Header */}
        <div className="mb-4 flex items-center justify-between gap-2">
          <div className="flex items-center gap-2">
            <Cpu className="h-4 w-4 text-cyan-400" />
            <span className="text-xs font-semibold tracking-wider text-cyan-200">
              X-RAY OS // INITIALIZING SILICON RUNTIME
            </span>
          </div>
          <span className="text-xs font-semibold tabular-nums text-cyan-300">
            {percent}%
          </span>
        </div>

        {/* Progress Bar */}
        <div className="mb-2 h-2 w-full overflow-hidden rounded-full border border-zinc-800 bg-[#05070b]">
          <div
            style={{ width: `${percent}%` }}
            className="h-full rounded-full bg-gradient-to-r from-cyan-600 via-cyan-400 to-emerald-400 transition-all duration-150"
          />
        </div>

        {/* Live Status & MB Counter */}
        <div className="mb-4 flex items-center justify-between gap-2 text-[11px] text-zinc-400">
          <span className="truncate">{statusText}</span>
          <span className="shrink-0 tabular-nums text-zinc-300">
            {bytesTotal > 0
              ? `${formatMb(bytesLoaded)} MB / ${formatMb(bytesTotal)} MB`
              : '--'}
          </span>
        </div>

        {/* 3-Step Checklist */}
        <div className="space-y-2 border-t border-zinc-800/80 pt-3">
          {steps.map((item, idx) => (
            <div
              key={idx}
              className={`flex items-center gap-2.5 text-[11px] ${
                item.done
                  ? 'text-emerald-300'
                  : item.active
                    ? 'text-cyan-200'
                    : 'text-zinc-600'
              }`}
            >
              {item.done ? (
                <CheckCircle2 className="h-3.5 w-3.5 shrink-0 text-emerald-400" />
              ) : item.active ? (
                <Loader2 className="h-3.5 w-3.5 shrink-0 animate-spin text-cyan-400" />
              ) : (
                <span className="h-3.5 w-3.5 shrink-0 rounded-full border border-zinc-700" />
              )}
              <span>
                {idx + 1}. {item.label}
              </span>
            </div>
          ))}
        </div>
      </div>
    </div>
  );
}
