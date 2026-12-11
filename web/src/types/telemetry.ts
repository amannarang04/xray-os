export type EmulatorStatus =
  | 'idle'
  | 'loading'
  | 'booting'
  | 'running'
  | 'paused'
  | 'error';

export type BootStage =
  | 'idle'
  | 'fetching_assets'
  | 'booting_vm'
  | 'ready'
  | 'error';

export interface BootProgress {
  stage: BootStage;
  percent: number;
  statusText: string;
  bytesLoaded: number;
  bytesTotal: number;
}

export interface BootEvent {
  type: 'boot';
  seq: number;
  ts: number;
  arch: string;
  magic: string;
  mbi_addr: string;
  multiboot2_valid: boolean;
  bootloader: string;
  kernel_start: string;
  kernel_end: string;
  kernel_bytes: number;
  usable_ram_kb: number;
}

export interface CpuInfoEvent {
  type: 'cpu_info';
  seq: number;
  ts: number;
  vendor: string;
  max_leaf: number;
  family: number;
  model: number;
  stepping: number;
  has_tsc: boolean;
  has_apic: boolean;
}

export interface MemMapEntry {
  base: string;
  len_kb: number;
  kind: 'usable' | 'reserved' | 'acpi_reclaimable' | 'acpi_nvs' | 'bad_ram' | 'unknown' | string;
}

export interface MemMapEvent {
  type: 'mem_map';
  seq: number;
  ts: number;
  mem_lower_kb: number;
  mem_upper_kb: number;
  usable_ram_kb: number;
  entries: MemMapEntry[];
}

export interface LogEvent {
  type: 'log';
  seq: number;
  ts: number;
  level: 'info' | 'warn' | 'error' | 'debug' | string;
  subsystem: string;
  msg: string;
}

export interface HeartbeatEvent {
  type: 'heartbeat';
  seq: number;
  ts: number;
  ticks: number;
  tsc_lo: number;
  tsc_hi: number;
  uart_tx_bytes: number;
  uart_rx_bytes: number;
}

export interface PongEvent {
  type: 'pong';
  seq: number;
  ts: number;
  uptime_ms: number;
  ticks: number;
}

export interface CmdReplyEvent {
  type: 'cmd_reply';
  seq: number;
  ts: number;
  cmd: string;
  ok: boolean;
  msg: string;
}

export interface PanicEvent {
  type: 'panic';
  seq: number;
  ts: number;
  msg: string;
  file?: string;
  line?: number;
}

export interface IrqEvent {
  type: 'irq';
  seq: number;
  ts: number;
  irq: number;
  scancode: number;
  key: string;
}

export interface ExceptionEvent {
  type: 'exception';
  seq: number;
  ts: number;
  vector: number;
  name: string;
  err: number;
  eip: string;
  esp: string;
  eax: string;
  ebx?: string;
  ecx?: string;
  edx?: string;
  esi?: string;
  edi?: string;
  ebp?: string;
  eflags?: string;
  cr0?: string;
  cr2: string;
  cr3: string;
}

export interface PagingReadyEvent {
  type: 'paging_ready';
  seq: number;
  ts: number;
  cr3: string;
  mapped_mb: number;
}

export interface FbReadyEvent {
  type: 'fb_ready';
  seq: number;
  ts: number;
  addr: string;
  width: number;
  height: number;
  bpp: number;
  pitch: number;
}

export interface HeapAllocEvent {
  type: 'heap_alloc';
  seq: number;
  ts: number;
  id: number;
  addr: string;
  size: number;
}

export interface HeapFreeEvent {
  type: 'heap_free';
  seq: number;
  ts: number;
  id: number;
  addr: string;
  size: number;
}

export interface FsEvent {
  type: 'fs_event';
  seq: number;
  ts: number;
  op: 'touch' | 'write' | 'rm' | string;
  file: string;
  size: number;
}

export interface RegisterMap {
  eax: string;
  ebx: string;
  ecx: string;
  edx: string;
  esi: string;
  edi: string;
  ebp: string;
  esp: string;
  eip: string;
  eflags: string;
  cr0: string;
  cr3: string;
}

export interface RegSnapshotEvent extends RegisterMap {
  type: 'reg_snapshot';
  seq: number;
  ts: number;
}

export interface SchedSlice {
  pid: number;
  name: string;
  ticks: number;
}

export interface SchedSampleEvent {
  type: 'sched_sample';
  seq: number;
  ts: number;
  ticks: number;
  cs_per_sec: number;
  active_pid: number;
  slices: SchedSlice[];
}

export interface SnapshotMeta {
  id: number;
  timestampMs: number;
  uptimeMs: number;
  byteLength: number;
  label?: string;
  faultTag?: string;
}

