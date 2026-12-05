// Slate Log — settings feature: left-rail modal, appearance/theme/layout,
// inline shortcuts, Set Mode config, and persistent auto-updater with progress.

import {
  S, state, DEFAULT_QUICK, DEFAULT_SHORTCUTS, DEFAULT_SETTINGS,
  updateSettings, subscribe,
} from "../store.js";
import * as api from "../api.js";
import { keyName, nowTC } from "../utils.js";
import { $, toast, sndClick, confirmAsync } from "../ui.js";

const SHORTCUT_DEFS = [
  { key: "logTake", label: "Log take" },
  { key: "rateGood", label: "Rate Good" },
  { key: "rateMaybe", label: "Rate Maybe" },
  { key: "rateBad", label: "Rate Bad" },
  { key: "nextScene", label: "Next scene" },
  { key: "prevScene", label: "Previous scene" },
  { key: "newScene", label: "New scene" },
];

const VALID_LAYOUTS = new Set(["compact", "classic"]);
const VALID_DESIGNS = new Set(["slate", "material3"]);
const VALID_THEMES = new Set(["dark", "daylight", "midnight", "oled"]);
const HEX_COLOR = /^#[0-9a-f]{6}$/i;

let capturing = null;
let pendingUpdate = null;
let lastChecked = "";
let installingUpdate = false;
let updateListenerWired = false;
let deps = { renderChips() {}, syncLensSeg() {}, onResetSetToken() {} };

export function renderShortcutRows() {
  const w = $("shortcut-rows"); if (!w) return;
  w.innerHTML = "";
  SHORTCUT_DEFS.forEach((d) => {
    const row = document.createElement("div");
    row.className = "sc-row";
    const lab = document.createElement("span");
    lab.textContent = d.label;
    const b = document.createElement("button");
    b.type = "button";
    b.className = "btn ghost sc-key";
    b.textContent = keyName(S.shortcuts[d.key] || DEFAULT_SHORTCUTS[d.key]);
    b.onclick = () => { capturing = d.key; b.textContent = "press keys…"; };
    row.appendChild(lab); row.appendChild(b);
    w.appendChild(row);
  });
}

export function renderKeysHint() {
  const k = (a) => keyName(S.shortcuts[a] || DEFAULT_SHORTCUTS[a]);
  const el = $("keys-hint");
  if (el) el.textContent = `${k("logTake")} log · ${k("rateGood")} good · ${k("rateMaybe")} maybe · ${k("rateBad")} bad · ${k("prevScene")}/${k("nextScene")} scene`;
}

// Called first by the global keydown handler. Returns true when a remap
// capture consumed the key (app.js must stop there).
export function handleCaptureKey(e) {
  if (!capturing) return false;
  e.preventDefault();
  e.stopPropagation();
  if (e.code !== "Escape") {
    const clash = SHORTCUT_DEFS.find((d) => d.key !== capturing && (S.shortcuts[d.key] || DEFAULT_SHORTCUTS[d.key]) === e.code);
    if (clash) {
      toast(`Already used by ${clash.label}`);
    } else {
      updateSettings({ shortcuts: { ...S.shortcuts, [capturing]: e.code } });
      renderKeysHint(); sndClick();
    }
  }
  capturing = null;
  renderShortcutRows();
  return true;
}

function hexToRgb(hex) {
  return [
    parseInt(hex.slice(1, 3), 16),
    parseInt(hex.slice(3, 5), 16),
    parseInt(hex.slice(5, 7), 16),
  ];
}

function mixHex(a, b, weight) {
  const [r1, g1, b1] = hexToRgb(a);
  const [r2, g2, b2] = hexToRgb(b);
  const mix = (x, y) => Math.round(x * weight + y * (1 - weight)).toString(16).padStart(2, "0");
  return `#${mix(r1, r2)}${mix(g1, g2)}${mix(b1, b2)}`;
}

