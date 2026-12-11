import { ChangeEvent, useRef, useState } from 'react';
import {
  Activity,
  Clock,
  Cpu,
  Download,
  Monitor,
  Pause,
  Play,
  Radio,
  RotateCcw,
  Sparkles,
  Square,
  Upload,
} from 'lucide-react';
import { useXrayStore } from '../store/xrayStore';
import { EmulatorStatus, parseImportedTraceJson } from '../types/telemetry';

interface TopBarProps {
  onTogglePause: () => void;
  onReset: () => void;
  onPauseForReplay: () => void;
  demoRunning: boolean;
  demoStepLabel: string | null;
  onStartDemo: () => void;
  onStopDemo: () => void;
}

function formatUptime(ms: number): string {
  const totalSec = Math.floor(ms / 1000);
  const hours = Math.floor(totalSec / 3600);
  const mins = Math.floor((totalSec % 3600) / 60);
  const secs = totalSec % 60;
  return [hours, mins, secs].map((n) => String(n).padStart(2, '0')).join(':');
}

function statusMeta(status: EmulatorStatus, panicked: boolean): {
  label: string;
  dotClass: string;
  badgeClass: string;
} {
  if (panicked) {
    return {
      label: 'PANIC',
      dotClass: 'bg-rose-500 animate-ping',
      badgeClass: 'border-rose-500/50 bg-rose-500/20 text-rose-200',
    };
  }
  switch (status) {
    case 'running':
      return {
        label: 'RUNNING',
        dotClass: 'bg-emerald-400 animate-pulse',
        badgeClass: 'border-emerald-500/30 bg-emerald-500/10 text-emerald-300',
      };
    case 'booting':
      return {
        label: 'BOOTING',
        dotClass: 'bg-cyan-400 animate-ping',
        badgeClass: 'border-cyan-500/30 bg-cyan-500/10 text-cyan-300',
      };
    case 'loading':
      return {
        label: 'LOADING',
        dotClass: 'bg-amber-400 animate-pulse',
        badgeClass: 'border-amber-500/30 bg-amber-500/10 text-amber-300',
      };
    case 'paused':
      return {
        label: 'PAUSED',
        dotClass: 'bg-amber-400',
        badgeClass: 'border-amber-500/30 bg-amber-500/10 text-amber-300',
      };
    case 'error':
      return {
        label: 'ERROR',
        dotClass: 'bg-rose-500',
        badgeClass: 'border-rose-500/30 bg-rose-500/10 text-rose-300',
      };
    default:
      return {
        label: 'IDLE',
        dotClass: 'bg-zinc-500',
        badgeClass: 'border-zinc-700 bg-zinc-800/60 text-zinc-300',
      };
  }
}

