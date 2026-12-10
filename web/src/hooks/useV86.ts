import { RefObject, useCallback, useEffect, useRef } from 'react';
import { useXrayStore } from '../store/xrayStore';
import { SnapshotMeta, V86Instance } from '../types/telemetry';

interface AssetCheck {
  url: string;
  label: string;
  hint: string;
}

interface StoredSnapshot extends SnapshotMeta {
  buffer: ArrayBuffer;
}

const GUEST_MEMORY_SIZE = 32 * 1024 * 1024;
const MAX_SNAPSHOTS = 10;
const AUTO_SNAPSHOT_MS = 1500;

const REQUIRED_ASSETS: AssetCheck[] = [
  {
    url: '/v86/libv86.js',
    label: 'libv86.js',
    hint: 'Run ./scripts/setup-v86.sh to fetch v86 runtime assets.',
  },
  {
    url: '/v86/v86.wasm',
    label: 'v86.wasm',
    hint: 'Run ./scripts/setup-v86.sh to fetch v86 WebAssembly binary.',
  },
  {
    url: '/v86/seabios.bin',
    label: 'seabios.bin',
    hint: 'Run ./scripts/setup-v86.sh to fetch SeaBIOS ROM.',
  },
  {
    url: '/v86/vgabios.bin',
    label: 'vgabios.bin',
    hint: 'Run ./scripts/setup-v86.sh to fetch VGA BIOS ROM.',
  },
  {
    url: '/os/kernel.iso',
    label: 'kernel.iso',
    hint: 'Run ./scripts/build.sh on WSL2 Ubuntu to compile the Rust kernel ISO.',
  },
];

async function verifyRequiredAssets(): Promise<string | null> {
  for (const asset of REQUIRED_ASSETS) {
    try {
      const res = await fetch(asset.url, { method: 'HEAD', cache: 'no-store' });
      const contentType = res.headers.get('content-type') ?? '';
      if (!res.ok || contentType.includes('text/html')) {
        return `Missing ${asset.label} (${asset.url}). ${asset.hint}`;
      }
    } catch {
      return `Unable to fetch ${asset.label} (${asset.url}). ${asset.hint}`;
    }
  }
  return null;
}

async function ensureV86Loaded(): Promise<void> {
  if (window.V86) return;

  await new Promise<void>((resolve, reject) => {
    const existing = document.querySelector<HTMLScriptElement>(
      'script[src="/v86/libv86.js"]'
    );
    if (existing) {
      if (window.V86) {
        resolve();
        return;
      }
      const onLoad = () => {
        existing.removeEventListener('load', onLoad);
        existing.removeEventListener('error', onErr);
        resolve();
      };
      const onErr = () => {
        existing.removeEventListener('load', onLoad);
        existing.removeEventListener('error', onErr);
        reject(new Error('Failed to load /v86/libv86.js'));
      };
      existing.addEventListener('load', onLoad);
      existing.addEventListener('error', onErr);
      return;
    }

    const script = document.createElement('script');
    script.src = '/v86/libv86.js';
    script.async = true;
    script.onload = () => resolve();
    script.onerror = () => reject(new Error('Failed to load /v86/libv86.js'));
    document.head.appendChild(script);
  });
}

function toMetaList(list: StoredSnapshot[]): SnapshotMeta[] {
  return list.map(({ buffer: _buf, ...meta }) => meta);
}

