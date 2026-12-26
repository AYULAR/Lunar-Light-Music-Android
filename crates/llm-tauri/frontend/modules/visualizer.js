import { parseHexRgb, rgbToHsl, hslToRgb } from './utils.js';

export const VIZ_BANDS = 48;

export const VIZ_PRESETS = {
  calm: { label: '控えめ', vizSensitivity: 0.85, vizResponse: 25, vizContrast: 1.05, vizCeiling: 0.85 },
  standard: { label: '標準', vizSensitivity: 1.15, vizResponse: 65, vizContrast: 1.15, vizCeiling: 1.0 },
  aggressive: { label: '激しい', vizSensitivity: 2.2, vizResponse: 92, vizContrast: 1.05, vizCeiling: 1.35 }
};

export function vizResample(src, count = VIZ_BANDS) {
  const out = new Float32Array(count);
  if (!src || !src.length) return out;
  if (count === 1) { out[0] = Number(src[0]) || 0; return out; }
  for (let i = 0; i < count; i++) {
    const pos = (i / (count - 1)) * (src.length - 1);
    const lo = Math.floor(pos);
    const hi = Math.min(src.length - 1, lo + 1);
    out[i] = src[lo] + (src[hi] - src[lo]) * (pos - lo);
  }
  return out;
}

export function stepVizAutosens(current, overshoot, hasSignal, sensInit, framerateMod) {
  const cur = Number.isFinite(current) ? current : 1;
  if (!hasSignal) {
    return { autosens: Math.max(0.02, Math.min(12, cur)), sensInit: !!sensInit };
  }
  const fMod = Number.isFinite(framerateMod) ? framerateMod : 1;
  let nextSensInit = !!sensInit;
  let next;
  if (overshoot) {
    next = cur * (1 - 0.02 * fMod);
    nextSensInit = false;
  } else {
    next = cur * (1 + (nextSensInit ? 0.06 : 0.001) * fMod);
  }
  return {
    autosens: Math.max(0.02, Math.min(12, next)),
    sensInit: nextSensInit
  };
}