function hexRgba(hex, alpha) {
  const [r, g, b] = hexToRgb(hex);
  return `rgba(${r}, ${g}, ${b}, ${alpha})`;
}

function contrastInk(hex) {
  const [r, g, b] = hexToRgb(hex).map((v) => v / 255);
  const lin = (c) => (c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4);
  const L = 0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b);
  return L > 0.36 ? "#181512" : "#ffffff";
}

function syncSegGroup(id, value) {
  const el = $(id);
  if (!el) return;
  el.querySelectorAll("button").forEach((b) => b.classList.toggle("on", b.dataset.v === value));
}

function syncAccentUI(accent) {
  const sw = $("set-accent-swatches");
  if (sw) {
    sw.querySelectorAll("button").forEach((b) =>
      b.classList.toggle("on", (b.dataset.accent || "").toLowerCase() === accent.toLowerCase()));
  }
  const picker = $("set-accent");
  if (picker && HEX_COLOR.test(accent)) picker.value = accent;
}

export function applyAppearance() {
  const layout = VALID_LAYOUTS.has(S.layout) ? S.layout : "compact";
  const design = VALID_DESIGNS.has(S.designSystem) ? S.designSystem : "slate";
  const theme = VALID_THEMES.has(S.theme) ? S.theme : "dark";
  const accent = HEX_COLOR.test(S.accent || "") ? S.accent : "";

  const root = document.documentElement;
  if (root?.dataset) {
    root.dataset.layout = layout;
    root.dataset.design = design;
    root.dataset.theme = theme;
  }
  if (root?.style?.setProperty) {
    const vars = ["--rust", "--rust2", "--rust-accent", "--rust-bg", "--primary-fg", "--m3-tonal-bg", "--m3-tonal-fg"];
    if (accent) {
      const ink = contrastInk(accent);
      const isLight = theme === "daylight";
      root.style.setProperty("--rust", accent);
      root.style.setProperty("--rust2", mixHex(accent, isLight ? "#000000" : "#ffffff", 0.84));
      root.style.setProperty("--rust-accent", mixHex(accent, isLight ? "#000000" : "#ffffff", 0.78));
      root.style.setProperty("--rust-bg", hexRgba(accent, isLight ? 0.14 : 0.2));
      root.style.setProperty("--primary-fg", ink);
      root.style.setProperty("--m3-tonal-bg", mixHex(accent, isLight ? "#ffffff" : "#1a1917", isLight ? 0.22 : 0.34));
      root.style.setProperty("--m3-tonal-fg", isLight ? mixHex(accent, "#11100f", 0.72) : mixHex(accent, "#ffffff", 0.3));
    } else {
      vars.forEach((v) => root.style.removeProperty(v));
    }
  }

  syncSegGroup("set-design-system", design);
  syncSegGroup("set-layout", layout);
  syncSegGroup("set-theme", theme);
  syncAccentUI(accent);
}

export function applySettingsToUI() {
  state.rating = S.defaultRating;
  state.lens = S.defaultLens;
  document.querySelectorAll("#seg-rating button").forEach((b) =>
    b.classList.toggle("on", b.dataset.v === state.rating));
  deps.syncLensSeg();
  $("take-tc").classList.toggle("hidden", !S.manualTC);
  $("tc-now").style.display = S.manualTC ? "none" : "";
  deps.renderChips();
  renderKeysHint();
  applyAppearance();
}

function selectSettingsTab(tab) {
  document.querySelectorAll("#set-tabs button").forEach((x) => x.classList.toggle("on", x.dataset.tab === tab));
  document.querySelectorAll(".set-pane").forEach((p) => p.classList.toggle("hidden", p.dataset.pane !== tab));
  if (tab === "shortcuts") renderShortcutRows();
}