export function useV86(screenContainerRef: RefObject<HTMLDivElement | null>) {
  const emulatorRef = useRef<V86Instance | null>(null);
  const emulatorReadyRef = useRef<boolean>(false);
  const lineBufferRef = useRef<number[]>([]);
  const byteTimestampsRef = useRef<number[]>([]);
  const bootStartRef = useRef<number | null>(null);
  const pausedElapsedRef = useRef<number>(0);

  // Rolling 10-snapshot Time-Travel ring buffer (ArrayBuffers stay in ref, never cloned into Zustand)
  const snapshotsRef = useRef<StoredSnapshot[]>([]);
  const nextSnapIdRef = useRef<number>(1);
  const snapInFlightRef = useRef<boolean>(false);

  const status = useXrayStore((s) => s.status);
  const captureEnabled = useXrayStore((s) => s.captureEnabled);
  const exceptionFlashId = useXrayStore((s) => s.exceptionFlashId);

  const captureSnapshot = useCallback(
    async (label?: string, faultTag?: string): Promise<SnapshotMeta | null> => {
      const emu = emulatorRef.current;
      if (!emu || !emulatorReadyRef.current || snapInFlightRef.current) {
        return null;
      }
      snapInFlightRef.current = true;
      try {
        const buffer = await emu.save_state();
        if (!buffer || buffer.byteLength === 0) {
          return null;
        }
        const id = nextSnapIdRef.current++;
        const entry: StoredSnapshot = {
          id,
          timestampMs: Date.now(),
          uptimeMs: useXrayStore.getState().uptimeMs,
          byteLength: buffer.byteLength,
          label,
          faultTag,
          buffer,
        };

        const next = [...snapshotsRef.current, entry];
        while (next.length > MAX_SNAPSHOTS) {
          next.shift();
        }
        snapshotsRef.current = next;

        const metas = toMetaList(next);
        useXrayStore.getState().setSnapshots(metas, id);

        const { buffer: _buf, ...metaOnly } = entry;
        return metaOnly;
      } catch {
        return null;
      } finally {
        snapInFlightRef.current = false;
      }
    },
    []
  );

  const restoreSnapshot = useCallback(async (id: number): Promise<boolean> => {
    const emu = emulatorRef.current;
    if (!emu || !emulatorReadyRef.current) return false;

    const snap = snapshotsRef.current.find((s) => s.id === id);
    if (!snap || !snap.buffer || snap.buffer.byteLength === 0) {
      return false;
    }

    try {
      // Pause VM cleanly before restoring state
      const current = useXrayStore.getState().status;
      if (current === 'running' || current === 'booting') {
        if (bootStartRef.current !== null) {
          pausedElapsedRef.current += Date.now() - bootStartRef.current;
          bootStartRef.current = null;
        }
      }
      await emu.stop();
      useXrayStore.getState().setStatus('paused');

      // Verify ArrayBuffer is non-detached and restore
      if (snap.buffer.byteLength === 0) return false;
      await emu.restore_state(snap.buffer);

      // Force immediate VGA canvas redraw while paused
      emu.v86?.cpu?.devices?.vga?.screen_fill_buffer?.();

      pausedElapsedRef.current = snap.uptimeMs;
      bootStartRef.current = null;
      useXrayStore.getState().setUptimeMs(snap.uptimeMs);
      useXrayStore.getState().setActiveSnapshotId(id);
      useXrayStore.getState().bumpMemoryRefresh();
      return true;
    } catch {
      return false;
    }
  }, []);

  const stepBack = useCallback(async () => {
    const list = snapshotsRef.current;
    if (list.length === 0) return;

    const activeId = useXrayStore.getState().activeSnapshotId;
    if (activeId === null) {
      await restoreSnapshot(list[list.length - 1].id);
      return;
    }
    const idx = list.findIndex((s) => s.id === activeId);
    if (idx > 0) {
      await restoreSnapshot(list[idx - 1].id);
    } else if (idx === -1) {
      await restoreSnapshot(list[list.length - 1].id);
    } else {
      // Already on oldest snapshot in buffer; re-apply it cleanly
      await restoreSnapshot(list[0].id);
    }
  }, [restoreSnapshot]);

  useEffect(() => {
    let cancelled = false;
    let emulatorLoaded = false;
    let instance: V86Instance | null = null;
    const decoder = new TextDecoder('utf-8', { fatal: false });

    const setStatus = useXrayStore.getState().setStatus;
    const setError = useXrayStore.getState().setError;
    const addBytesRx = useXrayStore.getState().addBytesRx;
    const pushTelemetryLine = useXrayStore.getState().pushTelemetryLine;

    const onSerialByte = (byte: number) => {
      if (cancelled) return;
      const now = performance.now();
      byteTimestampsRef.current.push(now);
      addBytesRx(1);

      if (byte === 0x0a) {
        const bytes = new Uint8Array(lineBufferRef.current);
        lineBufferRef.current = [];
        const line = decoder.decode(bytes);
        pushTelemetryLine(line);
      } else if (byte !== 0x0d) {
        if (lineBufferRef.current.length < 16384) {
          lineBufferRef.current.push(byte);
        }
      }
    };

    const metricsTimer = window.setInterval(() => {
      if (cancelled) return;
      const now = performance.now();
      const cutoff = now - 1000;
      const recent = byteTimestampsRef.current.filter((t) => t >= cutoff);
      byteTimestampsRef.current = recent;
      useXrayStore.getState().setBytesPerSec(recent.length);

      const currStatus = useXrayStore.getState().status;
      if (
        (currStatus === 'running' || currStatus === 'booting') &&
        bootStartRef.current !== null
      ) {
        const elapsed =
          pausedElapsedRef.current + (Date.now() - bootStartRef.current);
        useXrayStore.getState().setUptimeMs(elapsed);
      }
    }, 250);

    async function boot() {
      setStatus('loading');
      setError(null);

      const missingError = await verifyRequiredAssets();
      if (cancelled) return;
      if (missingError) {
        setError(missingError);
        return;
      }

      try {
        await ensureV86Loaded();
      } catch (err) {
        if (!cancelled) {
          setError(
            err instanceof Error ? err.message : 'Unable to initialize v86 script.'
          );
        }
        return;
      }

      if (cancelled) return;

      const container = screenContainerRef.current;
      if (!container) {
        setError('VGA screen container ref is not mounted.');
        return;
      }

      const V86Ctor = window.V86;
      if (!V86Ctor) {
        setError(
          'window.V86 is undefined after loading /v86/libv86.js. Ensure you are using modern v86.'
        );
        return;
      }

      setStatus('booting');
      bootStartRef.current = Date.now();
      pausedElapsedRef.current = 0;
      lineBufferRef.current = [];
      byteTimestampsRef.current = [];
      snapshotsRef.current = [];
      nextSnapIdRef.current = 1;

      instance = new V86Ctor({
        wasm_path: '/v86/v86.wasm',
        memory_size: GUEST_MEMORY_SIZE,
        vga_memory_size: 2 * 1024 * 1024,
        screen_container: container,
        bios: { url: '/v86/seabios.bin' },
        vga_bios: { url: '/v86/vgabios.bin' },
        cdrom: { url: '/os/kernel.iso' },
        autostart: true,
      });

      const onLoaded = () => {
        emulatorLoaded = true;
        emulatorReadyRef.current = !cancelled;
        if (cancelled) {
          void instance?.destroy?.();
        }
      };

      instance.add_listener('emulator-loaded', onLoaded);
      instance.add_listener('serial0-output-byte', onSerialByte);
      emulatorRef.current = instance;
    }

    void boot();

    return () => {
      cancelled = true;
      emulatorReadyRef.current = false;
      snapshotsRef.current = [];
      window.clearInterval(metricsTimer);
      if (instance) {
        try {
          instance.remove_listener('serial0-output-byte', onSerialByte);
          if (emulatorLoaded) {
            void instance.destroy?.();
          }
        } catch {
          // Ignore teardown errors if emulator did not finish initializing
        }
      }
      emulatorRef.current = null;
    };
  }, [screenContainerRef]);

  // Auto-capture Time-Travel snapshot every 1,500 ms while running & captureEnabled
  useEffect(() => {
    if (status !== 'running' || !captureEnabled) return;

    const timer = window.setInterval(() => {
      void captureSnapshot();
    }, AUTO_SNAPSHOT_MS);

    return () => window.clearInterval(timer);
  }, [status, captureEnabled, captureSnapshot]);

  // Immediately tag the timeline (and capture if enabled) when an exception arrives
  useEffect(() => {
    if (exceptionFlashId === 0) return;
    const exc = useXrayStore.getState().latestException;
    if (!exc) return;

    const faultTag =
      exc.vector === 14
        ? `#PF [CR2: ${exc.cr2}]`
        : `${exc.name.split(' ')[0]} [EIP: ${exc.eip}]`;

    if (useXrayStore.getState().captureEnabled) {
      void captureSnapshot(faultTag, faultTag);
    } else if (snapshotsRef.current.length > 0) {
      const updated = snapshotsRef.current.slice();
      const last = updated[updated.length - 1];
      updated[updated.length - 1] = { ...last, faultTag };
      snapshotsRef.current = updated;
      useXrayStore
        .getState()
        .setSnapshots(toMetaList(updated), useXrayStore.getState().activeSnapshotId);
    }
  }, [exceptionFlashId, captureSnapshot]);

  const togglePause = useCallback(() => {
    const emu = emulatorRef.current;
    if (!emu) return;

    const current = useXrayStore.getState().status;
    if (current === 'paused') {
      bootStartRef.current = Date.now();
      void emu.run();
      useXrayStore.getState().setStatus('running');
    } else if (current === 'running' || current === 'booting') {
      if (bootStartRef.current !== null) {
        pausedElapsedRef.current += Date.now() - bootStartRef.current;
        bootStartRef.current = null;
      }
      void emu.stop();
      useXrayStore.getState().setStatus('paused');
    }
  }, []);

  const resetVm = useCallback(() => {
    const emu = emulatorRef.current;
    if (!emu) return;

    lineBufferRef.current = [];
    byteTimestampsRef.current = [];
    snapshotsRef.current = [];
    nextSnapIdRef.current = 1;
    pausedElapsedRef.current = 0;
    bootStartRef.current = Date.now();
    useXrayStore.getState().resetSession();
    emu.restart();
  }, []);

  const sendSerial = useCallback((command: string) => {
    const emu = emulatorRef.current;
    const trimmed = command.trim();
    if (!emu || !trimmed) return;

    useXrayStore.getState().pushCommandHistory(trimmed);
    emu.serial0_send(`${trimmed}\n`);
  }, []);

  /**
   * Direct zero-overhead guest physical RAM read via `v86` (`emulator.read_memory`).
   * Returns a cloned `Uint8Array` so snapshot diffs are isolated from live WASM memory.
   */
  const readMemory = useCallback(
    (physAddr: number, length: number): Uint8Array | null => {
      const emu = emulatorRef.current;
      if (!emu || !emulatorReadyRef.current) return null;
      const addr = physAddr >>> 0;
      if (length <= 0 || addr + length > GUEST_MEMORY_SIZE) {
        return null;
      }
      try {
        const view = emu.read_memory(addr, length);
        if (!view || view.length !== length) return null;
        return new Uint8Array(view);
      } catch {
        return null;
      }
    },
    []
  );

  return {
    status,
    togglePause,
    resetVm,
    sendSerial,
    readMemory,
    captureSnapshot,
    restoreSnapshot,
    stepBack,
  };
}
