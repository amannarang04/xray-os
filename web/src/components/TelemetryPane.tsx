import { FormEvent, KeyboardEvent, useEffect, useMemo, useRef, useState } from 'react';
import {
  ArrowDownToLine,
  Cpu,
  Flame,
  History,
  Plus,
  Send,
  Terminal,
  Trash2,
  X,
  Zap,
} from 'lucide-react';
import { useXrayStore } from '../store/xrayStore';
import { TelemetryEvent, TelemetryFilter, TelemetryLogEntry } from '../types/telemetry';
import { FlamegraphPanel } from './FlamegraphPanel';
import { HexDiffPanel } from './HexDiffPanel';
import { PageTablePanel } from './PageTablePanel';
import { RegistersPanel } from './RegistersPanel';

interface TelemetryPaneProps {
  onSendSerial: (cmd: string) => void;
  onExitReplay: () => void;
  readMemory: (physAddr: number, length: number) => Uint8Array | null;
}

const FILTER_OPTIONS: { value: TelemetryFilter; label: string }[] = [
  { value: 'all', label: 'ALL' },
  { value: 'sched_sample', label: 'SCHED' },
  { value: 'fs_event', label: 'FS' },
  { value: 'exception', label: 'FAULT' },
  { value: 'irq', label: 'IRQ' },
  { value: 'paging_ready', label: 'PAGING' },
  { value: 'fb_ready', label: 'FB' },
  { value: 'heap_alloc', label: 'ALLOC' },
  { value: 'heap_free', label: 'FREE' },
  { value: 'reg_snapshot', label: 'REGS' },
  { value: 'boot', label: 'BOOT' },
  { value: 'heartbeat', label: 'HB' },
  { value: 'cmd_reply', label: 'CMD' },
  { value: 'raw', label: 'RAW' },
];

const QUICK_COMMANDS = [
  'ls',
  'cat README.txt',
  'sysinfo',
  'resume',
  'ps',
  'spawn hog',
  'kill hog',
  'help',
];

function badgeClassForType(type: TelemetryEvent['type'] | 'raw'): string {
  switch (type) {
    case 'boot':
    case 'paging_ready':
    case 'fb_ready':
      return 'border-cyan-500/40 bg-cyan-500/15 text-cyan-300';
    case 'cpu_info':
    case 'reg_snapshot':
    case 'sched_sample':
      return 'border-indigo-500/40 bg-indigo-500/15 text-indigo-300';
    case 'mem_map':
    case 'heap_alloc':
      return 'border-emerald-500/40 bg-emerald-500/15 text-emerald-300';
    case 'fs_event':
      return 'border-teal-500/40 bg-teal-500/15 text-teal-300';
    case 'heap_free':
      return 'border-amber-500/40 bg-amber-500/15 text-amber-300';
    case 'irq':
    case 'log':
      return 'border-sky-500/40 bg-sky-500/15 text-sky-300';
    case 'heartbeat':
      return 'border-zinc-700 bg-zinc-800/80 text-zinc-400';
    case 'pong':
    case 'cmd_reply':
      return 'border-amber-500/40 bg-amber-500/15 text-amber-300';
    case 'exception':
    case 'panic':
      return 'border-rose-500/60 bg-rose-500/20 text-rose-300';
    case 'raw':
      return 'border-zinc-700 bg-zinc-900 text-zinc-400';
  }
}