function setUpdateIndicators(hasUpdate) {
  const dot = $("tab-update-dot");
  if (dot) dot.classList.toggle("hidden", !hasUpdate);
  const b1 = $("btn-settings");
  if (b1) b1.classList.toggle("has-update", hasUpdate);
  const b2 = $("btn-home-settings");
  if (b2) b2.classList.toggle("has-update", hasUpdate);
}

function renderUpdatePanel() {
  const statusEl = $("update-status");
  const headEl = $("update-headline");
  const chkEl = $("update-checked");
  const notesEl = $("update-notes");
  const progEl = $("update-progress");
  if (chkEl && lastChecked) chkEl.textContent = `Last checked at ${lastChecked}`;
  setUpdateIndicators(!!pendingUpdate);

  if (!pendingUpdate) {
    if (notesEl) { notesEl.textContent = ""; notesEl.classList.add("hidden"); }
    if (progEl && !installingUpdate) progEl.classList.add("hidden");
    return;
  }

  if (headEl) headEl.textContent = `Slate Log v${pendingUpdate.version} is ready`;
  if (statusEl) {
    statusEl.innerHTML = "";
    const b = document.createElement("button");
    b.type = "button";
    b.className = "btn primary";
    b.textContent = installingUpdate ? "Downloading…" : `Install v${pendingUpdate.version} & restart`;
    b.disabled = installingUpdate;
    b.onclick = startUpdateInstall;
    statusEl.appendChild(document.createTextNode(`v${pendingUpdate.version} available. `));
    statusEl.appendChild(b);
  }
  if (notesEl) {
    const body = String(pendingUpdate.notes || "").trim();
    if (body) {
      notesEl.textContent = body;
      notesEl.classList.remove("hidden");
    } else {
      notesEl.textContent = "";
      notesEl.classList.add("hidden");
    }
  }
}

async function startUpdateInstall() {
  if (installingUpdate) return;
  installingUpdate = true;
  const el = $("update-status");
  const prog = $("update-progress");
  const fill = $("update-progress-fill");
  const pctEl = $("update-progress-pct");
  if (el) el.textContent = "Downloading update…";
  if (prog) prog.classList.remove("hidden");
  if (fill) fill.style.width = "4%";
  if (pctEl) pctEl.textContent = "Starting…";
  try {
    await api.installUpdate();
  } catch (e) {
    installingUpdate = false;
    if (prog) prog.classList.add("hidden");
    if (el) el.textContent = "Install failed: " + e;
  }
}

function wireUpdateProgressEvents() {
  if (updateListenerWired) return;
  const listen = globalThis.__TAURI__?.event?.listen;
  if (typeof listen !== "function") return;
  updateListenerWired = true;
  listen("update-progress", (ev) => {
    const p = ev?.payload || {};
    const prog = $("update-progress");
    const fill = $("update-progress-fill");
    const pctEl = $("update-progress-pct");
    if (prog) prog.classList.remove("hidden");
    const pct = Math.max(0, Math.min(100, Number(p.pct) || 0));
    if (fill) fill.style.width = `${p.done ? 100 : Math.max(4, pct)}%`;
    if (pctEl) {
      if (p.done) pctEl.textContent = "Installing & restarting…";
      else if (p.total > 0) pctEl.textContent = `${pct}% (${(p.downloaded / 1048576).toFixed(1)} / ${(p.total / 1048576).toFixed(1)} MB)`;
      else pctEl.textContent = `${(p.downloaded / 1048576).toFixed(1)} MB downloaded…`;
    }
  }).catch(() => {});
}

