import { RefObject } from 'react';
import {
  AlertTriangle,
  CheckCircle2,
  HardDrive,
  MemoryStick,
  Monitor,
  RotateCcw,
  ShieldCheck,
  X,
} from 'lucide-react';
import { useXrayStore } from '../store/xrayStore';

interface OsViewportProps {
  screenContainerRef: RefObject<HTMLDivElement | null>;
  onReset: () => void;
  demoStepLabel: string | null;
  demoCompleteToast: boolean;
  onDismissToast: () => void;
}

export function OsViewport({
  screenContainerRef,
  onReset,
  demoStepLabel,
  demoCompleteToast,
  onDismissToast,
}: OsViewportProps) {
  const status = useXrayStore((s) => s.status);
  const errorMessage = useXrayStore((s) => s.errorMessage);
  const panicked = useXrayStore((s) => s.panicked);
  const bootInfo = useXrayStore((s) => s.bootInfo);
  const cpuInfo = useXrayStore((s) => s.cpuInfo);
  const fbInfo = useXrayStore((s) => s.fbInfo);
  const latestHeartbeat = useXrayStore((s) => s.latestHeartbeat);

  const usableMiB = bootInfo
    ? (bootInfo.usable_ram_kb / 1024).toFixed(1)
    : '--';

  return (
    <section className="flex min-h-0 flex-col border-b border-zinc-800/80 bg-[#06080d] lg:w-[60%] lg:border-b-0 lg:border-r">
      {/* Viewport Header */}
      <div className="flex items-center justify-between border-b border-zinc-800/70 bg-[#090c13] px-4 py-2">
        <div className="flex items-center gap-2">
          <Monitor className="h-3.5 w-3.5 text-cyan-400" />
          <span className="font-mono text-xs font-semibold tracking-wider text-zinc-200">
            OS VIEWPORT
          </span>
          <span className="rounded bg-zinc-900 px-1.5 py-0.5 font-mono text-[10px] text-zinc-500">
            {fbInfo
              ? `LFB ${fbInfo.addr} · ${fbInfo.width}×${fbInfo.height}`
              : 'VGA 0xB8000 · 80×25'}
          </span>
        </div>

        <div className="flex items-center gap-2 font-mono text-[11px] text-zinc-400">
          <span className="hidden rounded border border-zinc-800 bg-zinc-900/90 px-2 py-0.5 text-[10px] text-zinc-400 sm:inline-block">
            Click canvas to capture mouse/keyboard • ESC to release
          </span>
          {bootInfo?.multiboot2_valid && (
            <span className="inline-flex items-center gap-1 rounded border border-emerald-500/30 bg-emerald-500/10 px-2 py-0.5 text-[10px] text-emerald-300">
              <ShieldCheck className="h-3 w-3" />
              MB2 {bootInfo.magic}
            </span>
          )}
          <span className="text-zinc-600">v86 WASM</span>
        </div>
      </div>

      {/* Obsidian Hardware Monitor Frame */}
      <div className="relative flex min-h-0 flex-1 items-center justify-center overflow-hidden bg-[#05070b] p-3">
        <div className="relative flex h-full w-full flex-col rounded-xl border border-zinc-800 bg-[#080b10] p-2.5 shadow-[0_0_50px_rgba(0,0,0,0.85)] ring-1 ring-white/[0.03]">
          {/* Bezel top status rail */}
          <div className="mb-2 flex items-center justify-between px-1 font-mono text-[10px] text-zinc-500">
            <div className="flex items-center gap-2">
              <span
                className={`h-1.5 w-1.5 rounded-full ${
                  status === 'running'
                    ? 'bg-emerald-400'
                    : status === 'error'
                      ? 'bg-rose-500'
                      : 'bg-cyan-400'
                }`}
              />
              <span>
                {fbInfo
                  ? `DISPLAY: ${fbInfo.width}×${fbInfo.height}×${fbInfo.bpp} LINEAR FB`
                  : 'DISPLAY: TEXT/GFX AUTO'}
              </span>
            </div>
            <span>TARGET: i686 PROTECTED MODE</span>
          </div>

          {/* v86 screen_container: requires child <div> (text mode) and <canvas> (graphics) */}
          <div className="relative flex min-h-0 flex-1 items-center justify-center overflow-hidden rounded-lg border border-zinc-900 bg-black p-1">
            <div
              id="v86-screen-container"
              ref={screenContainerRef}
              className="flex h-full w-full items-center justify-center overflow-hidden"
            >
              <div
                style={{
                  whiteSpace: 'pre',
                  font: '14px/16px ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, monospace',
                }}
                className="text-zinc-100 select-text"
              />
              <canvas
                style={{ display: 'none' }}
                className="max-h-full max-w-full object-contain"
              />
            </div>

            {status === 'loading' && (
              <div className="absolute inset-0 flex flex-col items-center justify-center gap-2 bg-black/80 font-mono text-xs text-cyan-300">
                <div className="h-5 w-5 animate-spin rounded-full border-2 border-cyan-400 border-t-transparent" />
                <span>Initializing v86 WebAssembly runtime...</span>
              </div>
            )}

            {/* Floating Reboot Button after Kernel Panic */}
            {panicked && (
              <div className="pointer-events-none absolute inset-x-0 bottom-5 flex justify-center">
                <button
                  type="button"
                  onClick={onReset}
                  className="pointer-events-auto inline-flex items-center gap-2 rounded-lg border border-rose-300/70 bg-rose-950/90 px-4 py-2 font-mono text-xs font-semibold text-white shadow-[0_0_28px_rgba(244,63,94,0.65)] backdrop-blur transition hover:scale-105 hover:bg-rose-900"
                >
                  <RotateCcw className="h-4 w-4 text-amber-300" />
                  Reboot OS (1s)
                </button>
              </div>
            )}

            {/* Auto-Demo Live Step Pill */}
            {demoStepLabel && !panicked && (
              <div className="pointer-events-none absolute top-3 right-3 rounded-md border border-cyan-400/50 bg-[#050a12]/90 px-2.5 py-1 font-mono text-[11px] font-semibold text-cyan-200 shadow-[0_0_16px_rgba(34,211,238,0.25)] backdrop-blur">
                {demoStepLabel}
              </div>
            )}

            {/* Demo Complete Toast */}
            {demoCompleteToast && !panicked && (
              <div className="absolute bottom-4 left-1/2 flex -translate-x-1/2 items-center gap-2 rounded-lg border border-emerald-500/40 bg-[#061311]/95 px-3.5 py-2 font-mono text-xs text-emerald-200 shadow-lg backdrop-blur">
                <CheckCircle2 className="h-4 w-4 shrink-0 text-emerald-400" />
                <span>Demo Complete — Click canvas or Chaos buttons to explore</span>
                <button
                  type="button"
                  onClick={onDismissToast}
                  className="ml-1 rounded p-0.5 text-emerald-300/70 hover:bg-emerald-900/60 hover:text-white"
                >
                  <X className="h-3 w-3" />
                </button>
              </div>
            )}

            {status === 'error' && errorMessage && (
              <div className="absolute inset-0 flex items-center justify-center bg-[#07090f]/95 p-6">
                <div className="max-w-md rounded-lg border border-rose-500/30 bg-rose-950/20 p-4 font-mono text-xs text-rose-200">
                  <div className="mb-2 flex items-center gap-2 font-semibold text-rose-300">
                    <AlertTriangle className="h-4 w-4 shrink-0" />
                    <span>Boot Asset / Emulator Error</span>
                  </div>
                  <p className="mb-3 leading-relaxed text-rose-200/90">
                    {errorMessage}
                  </p>
                  <div className="rounded border border-zinc-800 bg-black/60 p-2.5 text-[11px] text-zinc-400">
                    <div>1. ./scripts/setup-v86.sh</div>
                    <div>2. ./scripts/build.sh</div>
                  </div>
                </div>
              </div>
            )}
          </div>
        </div>
      </div>

      {/* Hardware Telemetry Strip */}
      <div className="grid grid-cols-2 gap-px border-t border-zinc-800/80 bg-zinc-800/60 sm:grid-cols-4">
        <div className="bg-[#080b11] px-3 py-2">
          <div className="flex items-center gap-1.5 font-mono text-[10px] uppercase text-zinc-500">
            <HardDrive className="h-3 w-3 text-cyan-400" />
            Kernel Range
          </div>
          <div className="mt-0.5 truncate font-mono text-xs text-zinc-200">
            {bootInfo
              ? `${bootInfo.kernel_start}..${bootInfo.kernel_end}`
              : '0x00100000..--'}
          </div>
        </div>

        <div className="bg-[#080b11] px-3 py-2">
          <div className="flex items-center gap-1.5 font-mono text-[10px] uppercase text-zinc-500">
            <MemoryStick className="h-3 w-3 text-emerald-400" />
            Usable RAM
          </div>
          <div className="mt-0.5 truncate font-mono text-xs text-zinc-200">
            {bootInfo ? `${usableMiB} MiB (${bootInfo.usable_ram_kb} KiB)` : '--'}
          </div>
        </div>

        <div className="bg-[#080b11] px-3 py-2">
          <div className="font-mono text-[10px] uppercase text-zinc-500">
            CPU Silicon
          </div>
          <div className="mt-0.5 truncate font-mono text-xs text-zinc-200">
            {cpuInfo
              ? `${cpuInfo.vendor} F${cpuInfo.family}:M${cpuInfo.model}:S${cpuInfo.stepping}`
              : '--'}
          </div>
        </div>

        <div className="bg-[#080b11] px-3 py-2">
          <div className="font-mono text-[10px] uppercase text-zinc-500">
            Heartbeat / TX
          </div>
          <div className="mt-0.5 truncate font-mono text-xs text-zinc-200 tabular-nums">
            {latestHeartbeat
              ? `#${latestHeartbeat.ticks} · ${latestHeartbeat.uart_tx_bytes} B`
              : '--'}
          </div>
        </div>
      </div>
    </section>
  );
}
