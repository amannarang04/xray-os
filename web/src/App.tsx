import { useCallback, useRef } from 'react';
import { MobileGuard } from './components/MobileGuard';
import { OsViewport } from './components/OsViewport';
import { TelemetryPane } from './components/TelemetryPane';
import { TimeTravelBar } from './components/TimeTravelBar';
import { TopBar } from './components/TopBar';
import { useAutoDemo } from './hooks/useAutoDemo';
import { useV86 } from './hooks/useV86';
import { useXrayStore } from './store/xrayStore';

export function App() {
  const screenContainerRef = useRef<HTMLDivElement | null>(null);
  const wasRunningBeforeReplayRef = useRef<boolean>(false);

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

  const handlePauseForReplay = useCallback(() => {
    stopDemo();
    const curr = useXrayStore.getState().status;
    if (curr === 'running' || curr === 'booting') {
      wasRunningBeforeReplayRef.current = true;
      togglePause();
    } else {
      wasRunningBeforeReplayRef.current = false;
    }
  }, [stopDemo, togglePause]);

  const handleExitReplay = useCallback(() => {
    useXrayStore.getState().exitReplayMode();
    if (
      wasRunningBeforeReplayRef.current &&
      useXrayStore.getState().status === 'paused' &&
      !useXrayStore.getState().panicked
    ) {
      togglePause();
    }
    wasRunningBeforeReplayRef.current = false;
  }, [togglePause]);

  return (
    <div className="flex min-h-screen w-full flex-col bg-[#05070b] text-zinc-100 lg:h-screen lg:w-screen lg:overflow-hidden">
      <MobileGuard />
      <TopBar
        onTogglePause={togglePause}
        onReset={resetVm}
        onPauseForReplay={handlePauseForReplay}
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
        <TelemetryPane
          onSendSerial={sendSerial}
          onExitReplay={handleExitReplay}
          readMemory={readMemory}
        />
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
