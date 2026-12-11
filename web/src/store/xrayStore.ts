import { create } from 'zustand';
import {
  BootEvent,
  BootProgress,
  CpuInfoEvent,
  EmulatorStatus,
  ExceptionEvent,
  FbReadyEvent,
  HeapAllocEvent,
  HeartbeatEvent,
  MemMapEvent,
  PagingReadyEvent,
  PanicEvent,
  parseTelemetryLine,
  RegisterMap,
  SchedSampleEvent,
  SnapshotMeta,
  TelemetryEvent,
  TelemetryFilter,
  TelemetryLogEntry,
} from '../types/telemetry';

const MAX_LOG_ENTRIES = 500;
const MAX_SCHED_SAMPLES = 30;

interface SessionTelemetryState {
  entries: TelemetryLogEntry[];
  bootInfo: BootEvent | null;
  cpuInfo: CpuInfoEvent | null;
  memMap: MemMapEvent | null;
  latestHeartbeat: HeartbeatEvent | null;
  pagingReady: PagingReadyEvent | null;
  fbInfo: FbReadyEvent | null;
  registers: RegisterMap | null;
  prevRegisters: RegisterMap | null;
  latestException: ExceptionEvent | null;
  exceptionFlashId: number;
  panicked: boolean;
  panicInfo: PanicEvent | null;
  activeAllocs: HeapAllocEvent[];
  schedSamples: SchedSampleEvent[];
  latestSched: SchedSampleEvent | null;
}

function emptySessionTelemetry(): SessionTelemetryState {
  return {
    entries: [],
    bootInfo: null,
    cpuInfo: null,
    memMap: null,
    latestHeartbeat: null,
    pagingReady: null,
    fbInfo: null,
    registers: null,
    prevRegisters: null,
    latestException: null,
    exceptionFlashId: 0,
    panicked: false,
    panicInfo: null,
    activeAllocs: [],
    schedSamples: [],
    latestSched: null,
  };
}

function applyEventToSession(
  session: SessionTelemetryState,
  event: TelemetryEvent
): SessionTelemetryState {
  let {
    bootInfo,
    cpuInfo,
    memMap,
    latestHeartbeat,
    pagingReady,
    fbInfo,
    registers,
    prevRegisters,
    latestException,
    exceptionFlashId,
    panicked,
    panicInfo,
    activeAllocs,
    schedSamples,
    latestSched,
  } = session;

  switch (event.type) {
    case 'boot':
      bootInfo = event;
      break;
    case 'cpu_info':
      cpuInfo = event;
      break;
    case 'mem_map':
      memMap = event;
      break;
    case 'heartbeat':
      latestHeartbeat = event;
      break;
    case 'paging_ready':
      pagingReady = event;
      break;
    case 'fb_ready':
      fbInfo = event;
      break;
    case 'sched_sample':
      latestSched = event;
      schedSamples =
        schedSamples.length >= MAX_SCHED_SAMPLES
          ? [...schedSamples.slice(schedSamples.length - MAX_SCHED_SAMPLES + 1), event]
          : [...schedSamples, event];
      break;
    case 'reg_snapshot':
      prevRegisters = registers;
      registers = {
        eax: event.eax,
        ebx: event.ebx,
        ecx: event.ecx,
        edx: event.edx,
        esi: event.esi,
        edi: event.edi,
        ebp: event.ebp,
        esp: event.esp,
        eip: event.eip,
        eflags: event.eflags,
        cr0: event.cr0,
        cr3: event.cr3,
      };
      break;
    case 'exception':
      prevRegisters = registers;
      registers = {
        eax: event.eax,
        ebx: event.ebx ?? registers?.ebx ?? '0x00000000',
        ecx: event.ecx ?? registers?.ecx ?? '0x00000000',
        edx: event.edx ?? registers?.edx ?? '0x00000000',
        esi: event.esi ?? registers?.esi ?? '0x00000000',
        edi: event.edi ?? registers?.edi ?? '0x00000000',
        ebp: event.ebp ?? registers?.ebp ?? '0x00000000',
        esp: event.esp,
        eip: event.eip,
        eflags: event.eflags ?? registers?.eflags ?? '0x00000000',
        cr0: event.cr0 ?? registers?.cr0 ?? '0x00000000',
        cr3: event.cr3,
      };
      latestException = event;
      exceptionFlashId = exceptionFlashId + 1;
      break;
    case 'heap_alloc':
      activeAllocs = [...activeAllocs, event];
      break;
    case 'heap_free':
      activeAllocs = activeAllocs.filter((a) => a.id !== event.id);
      break;
    case 'panic':
      panicked = true;
      panicInfo = event;
      break;
    default:
      break;
  }

  return {
    ...session,
    bootInfo,
    cpuInfo,
    memMap,
    latestHeartbeat,
    pagingReady,
    fbInfo,
    registers,
    prevRegisters,
    latestException,
    exceptionFlashId,
    panicked,
    panicInfo,
    activeAllocs,
    schedSamples,
    latestSched,
  };
}