export type TelemetryEvent =
  | BootEvent
  | CpuInfoEvent
  | MemMapEvent
  | LogEvent
  | HeartbeatEvent
  | PongEvent
  | CmdReplyEvent
  | PanicEvent
  | IrqEvent
  | ExceptionEvent
  | PagingReadyEvent
  | FbReadyEvent
  | HeapAllocEvent
  | HeapFreeEvent
  | FsEvent
  | RegSnapshotEvent
  | SchedSampleEvent;

export type TelemetryFilter = 'all' | TelemetryEvent['type'] | 'raw';

export type TelemetryLogEntry =
  | {
      id: string;
      receivedAt: number;
      raw: string;
      kind: 'event';
      event: TelemetryEvent;
    }
  | {
      id: string;
      receivedAt: number;
      raw: string;
      kind: 'raw';
    };

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function isString(value: unknown): value is string {
  return typeof value === 'string';
}

function isNumber(value: unknown): value is number {
  return typeof value === 'number' && Number.isFinite(value);
}

function isBoolean(value: unknown): value is boolean {
  return typeof value === 'boolean';
}

export function parseTelemetryLine(rawLine: string): TelemetryEvent | null {
  const trimmed = rawLine.trim();
  if (!trimmed.startsWith('{') || !trimmed.endsWith('}')) {
    return null;
  }

  let parsed: unknown;
  try {
    parsed = JSON.parse(trimmed);
  } catch {
    return null;
  }

  if (!isRecord(parsed)) {
    return null;
  }

  const { type, seq, ts } = parsed;
  if (!isString(type) || !isNumber(seq) || !isNumber(ts)) {
    return null;
  }

  switch (type) {
    case 'boot': {
      if (
        isString(parsed.arch) &&
        isString(parsed.magic) &&
        isString(parsed.mbi_addr) &&
        isBoolean(parsed.multiboot2_valid) &&
        isString(parsed.bootloader) &&
        isString(parsed.kernel_start) &&
        isString(parsed.kernel_end) &&
        isNumber(parsed.kernel_bytes) &&
        isNumber(parsed.usable_ram_kb)
      ) {
        return {
          type: 'boot',
          seq,
          ts,
          arch: parsed.arch,
          magic: parsed.magic,
          mbi_addr: parsed.mbi_addr,
          multiboot2_valid: parsed.multiboot2_valid,
          bootloader: parsed.bootloader,
          kernel_start: parsed.kernel_start,
          kernel_end: parsed.kernel_end,
          kernel_bytes: parsed.kernel_bytes,
          usable_ram_kb: parsed.usable_ram_kb,
        };
      }
      return null;
    }

    case 'cpu_info': {
      if (
        isString(parsed.vendor) &&
        isNumber(parsed.max_leaf) &&
        isNumber(parsed.family) &&
        isNumber(parsed.model) &&
        isNumber(parsed.stepping) &&
        isBoolean(parsed.has_tsc) &&
        isBoolean(parsed.has_apic)
      ) {
        return {
          type: 'cpu_info',
          seq,
          ts,
          vendor: parsed.vendor,
          max_leaf: parsed.max_leaf,
          family: parsed.family,
          model: parsed.model,
          stepping: parsed.stepping,
          has_tsc: parsed.has_tsc,
          has_apic: parsed.has_apic,
        };
      }
      return null;
    }

    case 'mem_map': {
      if (
        isNumber(parsed.mem_lower_kb) &&
        isNumber(parsed.mem_upper_kb) &&
        isNumber(parsed.usable_ram_kb) &&
        Array.isArray(parsed.entries)
      ) {
        const entries: MemMapEntry[] = [];
        for (const item of parsed.entries) {
          if (
            isRecord(item) &&
            isString(item.base) &&
            isNumber(item.len_kb) &&
            isString(item.kind)
          ) {
            entries.push({
              base: item.base,
              len_kb: item.len_kb,
              kind: item.kind,
            });
          }
        }
        return {
          type: 'mem_map',
          seq,
          ts,
          mem_lower_kb: parsed.mem_lower_kb,
          mem_upper_kb: parsed.mem_upper_kb,
          usable_ram_kb: parsed.usable_ram_kb,
          entries,
        };
      }
      return null;
    }

    case 'log': {
      if (
        isString(parsed.level) &&
        isString(parsed.subsystem) &&
        isString(parsed.msg)
      ) {
        return {
          type: 'log',
          seq,
          ts,
          level: parsed.level,
          subsystem: parsed.subsystem,
          msg: parsed.msg,
        };
      }
      return null;
    }

    case 'heartbeat': {
      if (
        isNumber(parsed.ticks) &&
        isNumber(parsed.tsc_lo) &&
        isNumber(parsed.tsc_hi) &&
        isNumber(parsed.uart_tx_bytes) &&
        isNumber(parsed.uart_rx_bytes)
      ) {
        return {
          type: 'heartbeat',
          seq,
          ts,
          ticks: parsed.ticks,
          tsc_lo: parsed.tsc_lo,
          tsc_hi: parsed.tsc_hi,
          uart_tx_bytes: parsed.uart_tx_bytes,
          uart_rx_bytes: parsed.uart_rx_bytes,
        };
      }
      return null;
    }

    case 'pong': {
      if (isNumber(parsed.uptime_ms) && isNumber(parsed.ticks)) {
        return {
          type: 'pong',
          seq,
          ts,
          uptime_ms: parsed.uptime_ms,
          ticks: parsed.ticks,
        };
      }
      return null;
    }

    case 'cmd_reply': {
      if (isString(parsed.cmd) && isBoolean(parsed.ok) && isString(parsed.msg)) {
        return {
          type: 'cmd_reply',
          seq,
          ts,
          cmd: parsed.cmd,
          ok: parsed.ok,
          msg: parsed.msg,
        };
      }
      return null;
    }

    case 'panic': {
      const msg = isString(parsed.msg)
        ? parsed.msg
        : isString(parsed.message)
          ? parsed.message
          : null;
      if (msg !== null) {
        return {
          type: 'panic',
          seq,
          ts,
          msg,
          file: isString(parsed.file) ? parsed.file : undefined,
          line: isNumber(parsed.line) ? parsed.line : undefined,
        };
      }
      return null;
    }

    case 'irq': {
      if (isNumber(parsed.irq) && isNumber(parsed.scancode) && isString(parsed.key)) {
        return {
          type: 'irq',
          seq,
          ts,
          irq: parsed.irq,
          scancode: parsed.scancode,
          key: parsed.key,
        };
      }
      return null;
    }

    case 'exception': {
      if (
        isNumber(parsed.vector) &&
        isString(parsed.name) &&
        isNumber(parsed.err) &&
        isString(parsed.eip) &&
        isString(parsed.esp) &&
        isString(parsed.eax) &&
        isString(parsed.cr2) &&
        isString(parsed.cr3)
      ) {
        return {
          type: 'exception',
          seq,
          ts,
          vector: parsed.vector,
          name: parsed.name,
          err: parsed.err,
          eip: parsed.eip,
          esp: parsed.esp,
          eax: parsed.eax,
          ebx: isString(parsed.ebx) ? parsed.ebx : undefined,
          ecx: isString(parsed.ecx) ? parsed.ecx : undefined,
          edx: isString(parsed.edx) ? parsed.edx : undefined,
          esi: isString(parsed.esi) ? parsed.esi : undefined,
          edi: isString(parsed.edi) ? parsed.edi : undefined,
          ebp: isString(parsed.ebp) ? parsed.ebp : undefined,
          eflags: isString(parsed.eflags) ? parsed.eflags : undefined,
          cr0: isString(parsed.cr0) ? parsed.cr0 : undefined,
          cr2: parsed.cr2,
          cr3: parsed.cr3,
        };
      }
      return null;
    }

    case 'paging_ready': {
      if (isString(parsed.cr3) && isNumber(parsed.mapped_mb)) {
        return {
          type: 'paging_ready',
          seq,
          ts,
          cr3: parsed.cr3,
          mapped_mb: parsed.mapped_mb,
        };
      }
      return null;
    }

    case 'fb_ready': {
      if (
        isString(parsed.addr) &&
        isNumber(parsed.width) &&
        isNumber(parsed.height) &&
        isNumber(parsed.bpp) &&
        isNumber(parsed.pitch)
      ) {
        return {
          type: 'fb_ready',
          seq,
          ts,
          addr: parsed.addr,
          width: parsed.width,
          height: parsed.height,
          bpp: parsed.bpp,
          pitch: parsed.pitch,
        };
      }
      return null;
    }

    case 'heap_alloc': {
      if (isNumber(parsed.id) && isString(parsed.addr) && isNumber(parsed.size)) {
        return {
          type: 'heap_alloc',
          seq,
          ts,
          id: parsed.id,
          addr: parsed.addr,
          size: parsed.size,
        };
      }
      return null;
    }

    case 'heap_free': {
      if (isNumber(parsed.id) && isString(parsed.addr) && isNumber(parsed.size)) {
        return {
          type: 'heap_free',
          seq,
          ts,
          id: parsed.id,
          addr: parsed.addr,
          size: parsed.size,
        };
      }
      return null;
    }

    case 'fs_event': {
      if (isString(parsed.op) && isString(parsed.file) && isNumber(parsed.size)) {
        return {
          type: 'fs_event',
          seq,
          ts,
          op: parsed.op,
          file: parsed.file,
          size: parsed.size,
        };
      }
      return null;
    }

    case 'reg_snapshot': {
      if (
        isString(parsed.eax) &&
        isString(parsed.ebx) &&
        isString(parsed.ecx) &&
        isString(parsed.edx) &&
        isString(parsed.esi) &&
        isString(parsed.edi) &&
        isString(parsed.ebp) &&
        isString(parsed.esp) &&
        isString(parsed.eip) &&
        isString(parsed.eflags) &&
        isString(parsed.cr0) &&
        isString(parsed.cr3)
      ) {
        return {
          type: 'reg_snapshot',
          seq,
          ts,
          eax: parsed.eax,
          ebx: parsed.ebx,
          ecx: parsed.ecx,
          edx: parsed.edx,
          esi: parsed.esi,
          edi: parsed.edi,
          ebp: parsed.ebp,
          esp: parsed.esp,
          eip: parsed.eip,
          eflags: parsed.eflags,
          cr0: parsed.cr0,
          cr3: parsed.cr3,
        };
      }
      return null;
    }

    case 'sched_sample': {
      if (
        isNumber(parsed.ticks) &&
        isNumber(parsed.cs_per_sec) &&
        isNumber(parsed.active_pid) &&
        Array.isArray(parsed.slices)
      ) {
        const slices: SchedSlice[] = [];
        for (const item of parsed.slices) {
          if (
            isRecord(item) &&
            isNumber(item.pid) &&
            isString(item.name) &&
            isNumber(item.ticks)
          ) {
            slices.push({
              pid: item.pid,
              name: item.name,
              ticks: item.ticks,
            });
          }
        }
        return {
          type: 'sched_sample',
          seq,
          ts,
          ticks: parsed.ticks,
          cs_per_sec: parsed.cs_per_sec,
          active_pid: parsed.active_pid,
          slices,
        };
      }
      return null;
    }

    default:
      return null;
  }
}