export function TopBar({
  onTogglePause,
  onReset,
  onPauseForReplay,
  demoRunning,
  demoStepLabel,
  onStartDemo,
  onStopDemo,
}: TopBarProps) {
  const status = useXrayStore((s) => s.status);
  const panicked = useXrayStore((s) => s.panicked);
  const replayMode = useXrayStore((s) => s.replayMode);
  const bytesPerSec = useXrayStore((s) => s.bytesPerSec);
  const totalBytesRx = useXrayStore((s) => s.totalBytesRx);
  const uptimeMs = useXrayStore((s) => s.uptimeMs);
  const bootInfo = useXrayStore((s) => s.bootInfo);
  const fbInfo = useXrayStore((s) => s.fbInfo);
  const entries = useXrayStore((s) => s.entries);
  const enterReplayMode = useXrayStore((s) => s.enterReplayMode);

  const fileInputRef = useRef<HTMLInputElement | null>(null);
  const [importError, setImportError] = useState<string | null>(null);

  const meta = statusMeta(status, panicked);
  const kbPerSec = (bytesPerSec / 1024).toFixed(2);
  const canTogglePause =
    !panicked &&
    !replayMode &&
    (status === 'running' || status === 'booting' || status === 'paused');
  const canReset = status !== 'loading' && status !== 'idle';
  const canDemo =
    !panicked &&
    !replayMode &&
    (status === 'running' || status === 'booting' || status === 'paused');

  const handleImportClick = () => {
    setImportError(null);
    fileInputRef.current?.click();
  };

  const handleFileChange = async (e: ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    e.target.value = '';
    if (!file) return;

    try {
      const text = await file.text();
      const importedEntries = parseImportedTraceJson(text);
      onPauseForReplay();
      enterReplayMode(file.name, importedEntries);
      setImportError(null);
    } catch (err) {
      setImportError(
        err instanceof Error ? err.message : 'Failed to import trace file.'
      );
    }
  };

  const handleExportTrace = () => {
    const payload = {
      exportedAt: new Date().toISOString(),
      target: 'i686-unknown-none',
      totalEntries: entries.length,
      events: entries.map((e) => (e.kind === 'event' ? e.event : { raw: e.raw })),
    };
    const blob = new Blob([JSON.stringify(payload, null, 2)], {
      type: 'application/json',
    });
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    a.href = url;
    a.download = 'xray-os-trace.json';
    document.body.appendChild(a);
    a.click();
    a.remove();
    URL.revokeObjectURL(url);
  };

  return (
    <header className="flex flex-wrap items-center justify-between gap-3 border-b border-zinc-800/80 bg-[#080b11] px-4 py-2.5">
      {/* Left: Brand + Architecture Tag */}
      <div className="flex items-center gap-3">
        <div className="flex h-8 w-8 items-center justify-center rounded-md border border-cyan-500/30 bg-cyan-500/10 text-cyan-400">
          <Cpu className="h-4 w-4" />
        </div>
        <div>
          <div className="flex items-center gap-2">
            <h1 className="text-sm font-semibold tracking-wider text-zinc-100">
              X-RAY OS WORKBENCH
            </h1>
            <span className="rounded border border-cyan-500/30 bg-cyan-500/10 px-1.5 py-0.5 font-mono text-[10px] text-cyan-300">
              v1.0
            </span>
          </div>
          <p className="font-mono text-[11px] text-zinc-500">
            i686-unknown-none · Multiboot2 · {bootInfo?.bootloader ?? 'GRUB2 / v86'}
          </p>
        </div>
      </div>

      {/* Right: Auto-Demo, Telemetry Badges & VM Controls */}
      <div className="flex flex-wrap items-center gap-2">
        {/* Recruiter Auto-Demo Button + Live Step Indicator */}
        {demoRunning ? (
          <div className="flex items-center gap-2">
            {demoStepLabel && (
              <span className="hidden rounded border border-cyan-500/30 bg-cyan-950/60 px-2 py-1 font-mono text-[10px] font-semibold tracking-wide text-cyan-200 xl:inline-block">
                {demoStepLabel}
              </span>
            )}
            <button
              type="button"
              onClick={onStopDemo}
              className="inline-flex items-center gap-1.5 rounded-md border border-rose-500/60 bg-rose-500/20 px-3 py-1.5 font-mono text-xs font-semibold text-rose-200 shadow-[0_0_16px_rgba(244,63,94,0.3)] transition hover:bg-rose-500/30"
            >
              <Square className="h-3 w-3 fill-current" />
              Stop Demo
            </button>
          </div>
        ) : (
          <button
            type="button"
            disabled={!canDemo}
            onClick={onStartDemo}
            className="inline-flex items-center gap-1.5 rounded-md border border-cyan-400/70 bg-cyan-500/20 px-3 py-1.5 font-mono text-xs font-semibold text-cyan-100 shadow-[0_0_18px_rgba(34,211,238,0.35)] transition hover:bg-cyan-500/30 hover:shadow-[0_0_24px_rgba(34,211,238,0.5)] disabled:cursor-not-allowed disabled:opacity-40 disabled:shadow-none"
          >
            <Sparkles className="h-3.5 w-3.5 text-cyan-300" />
            Run Auto-Demo
          </button>
        )}

        {/* Framebuffer Resolution Badge */}
        <div
          title={
            fbInfo
              ? `Linear FB @ ${fbInfo.addr} (pitch ${fbInfo.pitch})`
              : 'Waiting for Multiboot2 framebuffer initialization'
          }
          className={`hidden items-center gap-1.5 rounded-md border px-2.5 py-1 font-mono text-xs md:flex ${
            fbInfo
              ? 'border-cyan-500/30 bg-cyan-500/10 text-cyan-200'
              : 'border-zinc-800 bg-[#0d1119] text-zinc-400'
          }`}
        >
          <Monitor className="h-3.5 w-3.5 text-cyan-400" />
          <span className="text-[10px] uppercase tracking-wider text-zinc-400">
            FRAMEBUFFER:
          </span>
          <span className="font-semibold tabular-nums">
            {fbInfo ? `${fbInfo.width}×${fbInfo.height} @ ${fbInfo.bpp}bpp` : 'TEXT 80×25'}
          </span>
        </div>

        {/* Emulator Status Badge */}
        <div
          className={`flex items-center gap-2 rounded-md border px-2.5 py-1 font-mono text-xs ${meta.badgeClass}`}
        >
          <span className="text-[10px] uppercase tracking-wider opacity-70">
            Emulator
          </span>
          <span className={`h-2 w-2 rounded-full ${meta.dotClass}`} />
          <span className="font-semibold">{meta.label}</span>
        </div>

        {/* COM1 Throughput Badge */}
        <div
          title={`Total COM1 RX: ${totalBytesRx.toLocaleString()} bytes`}
          className="flex items-center gap-2 rounded-md border border-zinc-800 bg-[#0d1119] px-2.5 py-1 font-mono text-xs text-zinc-200"
        >
          <Radio className="h-3.5 w-3.5 text-cyan-400" />
          <span className="text-[10px] uppercase tracking-wider text-zinc-500">
            COM1
          </span>
          <span className="font-semibold tabular-nums text-cyan-300">
            {kbPerSec} KB/s
          </span>
        </div>

        {/* Uptime Badge */}
        <div className="hidden items-center gap-2 rounded-md border border-zinc-800 bg-[#0d1119] px-2.5 py-1 font-mono text-xs text-zinc-200 sm:flex">
          <Clock className="h-3.5 w-3.5 text-indigo-400" />
          <span className="text-[10px] uppercase tracking-wider text-zinc-500">
            Uptime
          </span>
          <span className="font-semibold tabular-nums text-zinc-100">
            {formatUptime(uptimeMs)}
          </span>
        </div>

        {/* Import Trace Button */}
        <input
          ref={fileInputRef}
          type="file"
          accept=".json"
          onChange={(e) => void handleFileChange(e)}
          className="hidden"
        />
        <button
          type="button"
          onClick={handleImportClick}
          title={importError ?? 'Import exported xray-os-trace.json for offline replay'}
          className={`inline-flex items-center gap-1.5 rounded-md border px-2.5 py-1.5 font-mono text-xs transition ${
            importError
              ? 'border-rose-500/60 bg-rose-950/50 text-rose-200'
              : 'border-zinc-700/80 bg-zinc-900 text-zinc-200 hover:border-amber-500/50 hover:text-amber-200'
          }`}
        >
          <Upload className="h-3.5 w-3.5 text-amber-400" />
          <span className="hidden lg:inline">Import Trace</span>
        </button>

        {/* Export Trace Button */}
        <button
          type="button"
          disabled={entries.length === 0}
          onClick={handleExportTrace}
          title="Download COM1 NDJSON trace as xray-os-trace.json"
          className="inline-flex items-center gap-1.5 rounded-md border border-zinc-700/80 bg-zinc-900 px-2.5 py-1.5 font-mono text-xs text-zinc-200 transition hover:border-cyan-500/50 hover:text-cyan-200 disabled:cursor-not-allowed disabled:opacity-40"
        >
          <Download className="h-3.5 w-3.5 text-cyan-400" />
          <span className="hidden lg:inline">Export Trace</span>
        </button>

        {/* Pause / Resume Button */}
        <button
          type="button"
          onClick={onTogglePause}
          disabled={!canTogglePause}
          className="inline-flex items-center gap-1.5 rounded-md border border-zinc-700/80 bg-zinc-900 px-2.5 py-1.5 text-xs font-medium text-zinc-200 transition hover:border-cyan-500/50 hover:bg-zinc-800 disabled:cursor-not-allowed disabled:opacity-40"
        >
          {status === 'paused' ? (
            <>
              <Play className="h-3.5 w-3.5 text-emerald-400" />
              Resume
            </>
          ) : (
            <>
              <Pause className="h-3.5 w-3.5 text-amber-400" />
              Pause
            </>
          )}
        </button>

        {/* Reset Button */}
        <button
          type="button"
          onClick={onReset}
          disabled={!canReset}
          className="inline-flex items-center gap-1.5 rounded-md border border-zinc-700/80 bg-zinc-900 px-2.5 py-1.5 text-xs font-medium text-zinc-200 transition hover:border-rose-500/50 hover:bg-zinc-800 disabled:cursor-not-allowed disabled:opacity-40"
        >
          <RotateCcw className="h-3.5 w-3.5 text-rose-400" />
          Reset
        </button>

        <Activity className="hidden h-4 w-4 text-zinc-600 2xl:block" />
      </div>
    </header>
  );
}
