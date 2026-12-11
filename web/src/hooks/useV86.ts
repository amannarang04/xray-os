import { RefObject, useCallback, useEffect, useRef } from 'react';
import { useXrayStore } from '../store/xrayStore';
import { SnapshotMeta, V86Instance } from '../types/telemetry';

interface AssetDescriptor {
  url: string;
  label: string;
  estimatedBytes: number;
  hint: string;
}

interface StoredSnapshot extends SnapshotMeta {
  buffer: ArrayBuffer;
}

const GUEST_MEMORY_SIZE = 32 * 1024 * 1024;
const MAX_SNAPSHOTS = 10;
const AUTO_SNAPSHOT_MS = 1500;

const PRELOAD_ASSETS: AssetDescriptor[] = [
  {
    url: '/v86/v86.wasm',
    label: 'v86.wasm',
    estimatedBytes: 1_418_156,
    hint: 'Run ./scripts/setup-v86.sh to fetch v86 WebAssembly binary.',
  },
  {
    url: '/v86/seabios.bin',
    label: 'seabios.bin',
    estimatedBytes: 131_072,
    hint: 'Run ./scripts/setup-v86.sh to fetch SeaBIOS ROM.',
  },
  {
    url: '/v86/vgabios.bin',
    label: 'vgabios.bin',
    estimatedBytes: 36_352,
    hint: 'Run ./scripts/setup-v86.sh to fetch VGA BIOS ROM.',
  },
  {
    url: '/os/kernel.iso',
    label: 'kernel.iso',
    estimatedBytes: 5_437_440,
    hint: 'Run ./scripts/build.sh on WSL2 Ubuntu to compile the Rust kernel ISO.',
  },
];

function formatMb(bytes: number): string {
  return (bytes / (1024 * 1024)).toFixed(1);
}

