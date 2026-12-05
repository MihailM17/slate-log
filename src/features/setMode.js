// Slate Log — set mode: phones on the set WiFi push stills + quick takes
// straight into the live database. Runs in the background when the QR dialog
// is hidden, persists the pairing token so crew scan once per shoot, and
// refreshes the desktop live on incoming Tauri events.

import { S, state, updateSettings } from "../store.js";
import * as api from "../api.js";
import { $, toast, sndClick } from "../ui.js";
import { loadTakes, loadAllTakes } from "./takes.js";
import { renderScenes, renderHead } from "./scenes.js";

let setPollH = null;
let setRunning = false;
let lastRev = 0;
let eventWired = false;
let deps = {
  refreshStats() {},
};

function updateLivePill(running) {
  setRunning = !!running;
  const pill = $("set-live-pill");
  if (pill) pill.classList.toggle("hidden", !setRunning);
}

function populateIpPicker(ips, activeIp) {
  const row = $("set-ip-row");
  const sel = $("set-ip");
  if (!row || !sel) return;
  const list = Array.isArray(ips) ? ips : [];
  sel.innerHTML = "";
  list.forEach((item) => {
    const o = document.createElement("option");
    o.value = item.ip;
    o.textContent = `${item.ip} (${item.name})`;
    if (item.ip === activeIp) o.selected = true;
    sel.appendChild(o);
  });
  row.classList.toggle("hidden", list.length <= 1);
}

async function refreshDesktopFromPhone() {
  if (!state.activeProjectId) return;
  await loadTakes();
  renderScenes(); renderHead();
  await loadAllTakes();
  deps.refreshStats();
}

function wireSetActivityEvents() {
  if (eventWired) return;
  const listen = globalThis.__TAURI__?.event?.listen;
  if (typeof listen !== "function") return;
  eventWired = true;
  listen("set-activity", async (ev) => {
    const p = ev?.payload || {};
    if (p.kind === "photo") {
      toast(`Phone added still${p.scene_number ? ` to Scene ${p.scene_number}` : ""}`);
      await refreshDesktopFromPhone();
    } else if (p.kind === "take") {
      const no = p.take_no != null ? String(p.take_no).padStart(2, "0") : "";
      toast(`Phone logged Take ${no}${p.rating ? ` · ${p.rating}` : ""}`);
      await refreshDesktopFromPhone();
    } else if (p.kind === "caption") {
      await refreshDesktopFromPhone();
    } else if (p.kind === "scene") {
      refreshSetScene();
    }
  }).catch(() => {});
}

export async function openSetMode(forceNewToken = false) {
  if (!state.activeProjectId) { toast("Open a project first"); return; }
  try {
    const tokenArg = forceNewToken ? undefined : (S.setToken || undefined);
    const r = await api.setStart(state.activeId, S.setPort, tokenArg);
    if (r.token && r.token !== S.setToken) {
      updateSettings({ setToken: r.token });
    }
    const svg = await api.setQr();
    $("set-qr").innerHTML = svg;
    $("set-url").textContent = r.url;
    populateIpPicker(r.ips, r.ip);
    $("modal-set").classList.remove("hidden");
    updateLivePill(true);
    refreshSetScene();
    clearInterval(setPollH);
    setPollH = setInterval(refreshSetScene, 2500);
    if (!forceNewToken) {
      try {
        toast("Set mode live — you can hide this dialog and keep logging");
      } catch { /* ignore */ }
    }
  } catch (e) { toast("Set mode failed: " + e); }
}

export function hideSetMode() {
  $("modal-set").classList.add("hidden");
  sndClick();
  if (setRunning) toast("Set mode running in background");
}

export async function refreshSetScene() {
  try {
    const info = await api.setInfo();
    if (!info.running) { closeSetMode(true); return; }
    updateLivePill(true);
    $("set-scene").textContent = info.scene_number ? `Scene ${info.scene_number} ${info.scene_title || ""}` : "-";
    if (info.url && $("set-url")) $("set-url").textContent = info.url;
    if (info.rev && lastRev && info.rev !== lastRev && !eventWired) {
      await refreshDesktopFromPhone();
    }
    if (info.rev) lastRev = info.rev;
  } catch { /* server went away */ }
}

export async function closeSetMode(silent) {
  clearInterval(setPollH);
  setPollH = null;
  lastRev = 0;
  try { await api.setStop(); } catch { /* ignore */ }
  updateLivePill(false);
  $("modal-set").classList.add("hidden");
  if (!silent) sndClick();
  // Phone may have pushed stills/takes while running - ensure everything is fresh.
  await refreshDesktopFromPhone();
}

export async function resetSetToken() {
  updateSettings({ setToken: "" });
  if (setRunning) {
    try { await api.setStop(); } catch { /* ignore */ }
    await openSetMode(true);
    toast("New QR generated — previous phones disconnected");
  }
}

export async function pushSceneToServer() {
  try { await api.setServerScene(state.activeId); } catch { /* server off */ }
  if (setRunning || !$("modal-set").classList.contains("hidden")) refreshSetScene();
}

// Wire Set Mode controls + live topbar pill + Tauri activity listener.
export function initSetMode(d) {
  deps = { ...deps, ...d };
  setRunning = false;
  lastRev = 0;
  wireSetActivityEvents();

  $("btn-close-set").onclick = () => closeSetMode(false);
  const hideBtn = $("btn-hide-set");
  if (hideBtn) hideBtn.onclick = hideSetMode;
  const setModal = $("modal-set");
  if (setModal) {
    setModal.onclick = (e) => {
      if (e.target === setModal) hideSetMode();
    };
  }
  const pill = $("set-live-pill");
  if (pill) pill.onclick = () => openSetMode(false);
  const resetBtn = $("btn-set-reset-token");
  if (resetBtn) resetBtn.onclick = resetSetToken;
  const copyBtn = $("btn-copy-set-url");
  if (copyBtn) {
    copyBtn.onclick = async () => {
      const url = $("set-url")?.textContent || "";
      if (!url) return;
      try {
        await navigator.clipboard.writeText(url);
        sndClick();
        toast("Set mode link copied");
      } catch {
        toast(url);
      }
    };
  }
  const ipSel = $("set-ip");
  if (ipSel) {
    ipSel.onchange = async () => {
      const ip = ipSel.value;
      if (!ip) return;
      try {
        const svg = await api.setQr(ip);
        $("set-qr").innerHTML = svg;
        const info = await api.setInfo();
        if (info.url) $("set-url").textContent = info.url;
        sndClick();
      } catch (e) { toast("Could not switch network: " + e); }
    };
  }
}
