import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

const lockBtn = document.querySelector<HTMLButtonElement>("#lock-btn");
const statusDot = document.querySelector<HTMLElement>("#status-dot");
const statusText = document.querySelector<HTMLElement>("#status-text");
const progressBar = document.querySelector<HTMLElement>("#progress-bar");

let isLocked = false;

const setLocked = (locked: boolean) => {
  isLocked = locked;
  if (statusText) {
    statusText.textContent = locked ? "已锁定" : "未锁定";
  }
  if (statusDot) {
    statusDot.dataset.state = locked ? "locked" : "idle";
  }
  if (lockBtn) {
    lockBtn.disabled = locked;
    lockBtn.textContent = locked ? "清洁中…" : "进入锁定";
  }
  if (!locked && progressBar) {
    progressBar.style.width = "0%";
  }
};

const setProgress = (value: number) => {
  if (!progressBar) return;
  const clamped = Math.max(0, Math.min(1, value));
  progressBar.style.width = `${Math.round(clamped * 100)}%`;
};

lockBtn?.addEventListener("click", async () => {
  if (isLocked) return;
  lockBtn.disabled = true;
  try {
    await invoke("start_lock");
  } catch (error) {
    setLocked(false);
    const message =
      typeof error === "string" ? error : "无法启动锁定，请检查权限。";
    alert(message);
  }
});

window.addEventListener("DOMContentLoaded", () => {
  setLocked(false);
});

listen<boolean>("lock-state", (event) => {
  setLocked(Boolean(event.payload));
});

listen<number>("lock-progress", (event) => {
  setProgress(Number(event.payload ?? 0));
});