async function streamFetchAsset(
  asset: AssetDescriptor,
  signal: AbortSignal,
  onChunk: (chunkBytes: number, assetTotalBytes: number) => void
): Promise<{ buffer: ArrayBuffer; totalBytes: number }> {
  let res: Response;
  try {
    res = await fetch(asset.url, { signal });
  } catch (err) {
    if (signal.aborted) {
      throw err;
    }
    throw new Error(`Unable to fetch ${asset.label} (${asset.url}). ${asset.hint}`);
  }

  const contentType = res.headers.get('content-type') ?? '';
  if (!res.ok || contentType.includes('text/html')) {
    throw new Error(`Missing ${asset.label} (${asset.url}). ${asset.hint}`);
  }

  const headerLen = Number(res.headers.get('content-length') ?? '0');
  const assetTotal = Number.isFinite(headerLen) && headerLen > 0 ? headerLen : asset.estimatedBytes;

  if (!res.body) {
    const buffer = await res.arrayBuffer();
    onChunk(buffer.byteLength, buffer.byteLength);
    return { buffer, totalBytes: buffer.byteLength };
  }

  const reader = res.body.getReader();
  const chunks: Uint8Array[] = [];
  let received = 0;

  while (true) {
    const { done, value } = await reader.read();
    if (done) break;
    if (value && value.byteLength > 0) {
      chunks.push(value);
      received += value.byteLength;
      onChunk(value.byteLength, Math.max(assetTotal, received));
    }
  }

  const combined = new Uint8Array(received);
  let offset = 0;
  for (const chunk of chunks) {
    combined.set(chunk, offset);
    offset += chunk.byteLength;
  }

  return { buffer: combined.buffer, totalBytes: received };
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
        reject(
          new Error(
            'Failed to load /v86/libv86.js. Run ./scripts/setup-v86.sh to fetch v86 runtime assets.'
          )
        );
      };
      existing.addEventListener('load', onLoad);
      existing.addEventListener('error', onErr);
      return;
    }

    const script = document.createElement('script');
    script.src = '/v86/libv86.js';
    script.async = true;
    script.onload = () => resolve();
    script.onerror = () =>
      reject(
        new Error(
          'Failed to load /v86/libv86.js. Run ./scripts/setup-v86.sh to fetch v86 runtime assets.'
        )
      );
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
      const current = useXrayStore.getState().status;
      if (current === 'running' || current === 'booting') {
        if (bootStartRef.current !== null) {
          pausedElapsedRef.current += Date.now() - bootStartRef.current;
          bootStartRef.current = null;
        }
      }
      await emu.stop();
      useXrayStore.getState().setStatus('paused');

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
      await restoreSnapshot(list[0].id);
    }
  }, [restoreSnapshot]);

  useEffect(() => {
    let cancelled = false;
    let emulatorLoaded = false;
    let wasmObjectUrl: string | null = null;
    let instance: V86Instance | null = null;
    const abortController = new AbortController();
    const decoder = new TextDecoder('utf-8', { fatal: false });

    const setStatus = useXrayStore.getState().setStatus;
    const setBootProgress = useXrayStore.getState().setBootProgress;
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

      const estimatedTotals = PRELOAD_ASSETS.map((a) => a.estimatedBytes);
      let aggregateLoaded = 0;

      setBootProgress({
        stage: 'fetching_assets',
        percent: 2,
        statusText: 'Loading v86 JavaScript engine...',
        bytesLoaded: 0,
        bytesTotal: estimatedTotals.reduce((a, b) => a + b, 0),
      });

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

      const buffers: ArrayBuffer[] = [];

      try {
        for (let i = 0; i < PRELOAD_ASSETS.length; i++) {
          const asset = PRELOAD_ASSETS[i];
          const fetched = await streamFetchAsset(
            asset,
            abortController.signal,
            (chunkBytes, assetTotalBytes) => {
              if (cancelled) return;
              aggregateLoaded += chunkBytes;
              estimatedTotals[i] = assetTotalBytes;
              const totalBytes = Math.max(
                estimatedTotals.reduce((a, b) => a + b, 0),
                aggregateLoaded
              );
              const pct = Math.min(90, Math.max(4, Math.round((aggregateLoaded / totalBytes) * 90)));
              setBootProgress({
                stage: 'fetching_assets',
                percent: pct,
                statusText: `Fetching ${asset.label} (${formatMb(aggregateLoaded)} / ${formatMb(totalBytes)} MB)...`,
                bytesLoaded: aggregateLoaded,
                bytesTotal: totalBytes,
              });
            }
          );
          if (cancelled) return;
          estimatedTotals[i] = fetched.totalBytes;
          buffers.push(fetched.buffer);
        }
      } catch (err) {
        if (!cancelled && !abortController.signal.aborted) {
          setError(
            err instanceof Error ? err.message : 'Failed to fetch OS boot assets.'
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

      const finalTotalBytes = estimatedTotals.reduce((a, b) => a + b, 0);
      setBootProgress({
        stage: 'booting_vm',
        percent: 92,
        statusText: 'Booting GRUB2 -> Multiboot2 Ring 0 Kernel...',
        bytesLoaded: aggregateLoaded,
        bytesTotal: finalTotalBytes,
      });

      const [wasmBuffer, biosBuffer, vgaBiosBuffer, isoBuffer] = buffers;
      const wasmBlob = new Blob([wasmBuffer], { type: 'application/wasm' });
      wasmObjectUrl = URL.createObjectURL(wasmBlob);

      setStatus('booting');
      bootStartRef.current = Date.now();
      pausedElapsedRef.current = 0;
      lineBufferRef.current = [];
      byteTimestampsRef.current = [];
      snapshotsRef.current = [];
      nextSnapIdRef.current = 1;

      instance = new V86Ctor({
        wasm_path: wasmObjectUrl,
        memory_size: GUEST_MEMORY_SIZE,
        vga_memory_size: 2 * 1024 * 1024,
        screen_container: container,
        bios: { buffer: biosBuffer },
        vga_bios: { buffer: vgaBiosBuffer },
        cdrom: { buffer: isoBuffer },
        autostart: true,
      });

      const onLoaded = () => {
        emulatorLoaded = true;
        emulatorReadyRef.current = !cancelled;
        if (wasmObjectUrl) {
          URL.revokeObjectURL(wasmObjectUrl);
          wasmObjectUrl = null;
        }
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
      abortController.abort();
      emulatorReadyRef.current = false;
      snapshotsRef.current = [];
      window.clearInterval(metricsTimer);
      if (wasmObjectUrl) {
        URL.revokeObjectURL(wasmObjectUrl);
        wasmObjectUrl = null;
      }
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
