import { useEffect, useRef, useState } from 'react';
import { Binary } from 'lucide-react';
import { useXrayStore } from '../store/xrayStore';

interface HexDiffPanelProps {
  readMemory: (physAddr: number, length: number) => Uint8Array | null;
}

const BYTES_TO_READ = 256;
const BYTES_PER_ROW = 16;
const DIFF_HOLD_MS = 1500;

type DiffKind = 'modified' | 'zeroed';

interface ByteDiff {
  kind: DiffKind;
  expiresAt: number;
}

function parseHex32(input: string): number | null {
  const cleaned = input.trim().replace(/^0x/i, '');
  if (!/^[0-9a-fA-F]{1,8}$/.test(cleaned)) return null;
  return parseInt(cleaned, 16) >>> 0;
}

export function HexDiffPanel({ readMemory }: HexDiffPanelProps) {
  const status = useXrayStore((s) => s.status);
  const activeAllocs = useXrayStore((s) => s.activeAllocs);
  const memoryRefreshNonce = useXrayStore((s) => s.memoryRefreshNonce);

  const [addrInput, setAddrInput] = useState('0x00400000');
  const [userPinned, setUserPinned] = useState(false);
  const [bytes, setBytes] = useState<Uint8Array | null>(null);
  const [readError, setReadError] = useState(false);
  const [diffs, setDiffs] = useState<(ByteDiff | null)[]>(() =>
    Array(BYTES_TO_READ).fill(null)
  );

  const prevSnapshotRef = useRef<Uint8Array | null>(null);
  const prevAddrRef = useRef<number | null>(null);
  const diffsRef = useRef<(ByteDiff | null)[]>(Array(BYTES_TO_READ).fill(null));

  const latestAllocAddr =
    activeAllocs.length > 0 ? activeAllocs[activeAllocs.length - 1].addr : null;

  useEffect(() => {
    if (!userPinned && latestAllocAddr) {
      setAddrInput(latestAllocAddr);
    }
  }, [latestAllocAddr, userPinned]);

  useEffect(() => {
    const parsedAddr = parseHex32(addrInput);

    const sample = () => {
      if (parsedAddr === null) {
        setBytes(null);
        setReadError(true);
        return;
      }

      const mem = readMemory(parsedAddr, BYTES_TO_READ);
      if (!mem) {
        setBytes(null);
        setReadError(true);
        prevSnapshotRef.current = null;
        return;
      }

      setReadError(false);
      const now = Date.now();
      const addrChanged = prevAddrRef.current !== parsedAddr;
      const prev = prevSnapshotRef.current;

      if (addrChanged || !prev) {
        diffsRef.current = Array(BYTES_TO_READ).fill(null);
      } else {
        const nextDiffs = diffsRef.current.slice();
        for (let i = 0; i < BYTES_TO_READ; i++) {
          if (mem[i] !== prev[i]) {
            nextDiffs[i] = {
              kind: mem[i] === 0 ? 'zeroed' : 'modified',
              expiresAt: now + DIFF_HOLD_MS,
            };
          } else if (nextDiffs[i] && nextDiffs[i]!.expiresAt <= now) {
            nextDiffs[i] = null;
          }
        }
        diffsRef.current = nextDiffs;
      }

      prevAddrRef.current = parsedAddr;
      prevSnapshotRef.current = mem;
      setBytes(mem);
      setDiffs(diffsRef.current);
    };

    sample();
    const timer = window.setInterval(sample, 250);
    return () => window.clearInterval(timer);
  }, [addrInput, readMemory, status, memoryRefreshNonce]);

  const parsedAddr = parseHex32(addrInput);

  const rows = [];
  if (bytes && parsedAddr !== null) {
    for (let row = 0; row < BYTES_TO_READ / BYTES_PER_ROW; row++) {
      const start = row * BYTES_PER_ROW;
      const rowAddr = (parsedAddr + start) >>> 0;
      const slice = bytes.subarray(start, start + BYTES_PER_ROW);
      rows.push({ rowAddr, start, slice });
    }
  }

  return (
    <div className="rounded-lg border border-zinc-800/90 bg-[#080b11] p-3">
      <div className="mb-2 flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-2">
          <Binary className="h-3.5 w-3.5 text-amber-400" />
          <span className="font-mono text-[11px] font-semibold tracking-wider text-zinc-200">
            HEX MEMORY DIFF (256 B)
          </span>
        </div>
        <div className="flex items-center gap-2 font-mono text-[9px]">
          <span className="text-emerald-400">■ MOD</span>
          <span className="text-amber-400">■ ZERO</span>
          <span className="text-rose-400">■ FAULT</span>
        </div>
      </div>

      {/* Base Address Controls */}
      <div className="mb-2 flex flex-wrap items-center gap-1.5">
        <input
          type="text"
          value={addrInput}
          onChange={(e) => {
            setUserPinned(true);
            setAddrInput(e.target.value);
          }}
          spellCheck={false}
          placeholder="0x00400000"
          className="w-28 rounded border border-zinc-800 bg-[#05070b] px-2 py-1 font-mono text-[11px] text-amber-200 focus:border-amber-500/60 focus:outline-none"
        />
        <button
          type="button"
          onClick={() => {
            setUserPinned(true);
            setAddrInput('0x00400000');
          }}
          className="rounded border border-zinc-800 bg-zinc-900 px-1.5 py-0.5 font-mono text-[10px] text-zinc-400 hover:border-zinc-700 hover:text-zinc-200"
        >
          Heap
        </button>
        <button
          type="button"
          onClick={() => {
            setUserPinned(true);
            setAddrInput('0x000B8000');
          }}
          className="rounded border border-zinc-800 bg-zinc-900 px-1.5 py-0.5 font-mono text-[10px] text-zinc-400 hover:border-zinc-700 hover:text-zinc-200"
        >
          VGA
        </button>
        <button
          type="button"
          onClick={() => {
            setUserPinned(true);
            setAddrInput('0x00100000');
          }}
          className="rounded border border-zinc-800 bg-zinc-900 px-1.5 py-0.5 font-mono text-[10px] text-zinc-400 hover:border-zinc-700 hover:text-zinc-200"
        >
          Kernel
        </button>
        {latestAllocAddr && (
          <button
            type="button"
            onClick={() => {
              setUserPinned(false);
              setAddrInput(latestAllocAddr);
            }}
            className="rounded border border-emerald-500/30 bg-emerald-500/10 px-1.5 py-0.5 font-mono text-[10px] text-emerald-300 hover:bg-emerald-500/20"
          >
            Alloc
          </button>
        )}
      </div>

      {/* Hex Grid */}
      {readError || !bytes ? (
        <div className="rounded border border-rose-500/40 bg-rose-950/30 p-3 font-mono text-[11px] text-rose-300">
          {status === 'loading' || status === 'idle'
            ? 'Waiting for v86 guest memory initialization...'
            : `Unmapped or out-of-bounds physical memory read at ${addrInput}.`}
        </div>
      ) : (
        <div className="overflow-x-auto rounded border border-zinc-800/80 bg-[#05070b] p-2 font-mono text-[10px] leading-4">
          {rows.map(({ rowAddr, start, slice }) => (
            <div key={rowAddr} className="flex items-center gap-2 whitespace-nowrap">
              <span className="w-[68px] shrink-0 text-zinc-500 tabular-nums">
                {rowAddr.toString(16).padStart(8, '0')}
              </span>
              <div className="flex gap-1">
                {Array.from(slice).map((b, idx) => {
                  const diff = diffs[start + idx];
                  const cellClass = diff
                    ? diff.kind === 'modified'
                      ? 'rounded bg-emerald-500/25 text-emerald-300 font-semibold'
                      : 'rounded bg-amber-500/25 text-amber-300 font-semibold'
                    : b === 0
                      ? 'text-zinc-600'
                      : 'text-zinc-300';

                  return (
                    <span
                      key={idx}
                      className={`inline-block w-[15px] text-center tabular-nums ${cellClass} ${
                        idx === 7 ? 'mr-1' : ''
                      }`}
                    >
                      {b.toString(16).padStart(2, '0')}
                    </span>
                  );
                })}
              </div>
              <span className="ml-1 border-l border-zinc-800 pl-2 text-zinc-400">
                {Array.from(slice)
                  .map((b) => (b >= 0x20 && b <= 0x7e ? String.fromCharCode(b) : '.'))
                  .join('')}
              </span>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}