export function createVisualizer({ canvas, getExpanded, getAccentRgb, getSidebarEl, getToolbarEl, artGlowEl, onFrame }) {
  const ctx = canvas ? canvas.getContext('2d') : null;
  let visualizerSetting = true;
  let reduceMotionSetting = false;
  let lowPowerSetting = false;
  let isPlaying = false;
  let isDecaying = false;
  let cachedLeft = 0;
  let cachedTop = 0;
  let cachedGradKey = '';
  let cachedGrad = null;
  let cachedFloorGrad = null;
  let cachedCrestGrad = null;
  let cachedRgbKey = '';
  let cachedPartsRgb = [167, 139, 250];
  let cachedHsl = [258, 0.9, 0.76];
  let lastDrawAt = 0;
  let vizTarget = { bass: 0, level: 0 };
  let vizBarWidthRatio = 0.66;
  let vizBarMaxH = 0.26;
  let vizBarCount = 64;
  let vizSensitivity = 1.15;
  let vizResponse = 65;
  let vizContrast = 1.15;
  let vizCeiling = 1.0;
  let vizColorMode = 'accent';
  let vizStyle = 'bars';
  let vizCustomColor = [192, 95, 142];
  const vizSamples = [];
  let vizCurrent = { bass: 0, level: 0 };
  let vizRaf = null;
  let vizTimer = 0;
  let vizFps = 60; // Only the mobile setting lowers this; desktop paces itself in vizLoop.
  let vizLastT = 0;
  const vizBandCurrent = new Float32Array(VIZ_BANDS);
  const vizSmooth = new Float32Array(VIZ_BANDS);
  const vizSpatial = new Float32Array(VIZ_BANDS);
  // cava core state (cavacore.c): gravity fall, integral memory, peak.
  const vizMem = new Float32Array(VIZ_BANDS);
  const vizPeak = new Float32Array(VIZ_BANDS);
  const vizFall = new Float32Array(VIZ_BANDS);
  const vizPrevOut = new Float32Array(VIZ_BANDS);
  let vizAutosens = 1;
  let vizSensInit = true;
  const vizParticles = [];
  let vizCanvasW = 0;
  let vizCanvasH = 0;
  let wavePresence = 0;
  let cachedWaveGrads = null;
  let cachedWaveKey = '';
  const isMobileUi = () => typeof document !== 'undefined' && document.body.classList.contains('is-mobile');

  function setVizVars(bass, level) {
    if (!artGlowEl) return;
    if (bass > 0.001 || level > 0.001) {
      artGlowEl.style.transform = `scale(${(1 + bass * 0.14).toFixed(3)})`;
      artGlowEl.style.opacity = (0.72 + Math.min(0.28, bass * 0.35)).toFixed(3);
    } else {
      artGlowEl.style.transform = '';
      artGlowEl.style.opacity = '';
    }
  }

  function clearVizBuffers() {
    vizBandCurrent.fill(0);
    vizSmooth.fill(0);
    vizSpatial.fill(0);
    vizMem.fill(0);
    vizPeak.fill(0);
    vizFall.fill(0);
    vizPrevOut.fill(0);
    vizSpatial.fill(0);
    vizSamples.length = 0;
    vizTarget = { bass: 0, level: 0 };
    vizCurrent = { bass: 0, level: 0 };
    wavePresence = 0;
    setVizVars(0, 0);
  }

  function updateLayout() {
    if (!canvas || typeof window === 'undefined') return;
    const isMobile = typeof document !== 'undefined' && document.body.classList.contains('is-mobile');
    let left = 0;
    let top = 0;
    let cssW = Math.max(1, Math.round(window.innerWidth));
    let cssH = Math.max(1, Math.round(window.innerHeight));
    if (!isMobile) {
      const sideEl = getSidebarEl ? getSidebarEl() : null;
      const toolbarEl = getToolbarEl ? getToolbarEl() : null;
      left = Math.max(0, Math.round(sideEl ? sideEl.getBoundingClientRect().right : 0));
      top = Math.max(0, Math.round(toolbarEl ? toolbarEl.getBoundingClientRect().bottom : 0));
      cssW = Math.max(1, Math.round(window.innerWidth - left));
      cssH = Math.max(1, Math.round(window.innerHeight - top));
    } else if (vizStyle === 'wave') {
      // The mobile wave only lives along the bottom edge; don't clear and composite the rest.
      top = Math.round(cssH * 0.72);
      cssH -= top;
    }
    if (canvas.style) {
      canvas.style.left = `${left}px`;
      canvas.style.top = `${top}px`;
      canvas.style.width = `${cssW}px`;
      canvas.style.height = `${cssH}px`;
    }
    // Mobile draws in half-size logical units, but at the screen's pixel density so edges stay sharp.
    const density = isMobile ? Math.min(3, window.devicePixelRatio || 1) : 1;
    const backingW = Math.max(1, Math.round(cssW * density));
    const backingH = Math.max(1, Math.round(cssH * density));
    const sizeChanged = canvas.width !== backingW || canvas.height !== backingH;
    const offsetChanged = left !== cachedLeft || top !== cachedTop;
    // Desktop caps the backing store at DPR 1: soft blurred glow bars need no supersampling.
    vizCanvasW = isMobile ? Math.max(1, Math.round(cssW * 0.5)) : cssW;
    vizCanvasH = isMobile ? Math.max(1, Math.round(cssH * 0.5)) : cssH;
    cachedLeft = left;
    cachedTop = top;
    if (sizeChanged) {
      canvas.width = backingW;
      canvas.height = backingH;
      // Resizing resets the context, so the logical-to-device scale is set again here.
      if (isMobile && ctx) ctx.setTransform(backingW / vizCanvasW, 0, 0, backingH / vizCanvasH, 0, 0);
    }
    if (sizeChanged || offsetChanged) {
      cachedGradKey = '';
    }
  }

  if (typeof window !== 'undefined') {
    window.addEventListener('resize', updateLayout);
  }
  if (typeof document !== 'undefined') {
    document.addEventListener('visibilitychange', () => syncVizState());
  }

  function buildPaletteCache(gradKey, availW, maxH, isLight, isGaming, baseHue, baseSat, baseLight, partsRgb) {
    const gBot = isGaming
      ? hslToRgb(baseHue, 1, 0.5)
      : hslToRgb(baseHue, Math.min(1, Math.max(baseSat * 1.25, 0.48)), isLight ? Math.max(0.32, baseLight * 0.52) : baseLight * 0.55);
    const gMid = isGaming
      ? hslToRgb(baseHue + 45, 1, 0.55)
      : hslToRgb(baseHue, Math.min(1, Math.max(baseSat * 1.15, 0.42)), isLight ? Math.min(0.62, baseLight * 0.95) : Math.min(0.72, baseLight * 1.05));
    const gTop = isGaming
      ? hslToRgb(baseHue + 90, 1, 0.68)
      : hslToRgb(baseHue + 38, Math.min(1, Math.max(baseSat, 0.4)), isLight ? Math.min(0.76, baseLight + 0.14) : Math.min(0.84, baseLight + 0.24));

    const grad = ctx.createLinearGradient(0, vizCanvasH, 0, vizCanvasH - maxH);
    grad.addColorStop(0, `rgba(${gBot[0]}, ${gBot[1]}, ${gBot[2]}, ${isGaming ? '.95' : isLight ? '.82' : '.90'})`);
    grad.addColorStop(0.55, `rgba(${gMid[0]}, ${gMid[1]}, ${gMid[2]}, ${isGaming ? '.78' : isLight ? '.58' : '.62'})`);
    grad.addColorStop(1, `rgba(${gTop[0]}, ${gTop[1]}, ${gTop[2]}, ${isGaming ? '.58' : isLight ? '.42' : '.46'})`);

    const floorH = Math.round(vizCanvasH * 0.18);
    const floorGrad = ctx.createLinearGradient(0, vizCanvasH, 0, vizCanvasH - floorH);
    floorGrad.addColorStop(0, `rgba(${partsRgb[0]}, ${partsRgb[1]}, ${partsRgb[2]}, ${isLight ? '.26' : '.30'})`);
    floorGrad.addColorStop(0.55, `rgba(${partsRgb[0]}, ${partsRgb[1]}, ${partsRgb[2]}, ${isLight ? '.09' : '.11'})`);
    floorGrad.addColorStop(1, `rgba(${partsRgb[0]}, ${partsRgb[1]}, ${partsRgb[2]}, 0)`);

    const crestGrad = ctx.createLinearGradient(0, 0, availW, 0);
    const cA = hslToRgb(baseHue, Math.min(1, Math.max(baseSat * 1.2, 0.45)), isLight ? Math.min(0.62, baseLight) : Math.min(0.78, baseLight * 1.08));
    const cB = hslToRgb(baseHue + 55, Math.min(1, Math.max(baseSat * 1.15, 0.45)), isLight ? 0.52 : 0.62);
    const cC = hslToRgb(baseHue + 110, Math.min(1, Math.max(baseSat * 1.1, 0.45)), isLight ? Math.min(0.68, baseLight + 0.1) : Math.min(0.84, baseLight + 0.18));
    crestGrad.addColorStop(0, `rgba(${cA[0]}, ${cA[1]}, ${cA[2]}, .90)`);
    crestGrad.addColorStop(0.55, `rgba(${cB[0]}, ${cB[1]}, ${cB[2]}, .84)`);
    crestGrad.addColorStop(1, `rgba(${cC[0]}, ${cC[1]}, ${cC[2]}, .78)`);

    cachedGrad = grad;
    cachedFloorGrad = floorGrad;
    cachedCrestGrad = crestGrad;
    cachedGradKey = gradKey;
  }

  // Mobile wave: three calm swells for treble (back), mids and bass (front). Each is
  // mirrored around the center, so the energy sits mid-screen instead of piling up on
  // the left, and each one visibly follows its own part of the music.
  const WAVE_LAYERS = [
    { lo: 26, hi: 47, base: 0.31, amp: 0.46, alpha: 0.20, hue: 34, speed: 0.00042 },
    { lo: 9, hi: 25, base: 0.24, amp: 0.42, alpha: 0.30, hue: 17, speed: -0.00055 },
    { lo: 0, hi: 8, base: 0.16, amp: 0.38, alpha: 0.46, hue: 0, speed: 0.0007 }
  ];
  const WAVE_POINTS = 13;
  const waveY = new Float32Array(WAVE_POINTS);
  const waveV = new Float32Array(WAVE_POINTS);

  function drawMobileWave(now, dt, partsRgb, hsl, colorKey) {
    const w = vizCanvasW, h = vizCanvasH;
    wavePresence += ((isPlaying ? 1 : 0) - wavePresence) * (1 - Math.exp(-dt / 260));
    const key = `${w}:${h}:${colorKey}`;
    if (cachedWaveKey !== key) {
      cachedWaveKey = key;
      cachedWaveGrads = WAVE_LAYERS.map((layer) => {
        const c = layer.hue ? hslToRgb(hsl[0] + layer.hue, hsl[1], hsl[2]).map(Math.round) : partsRgb;
        const g = ctx.createLinearGradient(0, 0, 0, h);
        g.addColorStop(0, `rgba(${c.join(', ')}, ${layer.alpha})`);
        g.addColorStop(0.7, `rgba(${c.join(', ')}, ${layer.alpha * 0.7})`);
        g.addColorStop(1, `rgba(${c.join(', ')}, ${layer.alpha * 0.25})`);
        return g;
      });
    }
    const heightScale = Math.min(1.5, vizBarMaxH / 0.26);
    const step = w / (WAVE_POINTS - 1);
    for (let l = 0; l < WAVE_LAYERS.length; l++) {
      const layer = WAVE_LAYERS[l];
      for (let i = 0; i < WAVE_POINTS; i++) {
        const d = Math.abs(i / (WAVE_POINTS - 1) - 0.5) * 2;
        const pos = layer.lo + d * (layer.hi - layer.lo);
        const lo = Math.floor(pos);
        waveV[i] = vizSpatial[lo] + (vizSpatial[Math.min(VIZ_BANDS - 1, lo + 1)] - vizSpatial[lo]) * (pos - lo);
      }
      for (let i = 0; i < WAVE_POINTS; i++) {
        const d = Math.abs(i / (WAVE_POINTS - 1) - 0.5) * 2;
        // Neighbors are blended so single bands swell instead of spiking.
        const v = 0.5 * waveV[i] + 0.25 * (waveV[Math.max(0, i - 1)] + waveV[Math.min(WAVE_POINTS - 1, i + 1)]);
        const swell = 0.045 * Math.sin(now * layer.speed + i * 0.85 + l * 2.1);
        const lift = layer.base + swell + layer.amp * Math.min(1, v) * (0.4 + 0.6 * Math.cos(d * Math.PI / 2)) * heightScale;
        waveY[i] = h - Math.min(0.97, lift * wavePresence) * h;
      }
      ctx.beginPath();
      ctx.moveTo(0, waveY[0]);
      for (let i = 0; i < WAVE_POINTS - 1; i++) {
        const before = waveY[Math.max(0, i - 1)], a = waveY[i], b = waveY[i + 1], after = waveY[Math.min(WAVE_POINTS - 1, i + 2)];
        ctx.bezierCurveTo((i + 1 / 3) * step, a + (b - before) / 6, (i + 2 / 3) * step, b - (after - a) / 6, (i + 1) * step, b);
      }
      ctx.lineTo(w, h);
      ctx.lineTo(0, h);
      ctx.closePath();
      ctx.fillStyle = cachedWaveGrads[l];
      ctx.fill();
    }
  }

  // Advances the band levels by dt and returns the highest one.
  function stepBands(dt, now) {
    const resp = vizResponse / 100;
    const fps = Math.max(20, Math.min(120, 1000 / dt));
    const framerateMod = Math.max(0.5, Math.min(2.2, 66 / fps));
    const nr = 0.77;
    const gravityMod = Math.pow(framerateMod, 2.5) * 2 / nr * (0.6 + 1.2 * resp);
    const integralMod = Math.pow(framerateMod, 0.1);
    const clipLevel = (0.75 + 0.35 * vizSensitivity) * vizCeiling;

    let s0 = null, s1 = null, t = 1, span = 1;
    if (isPlaying && vizSamples.length) {
      s1 = vizSamples[vizSamples.length - 1];
      s0 = vizSamples.length > 1 ? vizSamples[vizSamples.length - 2] : s1;
      span = Math.max(8, s1.at - s0.at);
      t = Math.min(1, Math.max(0, (now - s1.at) / span));
    }

    const freshSample = !!(isPlaying && s1 && (now - s1.at) < 400);
    let samplePeak = 0;
    if (freshSample) {
      for (let i = 0; i < s1.bands.length; i++) {
        if (s1.bands[i] > samplePeak) samplePeak = s1.bands[i];
      }
    }
    const hasSignal = freshSample && samplePeak > 0.0005;

    let overshoot = false;
    let bassSum = 0, levelSum = 0, maxSettled = 0;
    for (let i = 0; i < VIZ_BANDS; i++) {
      const rawIn = freshSample ? Math.max(0, s0.bands[i] + (s1.bands[i] - s0.bands[i]) * t) : 0;
      const scaled = Math.pow(rawIn, vizContrast) * vizAutosens;
      let out;
      if (scaled < vizPrevOut[i]) {
        out = vizPeak[i] * (1 - vizFall[i] * vizFall[i] * gravityMod);
        if (out < 0) out = 0;
        vizFall[i] += 0.028 * (dt / 16.667);
      } else {
        vizPeak[i] = scaled;
        vizFall[i] = 0;
        out = scaled;
      }
      vizPrevOut[i] = out;
      out = vizMem[i] * nr / integralMod + out;
      vizMem[i] = out;
      if (out > clipLevel) overshoot = true;
      const clipped = Math.min(vizCeiling, out);
      vizBandCurrent[i] = clipped;
      if (clipped > maxSettled) maxSettled = clipped;
      levelSum += clipped;
      if (i < 4) bassSum += clipped;
    }

    const autosensRes = stepVizAutosens(vizAutosens, overshoot, hasSignal, vizSensInit, framerateMod);
    vizAutosens = autosensRes.autosens;
    vizSensInit = autosensRes.sensInit;

    vizSmooth.set(vizBandCurrent);
    for (let i = 0; i < VIZ_BANDS; i++) {
      const prev = i > 0 ? vizSmooth[i - 1] : vizSmooth[i];
      const cur = vizSmooth[i];
      const next = i < VIZ_BANDS - 1 ? vizSmooth[i + 1] : vizSmooth[i];
      vizSpatial[i] = 0.18 * prev + 0.64 * cur + 0.18 * next;
    }
    vizTarget.bass = Math.min(1, bassSum / 4);
    vizTarget.level = Math.min(1, levelSum / VIZ_BANDS);
    return maxSettled;
  }

  function drawVizCanvas(dtMs) {
    if (!ctx || !vizCanvasW) return false;
    const dt = Math.max(8, dtMs || 16.667);
    const dtSec = dt / 1000;
    const now = performance.now();
    // The levels always advance in ~60fps steps on mobile, so drawing less often
    // changes how smooth the motion is but not how fast the bars rise and fall.
    const steps = vizFps < 60 ? Math.max(1, Math.round(dt / 16.667)) : 1;
    let maxSettled = 0;
    for (let i = steps - 1; i >= 0; i--) maxSettled = stepBands(dt / steps, now - i * (dt / steps));

    const rgb = (getAccentRgb && getAccentRgb()) || '167, 139, 250';
    ctx.clearRect(0, 0, vizCanvasW, vizCanvasH);
    const availW = vizCanvasW;
    const maxH = vizCanvasH * vizBarMaxH;
    const idle = 1 - vizCurrent.level;
    const bars = vizBarCount;
    const slot = availW / bars;
    const bw = Math.max(2, slot * vizBarWidthRatio);
    const isLight = typeof document !== 'undefined' && document.body.classList.contains('light');
    const isGaming = vizColorMode === 'gaming';
    let partsRgb;
    let baseHue, baseSat, baseLight;
    if (isGaming) {
      partsRgb = hslToRgb((now * 0.045) % 360, 0.85, 0.6);
      [baseHue, baseSat, baseLight] = rgbToHsl(partsRgb);
    } else {
      const colorKey = vizColorMode === 'custom' ? vizCustomColor.join(',') : rgb;
      const rgbKey = `${vizColorMode}:${colorKey}`;
      if (cachedRgbKey !== rgbKey) {
        cachedPartsRgb = vizColorMode === 'custom'
          ? vizCustomColor
          : rgb.split(',').map((s) => parseInt(s.trim(), 10) || 0);
        cachedHsl = rgbToHsl(cachedPartsRgb);
        cachedRgbKey = rgbKey;
      }
      partsRgb = cachedPartsRgb;
      [baseHue, baseSat, baseLight] = cachedHsl;
    }
    if (vizStyle === 'wave' && isMobileUi()) {
      const waveKey = isGaming ? `gaming:${Math.floor(now / 120)}` : cachedRgbKey;
      drawMobileWave(now, dt, partsRgb.map(Math.round), [baseHue, baseSat, baseLight], waveKey);
      return isDecaying && maxSettled < 0.003 && wavePresence < 0.01;
    }
    const gradColorKey = vizColorMode === 'custom' ? vizCustomColor.join(',') : rgb;
    const gradKey = `${vizCanvasH}:${vizCanvasW}:${Math.round(maxH)}:${vizColorMode}:${gradColorKey}:${bars}:${isLight ? 1 : 0}:${isGaming ? Math.floor(now / 120) : ''}`;
    if (!cachedGrad || cachedGradKey !== gradKey) {
      buildPaletteCache(gradKey, availW, maxH, isLight, isGaming, baseHue, baseSat, baseLight, partsRgb);
    }

    // Subtle ambient floor glow that breathes with bass
    const floorH = Math.round(vizCanvasH * 0.18);
    if (floorH > 0 && cachedFloorGrad) {
      ctx.save();
      ctx.globalAlpha = Math.min(0.65, (isDecaying ? Math.min(1, maxSettled * 4) : 1) * (0.16 + vizCurrent.bass * 0.45));
      ctx.fillStyle = cachedFloorGrad;
      ctx.fillRect(0, vizCanvasH - floorH, availW, floorH);
      ctx.restore();
    }

    const showBreathe = isPlaying;
    if (vizStyle === 'wave') {
      ctx.fillStyle = cachedGrad;
      const pts = [];
      const ptsBack = [];
      for (let i = 0; i < bars; i++) {
        const breathe = showBreathe ? (0.016 + 0.011 * Math.sin(now * 0.0011 + i * 0.42)) : 0;
        const pos = (i / Math.max(1, bars - 1)) * (VIZ_BANDS - 1);
        const loI = Math.floor(pos);
        const hiI = Math.min(VIZ_BANDS - 1, loI + 1);
        const frac = pos - loI;
        const bandV = vizSpatial[loI] + (vizSpatial[hiI] - vizSpatial[loI]) * frac;
        const v = Math.min(vizCeiling, Math.max(0, bandV) + breathe * idle);
        const x = (availW * i) / Math.max(1, bars - 1);
        pts.push({ x, y: vizCanvasH - Math.max(isDecaying ? 0 : 2, v * maxH) });
        const backI = Math.min(VIZ_BANDS - 1, loI + 2);
        const vBack = Math.min(vizCeiling, Math.max(0, vizSpatial[backI]) * 0.68 + breathe * 0.5 * idle);
        ptsBack.push({ x, y: vizCanvasH - Math.max(0, vBack * maxH) });
      }
      const traceWave = (arr, close) => {
        const p = (idx) => arr[Math.max(0, Math.min(arr.length - 1, idx))];
        ctx.beginPath();
        ctx.moveTo(arr[0].x, arr[0].y);
        for (let i = 0; i < arr.length - 1; i++) {
          const p0 = p(i - 1), p1 = p(i), p2 = p(i + 1), p3 = p(i + 2);
          ctx.bezierCurveTo(
            p1.x + (p2.x - p0.x) / 6, p1.y + (p2.y - p0.y) / 6,
            p2.x - (p3.x - p1.x) / 6, p2.y - (p3.y - p1.y) / 6,
            p2.x, p2.y
          );
        }
        if (close) {
          ctx.lineTo(arr[arr.length - 1].x, vizCanvasH);
          ctx.lineTo(arr[0].x, vizCanvasH);
          ctx.closePath();
        }
      };
      // Secondary softer harmonic wave behind primary
      ctx.save();
      ctx.globalAlpha = 0.28;
      traceWave(ptsBack, true);
      ctx.fill();
      ctx.restore();

      traceWave(pts, true);
      ctx.fill();
      traceWave(pts, false);
      ctx.strokeStyle = cachedCrestGrad;
      ctx.lineWidth = Math.max(1.5, vizCanvasW * 0.0016);
      ctx.lineJoin = 'round';
      ctx.stroke();
    } else {
      const isMobile = typeof document !== 'undefined' && document.body.classList.contains('is-mobile');
      const radius = isMobile ? Math.min(bw * 0.16, 2) : Math.min(bw / 2, 6);
      ctx.fillStyle = cachedGrad;
      ctx.beginPath();
      let hasBars = false;
      for (let i = 0; i < bars; i++) {
        const breathe = showBreathe ? (0.016 + 0.011 * Math.sin(now * 0.0011 + i * 0.42)) : 0;
        const pos = (i / Math.max(1, bars - 1)) * (VIZ_BANDS - 1);
        const loI = Math.floor(pos);
        const hiI = Math.min(VIZ_BANDS - 1, loI + 1);
        const frac = pos - loI;
        const bandV = vizSpatial[loI] + (vizSpatial[hiI] - vizSpatial[loI]) * frac;
        const v = Math.min(vizCeiling, Math.max(0, bandV) + breathe * idle);
        const h = isDecaying ? (v * maxH) : Math.max(2, v * maxH);
        const x = i * slot + (slot - bw) / 2;
        if (h >= 0.5) {
          const y = vizCanvasH - h;
          if (ctx.roundRect) ctx.roundRect(x, y, bw, h + bw, radius);
          else ctx.rect(x, y, bw, h + bw);
          hasBars = true;
        }
      }
      if (hasBars) ctx.fill();
    }

    if (!vizParticles.length) {
      for (let i = 0; i < 24; i++) {
        vizParticles.push({
          fx: Math.random(),
          y: Math.random() * vizCanvasH,
          r: 0.7 + Math.random() * 1.3,
          s: 5 + Math.random() * 13,
          ph: Math.random() * Math.PI * 2
        });
      }
    }
    const nowSec = now / 1000;
    const speedBoost = 1 + vizCurrent.bass * 1.4;
    const pAlphaScale = isDecaying ? Math.min(1, maxSettled * 4) : 1;
    if (pAlphaScale > 0.02) {
      ctx.save();
      ctx.fillStyle = `rgb(${partsRgb.join(', ')})`;
      for (const p of vizParticles) {
        if (isPlaying || vizCurrent.level > 0.02) {
          p.y -= p.s * speedBoost * dtSec;
        }
        if (p.y < -4) { p.y = vizCanvasH + 4; p.fx = Math.random(); }
        const tw = 0.35 + 0.65 * (0.5 + 0.5 * Math.sin(nowSec * 0.9 + p.ph));
        const sway = Math.sin(nowSec * 0.4 + p.ph) * 6;
        ctx.globalAlpha = 0.22 * tw * pAlphaScale;
        ctx.beginPath();
        ctx.arc(p.fx * availW + sway, p.y, p.r, 0, Math.PI * 2);
        ctx.fill();
      }
      ctx.restore();
    }

    return isDecaying && maxSettled < 0.003 && vizCurrent.level < 0.003;
  }

  function cancelVizLoop() {
    if (vizRaf) cancelAnimationFrame(vizRaf);
    clearTimeout(vizTimer);
    vizTimer = 0;
    vizRaf = null;
  }

  // Below 60fps, sleep through the skipped frames instead of waking up for each one.
  function scheduleVizLoop() {
    vizRaf = null;
    vizTimer = 0;
    if (vizFps >= 60) { vizRaf = requestAnimationFrame(vizLoop); return; }
    const wait = Math.max(0, 1000 / vizFps - 12 - (performance.now() - lastDrawAt));
    vizTimer = setTimeout(() => { vizTimer = 0; vizRaf = requestAnimationFrame(vizLoop); }, wait);
  }

  /** The queue or lyrics sheet is over the player: the picture stays as it is. */
  const isCovered = () => isMobileUi() && document.body.classList.contains('panel-open');

  function vizLoop() {
    // `syncVizState` starts it again once the sheet is gone.
    if (isCovered()) { cancelVizLoop(); return; }
    const settled = drawVizFrame();
    if (settled) {
      cancelVizLoop();
      isDecaying = false;
      if (ctx && canvas && canvas.width && canvas.height) {
        ctx.clearRect(0, 0, canvas.width, canvas.height);
      }
      clearVizBuffers();
    } else {
      scheduleVizLoop();
    }
  }

  function drawVizFrame() {
    const now = performance.now();
    const focused = typeof document === 'undefined' || typeof document.hasFocus !== 'function' || document.hasFocus();
    const isMobile = typeof document !== 'undefined' && document.body.classList.contains('is-mobile');
    // A phone page can lack DOM focus while on screen, so the chosen rate applies regardless.
    const minStep = isMobile ? (vizFps < 60 ? 1000 / vizFps - 5 : 15) : (focused ? 14 : 32);
    if (lastDrawAt && now - lastDrawAt < minStep) return false;
    lastDrawAt = now;
    const rawDt = vizLastT ? (now - vizLastT) : 16.667;
    const dt = Math.max(8, Math.min(vizFps < 60 ? 120 : 50, rawDt));
    vizLastT = now;
    const k = 1 - Math.exp(-dt / 90);
    vizCurrent.bass += (vizTarget.bass - vizCurrent.bass) * k;
    vizCurrent.level += (vizTarget.level - vizCurrent.level) * k;
    const expanded = getExpanded();
    if (expanded) setVizVars(vizCurrent.bass, vizCurrent.level);
    if (expanded && !document.body.classList.contains('closing')) {
      if (onFrame) onFrame(now);
      return drawVizCanvas(dt);
    }
    return false;
  }

  function syncVizState() {
    const hidden = typeof document !== 'undefined' && document.hidden;
    const enabled = visualizerSetting && !reduceMotionSetting && !lowPowerSetting;
    const canDraw = enabled && getExpanded() && !hidden;
    const active = canDraw && (isPlaying || isDecaying);
    if (typeof document !== 'undefined') {
      document.body.classList.toggle('viz-on', enabled);
    }
    if (active) {
      updateLayout();
      if (!vizRaf && !vizTimer) {
        lastDrawAt = 0;
        vizLastT = 0;
        vizLoop();
      }
    } else {
      isDecaying = false;
      cancelVizLoop();
      if (ctx && canvas && canvas.width && canvas.height) {
        ctx.clearRect(0, 0, canvas.width, canvas.height);
      }
      clearVizBuffers();
    }
  }

  function applyVisualizer(on) {
    visualizerSetting = !!on;
    syncVizState();
  }

  function setReduceMotion(on) {
    reduceMotionSetting = !!on;
    syncVizState();
  }

  function setLowPower(on) {
    lowPowerSetting = !!on;
    syncVizState();
  }

  function setPlaying(playing) {
    const next = !!playing;
    if (next === isPlaying) return;
    isPlaying = next;
    vizSamples.length = 0;
    if (isPlaying) {
      isDecaying = false;
      vizFall.fill(0);
    } else {
      const hidden = typeof document !== 'undefined' && document.hidden;
      const enabled = visualizerSetting && !reduceMotionSetting && !lowPowerSetting;
      isDecaying = enabled && getExpanded() && !hidden;
    }
    syncVizState();
  }

  function applyVizIntensity(v) {
    const n = Number(v);
    document.documentElement.style.setProperty('--viz-alpha', Number.isFinite(n) ? String(n) : '0.8');
  }

  function applyVizBars(w, h, count) {
    const wn = Number(w), hn = Number(h), cn = Number(count);
    if (Number.isFinite(wn)) vizBarWidthRatio = Math.max(0.1, Math.min(1, wn));
    if (Number.isFinite(hn)) vizBarMaxH = Math.max(0.05, Math.min(0.6, hn));
    const isMobile = typeof document !== 'undefined' && document.body.classList.contains('is-mobile');
    if (Number.isFinite(cn)) {
      if (isMobile) {
        vizBarCount = Math.max(8, Math.min(32, Math.round(cn)));
      } else if ([16, 32, 64].includes(cn)) {
        vizBarCount = cn;
      }
    }
  }

  function applyVizParams(st) {
    if (!st) return;
    const s = Number(st.vizSensitivity), r = Number(st.vizResponse), c = Number(st.vizContrast), ce = Number(st.vizCeiling);
    if (Number.isFinite(s)) vizSensitivity = Math.max(0.3, Math.min(3, s));
    if (Number.isFinite(r)) vizResponse = Math.max(0, Math.min(100, r));
    if (Number.isFinite(c)) vizContrast = Math.max(0.6, Math.min(2.2, c));
    if (Number.isFinite(ce)) vizCeiling = Math.max(0.3, Math.min(3.0, ce));
    if (st.vizColorMode === 'gaming' || st.vizColorMode === 'accent' || st.vizColorMode === 'custom') vizColorMode = st.vizColorMode;
    if (st.vizStyle === 'wave' || st.vizStyle === 'bars') {
      const changed = vizStyle !== st.vizStyle;
      vizStyle = st.vizStyle;
      if (isMobileUi()) {
        document.body.classList.toggle('viz-wave', vizStyle === 'wave');
        if (changed) updateLayout();
      }
    }
    if (isMobileUi() && Number(st.vizFps) > 0) vizFps = Math.max(10, Math.min(30, Number(st.vizFps)));
    const rgb = parseHexRgb(st.vizCustomColor);
    if (rgb) {
      vizCustomColor = rgb;
      cachedRgbKey = '';
      cachedGradKey = '';
    }
  }

  function setLevels(lv) {
    if (!isPlaying || !visualizerSetting || reduceMotionSetting || lowPowerSetting || !lv) return;
    const rawBands = Array.isArray(lv) ? lv : (lv.bands || []);
    const bands = vizResample(rawBands, VIZ_BANDS);
    vizSamples.push({ bands, at: performance.now() });
    if (vizSamples.length > 2) vizSamples.splice(0, vizSamples.length - 2);
    vizTarget.bass = (bands[0] + bands[1] + bands[2] + bands[3]) / 4;
    let sum = 0;
    for (let i = 0; i < bands.length; i++) sum += bands[i];
    vizTarget.level = sum / bands.length;
  }

  function resetAutosens() {
    vizAutosens = 1;
    vizSensInit = true;
    cachedGradKey = '';
  }

  return {
    isRunning: () => !!(vizRaf || vizTimer),
    syncVizState,
    setVizVars,
    applyVisualizer,
    setReduceMotion,
    setLowPower,
    setPlaying,
    applyVizIntensity,
    applyVizBars,
    applyVizParams,
    setLevels,
    resetAutosens,
    sizeVizCanvas: updateLayout,
    updateLayout
  };
}