export function openSettings(tab = "general") {
  $("set-sound").checked = S.sounds;
  $("set-confirm").checked = S.confirmDelete;
  $("set-manual-tc").checked = S.manualTC;
  $("set-def-rating").value = S.defaultRating;
  $("set-def-lens").value = S.defaultLens;
  $("set-def-intext").value = S.defaultIntExt;
  $("set-def-cam").value = S.defaultCam;
  $("set-quick").value = S.quickNotes.join("\n");
  $("set-exp-good").checked = S.exportGood;
  $("set-exp-days").checked = S.exportDays;
  $("set-autobump").checked = S.autoBump;
  $("set-fill-location").checked = !!S.fillLocation;
  $("set-port").value = S.setPort;
  $("set-check-startup").checked = S.checkStartup;
  applyAppearance();
  renderShortcutRows();
  renderUpdatePanel();
  api.appVersion()
    .then((v) => { const el = $("app-version-label"); if (el && v) el.textContent = `v${v}`; })
    .catch(() => {});
  selectSettingsTab(typeof tab === "string" ? tab : "general");
  $("modal-settings").classList.remove("hidden");
}

// ---------- updates (manual button + silent boot check) ----------
export async function checkForUpdates(manual) {
  const el = $("update-status");
  const headEl = $("update-headline");
  const chkEl = $("update-checked");
  try {
    if (manual && el) el.textContent = "Checking…";
    const r = await api.checkUpdate();
    lastChecked = nowTC();
    if (chkEl) chkEl.textContent = `Last checked at ${lastChecked}`;
    if (r.available) {
      pendingUpdate = { version: r.version, notes: r.notes || "" };
      renderUpdatePanel();
      const banner = $("update-banner");
      const bannerTxt = $("update-banner-text");
      if (bannerTxt) bannerTxt.textContent = `Slate Log v${r.version} is available`;
      if (banner) banner.classList.remove("hidden");
      if (!manual) toast(`Slate Log v${r.version} is ready — see Settings → Updates`);
    } else {
      pendingUpdate = null;
      renderUpdatePanel();
      if (manual) {
        const v = await api.appVersion().catch(() => "");
        if (headEl) headEl.textContent = "Up to date";
        if (el) el.textContent = `You're on the latest${v ? " (v" + v + ")" : ""}.`;
      }
    }
  } catch (e) {
    if (manual && el) el.textContent = "Check failed (offline?): " + e;
  }
}

