import { useRef } from 'react';
import { OsViewport } from './components/OsViewport';
import { TelemetryPane } from './components/TelemetryPane';
import { TimeTravelBar } from './components/TimeTravelBar';
import { TopBar } from './components/TopBar';
import { useAutoDemo } from './hooks/useAutoDemo';
import { useV86 } from './hooks/useV86';

export function App() {
  const screenContainerRef = useRef<HTMLDivElement | null>(null);
  const {
    status,
    togglePause,
    resetVm,
    sendSerial,
    readMemory,
    captureSnapshot,
    restoreSnapshot,
    stepBack,
  } = useV86(screenContainerRef);

  const {
    demoRunning,
    demoStepLabel,
    demoCompleteToast,
    dismissDemoToast,
    startDemo,
    stopDemo,
  } = useAutoDemo({
    status,
    sendSerial,
    stepBack,
    togglePause,
  });

  return (
    <div className="flex h-screen w-screen flex-col overflow-hidden bg-[#05070b] text-zinc-100">
      <TopBar
        onTogglePause={togglePause}
        onReset={resetVm}
        demoRunning={demoRunning}
        demoStepLabel={demoStepLabel}
        onStartDemo={startDemo}
        onStopDemo={stopDemo}
      />
      <main className="flex min-h-0 flex-1 flex-col lg:flex-row">
        <OsViewport
          screenContainerRef={screenContainerRef}
          onReset={resetVm}
          demoStepLabel={demoStepLabel}
          demoCompleteToast={demoCompleteToast}
          onDismissToast={dismissDemoToast}
        />
        <TelemetryPane onSendSerial={sendSerial} readMemory={readMemory} />
      </main>
      <TimeTravelBar
        onTogglePause={togglePause}
        onStepBack={stepBack}
        onRestoreSnapshot={restoreSnapshot}
        onCaptureNow={() => captureSnapshot('Manual')}
      />
    </div>
  );
}
