import { useCallback, useEffect, useRef, useState } from 'react';
import { useXrayStore } from '../store/xrayStore';
import { EmulatorStatus } from '../types/telemetry';

interface UseAutoDemoOptions {
  status: EmulatorStatus;
  sendSerial: (cmd: string) => void;
  stepBack: () => Promise<void>;
  togglePause: () => void;
}

export function useAutoDemo({
  status,
  sendSerial,
  stepBack,
  togglePause,
}: UseAutoDemoOptions) {
  const [demoRunning, setDemoRunning] = useState(false);
  const [demoStepLabel, setDemoStepLabel] = useState<string | null>(null);
  const [demoCompleteToast, setDemoCompleteToast] = useState(false);

  const timersRef = useRef<number[]>([]);
  const toastTimerRef = useRef<number | null>(null);

  const clearScheduled = useCallback(() => {
    for (const id of timersRef.current) {
      window.clearTimeout(id);
    }
    timersRef.current = [];
  }, []);

  const stopDemo = useCallback(() => {
    clearScheduled();
    setDemoRunning(false);
    setDemoStepLabel(null);
  }, [clearScheduled]);

  const dismissDemoToast = useCallback(() => {
    if (toastTimerRef.current !== null) {
      window.clearTimeout(toastTimerRef.current);
      toastTimerRef.current = null;
    }
    setDemoCompleteToast(false);
  }, []);

  const startDemo = useCallback(() => {
    const currStatus = useXrayStore.getState().status;
    if (currStatus !== 'running' && currStatus !== 'paused' && currStatus !== 'booting') {
      return;
    }
    if (currStatus === 'paused') {
      togglePause();
    }

    clearScheduled();
    dismissDemoToast();
    setDemoRunning(true);

    const schedule = (delayMs: number, fn: () => void) => {
      const id = window.setTimeout(fn, delayMs);
      timersRef.current.push(id);
    };

    // Step 1 (0.0s): sysinfo
    setDemoStepLabel('STEP 1/6: SYSTEM INTRO...');
    sendSerial('sysinfo');

    // Step 2 (2.0s): alloc 16
    schedule(2000, () => {
      setDemoStepLabel('STEP 2/6: ALLOCATING 16 KB HEAP...');
      sendSerial('alloc 16');
    });

    // Step 3 (4.5s): spawn hog twice
    schedule(4500, () => {
      setDemoStepLabel('STEP 3/6: STRESSING SCHEDULER...');
      sendSerial('spawn hog');
      schedule(150, () => sendSerial('spawn hog'));
    });

    // Step 4 (7.5s): fault pf
    schedule(7500, () => {
      setDemoStepLabel('STEP 4/6: TRIGGERING #PF FAULT...');
      sendSerial('fault pf');
    });

    // Step 5 (10.5s): rewind 1 snapshot via Time-Travel Scrubber
    schedule(10500, () => {
      setDemoStepLabel('STEP 5/6: REWINDING TIME-TRAVEL...');
      void stepBack();
    });

    // Step 6 (13.5s): resume VM, kill hog, show completion toast at 15.0s
    schedule(13500, () => {
      setDemoStepLabel('STEP 6/6: RECOVERING & CLEANUP...');
      if (useXrayStore.getState().status === 'paused') {
        togglePause();
      }
      schedule(250, () => sendSerial('kill hog'));
    });

    schedule(15000, () => {
      clearScheduled();
      setDemoRunning(false);
      setDemoStepLabel(null);
      setDemoCompleteToast(true);
      toastTimerRef.current = window.setTimeout(() => {
        setDemoCompleteToast(false);
      }, 6500);
    });
  }, [clearScheduled, dismissDemoToast, sendSerial, stepBack, togglePause]);

  // Stop demo cleanly if VM hits error/reset
  useEffect(() => {
    if (status === 'error' || status === 'idle' || status === 'loading') {
      stopDemo();
    }
  }, [status, stopDemo]);

  useEffect(() => {
    return () => {
      clearScheduled();
      if (toastTimerRef.current !== null) {
        window.clearTimeout(toastTimerRef.current);
      }
    };
  }, [clearScheduled]);

  return {
    demoRunning,
    demoStepLabel,
    demoCompleteToast,
    dismissDemoToast,
    startDemo,
    stopDemo,
  };
}