// Wire every control in the settings modal. Takes-domain refresh callbacks
// arrive as deps; settings state stays in the store.
export function initSettings(d) {
  deps = { ...deps, ...d };
  pendingUpdate = null;
  installingUpdate = false;
  lastChecked = "";
  wireUpdateProgressEvents();

  $("btn-settings").onclick = () => openSettings("general");
  const homeSet = $("btn-home-settings");
  if (homeSet) homeSet.onclick = () => openSettings("general");
  $("btn-open-shortcuts").onclick = () => {
    selectSettingsTab("shortcuts");
    sndClick();
  };
  $("btn-close-shortcuts").onclick = () => $("modal-shortcuts").classList.add("hidden");

  const bannerUpd = $("btn-banner-update");
  if (bannerUpd) bannerUpd.onclick = () => openSettings("system");
  const bannerDis = $("btn-banner-dismiss");
  if (bannerDis) bannerDis.onclick = () => $("update-banner").classList.add("hidden");

  const tabs = $("set-tabs");
  if (tabs) {
    tabs.onclick = (e) => {
      const b = e.target.closest?.("button[data-tab]") || (e.target.dataset?.tab ? e.target : null);
      if (!b) return;
      selectSettingsTab(b.dataset.tab);
      sndClick();
    };
  }
  $("set-sound").onchange = (e) => {
    updateSettings({ sounds: e.target.checked });
    if (S.sounds) sndClick();
  };
  $("set-confirm").onchange = (e) => { updateSettings({ confirmDelete: e.target.checked }); };
  $("set-manual-tc").onchange = (e) => {
    updateSettings({ manualTC: e.target.checked });
    if (S.manualTC) $("take-tc").value = nowTC();
  };
  $("set-def-rating").onchange = (e) => {
    updateSettings({ defaultRating: e.target.value }); state.rating = S.defaultRating; sndClick();
  };
  $("set-def-lens").onchange = (e) => {
    updateSettings({ defaultLens: e.target.value.trim() || "35" }); state.lens = S.defaultLens; sndClick();
  };
  $("set-def-intext").onchange = (e) => { updateSettings({ defaultIntExt: e.target.value }); sndClick(); };
  $("set-def-cam").onchange = (e) => { updateSettings({ defaultCam: e.target.value.trim() }); };
  $("set-quick").onchange = (e) => {
    const quickNotes = e.target.value.split("\n").map((s) => s.trim()).filter(Boolean);
    updateSettings({ quickNotes: quickNotes.length ? quickNotes : [...DEFAULT_QUICK] });
    sndClick();
  };
  $("set-exp-good").onchange = (e) => { updateSettings({ exportGood: e.target.checked }); };
  $("set-exp-days").onchange = (e) => { updateSettings({ exportDays: e.target.checked }); };
  $("set-autobump").onchange = (e) => { updateSettings({ autoBump: e.target.checked }); sndClick(); };
  $("set-fill-location").onchange = (e) => { updateSettings({ fillLocation: e.target.checked }); sndClick(); };
  $("set-port").onchange = (e) => {
    const p = parseInt(e.target.value);
    updateSettings({ setPort: p >= 1024 && p <= 65535 ? p : 17831 });
    e.target.value = S.setPort;
    sndClick();
  };
  const resetTok = $("btn-reset-set-token");
  if (resetTok) {
    resetTok.onclick = async () => {
      updateSettings({ setToken: "" });
      await deps.onResetSetToken?.();
      sndClick();
      toast("Phone pairing QR reset");
    };
  }
  $("set-check-startup").onchange = (e) => { updateSettings({ checkStartup: e.target.checked }); };
  const wireAppearanceSeg = (id, key) => {
    const el = $(id);
    if (!el) return;
    el.onclick = (e) => {
      const b = e.target.closest?.("button[data-v]") || (e.target.dataset?.v ? e.target : null);
      if (!b) return;
      updateSettings({ [key]: b.dataset.v });
      sndClick();
    };
  };
  wireAppearanceSeg("set-design-system", "designSystem");
  wireAppearanceSeg("set-layout", "layout");
  wireAppearanceSeg("set-theme", "theme");
  const sw = $("set-accent-swatches");
  if (sw) {
    sw.onclick = (e) => {
      const b = e.target.closest?.("button[data-accent]") || ("accent" in (e.target.dataset || {}) ? e.target : null);
      if (!b) return;
      updateSettings({ accent: b.dataset.accent || "" });
      sndClick();
    };
  }
  const onAccentPick = (e) => {
    const v = String(e.target.value || "").trim();
    if (HEX_COLOR.test(v)) updateSettings({ accent: v });
  };
  $("set-accent").oninput = onAccentPick;
  $("set-accent").onchange = onAccentPick;
  $("btn-accent-reset").onclick = () => {
    updateSettings({ accent: "" });
    sndClick();
  };
  $("btn-check-updates").onclick = () => checkForUpdates(true);
  $("btn-defaults").onclick = async () => {
    if (!(await confirmAsync("Restore all settings (appearance, shortcuts, defaults) back to factory defaults?", "Restore defaults", true))) return;
    updateSettings({ ...DEFAULT_SETTINGS, quickNotes: [...DEFAULT_QUICK], shortcuts: { ...DEFAULT_SHORTCUTS } });
    openSettings("general");
    toast("Settings restored to defaults");
  };
  $("btn-shortcut-reset").onclick = () => {
    updateSettings({ shortcuts: { ...DEFAULT_SHORTCUTS } });
    renderShortcutRows(); renderKeysHint(); sndClick();
    toast("Shortcuts reset");
  };
  $("btn-close-settings").onclick = () => $("modal-settings").classList.add("hidden");
  subscribe((evt) => { if (evt === "settings") applySettingsToUI(); });
  if (S.checkStartup) setTimeout(() => checkForUpdates(false), 5000);
}