interface XrayState extends SessionTelemetryState {
  status: EmulatorStatus;
  bootProgress: BootProgress;
  errorMessage: string | null;
  snapshots: SnapshotMeta[];
  activeSnapshotId: number | null;
  captureEnabled: boolean;
  memoryRefreshNonce: number;
  totalBytesRx: number;
  bytesPerSec: number;
  uptimeMs: number;
  filter: TelemetryFilter;
  autoScroll: boolean;
  commandHistory: string[];

  replayMode: boolean;
  replayFileName: string | null;
  replayFrameCount: number;
  liveBackup: SessionTelemetryState | null;

  setStatus: (status: EmulatorStatus) => void;
  setBootProgress: (progress: BootProgress) => void;
  setError: (message: string | null) => void;
  addBytesRx: (count: number) => void;
  setBytesPerSec: (rate: number) => void;
  setUptimeMs: (uptimeMs: number) => void;
  pushTelemetryLine: (rawLine: string) => void;
  clearLogs: () => void;
  clearFaultBanner: () => void;
  setSnapshots: (snapshots: SnapshotMeta[], activeId: number | null) => void;
  setActiveSnapshotId: (id: number | null) => void;
  setCaptureEnabled: (enabled: boolean) => void;
  bumpMemoryRefresh: () => void;
  enterReplayMode: (fileName: string, importedEntries: TelemetryLogEntry[]) => void;
  exitReplayMode: () => void;
  resetSession: () => void;
  setFilter: (filter: TelemetryFilter) => void;
  setAutoScroll: (enabled: boolean) => void;
  pushCommandHistory: (cmd: string) => void;
}

let nextEntryId = 1;

