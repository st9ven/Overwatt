/* Overwatt desktop app: UI logic. Talks to the Rust backend through Tauri commands. */
(function () {
  "use strict";

  const { renderReport, fmt } = window.OverwattReport;
  const invoke = (cmd, args) => window.__TAURI__.core.invoke(cmd, args);
  const $ = (id) => document.getElementById(id);

  const FPS_CHOICES = [30, 60, 75, 120, 144, 165, 240];
  const state = { monitorHz: null, picked: false, selected: [], target: 60, status: null, session: null, liveTimer: null, idleTimer: null, history: [], startedAt: 0, demo: false, mode: "measure" };

  try {
    // Only a target the user picked in this version overrides the monitor's refresh rate.
    const saved = Number(localStorage.getItem("overwatt.target"));
    if (localStorage.getItem("overwatt.target.picked") === "1" && saved >= 10 && saved <= 1000) {
      state.target = saved;
      state.picked = true;
    }
  } catch (_) { /* storage unavailable */ }

  /* Refresh rate of the display showing this window, measured from animation frames.
     Read-only: nothing about the display is queried through the system or changed. */
  const COMMON_HZ = [60, 75, 90, 100, 120, 144, 165, 170, 175, 180, 200, 240, 280, 300, 360, 480, 500];
  function detectRefreshHz() {
    return new Promise((resolve) => {
      if (document.hidden) return resolve(null);
      const stamps = [];
      const stop = setTimeout(() => resolve(null), 2000);
      const tick = (t) => {
        stamps.push(t);
        if (stamps.length < 90) return requestAnimationFrame(tick);
        clearTimeout(stop);
        const d = stamps.slice(1).map((x, i) => x - stamps[i]).sort((a, b) => a - b);
        const hz = 1000 / d[Math.floor(d.length / 2)];
        if (!(hz >= 50 && hz <= 520)) return resolve(null);
        const near = COMMON_HZ.find((c) => Math.abs(c - hz) / c < 0.04);
        resolve(near || Math.round(hz));
      };
      requestAnimationFrame(tick);
    });
  }

  /* ---------- helpers ---------- */
  function toast(msg, isError) {
    const t = $("toast");
    t.textContent = msg;
    t.className = "toast" + (isError ? " err" : "");
    t.hidden = false;
    clearTimeout(toast._h);
    toast._h = setTimeout(() => (t.hidden = true), isError ? 6000 : 3500);
  }
  const errText = (e) => (typeof e === "string" ? e : (e && e.message) || "Something went wrong.");

  function show(view) {
    document.querySelectorAll(".view").forEach((v) => v.classList.toggle("active", v.id === `view-${view}`));
    document.querySelectorAll(".tab").forEach((b) =>
      b.classList.toggle("active", b.dataset.nav === view || (view === "compare" && b.dataset.nav === "history") || (!["history", "compare"].includes(view) && b.dataset.nav === "home")));
    if (view === "home") startIdle(); else stopIdle();
    if (view === "history") loadHistory();
  }

  function clock(sec) {
    const s = Math.max(0, Math.floor(sec));
    const h = Math.floor(s / 3600), m = Math.floor((s % 3600) / 60), r = s % 60;
    const mm = String(m).padStart(2, "0"), ss = String(r).padStart(2, "0");
    return h ? `${h}:${mm}:${ss}` : `${mm}:${ss}`;
  }

  /* ---------- home ---------- */
  function renderChips() {
    const box = $("fps-chips");
    box.replaceChildren();
    const choices = [...FPS_CHOICES];
    if (state.monitorHz && !choices.includes(state.monitorHz)) {
      choices.push(state.monitorHz);
      choices.sort((a, b) => a - b);
    }
    const custom = !choices.includes(state.target);
    for (const f of choices) {
      const b = document.createElement("button");
      b.className = "chip";
      b.setAttribute("role", "radio");
      b.setAttribute("aria-checked", String(f === state.target));
      b.textContent = `${f} FPS`;
      if (f === state.monitorHz) {
        b.classList.add("monitor");
        b.title = "Your monitor's refresh rate";
        const tag = document.createElement("span");
        tag.className = "chip-tag";
        tag.textContent = "monitor";
        b.append(tag);
      }
      b.onclick = () => setTarget(f);
      box.append(b);
    }
    const c = document.createElement("label");
    c.className = "chip";
    c.setAttribute("role", "radio");
    c.setAttribute("aria-checked", String(custom));
    const input = document.createElement("input");
    input.type = "number"; input.min = 10; input.max = 1000; input.placeholder = "Other";
    input.setAttribute("aria-label", "Custom frame rate");
    if (custom) input.value = state.target;
    input.onchange = () => { const v = Number(input.value); if (v >= 10 && v <= 1000) setTarget(v); else renderChips(); };
    c.append(input);
    box.append(c);
  }

  function setTarget(f) {
    state.target = f;
    state.picked = true;
    try {
      localStorage.setItem("overwatt.target", String(f));
      localStorage.setItem("overwatt.target.picked", "1");
    } catch (_) { /* ignore */ }
    renderChips();
  }

  async function loadStatus() {
    try {
      state.status = await invoke("status");
    } catch (e) {
      state.status = { gpu: null, error: errText(e), presentmon: false, version: "" };
    }
    const s = state.status;
    $("version").textContent = s.version ? `Overwatt ${s.version}` : "Overwatt";
    if (s.recovered_w) toast(`An earlier session did not end cleanly. The power limit was restored to ${fmt(s.recovered_w)} W.`);
    if (s.gpu) {
      $("gpu-name").textContent = s.gpu.name;
      $("gpu-meta").textContent = `Driver ${s.gpu.driver} · power limit ${fmt(s.gpu.enforced_power_limit_w)} W (allowed ${fmt(s.gpu.min_power_limit_w)}–${fmt(s.gpu.max_power_limit_w)} W)`;
      $("gpu-error").hidden = true;
      $("idle").hidden = false;
      $("btn-start").disabled = false;
      $("pm-missing").hidden = !!s.presentmon;
    } else {
      $("gpu-name").textContent = "No NVIDIA GPU found";
      $("gpu-meta").textContent = "";
      $("idle").hidden = true;
      $("gpu-error").hidden = false;
      $("gpu-error").textContent = "Overwatt currently supports NVIDIA graphics cards with an up-to-date driver. You can still try the demo to see how it works.";
      $("btn-start").disabled = true;
    }
  }

  async function idleTick() {
    if (!state.status || !state.status.gpu) return;
    try {
      const s = await invoke("idle_sample");
      if (!s) return;
      $("idle-power").textContent = s.power_w == null ? "–" : `${fmt(s.power_w)} W`;
      $("idle-temp").textContent = s.temp_c == null ? "–" : `${s.temp_c} °C`;
      $("idle-util").textContent = s.gpu_util_pct == null ? "–" : `${s.gpu_util_pct}%`;
    } catch (_) { /* transient */ }
  }
  function startIdle() { stopIdle(); idleTick(); state.idleTimer = setInterval(idleTick, 1000); }
  function stopIdle() { clearInterval(state.idleTimer); state.idleTimer = null; }

  /* ---------- live session ---------- */
  const spark = { power: [], need: [], limit: [] };

  async function startSession(demo) {
    let started;
    try {
      started = await invoke("start_session", { targetFps: state.target, demo, mode: state.mode });
    } catch (e) { toast(errText(e), true); return; }
    const m = MODES[state.mode];
    const active = state.mode !== "measure";
    state.demo = demo;
    state.startedAt = Date.now();
    spark.power = []; spark.need = [];
    $("live-label").textContent = demo ? "Demo session (simulated data)" : `Recording · target ${state.target} FPS`;
    $("live-sub").textContent = demo
      ? "A two-minute session replayed in about twelve seconds."
      : active
        ? `Launch your game and play as usual. ${m.name} adjusts only the power limit, and restores it when you stop.`
        : "Launch your game and play as usual. Overwatt is only reading sensors.";
    setBadge(state.mode);
    $("live-warnings").replaceChildren();
    $("eco-bar").hidden = !active;
    $("eco-bar").classList.remove("off");
    $("eco-bar").classList.toggle("perf", state.mode === "performance");
    $("btn-eco-off").hidden = !active;
    $("btn-eco-off").textContent = "Restore normal power";
    $("eco-status").textContent = active ? `${m.name} on · ${m.waiting}` : "";
    $("eco-hint").textContent = !active ? ""
      : started && started.hotkey ? `Back to normal anytime: ${started.hotkey}`
      : demo ? "Demo session: nothing on your GPU is changed."
      : `The escape hotkeys are in use by another app; use "Restore normal power" instead.`;
    spark.limit = [];
    ["l-power", "l-fps", "l-util", "l-temp"].forEach((id) => ($(id).textContent = "–"));
    $("l-app").textContent = "waiting for a game…";
    document.querySelectorAll(".tab").forEach((b) => (b.disabled = true));
    show("live");
    state.liveTimer = setInterval(liveTick, demo ? 150 : 500);
  }

  async function liveTick() {
    let live;
    try { live = await invoke("live"); } catch (_) { return; }
    if (!live) return;
    const s = live.latest;
    $("live-timer").textContent = clock(state.demo && s ? s.t : (Date.now() - state.startedAt) / 1000);
    if (s) {
      $("l-power").textContent = s.power_w == null ? "–" : fmt(s.power_w);
      $("l-fps").textContent = s.fps == null ? "–" : fmt(s.fps);
      $("l-app").textContent = s.app || "waiting for a game…";
      $("l-util").textContent = s.gpu_util_pct == null ? "–" : s.gpu_util_pct;
      $("l-temp").textContent = s.temp_c == null ? "–" : s.temp_c;
      spark.power.push(s.power_w);
      spark.need.push(s.est_cap_w);
      spark.limit.push(s.power_limit_w);
      if (spark.power.length > 240) { spark.power.shift(); spark.need.shift(); spark.limit.shift(); }
      drawSpark();
      $("l-needed").textContent = s.est_cap_w != null && s.power_w != null
        ? `≈ ${fmt(Math.max(0, s.power_w - s.est_cap_w))} W above what ${state.target} FPS needs` : "";
    }
    if (state.mode !== "measure") renderEco(live);
    const warn = $("live-warnings");
    if (live.warnings.length && !warn.childElementCount) {
      for (const w of live.warnings) {
        const p = document.createElement("p");
        p.className = "callout warn";
        p.textContent = w;
        warn.append(p);
      }
    }
    if (live.finished) stopSession();
  }

  function drawSpark() {
    const vals = spark.power.concat(spark.need, spark.limit).filter((v) => v != null);
    const max = Math.max(50, ...vals) * 1.1;
    const n = Math.max(spark.power.length, 2);
    const x = (i) => (i / (n - 1)) * 600;
    const y = (v) => 118 - (v / max) * 112;
    const path = (arr) => {
      let d = "", pen = false;
      arr.forEach((v, i) => {
        if (v == null) { pen = false; return; }
        d += `${pen ? "L" : "M"}${x(i).toFixed(1)},${y(v).toFixed(1)}`;
        pen = true;
      });
      return d;
    };
    const line = path(spark.power);
    $("spark-line").setAttribute("d", line);
    $("spark-need").setAttribute("d", path(spark.need));
    $("spark-limit").setAttribute("d", path(spark.limit));
    const first = spark.power.findIndex((v) => v != null);
    $("spark-area").setAttribute("d", line && first >= 0 ? `${line}L${x(spark.power.length - 1)},120L${x(first)},120Z` : "");
  }

  /* ---------- modes ---------- */
  const ESCAPE = "<kbd>Ctrl</kbd> + <kbd>Shift</kbd> + <kbd>Alt</kbd> + <kbd>E</kbd> (or <kbd>Ctrl</kbd> + <kbd>Shift</kbd> + <kbd>F12</kbd>)";
  const MODES = {
    measure: {
      name: "Measuring",
      desc: "Reads sensors only. Nothing on your PC is changed.",
    },
    eco: {
      name: "Eco mode",
      desc: "Lowers the power limit while the game runs well above your target. Best for relaxed games.",
      waiting: "normal power until the game runs above your target",
      title: "Turn on eco mode?",
      intro: "For this session only, Overwatt will lower your GPU's power limit while the game runs well above your target frame rate.",
      confirm: "Turn on eco mode",
      rules: [
        "<b>Lower only.</b> Never above the limit you have now, never below the driver minimum.",
        "<b>Frame rate first.</b> If FPS drops below your target, full power comes back instantly.",
        "<b>Best for relaxed games.</b> With less power the GPU works at full load, so the game can respond slightly later. For fast-paced games, a frame cap is usually the better trade.",
      ],
    },
    performance: {
      name: "Performance mode",
      desc: "Gives the GPU the most power the driver allows while you play, and goes back to normal at 80 °C.",
      waiting: "normal limit until a game is running",
      title: "Turn on performance mode?",
      intro: "For this session only, Overwatt will raise your GPU's power limit to the highest value the driver allows for this card while a game is running.",
      confirm: "Turn on performance mode",
      rules: [
        "<b>Within the manufacturer's range.</b> Never above the maximum the driver allows for your card. Voltage, clocks and fans stay untouched, and the card's own protections stay in charge.",
        "<b>Temperature first.</b> At 80 °C the normal limit comes back at once, and stays until the GPU has cooled down.",
        "<b>Honest gains.</b> Usually a few percent more FPS, and only when the power limit was holding the card back. Expect a little more heat and fan noise.",
      ],
    },
  };
  const COMMON_RULES = [
    "<b>Nothing permanent.</b> The normal limit is restored when you stop, close Overwatt, or if it crashes. A restart also resets it.",
    `<b>Escape hatch.</b> ${ESCAPE} restores the normal limit from inside any game.`,
    "Never touches voltage, clocks, fans, drivers or the BIOS.",
  ];

  /* The header badge always states what Overwatt is doing right now. */
  function setBadge(mode) {
    const b = $("mode-badge");
    b.classList.toggle("eco", mode === "eco");
    b.classList.toggle("perf", mode === "performance");
    b.textContent = mode === "eco" ? "Eco mode active" : mode === "performance" ? "Performance mode active" : "Read-only";
    b.title = mode === "measure" || !mode
      ? "Measuring only: no GPU, driver or system setting is changed."
      : "The power limit is managed for this session only. It is restored when you stop.";
  }

  function renderEco(live) {
    const bar = $("eco-bar");
    const m = MODES[state.mode];
    setBadge(live.eco_active ? live.mode : "measure");
    if (!live.eco_active) {
      bar.classList.add("off");
      $("eco-status").textContent = `${m.name} off · normal power limit restored`;
      $("eco-hint").textContent = "Recording continues.";
      $("btn-eco-off").hidden = true;
      return;
    }
    const temp = live.latest && live.latest.temp_c != null ? ` · GPU ${live.latest.temp_c} °C` : "";
    $("eco-status").textContent = live.eco_limit_w != null
      ? `${m.name} on · power limit ${fmt(live.eco_limit_w)} W${state.mode === "performance" ? temp : ""}`
      : `${m.name} on · ${m.waiting}${state.mode === "performance" ? temp : ""}`;
  }

  async function ecoOff() {
    try {
      await invoke("disable_eco");
      toast("Normal power limit restored. Recording continues.");
    } catch (e) { toast(errText(e), true); }
  }

  /* Modes that change the power limit ask for confirmation every time they are chosen. */
  function setMode(mode) {
    state.mode = mode;
    document.querySelectorAll("#mode-seg button").forEach((b) =>
      b.setAttribute("aria-checked", String(b.dataset.mode === mode)));
    $("mode-desc").textContent = MODES[mode].desc;
  }
  let pendingMode = null;
  function askMode(mode) {
    const m = MODES[mode];
    pendingMode = mode;
    $("eco-title").textContent = m.title;
    $("eco-intro").textContent = m.intro;
    $("eco-confirm").textContent = m.confirm;
    // Static, trusted strings only (no session data), so markup is fine here.
    $("eco-rules").innerHTML = [...m.rules, ...COMMON_RULES].map((r) => `<li>${r}</li>`).join("");
    $("eco-modal").hidden = false;
    $("eco-confirm").focus();
  }

  async function stopSession() {
    clearInterval(state.liveTimer);
    state.liveTimer = null;
    $("btn-stop").disabled = true;
    try {
      const session = await invoke("stop_session");
      openResults(session);
    } catch (e) {
      toast(errText(e), true);
      show("home");
    } finally {
      $("btn-stop").disabled = false;
      setBadge("measure");
      // Modes are opt-in per session: they never carry over to the next one.
      setMode("measure");
      document.querySelectorAll(".tab").forEach((b) => (b.disabled = false));
    }
  }

  /* ---------- results ---------- */
  function sessionDate(id) {
    const n = Number(String(id).replace("session-", ""));
    const ms = n < 1e11 ? n * 1000 : n;
    return new Date(ms);
  }

  function openResults(session) {
    state.session = session;
    const d = sessionDate(session.id);
    $("res-when").textContent = `Session · ${d.toLocaleDateString()} ${d.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })}`;
    renderReport($("report"), session);
    show("results");
    document.querySelector("main").scrollTop = 0;
  }

  async function exportReport() {
    const s = state.session;
    if (!s) return;
    try {
      const [css, js] = await Promise.all([fetch("report.css").then((r) => r.text()), fetch("report.js").then((r) => r.text())]);
      const data = JSON.stringify({ summary: s.summary, samples: s.samples }).replace(/</g, "\\u003c");
      const title = `Overwatt report · ${s.summary.gpu ? s.summary.gpu.name : "GPU"}`.replace(/[<>&"]/g, "");
      const html = `<!DOCTYPE html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">` +
        `<title>${title}</title><style>${css}</style></head><body class="ow-page"><main>` +
        `<header><h1>GPU efficiency report</h1><span class="ow-badge">Made with Overwatt · read-only</span></header>` +
        `<div id="r" class="ow-report"></div></main><script>${js.replace(/<\/script/gi, "<\\/script")}<\/script>` +
        `<script>OverwattReport.renderReport(document.getElementById("r"), ${data});<\/script></body></html>`;
      const d = sessionDate(s.id), pad = (n) => String(n).padStart(2, "0");
      const fileName = `Overwatt report ${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}.${pad(d.getMinutes())}`;
      const path = await invoke("export_report", { id: s.id, html, fileName });
      if (path) toast(`Report saved: ${path}`);
    } catch (e) { toast(errText(e), true); }
  }

  /* ---------- history ---------- */
  async function loadHistory() {
    const box = $("history-list");
    let items = [];
    try { items = await invoke("list_sessions"); } catch (e) { toast(errText(e), true); }
    box.replaceChildren();
    state.selected = state.selected.filter((id) => items.some((it) => it.id === id));
    $("btn-compare").disabled = state.selected.length !== 2;
    if (!items.length) {
      const p = document.createElement("div");
      p.className = "empty";
      p.textContent = "No sessions yet. Start one from the Session tab.";
      box.append(p);
      return;
    }
    for (const it of items) {
      const row = document.createElement("div");
      row.className = "row";
      row.dataset.id = it.id;
      row.tabIndex = 0;
      const d = new Date(it.started_ms);
      const left = document.createElement("div");
      const title = document.createElement("div");
      title.className = "title";
      title.textContent = `${d.toLocaleDateString()} · ${d.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })}${it.demo ? " · demo" : ""}`;
      const meta = document.createElement("div");
      meta.className = "meta";
      meta.textContent = `${it.gpu} · target ${fmt(it.target_fps)} FPS · ${clock(it.duration_s)}`;
      left.append(title, meta);
      const fps = document.createElement("span");
      fps.className = "num";
      fps.textContent = it.avg_fps == null ? "– FPS" : `${fmt(it.avg_fps)} FPS`;
      const pw = document.createElement("span");
      pw.className = "num";
      pw.textContent = it.avg_power_w == null ? "– W" : `${fmt(it.avg_power_w)} W avg`;
      const pill = document.createElement("span");
      pill.className = "pill" + (it.savings_pct == null || it.savings_pct < 5 ? " none" : "");
      pill.textContent = it.savings_pct == null ? "no FPS" : it.savings_pct < 5 ? "efficient" : `−${fmt(it.savings_pct)}%`;
      pill.title = "Estimated power saving at the target frame rate";
      const del = document.createElement("button");
      del.className = "del";
      del.title = "Delete session";
      del.setAttribute("aria-label", "Delete session");
      del.textContent = "✕";
      del.onclick = async (ev) => {
        ev.stopPropagation();
        if (!confirmDelete(del)) return;
        try { await invoke("delete_session", { id: it.id }); loadHistory(); } catch (e) { toast(errText(e), true); }
      };
      const pick = document.createElement("input");
      pick.type = "checkbox";
      pick.className = "pick";
      pick.setAttribute("aria-label", "Select for comparison");
      pick.checked = state.selected.includes(it.id);
      pick.onclick = (ev) => ev.stopPropagation();
      pick.onchange = () => togglePick(it.id, pick.checked);
      row.append(pick, left, fps, pw, pill, del);
      const open = async () => {
        try { openResults(await invoke("load_session", { id: it.id })); } catch (e) { toast(errText(e), true); }
      };
      row.onclick = open;
      row.onkeydown = (ev) => { if (ev.key === "Enter") open(); };
      box.append(row);
    }
  }

  /* ---------- compare ---------- */
  function togglePick(id, on) {
    state.selected = state.selected.filter((x) => x !== id);
    if (on) state.selected.push(id);
    // Keep the two most recent picks.
    if (state.selected.length > 2) state.selected.shift();
    document.querySelectorAll("#history-list .pick").forEach((cb, i) => {
      const id2 = cb.closest(".row").dataset.id;
      cb.checked = state.selected.includes(id2);
    });
    $("btn-compare").disabled = state.selected.length !== 2;
  }

  const minutes = (s) => (s.duration_s || 0) / 60;
  const lowsOf = (s) => s.pacing && (s.pacing.near_target || s.pacing.all);
  // [label, getter, decimals, unit, direction] — direction: -1 lower is better, 1 higher is better, 0 neutral.
  const METRICS = [
    ["Average power", (s) => s.avg_power_w, 0, "W", -1],
    ["Energy per minute", (s) => (s.energy_wh != null && minutes(s) > 0 ? s.energy_wh / minutes(s) : null), 2, "Wh", -1],
    ["Average FPS", (s) => s.avg_fps, 0, "", 0],
    ["1% low", (s) => lowsOf(s) && lowsOf(s).low1_fps, 0, "FPS", 1],
    ["Stutters per minute", (s) => lowsOf(s) && lowsOf(s).stutters_per_min, 1, "", -1],
    ["Efficiency (useful FPS per watt)", (s) => s.fps_per_watt, 2, "FPS/W", 1],
    ["Average temperature", (s) => s.avg_temp_c, 0, "°C", -1],
  ];

  async function openCompare() {
    if (state.selected.length !== 2) return;
    let a, b;
    try {
      [a, b] = await Promise.all(state.selected.map((id) => invoke("load_session", { id })));
    } catch (e) { toast(errText(e), true); return; }
    // Oldest first, so the difference reads "second against first".
    if (sessionDate(a.id) > sessionDate(b.id)) [a, b] = [b, a];
    const table = $("compare-table");
    table.replaceChildren();
    const cell = (tag, text, cls) => { const c = document.createElement(tag); if (cls) c.className = cls; c.textContent = text; return c; };
    const head = document.createElement("tr");
    head.append(cell("th", ""));
    for (const x of [a, b]) {
      const th = document.createElement("th");
      const d = sessionDate(x.id);
      th.append(cell("span", `${d.toLocaleDateString()} ${d.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })}`, "when"),
        `${x.summary.eco ? "Eco mode" : x.summary.performance ? "Performance mode" : "Measuring only"} · target ${fmt(x.summary.target_fps)} FPS · ${clock(x.summary.duration_s)}`);
      head.append(th);
    }
    head.append(cell("th", "Difference"));
    table.append(head);
    for (const [label, get, dec, unit, dir] of METRICS) {
      const va = get(a.summary), vb = get(b.summary);
      const tr = document.createElement("tr");
      tr.append(cell("td", label), cell("td", va == null ? "–" : `${fmt(va, dec)} ${unit}`.trim(), "v"),
        cell("td", vb == null ? "–" : `${fmt(vb, dec)} ${unit}`.trim(), "v"));
      let cls = "flat", text = "–";
      if (va != null && vb != null) {
        const diff = vb - va;
        const pct = va !== 0 ? (diff / Math.abs(va)) * 100 : null;
        const sign = diff > 0 ? "+" : diff < 0 ? "−" : "±";
        text = `${sign}${fmt(Math.abs(diff), dec)} ${unit}`.trim() + (pct != null && Math.abs(pct) >= 0.5 ? ` (${sign}${fmt(Math.abs(pct))}%)` : "");
        const tiny = pct != null ? Math.abs(pct) < 2 : Math.abs(diff) < 1e-9;
        cls = dir === 0 || tiny ? "flat" : (diff * dir > 0 ? "good" : "bad");
      }
      tr.append(cell("td", text, `delta ${cls}`));
      table.append(tr);
    }
    const notes = [];
    if (a.summary.target_fps !== b.summary.target_fps) notes.push("The sessions use different FPS targets.");
    if (a.summary.gpu && b.summary.gpu && a.summary.gpu.name !== b.summary.gpu.name) notes.push("The sessions were recorded on different GPUs.");
    if (a.summary.top_app && b.summary.top_app && a.summary.top_app !== b.summary.top_app) notes.push(`Different games were running (${a.summary.top_app} and ${b.summary.top_app}).`);
    $("compare-note").hidden = !notes.length;
    $("compare-note").textContent = notes.length ? `${notes.join(" ")} Compare with care.` : "";
    show("compare");
  }

  /* Two-click delete without a blocking dialog: first click arms, second deletes. */
  function confirmDelete(btn) {
    if (btn.dataset.armed) return true;
    btn.dataset.armed = "1";
    btn.textContent = "Delete?";
    btn.style.width = "auto";
    setTimeout(() => { delete btn.dataset.armed; btn.textContent = "✕"; }, 3000);
    return false;
  }

  /* ---------- wiring ---------- */
  document.querySelectorAll(".tab").forEach((b) => (b.onclick = () => show(b.dataset.nav)));
  $("btn-start").onclick = () => startSession(false);
  $("btn-demo").onclick = () => startSession(true);
  $("btn-stop").onclick = stopSession;
  $("btn-new").onclick = () => show("home");
  $("btn-export").onclick = exportReport;
  document.querySelectorAll("#mode-seg button").forEach((b) => {
    b.onclick = () => {
      const mode = b.dataset.mode;
      if (mode === state.mode) return;
      if (mode === "measure") setMode("measure"); else askMode(mode);
    };
  });
  $("eco-cancel").onclick = () => { $("eco-modal").hidden = true; pendingMode = null; };
  $("eco-confirm").onclick = () => { $("eco-modal").hidden = true; if (pendingMode) setMode(pendingMode); pendingMode = null; };
  document.addEventListener("keydown", (e) => { if (e.key === "Escape" && !$("eco-modal").hidden) $("eco-cancel").onclick(); });
  $("btn-eco-off").onclick = ecoOff;
  $("btn-compare").onclick = openCompare;
  $("btn-compare-back").onclick = () => show("history");
  $("btn-folder").onclick = () => invoke("open_sessions_folder").catch((e) => toast(errText(e), true));

  renderChips();
  setMode("measure");
  loadStatus().then(() => show("home"));
  detectRefreshHz().then((hz) => {
    if (!hz) return;
    state.monitorHz = hz;
    if (!state.picked) state.target = hz;
    renderChips();
  });
})();