/**
 * Validates and parses an exported trace JSON file (supports either a direct JSON
 * array of telemetry frames or `{ events: [...] }` exported by TopBar).
 */
export function parseImportedTraceJson(rawText: string): TelemetryLogEntry[] {
  let parsed: unknown;
  try {
    parsed = JSON.parse(rawText);
  } catch {
    throw new Error('Invalid JSON syntax in trace file.');
  }

  let items: unknown[];
  if (Array.isArray(parsed)) {
    items = parsed;
  } else if (isRecord(parsed) && Array.isArray(parsed.events)) {
    items = parsed.events;
  } else {
    throw new Error('Trace file must be a JSON array of frames or an object with an "events" array.');
  }

  if (items.length === 0) {
    throw new Error('Trace file contains zero telemetry frames.');
  }

  const entries: TelemetryLogEntry[] = [];
  const baseTs = Date.now();

  for (let i = 0; i < items.length; i++) {
    const item = items[i];
    if (isRecord(item) && isString(item.raw) && Object.keys(item).length === 1) {
      entries.push({
        id: `replay-raw-${i + 1}`,
        receivedAt: baseTs + i,
        raw: item.raw,
        kind: 'raw',
      });
      continue;
    }

    const serialized = JSON.stringify(item);
    const event = parseTelemetryLine(serialized);
    if (!event) {
      throw new Error(`Invalid telemetry frame at index ${i}.`);
    }
    entries.push({
      id: `replay-evt-${i + 1}`,
      receivedAt: baseTs + i,
      raw: serialized,
      kind: 'event',
      event,
    });
  }

  return entries;
}

