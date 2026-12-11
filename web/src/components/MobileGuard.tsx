import { useEffect, useState } from 'react';
import { ArrowRight, Monitor } from 'lucide-react';

const DESKTOP_MIN_WIDTH = 1024;

export function MobileGuard() {
  const [isSmallViewport, setIsSmallViewport] = useState<boolean>(() =>
    typeof window !== 'undefined' ? window.innerWidth < DESKTOP_MIN_WIDTH : false
  );
  const [dismissed, setDismissed] = useState(false);

  useEffect(() => {
    const onResize = () => {
      setIsSmallViewport(window.innerWidth < DESKTOP_MIN_WIDTH);
    };
    window.addEventListener('resize', onResize);
    return () => window.removeEventListener('resize', onResize);
  }, []);

  if (!isSmallViewport || dismissed) {
    return null;
  }

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-[#05070b]/95 p-5 backdrop-blur-md">
      <div className="w-full max-w-md rounded-xl border border-zinc-800 bg-[#090c13] p-6 font-mono shadow-[0_0_50px_rgba(0,0,0,0.9)] ring-1 ring-cyan-500/15">
        <div className="mb-4 flex items-center gap-3">
          <div className="flex h-10 w-10 items-center justify-center rounded-lg border border-cyan-500/30 bg-cyan-500/10 text-cyan-400">
            <Monitor className="h-5 w-5" />
          </div>
          <div>
            <div className="text-xs font-semibold uppercase tracking-wider text-cyan-300">
              Desktop Recommended
            </div>
            <div className="text-[11px] text-zinc-500">
              Viewport &lt; 1024px detected
            </div>
          </div>
        </div>

        <p className="mb-4 text-xs leading-relaxed text-zinc-300">
          X-Ray OS boots a real <span className="text-cyan-200">1024×768</span>{' '}
          bare-metal x86 operating system alongside a multi-panel{' '}
          <span className="text-cyan-200">Silicon &amp; Kernel Debugger</span>{' '}
          built for desktop viewports (<span className="text-zinc-100">&gt;= 1024px</span>).
        </p>

        <div className="mb-5 rounded-md border border-zinc-800/90 bg-[#05070b] p-3 text-[11px] text-zinc-400">
          You can still continue below—panels will stack vertically for scrolling.
        </div>

        <button
          type="button"
          onClick={() => setDismissed(true)}
          className="inline-flex w-full items-center justify-center gap-2 rounded-md border border-cyan-400/60 bg-cyan-500/20 px-4 py-2.5 text-xs font-semibold text-cyan-100 transition hover:bg-cyan-500/30"
        >
          Continue Anyway
          <ArrowRight className="h-3.5 w-3.5" />
        </button>
      </div>
    </div>
  );
}