function summarizeEvent(event: TelemetryEvent): string {
  switch (event.type) {
    case 'boot':
      return `arch=${event.arch} magic=${event.magic} mb2=${event.multiboot2_valid} ram=${(event.usable_ram_kb / 1024).toFixed(1)}MiB`;
    case 'cpu_info':
      return `${event.vendor} fam=${event.family} mod=${event.model} step=${event.stepping} tsc=${event.has_tsc} apic=${event.has_apic}`;
    case 'mem_map':
      return `${event.entries.length} regions · usable=${event.usable_ram_kb} KiB`;
    case 'paging_ready':
      return `32-bit paging active CR3=${event.cr3} (${event.mapped_mb} MiB identity mapped)`;
    case 'fb_ready':
      return `Framebuffer ${event.width}×${event.height}@${event.bpp}bpp @ ${event.addr} (pitch=${event.pitch})`;
    case 'reg_snapshot':
      return `EIP=${event.eip} ESP=${event.esp} EAX=${event.eax} CR3=${event.cr3}`;
    case 'sched_sample':
      return `active=#${event.active_pid} cs=${event.cs_per_sec}/s [${event.slices
        .map((s) => `${s.name}:${s.ticks}`)
        .join(', ')}]`;
    case 'irq':
      return `IRQ${event.irq} scancode=0x${event.scancode.toString(16).padStart(2, '0')} key="${event.key}"`;
    case 'exception':
      return `${event.name} (vec=${event.vector}, err=${event.err}) EIP=${event.eip} CR2=${event.cr2}`;
    case 'heap_alloc':
      return `alloc #${event.id} addr=${event.addr} size=${event.size} B`;
    case 'heap_free':
      return `free #${event.id} addr=${event.addr} size=${event.size} B`;
    case 'fs_event':
      return `[${event.op}] ${event.file} (${event.size} B)`;
    case 'log':
      return `[${event.level}/${event.subsystem}] ${event.msg}`;
    case 'heartbeat':
      return `tick=#${event.ticks} tsc=0x${event.tsc_hi.toString(16).padStart(8, '0')}${event.tsc_lo.toString(16).padStart(8, '0')} tx=${event.uart_tx_bytes}B rx=${event.uart_rx_bytes}B`;
    case 'pong':
      return `pong uptime=${event.uptime_ms}ms ticks=${event.ticks}`;
    case 'cmd_reply':
      return `${event.ok ? 'OK' : 'ERR'} [${event.cmd}] ${event.msg}`;
    case 'panic':
      return `PANIC: ${event.msg}${event.file ? ` (${event.file}:${event.line ?? 0})` : ''}`;
  }
}

