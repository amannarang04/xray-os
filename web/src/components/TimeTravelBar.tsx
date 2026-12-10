import { Camera, History, Pause, Play, SkipBack } from 'lucide-react';
import { useRef } from 'react';
import { useXrayStore } from '../store/xrayStore';

interface TimeTravelBarProps {
  onTogglePause: () => void;
  onStepBack: () => Promise<void>;
  onRestoreSnapshot: (id: number) => Promise<boolean>;
  onCaptureNow: () => Promise<unknown>;
}

function formatMs(ms: number): string {
  const secs = (ms / 1000).toFixed(1);
  return `${secs}s`;
}

export function TimeTravelBar({
  onTogglePause,
  onStepBack,
  onRestoreSnapshot,
  onCaptureNow,
}: TimeTravelBarProps) {
  const status = useXrayStore((s) => s.status);
  const snapshots = useXrayStore((s) => s.snapshots);
  const activeSnapshotId = useXrayStore((s) => s.activeSnapshotId);
  const captureEnabled = useXrayStore((s) => s.captureEnabled);
  const setCaptureEnabled = useXrayStore((s) => s.setCaptureEnabled);

  const trackRef = useRef<HTMLDivElement | null>(null);
  const isDraggingRef = useRef<boolean>(false);

  const canControl =
    status === 'running' || status === 'booting' || status === 'paused';

  const activeIndex = snapshots.findIndex((s) => s.id === activeSnapshotId);
  const thumbPct =
    snapshots.length <= 1
      ? snapshots.length === 1
        ? 100
        : 0
      : activeIndex >= 0
        ? (activeIndex / (snapshots.length - 1)) * 100
        : 100;

  const scrubAtClientX = (clientX: number) => {
    const track = trackRef.current;
    if (!track || snapshots.length === 0) return;
    const rect = track.getBoundingClientRect();
    if (rect.width <= 0) return;
    const ratio = Math.max(0, Math.min(1, (clientX - rect.left) / rect.width));
    const idx = Math.round(ratio * (snapshots.length - 1));
    const snap = snapshots[idx];
    if (snap && snap.id !== activeSnapshotId) {
      void onRestoreSnapshot(snap.id);
    }
  };

  return (
    <footer className="flex flex-wrap items-center gap-3 border-t border-zinc-800/80 bg-[#080b11] px-4 py-2">
      {/* Left: Time-Travel Transport Controls */}
      <div className="flex items-center gap-2">
        <div className="flex items-center gap-1.5 font-mono text-[11px] font-semibold tracking-wider text-zinc-300">
          <History className="h-3.5 w-3.5 text-amber-400" />
          <span className="hidden sm:inline">TIME-TRAVEL</span>
        </div>

        <button
          type="button"
          disabled={!canControl || snapshots.length === 0}
          onClick={() => void onStepBack()}
          title="Step back to previous hardware snapshot"
          className="inline-flex items-center gap-1 rounded border border-zinc-700/80 bg-zinc-900 px-2.5 py-1 font-mono text-[11px] text-zinc-200 transition hover:border-amber-500/50 hover:text-amber-200 disabled:cursor-not-allowed disabled:opacity-40"
        >
          <SkipBack className="h-3 w-3 text-amber-400" />
          Step Back
        </button>

        <button
          type="button"
          disabled={!canControl}
          onClick={onTogglePause}
          className="inline-flex items-center gap-1 rounded border border-zinc-700/80 bg-zinc-900 px-2.5 py-1 font-mono text-[11px] text-zinc-200 transition hover:border-cyan-500/50 disabled:cursor-not-allowed disabled:opacity-40"
        >
          {status === 'paused' ? (
            <>
              <Play className="h-3 w-3 text-emerald-400" />
              Play
            </>
          ) : (
            <>
              <Pause className="h-3 w-3 text-amber-400" />
              Pause
            </>
          )}
        </button>

        <button
          type="button"
          onClick={() => setCaptureEnabled(!captureEnabled)}
          title="Toggle 1.5s automatic hardware snapshot capture (10-slot ring)"
          className={`inline-flex items-center gap-1.5 rounded border px-2.5 py-1 font-mono text-[11px] transition ${
            captureEnabled
              ? 'border-rose-500/40 bg-rose-500/10 text-rose-200'
              : 'border-zinc-800 bg-zinc-900 text-zinc-400 hover:text-zinc-200'
          }`}
        >
          <span
            className={`h-2 w-2 rounded-full ${
              captureEnabled ? 'bg-rose-500 animate-pulse' : 'bg-zinc-600'
            }`}
          />
          Capture Trace
        </button>

        <button
          type="button"
          disabled={!canControl}
          onClick={() => void onCaptureNow()}
          title="Capture hardware snapshot immediately"
          className="inline-flex items-center gap-1 rounded border border-zinc-800 bg-zinc-900 px-2 py-1 font-mono text-[11px] text-zinc-300 transition hover:border-zinc-700 hover:text-zinc-100 disabled:cursor-not-allowed disabled:opacity-40"
        >
          <Camera className="h-3 w-3 text-cyan-400" />
        </button>
      </div>

      {/* Center/Right: Interactive 10-Snapshot Scrubber Track */}
      <div className="flex min-w-[260px] flex-1 items-center gap-3">
        <div
          ref={trackRef}
          onPointerDown={(e) => {
            if (snapshots.length === 0) return;
            isDraggingRef.current = true;
            (e.currentTarget as HTMLDivElement).setPointerCapture(e.pointerId);
            scrubAtClientX(e.clientX);
          }}
          onPointerMove={(e) => {
            if (!isDraggingRef.current) return;
            scrubAtClientX(e.clientX);
          }}
          onPointerUp={() => {
            isDraggingRef.current = false;
          }}
          className="relative flex h-9 flex-1 cursor-pointer items-center select-none"
        >
          {/* Base Track */}
          <div className="h-1.5 w-full rounded-full border border-zinc-800 bg-[#05070b]">
            <div
              style={{ width: `${thumbPct}%` }}
              className="h-full rounded-full bg-gradient-to-r from-amber-600/70 to-amber-400 transition-all duration-150"
            />
          </div>

          {/* Clickable Snapshot Ticks & Crimson Fault Markers */}
          {snapshots.map((snap, idx) => {
            const leftPct =
              snapshots.length <= 1 ? 100 : (idx / (snapshots.length - 1)) * 100;
            const isActive = snap.id === activeSnapshotId;
            const hasFault = Boolean(snap.faultTag);

            return (
              <button
                key={snap.id}
                type="button"
                onClick={(e) => {
                  e.stopPropagation();
                  void onRestoreSnapshot(snap.id);
                }}
                style={{ left: `${leftPct}%` }}
                title={
                  hasFault
                    ? `SNAP #${idx + 1} (${formatMs(snap.uptimeMs)}) · FAULT: ${snap.faultTag}`
                    : `SNAP #${idx + 1} · uptime ${formatMs(snap.uptimeMs)} (${Math.round(
                        snap.byteLength / (1024 * 1024)
                      )} MiB)`
                }
                className="group absolute top-1/2 -translate-x-1/2 -translate-y-1/2 p-1 focus:outline-none"
              >
                <span
                  className={`block rounded-full transition-transform ${
                    hasFault
                      ? 'h-3 w-3 border border-rose-200 bg-rose-500 shadow-[0_0_8px_rgba(244,63,94,0.8)]'
                      : isActive
                        ? 'h-3.5 w-3.5 border-2 border-amber-100 bg-amber-400 shadow-[0_0_10px_rgba(251,191,36,0.7)]'
                        : 'h-2.5 w-2.5 border border-zinc-600 bg-zinc-800 group-hover:scale-125 group-hover:bg-amber-400/70'
                  }`}
                />
                <span className="pointer-events-none absolute -top-3.5 left-1/2 -translate-x-1/2 whitespace-nowrap font-mono text-[8px] text-zinc-500 group-hover:text-zinc-200">
                  #{idx + 1}
                </span>
                <span className="pointer-events-none absolute top-4 left-1/2 -translate-x-1/2 whitespace-nowrap font-mono text-[8px] text-zinc-600 tabular-nums">
                  {formatMs(snap.uptimeMs)}
                </span>
              </button>
            );
          })}
        </div>

        {/* Ring Buffer Status Badge */}
        <div className="shrink-0 rounded border border-zinc-800 bg-[#05070b] px-2 py-1 font-mono text-[10px] text-zinc-400 tabular-nums">
          SNAPS:{' '}
          <span className="font-semibold text-amber-300">
            {snapshots.length}/10
          </span>
          {activeIndex >= 0 && (
            <span className="ml-1.5 text-zinc-500">
              (@#{activeIndex + 1})
            </span>
          )}
        </div>
      </div>
    </footer>
  );
}
