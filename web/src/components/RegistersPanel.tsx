import { AlertOctagon, Cpu, X } from 'lucide-react';
import { useXrayStore } from '../store/xrayStore';
import { RegisterMap } from '../types/telemetry';

const REGISTER_ORDER: (keyof RegisterMap)[] = [
  'eax',
  'ebx',
  'ecx',
  'edx',
  'esi',
  'edi',
  'ebp',
  'esp',
  'eip',
  'eflags',
  'cr0',
  'cr3',
];

export function RegistersPanel() {
  const registers = useXrayStore((s) => s.registers);
  const prevRegisters = useXrayStore((s) => s.prevRegisters);
  const latestException = useXrayStore((s) => s.latestException);
  const exceptionFlashId = useXrayStore((s) => s.exceptionFlashId);
  const clearFaultBanner = useXrayStore((s) => s.clearFaultBanner);

  const cr0Val = registers ? parseInt(registers.cr0, 16) : 0;
  const eflagsVal = registers ? parseInt(registers.eflags, 16) : 0;
  const pagingOn = (cr0Val & 0x80000000) !== 0;
  const irqOn = (eflagsVal & 0x200) !== 0;

  return (
    <div className="rounded-lg border border-zinc-800/90 bg-[#080b11] p-3">
      <div className="mb-2.5 flex items-center justify-between gap-2">
        <div className="flex items-center gap-2">
          <Cpu className="h-3.5 w-3.5 text-cyan-400" />
          <span className="font-mono text-[11px] font-semibold tracking-wider text-zinc-200">
            CPU REGISTERS (i686)
          </span>
        </div>
        <div className="flex items-center gap-1.5 font-mono text-[10px]">
          <span
            className={`rounded border px-1.5 py-0.5 ${
              pagingOn
                ? 'border-emerald-500/30 bg-emerald-500/10 text-emerald-300'
                : 'border-zinc-700 bg-zinc-900 text-zinc-500'
            }`}
          >
            PG={pagingOn ? '1' : '0'}
          </span>
          <span
            className={`rounded border px-1.5 py-0.5 ${
              irqOn
                ? 'border-cyan-500/30 bg-cyan-500/10 text-cyan-300'
                : 'border-zinc-700 bg-zinc-900 text-zinc-500'
            }`}
          >
            IF={irqOn ? '1' : '0'}
          </span>
        </div>
      </div>

      {/* Crimson Fault Banner on #DE / #PF / #GP */}
      {latestException && (
        <div
          key={exceptionFlashId}
          className="mb-2.5 rounded-md border border-rose-500/60 bg-rose-950/50 p-2.5 font-mono text-[11px] text-rose-100 shadow-[0_0_20px_rgba(244,63,94,0.2)]"
        >
          <div className="flex items-start justify-between gap-2">
            <div className="flex items-center gap-1.5 font-semibold text-rose-300">
              <AlertOctagon className="h-3.5 w-3.5 shrink-0 text-rose-400" />
              <span>
                FAULT vec={latestException.vector} ({latestException.name}) err=
                {latestException.err}
              </span>
            </div>
            <button
              type="button"
              onClick={clearFaultBanner}
              title="Dismiss fault banner"
              className="rounded p-0.5 text-rose-300/70 transition hover:bg-rose-900/60 hover:text-rose-100"
            >
              <X className="h-3 w-3" />
            </button>
          </div>
          <div className="mt-1 grid grid-cols-2 gap-x-3 gap-y-0.5 text-[10px] text-rose-200/90">
            <div>EIP: {latestException.eip}</div>
            <div>ESP: {latestException.esp}</div>
            <div>CR2: {latestException.cr2}</div>
            <div>CR3: {latestException.cr3}</div>
          </div>
        </div>
      )}

      {/* 12-Register Grid */}
      <div className="grid grid-cols-3 gap-1.5">
        {REGISTER_ORDER.map((reg) => {
          const val = registers ? registers[reg] : '0x--------';
          const prev = prevRegisters ? prevRegisters[reg] : undefined;
          const changed = Boolean(registers && prev && prev !== val);

          return (
            <div
              key={reg}
              className={`flex items-center justify-between rounded border px-2 py-1 font-mono text-[11px] transition-colors duration-300 ${
                changed
                  ? 'border-cyan-500/60 bg-cyan-500/15 text-cyan-200'
                  : 'border-zinc-800/80 bg-[#05070b] text-zinc-300'
              }`}
            >
              <span
                className={`text-[10px] uppercase ${
                  changed ? 'text-cyan-300 font-semibold' : 'text-zinc-500'
                }`}
              >
                {reg}
              </span>
              <span className="tabular-nums tracking-tight">{val}</span>
            </div>
          );
        })}
      </div>
    </div>
  );
}