export interface V86BufferSource {
  buffer: ArrayBuffer;
}

export interface V86UrlSource {
  url: string;
}

export interface V86Config {
  wasm_path: string;
  memory_size: number;
  vga_memory_size: number;
  screen_container: HTMLElement | null;
  bios: V86UrlSource | V86BufferSource;
  vga_bios: V86UrlSource | V86BufferSource;
  cdrom: V86UrlSource | V86BufferSource;
  autostart: boolean;
}

export interface V86Instance {
  add_listener(event: 'serial0-output-byte', callback: (byte: number) => void): void;
  add_listener(event: string, callback: (...args: unknown[]) => void): void;
  remove_listener(event: 'serial0-output-byte', callback: (byte: number) => void): void;
  remove_listener(event: string, callback: (...args: unknown[]) => void): void;
  serial0_send(data: string): void;
  read_memory(physAddr: number, length: number): Uint8Array;
  save_state(): Promise<ArrayBuffer>;
  restore_state(state: ArrayBuffer): Promise<void>;
  run(): Promise<void> | void;
  stop(): Promise<void> | void;
  restart(): void;
  destroy?(): void;
  is_running?(): boolean;
  v86?: {
    cpu?: {
      devices?: {
        vga?: {
          screen_fill_buffer?: () => void;
        };
      };
    };
  };
}

export interface V86Constructor {
  new (config: V86Config): V86Instance;
}

declare global {
  interface Window {
    V86?: V86Constructor;
  }
}