export const useXrayStore = create<XrayState>()((set) => ({
  ...emptySessionTelemetry(),
  status: 'idle',
  bootProgress: {
    stage: 'idle',
    percent: 0,
    statusText: 'Initializing silicon runtime...',
    bytesLoaded: 0,
    bytesTotal: 0,
  },
  errorMessage: null,
  snapshots: [],
  activeSnapshotId: null,
  captureEnabled: true,
  memoryRefreshNonce: 0,
  totalBytesRx: 0,
  bytesPerSec: 0,
  uptimeMs: 0,
  filter: 'all',
  autoScroll: true,
  commandHistory: [],

  replayMode: false,
  replayFileName: null,
  replayFrameCount: 0,
  liveBackup: null,

  setStatus: (status) => set({ status }),

  setBootProgress: (bootProgress) => set({ bootProgress }),

  setError: (errorMessage) =>
    set((state) => ({
      errorMessage,
      status: errorMessage ? 'error' : 'idle',
      bootProgress: errorMessage
        ? {
            ...state.bootProgress,
            stage: 'error',
            statusText: errorMessage,
          }
        : state.bootProgress,
    })),

  addBytesRx: (count) =>
    set((state) => ({ totalBytesRx: state.totalBytesRx + count })),

  setBytesPerSec: (bytesPerSec) => set({ bytesPerSec }),

  setUptimeMs: (uptimeMs) => set({ uptimeMs }),

  pushTelemetryLine: (rawLine) => {
    const trimmed = rawLine.trim();
    if (!trimmed) return;

    const event = parseTelemetryLine(trimmed);
    const entry: TelemetryLogEntry = event
      ? {
          id: `evt-${nextEntryId++}`,
          receivedAt: Date.now(),
          raw: trimmed,
          kind: 'event',
          event,
        }
      : {
          id: `raw-${nextEntryId++}`,
          receivedAt: Date.now(),
          raw: trimmed,
          kind: 'raw',
        };

    set((state) => {
      // While in offline Replay Mode, buffer incoming live lines into liveBackup instead
      if (state.replayMode && state.liveBackup) {
        const backupEntries =
          state.liveBackup.entries.length >= MAX_LOG_ENTRIES
            ? [
                ...state.liveBackup.entries.slice(
                  state.liveBackup.entries.length - MAX_LOG_ENTRIES + 1
                ),
                entry,
              ]
            : [...state.liveBackup.entries, entry];
        let nextBackup: SessionTelemetryState = {
          ...state.liveBackup,
          entries: backupEntries,
        };
        if (event) {
          nextBackup = applyEventToSession(nextBackup, event);
        }
        return { liveBackup: nextBackup };
      }

      const nextEntries =
        state.entries.length >= MAX_LOG_ENTRIES
          ? [...state.entries.slice(state.entries.length - MAX_LOG_ENTRIES + 1), entry]
          : [...state.entries, entry];

      let updated: SessionTelemetryState = {
        entries: nextEntries,
        bootInfo: state.bootInfo,
        cpuInfo: state.cpuInfo,
        memMap: state.memMap,
        latestHeartbeat: state.latestHeartbeat,
        pagingReady: state.pagingReady,
        fbInfo: state.fbInfo,
        registers: state.registers,
        prevRegisters: state.prevRegisters,
        latestException: state.latestException,
        exceptionFlashId: state.exceptionFlashId,
        panicked: state.panicked,
        panicInfo: state.panicInfo,
        activeAllocs: state.activeAllocs,
        schedSamples: state.schedSamples,
        latestSched: state.latestSched,
      };

      let nextStatus = state.status;
      let bootProgress = state.bootProgress;

      if (event) {
        if (state.status === 'booting') {
          nextStatus = 'running';
        }
        updated = applyEventToSession(updated, event);
        if (event.type === 'boot' && bootProgress.stage !== 'ready') {
          bootProgress = {
            ...bootProgress,
            stage: 'ready',
            percent: 100,
            statusText: 'Multiboot2 kernel booted',
          };
        } else if (event.type === 'fb_ready') {
          bootProgress = {
            ...bootProgress,
            stage: 'ready',
            percent: 100,
            statusText: `Kernel ready (${event.width}x${event.height}@${event.bpp}bpp)`,
          };
        }
      }

      return {
        ...updated,
        status: nextStatus,
        bootProgress,
      };
    });
  },

  clearLogs: () => set({ entries: [] }),

  clearFaultBanner: () => set({ latestException: null }),

  setSnapshots: (snapshots, activeSnapshotId) =>
    set({ snapshots, activeSnapshotId }),

  setActiveSnapshotId: (activeSnapshotId) => set({ activeSnapshotId }),

  setCaptureEnabled: (captureEnabled) => set({ captureEnabled }),

  bumpMemoryRefresh: () =>
    set((state) => ({ memoryRefreshNonce: state.memoryRefreshNonce + 1 })),

  enterReplayMode: (fileName, importedEntries) =>
    set((state) => {
      const backup: SessionTelemetryState =
        state.replayMode && state.liveBackup
          ? state.liveBackup
          : {
              entries: state.entries,
              bootInfo: state.bootInfo,
              cpuInfo: state.cpuInfo,
              memMap: state.memMap,
              latestHeartbeat: state.latestHeartbeat,
              pagingReady: state.pagingReady,
              fbInfo: state.fbInfo,
              registers: state.registers,
              prevRegisters: state.prevRegisters,
              latestException: state.latestException,
              exceptionFlashId: state.exceptionFlashId,
              panicked: state.panicked,
              panicInfo: state.panicInfo,
              activeAllocs: state.activeAllocs,
              schedSamples: state.schedSamples,
              latestSched: state.latestSched,
            };

      let replayed = emptySessionTelemetry();
      replayed.entries =
        importedEntries.length > MAX_LOG_ENTRIES
          ? importedEntries.slice(importedEntries.length - MAX_LOG_ENTRIES)
          : importedEntries;

      for (const entry of importedEntries) {
        if (entry.kind === 'event') {
          replayed = applyEventToSession(replayed, entry.event);
        }
      }

      return {
        ...replayed,
        replayMode: true,
        replayFileName: fileName,
        replayFrameCount: importedEntries.length,
        liveBackup: backup,
      };
    }),

  exitReplayMode: () =>
    set((state) => {
      if (!state.replayMode || !state.liveBackup) {
        return {
          replayMode: false,
          replayFileName: null,
          replayFrameCount: 0,
          liveBackup: null,
        };
      }
      return {
        ...state.liveBackup,
        replayMode: false,
        replayFileName: null,
        replayFrameCount: 0,
        liveBackup: null,
      };
    }),

  resetSession: () =>
    set((state) => ({
      ...emptySessionTelemetry(),
      status: 'booting',
      bootProgress: {
        stage: 'booting_vm',
        percent: 92,
        statusText: 'Rebooting GRUB2 -> Multiboot2 Ring 0 Kernel...',
        bytesLoaded: state.bootProgress.bytesTotal,
        bytesTotal: state.bootProgress.bytesTotal,
      },
      errorMessage: null,
      snapshots: [],
      activeSnapshotId: null,
      memoryRefreshNonce: 0,
      totalBytesRx: 0,
      bytesPerSec: 0,
      uptimeMs: 0,
      replayMode: false,
      replayFileName: null,
      replayFrameCount: 0,
      liveBackup: null,
    })),

  setFilter: (filter) => set({ filter }),

  setAutoScroll: (autoScroll) => set({ autoScroll }),

  pushCommandHistory: (cmd) =>
    set((state) => {
      const cleaned = cmd.trim();
      if (!cleaned) return state;
      const deduped = state.commandHistory.filter((item) => item !== cleaned);
      return {
        commandHistory: [cleaned, ...deduped].slice(0, 32),
      };
    }),
}));
