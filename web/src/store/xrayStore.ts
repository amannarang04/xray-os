import { create } from 'zustand';
import {
  BootEvent,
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
  TelemetryFilter,
  TelemetryLogEntry,
} from '../types/telemetry';

const MAX_LOG_ENTRIES = 500;
const MAX_SCHED_SAMPLES = 30;

interface XrayState {
  status: EmulatorStatus;
  errorMessage: string | null;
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

  setStatus: (status: EmulatorStatus) => void;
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
  resetSession: () => void;
  setFilter: (filter: TelemetryFilter) => void;
  setAutoScroll: (enabled: boolean) => void;
  pushCommandHistory: (cmd: string) => void;
}

let nextEntryId = 1;

export const useXrayStore = create<XrayState>()((set) => ({
  status: 'idle',
  errorMessage: null,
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

  setStatus: (status) => set({ status }),

  setError: (errorMessage) =>
    set({
      errorMessage,
      status: errorMessage ? 'error' : 'idle',
    }),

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
      const nextEntries =
        state.entries.length >= MAX_LOG_ENTRIES
          ? [...state.entries.slice(state.entries.length - MAX_LOG_ENTRIES + 1), entry]
          : [...state.entries, entry];

      let bootInfo = state.bootInfo;
      let cpuInfo = state.cpuInfo;
      let memMap = state.memMap;
      let latestHeartbeat = state.latestHeartbeat;
      let pagingReady = state.pagingReady;
      let fbInfo = state.fbInfo;
      let registers = state.registers;
      let prevRegisters = state.prevRegisters;
      let latestException = state.latestException;
      let exceptionFlashId = state.exceptionFlashId;
      let panicked = state.panicked;
      let panicInfo = state.panicInfo;
      let activeAllocs = state.activeAllocs;
      let schedSamples = state.schedSamples;
      let latestSched = state.latestSched;
      let nextStatus = state.status;

      if (event) {
        if (state.status === 'booting') {
          nextStatus = 'running';
        }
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
              state.schedSamples.length >= MAX_SCHED_SAMPLES
                ? [
                    ...state.schedSamples.slice(
                      state.schedSamples.length - MAX_SCHED_SAMPLES + 1
                    ),
                    event,
                  ]
                : [...state.schedSamples, event];
            break;
          case 'reg_snapshot':
            prevRegisters = state.registers;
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
            prevRegisters = state.registers;
            registers = {
              eax: event.eax,
              ebx: event.ebx ?? state.registers?.ebx ?? '0x00000000',
              ecx: event.ecx ?? state.registers?.ecx ?? '0x00000000',
              edx: event.edx ?? state.registers?.edx ?? '0x00000000',
              esi: event.esi ?? state.registers?.esi ?? '0x00000000',
              edi: event.edi ?? state.registers?.edi ?? '0x00000000',
              ebp: event.ebp ?? state.registers?.ebp ?? '0x00000000',
              esp: event.esp,
              eip: event.eip,
              eflags: event.eflags ?? state.registers?.eflags ?? '0x00000000',
              cr0: event.cr0 ?? state.registers?.cr0 ?? '0x00000000',
              cr3: event.cr3,
            };
            latestException = event;
            exceptionFlashId = state.exceptionFlashId + 1;
            break;
          case 'heap_alloc':
            activeAllocs = [...state.activeAllocs, event];
            break;
          case 'heap_free':
            activeAllocs = state.activeAllocs.filter((a) => a.id !== event.id);
            break;
          case 'panic':
            panicked = true;
            panicInfo = event;
            break;
          default:
            break;
        }
      }

      return {
        entries: nextEntries,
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
        status: nextStatus,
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

  resetSession: () =>
    set({
      status: 'booting',
      errorMessage: null,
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
      snapshots: [],
      activeSnapshotId: null,
      memoryRefreshNonce: 0,
      totalBytesRx: 0,
      bytesPerSec: 0,
      uptimeMs: 0,
    }),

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
