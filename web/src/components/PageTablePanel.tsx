import { useEffect, useMemo, useState } from 'react';
import { ArrowRight, Layers } from 'lucide-react';
import { useXrayStore } from '../store/xrayStore';

interface PageTablePanelProps {
  readMemory: (physAddr: number, length: number) => Uint8Array | null;
}

interface WalkResult {
  validHex: boolean;
  vaddr: number;
  dirIdx: number;
  tblIdx: number;
  offset: number;
  cr3: number | null;
  pde: number | null;
  pdePresent: boolean;
  pdeRw: boolean;
  ptPhys: number | null;
  pte: number | null;
  ptePresent: boolean;
  pteRw: boolean;
  framePhys: number | null;
  physAddr: number | null;
}

function parseHex32(input: string): number | null {
  const cleaned = input.trim().replace(/^0x/i, '');
  if (!/^[0-9a-fA-F]{1,8}$/.test(cleaned)) return null;
  return parseInt(cleaned, 16) >>> 0;
}

function hex32(val: number): string {
  return `0x${(val >>> 0).toString(16).padStart(8, '0')}`;
}

export function PageTablePanel({ readMemory }: PageTablePanelProps) {
  const pagingReady = useXrayStore((s) => s.pagingReady);
  const registers = useXrayStore((s) => s.registers);
  const activeAllocs = useXrayStore((s) => s.activeAllocs);
  const status = useXrayStore((s) => s.status);
  const memoryRefreshNonce = useXrayStore((s) => s.memoryRefreshNonce);

  const [vaddrInput, setVaddrInput] = useState('0x00100000');
  const [userEdited, setUserEdited] = useState(false);
  const [tick, setTick] = useState(0);

  // Default to latest heap_alloc address unless user manually edited the address
  const latestAllocAddr =
    activeAllocs.length > 0 ? activeAllocs[activeAllocs.length - 1].addr : null;

  useEffect(() => {
    if (!userEdited && latestAllocAddr) {
      setVaddrInput(latestAllocAddr);
    }
  }, [latestAllocAddr, userEdited]);

  // Periodically refresh live page table entries while running
  useEffect(() => {
    const id = window.setInterval(() => {
      setTick((t) => (t + 1) & 0xffff);
    }, 500);
    return () => window.clearInterval(id);
  }, []);

  const cr3Hex = pagingReady?.cr3 ?? registers?.cr3 ?? null;

  const walk: WalkResult = useMemo(() => {
    void tick;
    void memoryRefreshNonce;
    const vaddr = parseHex32(vaddrInput);
    const cr3 = cr3Hex ? parseHex32(cr3Hex) : null;

    if (vaddr === null) {
      return {
        validHex: false,
        vaddr: 0,
        dirIdx: 0,
        tblIdx: 0,
        offset: 0,
        cr3,
        pde: null,
        pdePresent: false,
        pdeRw: false,
        ptPhys: null,
        pte: null,
        ptePresent: false,
        pteRw: false,
        framePhys: null,
        physAddr: null,
      };
    }

    const dirIdx = (vaddr >>> 22) & 0x3ff;
    const tblIdx = (vaddr >>> 12) & 0x3ff;
    const offset = vaddr & 0xfff;

    if (cr3 === null || cr3 === 0) {
      return {
        validHex: true,
        vaddr,
        dirIdx,
        tblIdx,
        offset,
        cr3: null,
        pde: null,
        pdePresent: false,
        pdeRw: false,
        ptPhys: null,
        pte: null,
        ptePresent: false,
        pteRw: false,
        framePhys: null,
        physAddr: null,
      };
    }

    const pdBytes = readMemory(cr3, 4096);
    if (!pdBytes) {
      return {
        validHex: true,
        vaddr,
        dirIdx,
        tblIdx,
        offset,
        cr3,
        pde: null,
        pdePresent: false,
        pdeRw: false,
        ptPhys: null,
        pte: null,
        ptePresent: false,
        pteRw: false,
        framePhys: null,
        physAddr: null,
      };
    }

    const pdView = new DataView(
      pdBytes.buffer,
      pdBytes.byteOffset,
      pdBytes.byteLength
    );
    const pde = pdView.getUint32(dirIdx * 4, true) >>> 0;
    const pdePresent = (pde & 0x1) !== 0;
    const pdeRw = (pde & 0x2) !== 0;
    const ptPhys = pdePresent ? (pde & 0xfffff000) >>> 0 : null;

    let pte: number | null = null;
    let ptePresent = false;
    let pteRw = false;
    let framePhys: number | null = null;
    let physAddr: number | null = null;

    if (ptPhys !== null) {
      const ptBytes = readMemory(ptPhys, 4096);
      if (ptBytes) {
        const ptView = new DataView(
          ptBytes.buffer,
          ptBytes.byteOffset,
          ptBytes.byteLength
        );
        pte = ptView.getUint32(tblIdx * 4, true) >>> 0;
        ptePresent = (pte & 0x1) !== 0;
        pteRw = (pte & 0x2) !== 0;
        if (ptePresent) {
          framePhys = (pte & 0xfffff000) >>> 0;
          physAddr = (framePhys + offset) >>> 0;
        }
      }
    }

    return {
      validHex: true,
      vaddr,
      dirIdx,
      tblIdx,
      offset,
      cr3,
      pde,
      pdePresent,
      pdeRw,
      ptPhys,
      pte,
      ptePresent,
      pteRw,
      framePhys,
      physAddr,
    };
  }, [vaddrInput, cr3Hex, readMemory, tick, status, memoryRefreshNonce]);

  const selectPreset = (addr: string) => {
    setUserEdited(true);
    setVaddrInput(addr);
  };

  return (
    <div className="rounded-lg border border-zinc-800/90 bg-[#080b11] p-3">
      <div className="mb-2 flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-2">
          <Layers className="h-3.5 w-3.5 text-emerald-400" />
          <span className="font-mono text-[11px] font-semibold tracking-wider text-zinc-200">
            PAGE-TABLE WALKER
          </span>
        </div>
        <span className="font-mono text-[10px] text-zinc-400">
          CR3: <span className="text-emerald-300">{cr3Hex ?? 'unmapped'}</span>
        </span>
      </div>

      {/* Virtual Address Input + Presets */}
      <div className="mb-2.5 flex flex-wrap items-center gap-1.5">
        <input
          type="text"
          value={vaddrInput}
          onChange={(e) => {
            setUserEdited(true);
            setVaddrInput(e.target.value);
          }}
          spellCheck={false}
          placeholder="0x00100000"
          className="w-28 rounded border border-zinc-800 bg-[#05070b] px-2 py-1 font-mono text-[11px] text-cyan-200 focus:border-cyan-500/60 focus:outline-none"
        />
        <button
          type="button"
          onClick={() => selectPreset('0x00100000')}
          className="rounded border border-zinc-800 bg-zinc-900 px-1.5 py-0.5 font-mono text-[10px] text-zinc-400 hover:border-zinc-700 hover:text-zinc-200"
        >
          Kernel
        </button>
        <button
          type="button"
          onClick={() => selectPreset('0x00400000')}
          className="rounded border border-zinc-800 bg-zinc-900 px-1.5 py-0.5 font-mono text-[10px] text-zinc-400 hover:border-zinc-700 hover:text-zinc-200"
        >
          Heap
        </button>
        <button
          type="button"
          onClick={() => selectPreset('0xC0DE0000')}
          className="rounded border border-rose-500/30 bg-rose-500/10 px-1.5 py-0.5 font-mono text-[10px] text-rose-300 hover:bg-rose-500/20"
        >
          0xC0DE0000
        </button>
        {latestAllocAddr && (
          <button
            type="button"
            onClick={() => {
              setUserEdited(false);
              setVaddrInput(latestAllocAddr);
            }}
            className="rounded border border-emerald-500/30 bg-emerald-500/10 px-1.5 py-0.5 font-mono text-[10px] text-emerald-300 hover:bg-emerald-500/20"
          >
            Alloc
          </button>
        )}
      </div>

      {/* 4-Stage Page Translation Diagram */}
      {!walk.validHex ? (
        <div className="rounded border border-rose-500/40 bg-rose-950/20 px-2.5 py-2 font-mono text-[11px] text-rose-300">
          Enter a valid 32-bit hex virtual address (e.g. 0x00400000).
        </div>
      ) : (
        <div className="flex flex-wrap items-stretch gap-1.5 font-mono text-[10px]">
          {/* Stage 1: Linear Address */}
          <div className="flex min-w-[92px] flex-1 flex-col justify-between rounded border border-zinc-800 bg-[#05070b] p-2">
            <div className="text-[9px] uppercase text-zinc-500">Linear Addr</div>
            <div className="mt-1 font-semibold text-cyan-300">
              {hex32(walk.vaddr)}
            </div>
            <div className="mt-1 text-[9px] text-zinc-500">
              off: 0x{walk.offset.toString(16).padStart(3, '0')}
            </div>
          </div>

          <div className="flex items-center text-zinc-600">
            <ArrowRight className="h-3 w-3" />
          </div>

          {/* Stage 2: Page Directory Entry */}
          <div
            className={`flex min-w-[98px] flex-1 flex-col justify-between rounded border p-2 ${
              walk.pde === null
                ? 'border-zinc-800 bg-[#05070b]'
                : walk.pdePresent
                  ? 'border-emerald-500/30 bg-emerald-500/5'
                  : 'border-rose-500/40 bg-rose-950/25'
            }`}
          >
            <div className="flex items-center justify-between">
              <span className="text-[9px] uppercase text-zinc-500">
                Dir [{walk.dirIdx}]
              </span>
              {walk.pde !== null && (
                <span
                  className={`rounded px-1 text-[9px] font-semibold ${
                    walk.pdePresent
                      ? 'bg-emerald-500/20 text-emerald-300'
                      : 'bg-rose-500/20 text-rose-300'
                  }`}
                >
                  P={walk.pdePresent ? '1' : '0'} {walk.pdeRw ? 'RW' : 'RO'}
                </span>
              )}
            </div>
            <div className="mt-1 font-semibold text-zinc-200">
              {walk.pde !== null ? hex32(walk.pde) : '--'}
            </div>
            <div className="mt-1 truncate text-[9px] text-zinc-500">
              {walk.ptPhys !== null ? `PT ${hex32(walk.ptPhys)}` : 'Not Mapped'}
            </div>
          </div>

          <div className="flex items-center text-zinc-600">
            <ArrowRight className="h-3 w-3" />
          </div>

          {/* Stage 3: Page Table Entry */}
          <div
            className={`flex min-w-[98px] flex-1 flex-col justify-between rounded border p-2 ${
              walk.pte === null
                ? 'border-zinc-800 bg-[#05070b]'
                : walk.ptePresent
                  ? 'border-emerald-500/30 bg-emerald-500/5'
                  : 'border-rose-500/40 bg-rose-950/25'
            }`}
          >
            <div className="flex items-center justify-between">
              <span className="text-[9px] uppercase text-zinc-500">
                Table [{walk.tblIdx}]
              </span>
              {walk.pte !== null && (
                <span
                  className={`rounded px-1 text-[9px] font-semibold ${
                    walk.ptePresent
                      ? 'bg-emerald-500/20 text-emerald-300'
                      : 'bg-rose-500/20 text-rose-300'
                  }`}
                >
                  P={walk.ptePresent ? '1' : '0'} {walk.pteRw ? 'RW' : 'RO'}
                </span>
              )}
            </div>
            <div className="mt-1 font-semibold text-zinc-200">
              {walk.pte !== null ? hex32(walk.pte) : '--'}
            </div>
            <div className="mt-1 truncate text-[9px] text-zinc-500">
              {walk.framePhys !== null
                ? `Frame ${hex32(walk.framePhys)}`
                : walk.pdePresent
                  ? 'PTE Absent'
                  : 'Skipped'}
            </div>
          </div>

          <div className="flex items-center text-zinc-600">
            <ArrowRight className="h-3 w-3" />
          </div>

          {/* Stage 4: Physical Address */}
          <div
            className={`flex min-w-[98px] flex-1 flex-col justify-between rounded border p-2 ${
              walk.physAddr !== null
                ? 'border-emerald-500/40 bg-emerald-500/10'
                : 'border-rose-500/40 bg-rose-950/25'
            }`}
          >
            <div className="text-[9px] uppercase text-zinc-500">Physical Addr</div>
            <div
              className={`mt-1 font-semibold ${
                walk.physAddr !== null ? 'text-emerald-300' : 'text-rose-300'
              }`}
            >
              {walk.physAddr !== null ? hex32(walk.physAddr) : '#PF UNMAPPED'}
            </div>
            <div className="mt-1 text-[9px] text-zinc-500">
              {walk.physAddr !== null ? '4 KiB Page' : 'CR2 Fault Target'}
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
