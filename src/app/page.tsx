"use client";

import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";

interface StatusResponse {
  tracking: boolean;
  time_tracked_sec: number;
  blocked: boolean;
  block_remaining_sec: number;
}

export default function Home() {
  const [status, setStatus] = useState<StatusResponse | null>(null);
  const [error, setError] = useState<string>("");

  useEffect(() => {
    const interval = setInterval(async () => {
      try {
        const res = await invoke<StatusResponse>("get_status");
        setStatus(res);
        
        const appWindow = getCurrentWindow();
        if (res.blocked) {
          await appWindow.setFullscreen(true);
          await appWindow.setAlwaysOnTop(true);
          await appWindow.setFocus();
        } else {
          // Optional: Restore window state if needed, but usually we just let user manage it unless we want to hide it.
          // For now, we only enforce fullscreen/top when blocked.
          // We might want to unset it if we transition from blocked -> unblocked.
          // But since we don't track previous state easily here without ref, we can just check if we were blocked.
          // For simplicity, we can aggressively unset if not blocked, but that might annoy user if they want it on top.
          // Let's leave it unless we detect transition.
          // Actually, better to ensure it's NOT fullscreen/top if not blocked, to avoid getting stuck.
          // But only if we are the ones who set it.
          // Let's just set it to false if not blocked, assuming user doesn't want this app fullscreen normally.
          await appWindow.setFullscreen(false);
          await appWindow.setAlwaysOnTop(false);
        }
      } catch (e: any) {
        console.error(e);
        setError(typeof e === 'string' ? e : JSON.stringify(e) || "Failed to connect to backend");
      }
    }, 1000);

    return () => clearInterval(interval);
  }, []);

  const formatTime = (sec: number) => {
    const m = Math.floor(sec / 60);
    const s = sec % 60;
    return `${m.toString().padStart(2, "0")}:${s.toString().padStart(2, "0")}`;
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

  return (
    <div className="flex min-h-screen flex-col items-center justify-center bg-zinc-900 text-white p-8">
      <h1 className="text-4xl font-bold mb-8">FocusGuard</h1>
      
      <div className="bg-zinc-800 p-8 rounded-2xl shadow-xl w-full max-w-md text-center border border-zinc-700">
        <div className="mb-6">
          <p className="text-zinc-400 uppercase tracking-wider text-sm font-semibold mb-2">Status</p>
          <div className={`text-2xl font-bold ${status.tracking ? "text-green-400" : "text-zinc-500"}`}>
            {status.tracking ? "TRACKING VS CODE" : "IDLE"}
          </div>
        </div>

        <div>
          <p className="text-zinc-400 uppercase tracking-wider text-sm font-semibold mb-2">Session Time</p>
          <div className="text-6xl font-mono font-bold text-white">
            {formatTime(status.time_tracked_sec)}
          </div>
        </div>
      </div>

      <p className="mt-8 text-zinc-500 text-sm max-w-xs text-center">
        Keep VS Code open to track time. After 1 hour, you will be forced to take a 30 minute break.
      </p>
      
      {error && <p className="text-red-500 mt-4">{error}</p>}
    </div>
  );
}