export function TelemetryPane({
  onSendSerial,
  onExitReplay,
  readMemory,
}: TelemetryPaneProps) {
  const entries = useXrayStore((s) => s.entries);
  const filter = useXrayStore((s) => s.filter);
  const autoScroll = useXrayStore((s) => s.autoScroll);
  const status = useXrayStore((s) => s.status);
  const replayMode = useXrayStore((s) => s.replayMode);
  const replayFileName = useXrayStore((s) => s.replayFileName);
  const replayFrameCount = useXrayStore((s) => s.replayFrameCount);
  const commandHistory = useXrayStore((s) => s.commandHistory);
  const activeAllocs = useXrayStore((s) => s.activeAllocs);
  const setFilter = useXrayStore((s) => s.setFilter);
  const setAutoScroll = useXrayStore((s) => s.setAutoScroll);
  const clearLogs = useXrayStore((s) => s.clearLogs);

  const [viewMode, setViewMode] = useState<'inspector' | 'stream'>('inspector');
  const [input, setInput] = useState('');
  const [historyIdx, setHistoryIdx] = useState(-1);
  const [expandedId, setExpandedId] = useState<string | null>(null);
  const listEndRef = useRef<HTMLDivElement | null>(null);

  const filteredEntries = useMemo(() => {
    if (filter === 'all') return entries;
    if (filter === 'raw') return entries.filter((e) => e.kind === 'raw');
    return entries.filter((e) => e.kind === 'event' && e.event.type === filter);
  }, [entries, filter]);

  useEffect(() => {
    if (viewMode === 'stream' && autoScroll && listEndRef.current) {
      listEndRef.current.scrollIntoView({ behavior: 'auto', block: 'end' });
    }
  }, [filteredEntries.length, autoScroll, viewMode]);

  const handleSubmit = (e: FormEvent) => {
    e.preventDefault();
    const trimmed = input.trim();
    if (!trimmed) return;
    onSendSerial(trimmed);
    setInput('');
    setHistoryIdx(-1);
  };

  const handleKeyDown = (e: KeyboardEvent<HTMLInputElement>) => {
    if (e.key === 'ArrowUp') {
      if (commandHistory.length === 0) return;
      e.preventDefault();
      const nextIdx = Math.min(historyIdx + 1, commandHistory.length - 1);
      setHistoryIdx(nextIdx);
      setInput(commandHistory[nextIdx]);
    } else if (e.key === 'ArrowDown') {
      if (historyIdx <= 0) {
        setHistoryIdx(-1);
        setInput('');
        return;
      }
      e.preventDefault();
      const nextIdx = historyIdx - 1;
      setHistoryIdx(nextIdx);
      setInput(commandHistory[nextIdx]);
    }
  };

  const canSend = !replayMode && (status === 'running' || status === 'booting');
  const lastAlloc =
    activeAllocs.length > 0 ? activeAllocs[activeAllocs.length - 1] : null;

  const renderRow = (entry: TelemetryLogEntry) => {
    const isExpanded = expandedId === entry.id;
    const typeLabel = entry.kind === 'event' ? entry.event.type : 'raw';
    const seqLabel = entry.kind === 'event' ? `#${entry.event.seq}` : '--';
    const tsLabel =
      entry.kind === 'event'
        ? `${entry.event.ts}ms`
        : new Date(entry.receivedAt).toLocaleTimeString();

    return (
      <div
        key={entry.id}
        onClick={() => setExpandedId(isExpanded ? null : entry.id)}
        className="cursor-pointer border-b border-zinc-900/90 px-3 py-2 transition hover:bg-zinc-900/50"
      >
        <div className="flex items-start gap-2 font-mono text-[11px]">
          <span className="w-10 shrink-0 text-right text-zinc-600 tabular-nums">
            {seqLabel}
          </span>
          <span
            className={`shrink-0 rounded border px-1.5 py-0.2 text-[10px] font-semibold uppercase ${badgeClassForType(
              typeLabel
            )}`}
          >
            {typeLabel}
          </span>
          <span className="min-w-0 flex-1 break-words text-zinc-200">
            {entry.kind === 'event' ? summarizeEvent(entry.event) : entry.raw}
          </span>
          <span className="shrink-0 text-[10px] text-zinc-600 tabular-nums">
            {tsLabel}
          </span>
        </div>

        {isExpanded && (
          <pre className="mt-2 overflow-x-auto rounded border border-zinc-800 bg-[#05070b] p-2 font-mono text-[10px] leading-relaxed text-cyan-200/90">
            {entry.kind === 'event'
              ? JSON.stringify(entry.event, null, 2)
              : entry.raw}
          </pre>
        )}
      </div>
    );
  };

  return (
    <section className="flex min-h-0 flex-1 flex-col bg-[#070a10] lg:w-[40%]">
      {/* Header + View Switcher */}
      <div className="flex items-center justify-between border-b border-zinc-800/70 bg-[#090c13] px-3 py-2">
        <div className="flex items-center gap-1 rounded-md border border-zinc-800 bg-[#05070b] p-0.5">
          <button
            type="button"
            onClick={() => setViewMode('inspector')}
            className={`inline-flex items-center gap-1.5 rounded px-2.5 py-1 font-mono text-[11px] font-medium transition ${
              viewMode === 'inspector'
                ? 'bg-cyan-500/20 text-cyan-200'
                : 'text-zinc-500 hover:text-zinc-300'
            }`}
          >
            <Cpu className="h-3 w-3" />
            SILICON INSPECTOR
          </button>
          <button
            type="button"
            onClick={() => setViewMode('stream')}
            className={`inline-flex items-center gap-1.5 rounded px-2.5 py-1 font-mono text-[11px] font-medium transition ${
              viewMode === 'stream'
                ? 'bg-cyan-500/20 text-cyan-200'
                : 'text-zinc-500 hover:text-zinc-300'
            }`}
          >
            <Terminal className="h-3 w-3" />
            COM1 STREAM
            <span className="rounded bg-zinc-900 px-1 text-[10px] text-zinc-400 tabular-nums">
              {entries.length}
            </span>
          </button>
        </div>

        {viewMode === 'stream' && (
          <div className="flex items-center gap-1.5">
            <button
              type="button"
              onClick={() => setAutoScroll(!autoScroll)}
              title="Toggle auto-scroll"
              className={`inline-flex items-center gap-1 rounded border px-2 py-1 font-mono text-[10px] transition ${
                autoScroll
                  ? 'border-cyan-500/40 bg-cyan-500/10 text-cyan-300'
                  : 'border-zinc-800 bg-zinc-900 text-zinc-500 hover:text-zinc-300'
              }`}
            >
              <ArrowDownToLine className="h-3 w-3" />
              TAIL
            </button>
            <button
              type="button"
              onClick={clearLogs}
              title="Clear telemetry log"
              className="inline-flex items-center gap-1 rounded border border-zinc-800 bg-zinc-900 px-2 py-1 font-mono text-[10px] text-zinc-400 transition hover:border-zinc-700 hover:text-zinc-200"
            >
              <Trash2 className="h-3 w-3" />
              CLEAR
            </button>
          </div>
        )}
      </div>

      {/* Offline Replay Mode Banner */}
      {replayMode && (
        <div className="flex flex-wrap items-center justify-between gap-2 border-b border-amber-500/40 bg-amber-950/40 px-3 py-2 font-mono text-xs text-amber-200">
          <div className="flex items-center gap-2">
            <History className="h-3.5 w-3.5 shrink-0 text-amber-400" />
            <span className="font-semibold tracking-wide text-amber-300">
              REPLAY MODE
            </span>
            <span className="truncate text-[11px] text-amber-100/90">
              REPLAYING: {replayFileName} ({replayFrameCount} frames)
            </span>
          </div>
          <button
            type="button"
            onClick={onExitReplay}
            className="inline-flex items-center gap-1 rounded border border-amber-400/60 bg-amber-500/20 px-2.5 py-1 text-[11px] font-semibold text-amber-100 transition hover:bg-amber-500/30"
          >
            <X className="h-3 w-3" />
            Exit Replay
          </button>
        </div>
      )}

      {/* Quick Chaos Bar */}
      <div className="flex flex-wrap items-center gap-1.5 border-b border-zinc-800/70 bg-[#080b12] px-3 py-2">
        <span className="mr-0.5 flex items-center gap-1 font-mono text-[10px] font-semibold uppercase tracking-wider text-zinc-500">
          <Zap className="h-3 w-3 text-amber-400" />
          Chaos:
        </span>
        <button
          type="button"
          disabled={!canSend}
          onClick={() => onSendSerial('alloc 4')}
          className="inline-flex items-center gap-1 rounded border border-emerald-500/40 bg-emerald-500/10 px-2 py-1 font-mono text-[10px] font-medium text-emerald-300 transition hover:bg-emerald-500/20 disabled:cursor-not-allowed disabled:opacity-40"
        >
          <Plus className="h-3 w-3" />
          Alloc 4KB
        </button>
        <button
          type="button"
          disabled={!canSend || !lastAlloc}
          onClick={() => onSendSerial(lastAlloc ? `free ${lastAlloc.id}` : 'free last')}
          className="inline-flex items-center gap-1 rounded border border-amber-500/40 bg-amber-500/10 px-2 py-1 font-mono text-[10px] font-medium text-amber-300 transition hover:bg-amber-500/20 disabled:cursor-not-allowed disabled:opacity-40"
        >
          <Trash2 className="h-3 w-3" />
          Free Last{lastAlloc ? ` (#${lastAlloc.id})` : ''}
        </button>
        <button
          type="button"
          disabled={!canSend}
          onClick={() => onSendSerial('fault div0')}
          className="inline-flex items-center gap-1 rounded border border-rose-500/40 bg-rose-500/10 px-2 py-1 font-mono text-[10px] font-medium text-rose-300 transition hover:bg-rose-500/20 disabled:cursor-not-allowed disabled:opacity-40"
        >
          <Flame className="h-3 w-3" />
          Trigger #DE (Div0)
        </button>
        <button
          type="button"
          disabled={!canSend}
          onClick={() => onSendSerial('fault pf')}
          className="inline-flex items-center gap-1 rounded border border-rose-500/40 bg-rose-500/10 px-2 py-1 font-mono text-[10px] font-medium text-rose-300 transition hover:bg-rose-500/20 disabled:cursor-not-allowed disabled:opacity-40"
        >
          <Flame className="h-3 w-3" />
          Trigger #PF (Page Fault)
        </button>
        <button
          type="button"
          disabled={!canSend}
          onClick={() => onSendSerial('spawn hog')}
          className="inline-flex items-center gap-1 rounded border border-amber-500/40 bg-amber-500/15 px-2 py-1 font-mono text-[10px] font-medium text-amber-200 transition hover:bg-amber-500/25 disabled:cursor-not-allowed disabled:opacity-40"
        >
          <Plus className="h-3 w-3" />
          Spawn CPU Hog
        </button>
        <button
          type="button"
          disabled={!canSend}
          onClick={() => onSendSerial('kill hog')}
          className="inline-flex items-center gap-1 rounded border border-zinc-700 bg-zinc-900 px-2 py-1 font-mono text-[10px] font-medium text-zinc-300 transition hover:border-amber-500/40 hover:text-amber-200 disabled:cursor-not-allowed disabled:opacity-40"
        >
          <Trash2 className="h-3 w-3" />
          Kill CPU Hog
        </button>
        <button
          type="button"
          disabled={!canSend}
          onClick={() => onSendSerial('panic')}
          className="inline-flex items-center gap-1 rounded border border-rose-600/70 bg-rose-950/60 px-2 py-1 font-mono text-[10px] font-semibold text-rose-200 transition hover:bg-rose-900/70 disabled:cursor-not-allowed disabled:opacity-40"
        >
          <Flame className="h-3 w-3 text-rose-400" />
          Kernel Panic (BSOD)
        </button>
      </div>

      {/* Main Content Area: 4-Panel Silicon Inspector OR COM1 Stream */}
      {viewMode === 'inspector' ? (
        <div className="min-h-0 flex-1 space-y-2.5 overflow-y-auto bg-[#06080d] p-3">
          <RegistersPanel />
          <FlamegraphPanel />
          <PageTablePanel readMemory={readMemory} />
          <HexDiffPanel readMemory={readMemory} />
        </div>
      ) : (
        <>
          {/* Filter Bar */}
          <div className="flex flex-wrap gap-1 border-b border-zinc-800/70 bg-[#080b11] px-3 py-1.5">
            {FILTER_OPTIONS.map((opt) => {
              const active = filter === opt.value;
              return (
                <button
                  key={opt.value}
                  type="button"
                  onClick={() => setFilter(opt.value)}
                  className={`rounded px-2 py-0.5 font-mono text-[10px] font-medium transition ${
                    active
                      ? 'bg-cyan-500/20 text-cyan-300 ring-1 ring-cyan-500/40'
                      : 'text-zinc-500 hover:bg-zinc-900 hover:text-zinc-300'
                  }`}
                >
                  {opt.label}
                </button>
              );
            })}
          </div>

          <div className="min-h-0 flex-1 overflow-y-auto bg-[#06080d]">
            {filteredEntries.length === 0 ? (
              <div className="flex h-full flex-col items-center justify-center gap-2 p-6 text-center font-mono text-xs text-zinc-600">
                <Terminal className="h-6 w-6 text-zinc-700" />
                <p>Waiting for NDJSON frames on COM1 (0x3F8)...</p>
                <p className="text-[11px] text-zinc-700">
                  Click any event row to inspect the full parsed JSON payload.
                </p>
              </div>
            ) : (
              <div>
                {filteredEntries.map(renderRow)}
                <div ref={listEndRef} />
              </div>
            )}
          </div>
        </>
      )}

      {/* Serial Input Sender */}
      <div className="border-t border-zinc-800/80 bg-[#090c13] p-3">
        <div className="mb-2 flex flex-wrap items-center gap-1.5">
          <span className="font-mono text-[10px] uppercase tracking-wider text-zinc-500">
            Quick:
          </span>
          {QUICK_COMMANDS.map((cmd) => (
            <button
              key={cmd}
              type="button"
              disabled={!canSend}
              onClick={() => onSendSerial(cmd)}
              className="rounded border border-zinc-800 bg-zinc-900/90 px-2 py-0.5 font-mono text-[10px] text-zinc-300 transition hover:border-cyan-500/40 hover:text-cyan-200 disabled:cursor-not-allowed disabled:opacity-40"
            >
              {cmd}
            </button>
          ))}
        </div>

        <form onSubmit={handleSubmit} className="flex items-center gap-2">
          <div className="relative flex-1">
            <span className="pointer-events-none absolute left-2.5 top-1/2 -translate-y-1/2 font-mono text-xs text-cyan-500">
              &gt;
            </span>
            <input
              type="text"
              value={input}
              onChange={(e) => setInput(e.target.value)}
              onKeyDown={handleKeyDown}
              disabled={!canSend}
              placeholder={
                canSend
                  ? 'COM1 command (alloc 4, free 1, regs, fault pf, poke 0x400000 41)...'
                  : 'Emulator not active...'
              }
              className="w-full rounded-md border border-zinc-800 bg-[#05070b] py-1.5 pl-6 pr-3 font-mono text-xs text-zinc-100 placeholder:text-zinc-600 focus:border-cyan-500/60 focus:outline-none disabled:cursor-not-allowed disabled:opacity-50"
            />
          </div>
          <button
            type="submit"
            disabled={!canSend || !input.trim()}
            className="inline-flex items-center gap-1.5 rounded-md border border-cyan-500/40 bg-cyan-500/15 px-3 py-1.5 font-mono text-xs font-medium text-cyan-200 transition hover:bg-cyan-500/25 disabled:cursor-not-allowed disabled:opacity-40"
          >
            <Send className="h-3.5 w-3.5" />
            Send
          </button>
        </form>
      </div>
    </section>
  );
}
