/* Overwatt report renderer.
 * Shared by the desktop app and by exported standalone HTML reports.
 * Pure DOM + SVG, no dependencies, no network. */
(function (global) {
  "use strict";

  const SVG = "http://www.w3.org/2000/svg";

  function el(tag, attrs, ...children) {
    const node = document.createElement(tag);
    for (const [k, v] of Object.entries(attrs || {})) {
      if (v == null) continue;
      if (k === "class") node.className = v;
      else if (k === "text") node.textContent = v;
      else node.setAttribute(k, v);
    }
    for (const c of children.flat()) if (c != null) node.append(c);
    return node;
  }

  function svg(tag, attrs) {
    const node = document.createElementNS(SVG, tag);
    for (const [k, v] of Object.entries(attrs || {})) node.setAttribute(k, v);
    return node;
  }

  const fmt = (v, dec = 0) =>
    v == null || !isFinite(v) ? "–" : Number(v).toLocaleString("en-US", { minimumFractionDigits: dec, maximumFractionDigits: dec });

  function niceTicks(lo, hi, count = 5) {
    if (hi <= lo) hi = lo + 1;
    const raw = (hi - lo) / Math.max(count - 1, 1);
    const mag = Math.pow(10, Math.floor(Math.log10(raw)));
    const step = [1, 2, 2.5, 5, 10].map((m) => m * mag).find((s) => s >= raw);
    const start = Math.floor(lo / step) * step;
    const end = Math.ceil(hi / step) * step;
    const n = Math.round((end - start) / step);
    return Array.from({ length: n + 1 }, (_, i) => +(start + i * step).toFixed(10));
  }

  /* Push labels apart vertically so each pair is at least `gap` px away, within [lo, hi]. */
  function spreadLabels(labels, gap, lo, hi) {
    labels.sort((a, b) => a.y - b.y);
    for (let i = 1; i < labels.length; i++) labels[i].y = Math.max(labels[i].y, labels[i - 1].y + gap);
    const over = labels.length ? labels[labels.length - 1].y - hi : 0;
    if (over > 0) for (const lb of labels) lb.y -= over;
    for (let i = labels.length - 2; i >= 0; i--) labels[i].y = Math.min(labels[i].y, labels[i + 1].y - gap);
    if (labels.length && labels[0].y < lo) {
      const shift = lo - labels[0].y;
      for (const lb of labels) lb.y += shift;
    }
  }

  /* Line chart with one y-axis, recessive grid, end labels and a hover crosshair. */
  function lineChart({ title, unit, series, ref, yMin = 0, yMax = null }) {
    const W = 760, H = 230, L = 44, R = 104, T = 14, B = 30;
    const pw = W - L - R, ph = H - T - B;
    const values = series.flatMap((s) => s.points.map((p) => p[1]).filter((v) => v != null));
    if (ref) values.push(ref.value);
    const times = series.flatMap((s) => s.points.map((p) => p[0]));
    const fig = el("figure", { class: "ow-chart" });
    const cap = el("figcaption", {}, el("span", { text: title }), el("span", { class: "ow-unit", text: ` (${unit})` }));
    fig.append(cap);
    if (!values.length || !times.length) {
      fig.append(el("p", { class: "ow-muted", text: "No data recorded for this metric." }));
      return fig;
    }
    if (series.length > 1) {
      fig.append(
        el("ul", { class: "ow-legend" },
          series.map((s) => el("li", {}, el("span", { class: "ow-swatch" + (s.dashed ? " dashed" : ""), style: `--c:${s.color}` }), s.name)))
      );
    }
    const lo = yMin != null ? yMin : Math.min(...values);
    const hi = yMax != null ? yMax : Math.max(...values) * 1.05;
    const ticks = niceTicks(lo, hi);
    const y0 = ticks[0], y1 = ticks[ticks.length - 1];
    const t0 = Math.min(...times), t1 = Math.max(...times) || 1;
    const sx = (t) => L + ((t - t0) / (t1 - t0 || 1)) * pw;
    const sy = (v) => T + ph - ((v - y0) / (y1 - y0 || 1)) * ph;

    const root = svg("svg", { viewBox: `0 0 ${W} ${H}`, role: "img", "aria-label": title });
    for (const tv of ticks) {
      root.append(svg("line", { class: "ow-grid", x1: L, x2: L + pw, y1: sy(tv), y2: sy(tv) }));
      const tx = svg("text", { class: "ow-tick", x: L - 8, y: sy(tv) + 4, "text-anchor": "end" });
      tx.textContent = fmt(tv, tv % 1 ? 1 : 0);
      root.append(tx);
    }
    for (const tv of niceTicks(t0, t1, 6)) {
      if (tv < t0 || tv > t1) continue;
      const tx = svg("text", { class: "ow-tick", x: sx(tv), y: H - 8, "text-anchor": "middle" });
      tx.textContent = `${fmt(tv)} s`;
      root.append(tx);
    }
    // Right-hand labels (reference line + series ends) are collected first and
    // spread apart afterwards so they never overlap.
    const labels = [];
    if (ref) {
      root.append(svg("line", { class: "ow-ref", x1: L, x2: L + pw, y1: sy(ref.value), y2: sy(ref.value) }));
      labels.push({ text: ref.label, y: sy(ref.value) + 4, cls: "ow-ref-label" });
    }
    for (const s of series) {
      let d = "", pen = false;
      for (const [t, v] of s.points) {
        if (v == null) { pen = false; continue; }
        d += `${pen ? "L" : "M"}${sx(t).toFixed(1)},${sy(v).toFixed(1)}`;
        pen = true;
      }
      const path = svg("path", { class: "ow-line", d, style: `stroke:${s.color}` });
      if (s.dashed) path.setAttribute("stroke-dasharray", "6 4");
      root.append(path);
      const last = [...s.points].reverse().find((p) => p[1] != null);
      if (last && series.length > 1) labels.push({ text: s.name, y: sy(last[1]) + 4, cls: "ow-direct" });
    }
    spreadLabels(labels, 14, T + 4, T + ph + 4);
    for (const lb of labels) {
      const tx = svg("text", { class: lb.cls, x: L + pw + 6, y: lb.y });
      tx.textContent = lb.text;
      root.append(tx);
    }
    const cross = svg("line", { class: "ow-cross", x1: 0, x2: 0, y1: T, y2: T + ph });
    const hit = svg("rect", { class: "ow-hit", x: L, y: T, width: pw, height: ph });
    root.append(cross, hit);
    const plot = el("div", { class: "ow-plot" }, root);
    const tip = el("div", { class: "ow-tip", hidden: "" });
    plot.append(tip);
    fig.append(plot);

    const base = series[0].points;
    hit.addEventListener("mousemove", (e) => {
      const box = root.getBoundingClientRect(), k = W / box.width;
      const t = t0 + (((e.clientX - box.left) * k - L) / pw) * (t1 - t0);
      let best = 0;
      base.forEach((p, i) => { if (Math.abs(p[0] - t) < Math.abs(base[best][0] - t)) best = i; });
      const px = sx(base[best][0]);
      cross.setAttribute("x1", px); cross.setAttribute("x2", px); cross.style.opacity = 1;
      tip.replaceChildren(
        el("div", {}, el("b", { text: `${fmt(base[best][0])} s` })),
        ...series.map((s) => el("div", { class: "ow-tip-row" },
          el("span", { class: "ow-dot", style: `--c:${s.color}` }),
          `${s.name}: `, el("b", { text: fmt(s.points[best] && s.points[best][1], unit === "FPS/W" ? 2 : 0) }), ` ${unit}`))
      );
      tip.hidden = false;
      const left = px / k + 12, room = box.width - tip.offsetWidth - 4;
      tip.style.left = Math.min(left, room) + "px";
    });
    hit.addEventListener("mouseleave", () => { tip.hidden = true; cross.style.opacity = 0; });
    return fig;
  }

  /* A specific title per finding code; the severity label is the fallback. */
  const TITLES = {
    "eco-applied": "Eco mode",
    "power-headroom": "Power headroom",
    "frame-cap": "Frame cap",
    "performance-applied": "Performance mode",
    "cpu-bound": "Limited by the processor",
    "power-limited": "Held back by the power limit",
    "thermal-throttle": "Slowing down from heat",
    "pcie-link": "PCIe link",
    "gpu-bound": "GPU at its limit",
    "uncapped-fps": "Uncapped frame rate",
    stutter: "Stutters",
    "high-idle-power": "High idle power",
    "no-headroom": "Already efficient",
    "at-power-floor": "Power limit at its floor",
    "no-fps-data": "No frame-rate data",
    hot: "High temperature",
    "vram-pressure": "VRAM pressure",
  };

  const STATUS = {
    opportunity: ["good", "↓", "Saving opportunity"],
    warning: ["warn", "!", "Worth checking"],
    info: ["info", "i", "Note"],
  };

  function series(samples, key) {
    return samples.map((s) => [s.t, typeof s[key] === "number" ? s[key] : null]);
  }

  /* Render a full report for {summary, samples} into `root`. */
  function renderReport(root, session) {
    const s = session.summary, samples = session.samples || [];
    const target = s.target_fps || 60;
    const demo = s.gpu && s.gpu.driver === "demo";
    root.replaceChildren();
    root.classList.add("ow-report");

    if (demo) {
      root.append(el("p", { class: "ow-demo" }, el("b", { text: "Simulated data. " }),
        "This session comes from demo mode and does not describe a real GPU."));
    }

    // Hero
    const pct = s.est_savings_pct, watts = s.est_savings_w;
    const hero = el("section", { class: "ow-hero" });
    // Split by what is measured, never by guessing what the game was showing:
    // "near" = below twice the target FPS, "above" = at or above it.
    const threshold = target * 2;
    const withPower = samples.filter((x) => x.fps != null && x.power_w != null);
    const near = withPower.filter((x) => x.fps < threshold);
    const above = withPower.filter((x) => x.fps >= threshold);
    const avg = (rows, k) => rows.reduce((t, x) => t + x[k], 0) / rows.length;
    const ecoAbove = above.filter((x) => x.power_limit_w != null);
    const ecoRows = withPower.filter((x) => x.power_limit_w != null);
    const lows = s.pacing && (s.pacing.near_target || s.pacing.all);
    if (s.eco && ecoRows.length && near.length) {
      // Eco sessions show what was measured with eco on; no guessed counterfactual.
      const parts = [el("b", { text: `Near your target, the GPU drew ${fmt(avg(near, "power_w"))} W ` }),
        `at ${fmt(avg(near, "fps"))} FPS` + (lows ? ` (1% low ${fmt(lows.low1_fps)} FPS). ` : ". ")];
      if (ecoAbove.length) {
        parts.push(`When the frame rate ran above ${fmt(threshold)} FPS (often menus or loading screens), eco mode held the card at ` +
          `${fmt(avg(ecoAbove, "power_w"))} W with a ${fmt(avg(ecoAbove, "power_limit_w"))} W limit, instead of up to ${fmt(s.eco.ceiling_w)} W. `);
      }
      parts.push(el("b", { text: "The original limit is back now." }));
      hero.append(el("div", { class: "ow-big", text: `${fmt(avg(near, "power_w"))} W` }), el("p", {}, ...parts));
    } else if (s.eco && ecoRows.length) {
      hero.append(el("div", { class: "ow-big", text: `${fmt(avg(ecoRows, "power_w"))} W` }),
        el("p", {}, el("b", { text: "Average draw while eco mode was limiting power, " }),
          `with a ${fmt(avg(ecoRows, "power_limit_w"))} W limit instead of ${fmt(s.eco.ceiling_w)} W. `,
          el("b", { text: "The original limit is back now." })));
    } else if (pct == null) {
      hero.append(el("div", { class: "ow-big muted", text: "–" }),
        el("p", {}, el("b", { text: "No frame-rate data in this session. " }),
          "Savings are estimated from FPS, which needs administrator rights and a running game."));
    } else if (pct < 5) {
      hero.append(el("div", { class: "ow-big ok", text: "✓" }),
        el("p", {}, el("b", { text: "Your GPU is already efficient here. " }),
          `It works close to what ${fmt(target)} FPS requires, so there is little to save.`));
    } else {
      const yearly = (watts || 0) * 2 * 365 / 1000;
      hero.append(el("div", { class: "ow-big", text: `−${fmt(pct)}%` }),
        el("p", {}, el("b", { text: `About ${fmt(watts)} W less while gaming, ` }),
          `keeping ${fmt(target)} FPS. At two hours of play a day that is roughly `,
          el("b", { text: `${fmt(yearly)} kWh per year` }), ", plus a cooler, quieter GPU."));
    }
    root.append(hero);

    const tiles = [
      ["Average power", fmt(s.avg_power_w), "W"],
      ["Peak power", fmt(s.max_power_w), "W"],
      ["Energy used", fmt(s.energy_wh, 2), "Wh"],
      ["Efficiency", fmt(s.fps_per_watt, 2), "FPS/W"],
      ["Average FPS", fmt(s.avg_fps), ""],
      ["1% low", fmt(lows && lows.low1_fps), "FPS"],
      ["Stutters", fmt(lows && lows.stutters_per_min, 1), "/min"],
      ["Idle draw", fmt(s.idle_median_power_w), "W"],
    ];
    root.append(el("div", { class: "ow-tiles" },
      tiles.map(([k, v, u]) => el("div", { class: "ow-tile" },
        el("div", { class: "ow-k", text: k }),
        el("div", { class: "ow-v" }, v, u && v !== "–" ? el("small", { text: ` ${u}` }) : null)))));

    root.append(el("h3", { text: "Findings" }));
    const findings = s.findings || [];
    if (!findings.length) root.append(el("p", { class: "ow-muted", text: "Nothing unusual was detected." }));
    else root.append(el("ul", { class: "ow-findings" }, findings.map((f) => {
      const [cls, icon, fallback] = STATUS[f.severity] || STATUS.info;
      const label = TITLES[f.code] || fallback;
      return el("li", { class: "ow-finding" }, el("span", { class: `ow-icon ${cls}`, "aria-hidden": "true", text: icon }),
        el("div", {}, el("b", { text: label }), el("span", { text: f.message })));
    })));

    root.append(el("h3", { text: "Session timeline" }));
    const minLimit = s.gpu && s.gpu.min_power_limit_w;
    root.append(
      lineChart({
        title: "Power draw", unit: "W",
        series: [
          { name: "Measured", points: series(samples, "power_w"), color: "var(--ow-s1)" },
          { name: "Needed", points: series(samples, "est_cap_w"), color: "var(--ow-s2)", dashed: true },
        ].concat(samples.some((x) => x.power_limit_w != null)
          ? [{ name: "Eco limit", points: series(samples, "power_limit_w"), color: "var(--ow-good)", dashed: true }]
          : []),
        ref: minLimit ? { value: minLimit, label: "Driver min" } : null,
      }),
      el("p", { class: "ow-note", text: "The gap between the two lines is power spent on frames above your target." }),
      lineChart({
        title: "Frame rate", unit: "FPS",
        series: [{ name: "FPS", points: series(samples, "fps"), color: "var(--ow-s1)" }].concat(
          samples.some((x) => x.frame_p99_ms)
            ? [{ name: "1% low", points: samples.map((x) => [x.t, x.frame_p99_ms ? 1000 / x.frame_p99_ms : null]), color: "var(--ow-s2)", dashed: true }]
            : []),
        ref: { value: target, label: `Target ${fmt(target)}` },
      }),
      lineChart({ title: "GPU utilisation", unit: "%", series: [{ name: "Utilisation", points: series(samples, "gpu_util_pct"), color: "var(--ow-s1)" }], yMax: 100 }),
      lineChart({ title: "Temperature", unit: "°C", series: [{ name: "Temperature", points: series(samples, "temp_c"), color: "var(--ow-s1)" }], yMin: null })
    );

    root.append(el("p", { class: "ow-foot",
      text: `${s.gpu ? s.gpu.name : "GPU"} · ${fmt((s.duration_s || 0) / 60, 1)} min · target ${fmt(target)} FPS · ` +
        "Savings are a conservative estimate: power is assumed to scale linearly with frame rate, with a 10% margin, never below the driver's minimum power limit." }));
  }

  global.OverwattReport = { renderReport, lineChart, fmt, el };
})(window);
