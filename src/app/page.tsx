"use client";

import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";

interface StatusResponse {
  tracking: boolean;
  time_tracked_sec: number;
  blocked: boolean;
  block_remaining_sec: number;
  tracking_duration_limit: number;
  block_duration_limit: number;
  is_active: boolean;
  monitored_processes: string[];
}

export default function Home() {
  const [status, setStatus] = useState<StatusResponse | null>(null);
  const [error, setError] = useState<string>("");

  // Settings state
  const [trackingDurationInput, setTrackingDurationInput] = useState<string>("");
  const [blockDurationInput, setBlockDurationInput] = useState<string>("");
  const [isEditing, setIsEditing] = useState(false);

  // Process Selection state
  const [systemProcesses, setSystemProcesses] = useState<string[]>([]);
  const [selectedProcesses, setSelectedProcesses] = useState<Set<string>>(new Set());
  const [view, setView] = useState<"loading" | "selection" | "status">("loading");
  const [searchTerm, setSearchTerm] = useState("");

  useEffect(() => {
    const interval = setInterval(async () => {
      try {
        const res = await invoke<StatusResponse>("get_status");
        setStatus(res);

        // Determine view based on status
        if (view === "loading") {
          if (res.is_active) {
            setView("status");
          } else {
            setView("selection");
            fetchProcesses();
          }
        }

        const appWindow = getCurrentWindow();
        if (res.blocked) {
          await appWindow.setFullscreen(true);
          await appWindow.setAlwaysOnTop(true);
          await appWindow.setFocus();
        } else {
          await appWindow.setFullscreen(false);
          await appWindow.setAlwaysOnTop(false);
        }
      } catch (e: any) {
        console.error(e);
        setError(typeof e === 'string' ? e : JSON.stringify(e) || "Failed to connect to backend");
      }
    }, 1000);

    return () => clearInterval(interval);
  }, [view]);

  // Initialize inputs when status first loads
  useEffect(() => {
    if (status && !trackingDurationInput && !blockDurationInput && !isEditing) {
      setTrackingDurationInput((status.tracking_duration_limit / 60).toString());
      setBlockDurationInput((status.block_duration_limit / 60).toString());

      // Pre-select monitored processes if any
      if (status.monitored_processes.length > 0) {
        setSelectedProcesses(new Set(status.monitored_processes));
      }
    }
  }, [status, isEditing, trackingDurationInput, blockDurationInput]);

  const fetchProcesses = async () => {
    try {
      const processes = await invoke<string[]>("get_system_processes");
      setSystemProcesses(processes);
    } catch (e) {
      console.error("Failed to fetch processes", e);
    }
  };

  const formatTime = (sec: number) => {
    const m = Math.floor(sec / 60);
    const s = sec % 60;
    return `${m.toString().padStart(2, "0")}:${s.toString().padStart(2, "0")}`;
  };

  const handleSaveSettings = async () => {
    try {
      const trackingMin = parseFloat(trackingDurationInput);
      const blockMin = parseFloat(blockDurationInput);

      if (isNaN(trackingMin) || isNaN(blockMin)) {
        alert("Please enter valid numbers");
        return;
      }

      const trackingSec = Math.floor(trackingMin * 60);
      const blockSec = Math.floor(blockMin * 60);

      await invoke("update_settings", {
        trackingDurationSec: trackingSec,
        blockDurationSec: blockSec
      });

      setIsEditing(false);
      // Force refresh status immediately
      const res = await invoke<StatusResponse>("get_status");
      setStatus(res);
    } catch (e) {
      console.error(e);
      alert("Failed to save settings");
    }
  };

  const adjustValue = (setter: (val: string) => void, current: string, delta: number) => {
    const val = parseFloat(current) || 0;
    const newVal = Math.max(0.1, val + delta); // Minimum 0.1 min
    // Round to 1 decimal to avoid float errors
    const rounded = Math.round(newVal * 10) / 10;
    setter(rounded.toString());
    setIsEditing(true);
  };

  const toggleProcess = (proc: string) => {
    const newSet = new Set(selectedProcesses);
    if (newSet.has(proc)) {
      newSet.delete(proc);
    } else {
      newSet.add(proc);
    }
    setSelectedProcesses(newSet);
  };

  const handleStartTracking = async () => {
    if (selectedProcesses.size === 0) {
      alert("Please select at least one process to monitor.");
      return;
    }
    try {
      await invoke("start_tracking", { processes: Array.from(selectedProcesses) });
      setView("status");
    } catch (e) {
      console.error(e);
      alert("Failed to start tracking");
    }
  };

  const handleStopTracking = async () => {
    try {
      await invoke("stop_tracking");
      setView("selection");
      fetchProcesses();
    } catch (e) {
      console.error(e);
      alert("Failed to stop tracking");
    }
  };

  if (!status) return <div className="flex min-h-screen items-center justify-center bg-black text-white">Loading...</div>;

  if (status.blocked) {
    return (
      <div className="flex min-h-screen flex-col items-center justify-center bg-red-900 text-white p-8 text-center z-50 fixed inset-0">
        <h1 className="text-6xl font-bold mb-8">TIME TO REST</h1>
        <p className="text-2xl mb-8">You have been coding for too long.</p>
        <div className="text-9xl font-mono font-bold">
          {formatTime(status.block_remaining_sec)}
        </div>
        <p className="mt-8 text-xl opacity-75">Take a break. Walk around. Drink water.</p>
      </div>
    );
  }

  if (view === "selection") {
    const filteredProcesses = systemProcesses.filter(p => p.toLowerCase().includes(searchTerm.toLowerCase()));

    return (
      <div className="flex min-h-screen flex-col items-center bg-zinc-900 text-white p-8">
        <h1 className="text-3xl font-bold mb-6">Select Processes</h1>

        <div className="w-full max-w-md mb-4">
          <input
            type="text"
            placeholder="Search processes..."
            value={searchTerm}
            onChange={(e) => setSearchTerm(e.target.value)}
            className="w-full bg-zinc-800 border border-zinc-700 rounded px-4 py-2 text-white focus:outline-none focus:border-green-500"
          />
        </div>

        <div className="bg-zinc-800 rounded-xl border border-zinc-700 w-full max-w-md h-96 overflow-y-auto mb-6 p-2">
          {filteredProcesses.map(proc => (
            <div
              key={proc}
              onClick={() => toggleProcess(proc)}
              className={`flex items-center p-2 rounded cursor-pointer hover:bg-zinc-700 ${selectedProcesses.has(proc) ? "bg-zinc-700" : ""}`}
            >
              <div className={`w-5 h-5 rounded border mr-3 flex items-center justify-center ${selectedProcesses.has(proc) ? "bg-green-500 border-green-500" : "border-zinc-500"}`}>
                {selectedProcesses.has(proc) && <span className="text-black text-xs font-bold">✓</span>}
              </div>
              <span className="text-sm truncate">{proc}</span>
            </div>
          ))}
        </div>

        <button
          onClick={handleStartTracking}
          className="bg-green-600 hover:bg-green-700 text-white font-bold py-3 px-8 rounded-full transition-colors shadow-lg"
        >
          Start Tracking ({selectedProcesses.size})
        </button>
      </div>
    );
  }

  return (
    <div className="flex min-h-screen flex-col items-center justify-center bg-zinc-900 text-white p-8">
      <h1 className="text-4xl font-bold mb-8">FocusGuard</h1>

      <div className="bg-zinc-800 p-8 rounded-2xl shadow-xl w-full max-w-md text-center border border-zinc-700">
        <div className="mb-6">
          <p className="text-zinc-400 uppercase tracking-wider text-sm font-semibold mb-2">Status</p>
          <div className={`text-2xl font-bold ${status.tracking ? "text-green-400" : "text-zinc-500"}`}>
            {status.tracking ? "TRACKING" : "IDLE"}
          </div>
          <p className="text-xs text-zinc-500 mt-1 truncate">
            Monitoring: {status.monitored_processes.join(", ")}
          </p>
        </div>

        <div className="mb-8">
          <p className="text-zinc-400 uppercase tracking-wider text-sm font-semibold mb-2">Session Time</p>
          <div className="text-6xl font-mono font-bold text-white">
            {formatTime(status.time_tracked_sec)}
          </div>
          <p className="text-zinc-500 text-sm mt-2">
            Limit: {formatTime(status.tracking_duration_limit)}
          </p>
        </div>

        <div className="border-t border-zinc-700 pt-6">
          <h2 className="text-xl font-semibold mb-4">Settings</h2>
          <div className="flex flex-col gap-4">
            {/* Tracking Duration Control */}
            <div className="flex items-center justify-between">
              <label className="text-sm text-zinc-400">Tracking (min)</label>
              <div className="flex items-center bg-zinc-900 rounded border border-zinc-700 p-1">
                <button
                  onClick={() => adjustValue(setTrackingDurationInput, trackingDurationInput, -1)}
                  className="w-8 h-8 flex items-center justify-center bg-zinc-800 hover:bg-zinc-700 text-zinc-300 rounded transition-colors"
                >
                  -
                </button>
                <input
                  type="number"
                  value={trackingDurationInput}
                  onChange={(e) => {
                    setTrackingDurationInput(e.target.value);
                    setIsEditing(true);
                  }}
                  className="bg-transparent w-16 text-center text-white focus:outline-none mx-2 font-mono"
                />
                <button
                  onClick={() => adjustValue(setTrackingDurationInput, trackingDurationInput, 1)}
                  className="w-8 h-8 flex items-center justify-center bg-zinc-800 hover:bg-zinc-700 text-zinc-300 rounded transition-colors"
                >
                  +
                </button>
              </div>
            </div>

            {/* Block Duration Control */}
            <div className="flex items-center justify-between">
              <label className="text-sm text-zinc-400">Rest (min)</label>
              <div className="flex items-center bg-zinc-900 rounded border border-zinc-700 p-1">
                <button
                  onClick={() => adjustValue(setBlockDurationInput, blockDurationInput, -1)}
                  className="w-8 h-8 flex items-center justify-center bg-zinc-800 hover:bg-zinc-700 text-zinc-300 rounded transition-colors"
                >
                  -
                </button>
                <input
                  type="number"
                  value={blockDurationInput}
                  onChange={(e) => {
                    setBlockDurationInput(e.target.value);
                    setIsEditing(true);
                  }}
                  className="bg-transparent w-16 text-center text-white focus:outline-none mx-2 font-mono"
                />
                <button
                  onClick={() => adjustValue(setBlockDurationInput, blockDurationInput, 1)}
                  className="w-8 h-8 flex items-center justify-center bg-zinc-800 hover:bg-zinc-700 text-zinc-300 rounded transition-colors"
                >
                  +
                </button>
              </div>
            </div>

            {isEditing && (
              <button
                onClick={handleSaveSettings}
                className="w-full bg-zinc-700 hover:bg-zinc-600 text-green-400 font-bold py-3 px-4 rounded transition-colors mt-4 border border-zinc-600"
              >
                Save Settings
              </button>
            )}
          </div>
        </div>

        <button
          onClick={handleStopTracking}
          className="mt-8 text-zinc-500 hover:text-white text-sm underline"
        >
          Stop Tracking / Change Processes
        </button>
      </div>

      {error && <p className="text-red-500 mt-4">{error}</p>}
    </div>
  );
}
