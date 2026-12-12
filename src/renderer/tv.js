import { Go2RtcPlayer } from './go2rtcPlayer.js';
import { VncPlayer } from './vncPlayer.js';

const params = new URLSearchParams(window.location.search);
const TV_INDEX = Number.parseInt(params.get('tv') || '0', 10) || 0;
const IS_TEST_MODE = params.get('test') === '1';

const gridEl = document.getElementById('tv-grid');
const badgeEl = document.getElementById('tv-badge');
const rangeEl = document.getElementById('tv-range');
const pageEl = document.getElementById('tv-page');
const progressFillEl = document.getElementById('tv-progress-fill');
const countdownEl = document.getElementById('tv-countdown');
const clockEl = document.getElementById('tv-clock');

const btnPrev = document.getElementById('btn-prev');
const btnPause = document.getElementById('btn-pause');
const btnNext = document.getElementById('btn-next');
const btnLayout = document.getElementById('btn-layout');
const btnFullscreen = document.getElementById('btn-fullscreen');
const btnConfig = document.getElementById('btn-config');

const focusDialog = document.getElementById('focus-dialog');
const focusTitleEl = document.getElementById('focus-title');
const focusStatusEl = document.getElementById('focus-status');
const focusVncMount = document.getElementById('focus-vnc-mount');
const focusVncOverlay = document.getElementById('focus-vnc-overlay');
const focusCamVideo = document.getElementById('focus-cam-video');
const focusCamOverlay = document.getElementById('focus-cam-overlay');
const btnFocusControl = document.getElementById('btn-focus-control');
const btnFocusSnapshot = document.getElementById('btn-focus-snapshot');

let runtimeInfo = { go2rtcPort: null, localPort: null, wsToken: '' };
let currentState = null;
const cardPool = new Map(); // pdvId -> { id, pdv, connectionKey, el, titleEl, lastUsedAt, setHidden(), destroy() }
let emptySlotEls = [];
let emptyStateEl = null;
let prewarmTimer = null;
let lastLayoutKey = '';
let focusSession = null; // { pdv, vncPlayer, camPlayer, viewOnly, pausedBeforeFocus }
let cursorHideTimer = null;
let barHideTimer = null;
let hideCursorSeconds = 5;

function setDotState(dotEl, state, title) {
  if (!dotEl) return;
  dotEl.dataset.state = state;
  if (title) dotEl.title = title;
}

function setOverlay(el, show, text) {
  if (!el) return;
  if (show) {
    el.textContent = text || '';
    el.hidden = false;
  } else {
    el.hidden = true;
  }
}

function buildVncWsUrl(pdvId) {
  if (!runtimeInfo.localPort || !runtimeInfo.wsToken || !pdvId) return '';
  return `ws://127.0.0.1:${runtimeInfo.localPort}/vnc?token=${encodeURIComponent(runtimeInfo.wsToken)}&pdvId=${encodeURIComponent(pdvId)}`;
}

function destroyPoolEntry(pdvId) {
  const entry = cardPool.get(pdvId);
  if (!entry) return;
  cardPool.delete(pdvId);
  entry.destroy();
  if (entry.el && entry.el.parentElement) {
    entry.el.remove();
  }
}

function destroyAllPooledCards() {
  if (prewarmTimer) {
    clearTimeout(prewarmTimer);
    prewarmTimer = null;
  }
  for (const id of [...cardPool.keys()]) {
    destroyPoolEntry(id);
  }
  for (const el of emptySlotEls) {
    el.remove();
  }
  emptySlotEls = [];
  if (emptyStateEl) {
    emptyStateEl.remove();
    emptyStateEl = null;
  }
}

window.addEventListener('beforeunload', () => {
  destroyAllPooledCards();
});

function createPdvCard(pdv, slotIndex, state, connectionKey = '', startHidden = false) {
  const card = document.createElement('article');
  card.className = 'pdv-card';
  if (startHidden) {
    card.classList.add('is-warm-hidden');
    card.setAttribute('aria-hidden', 'true');
  }

  const header = document.createElement('header');
  header.className = 'pdv-header';

  const title = document.createElement('span');
  title.className = 'pdv-title';
  title.textContent = pdv.name;
  header.appendChild(title);

  const indicators = document.createElement('div');
  indicators.className = 'pdv-indicators';

  const vncPill = document.createElement('span');
  vncPill.className = 'status-pill';
  const vncDot = document.createElement('span');
  vncDot.className = 'status-dot';
  vncDot.dataset.state = 'connecting';
  vncPill.append(vncDot, document.createTextNode('VNC'));

  const camPill = document.createElement('span');
  camPill.className = 'status-pill';
  const camDot = document.createElement('span');
  camDot.className = 'status-dot';
  camDot.dataset.state = 'connecting';
  camPill.append(camDot, document.createTextNode('CAM'));

  let destroyed = false;
  let isHidden = Boolean(startHidden);
  let vncPlayer = null;
  let camPlayer = null;
  let staggerTimer = null;

  const slot = {
    id: pdv.id,
    pdv,
    connectionKey,
    el: card,
    titleEl: title,
    lastUsedAt: Date.now(),
    setHidden(hidden) {
      isHidden = Boolean(hidden);
      if (vncPlayer) vncPlayer.setHidden(isHidden);
      if (camPlayer) camPlayer.setHidden(isHidden);
    },
    destroy() {
      destroyed = true;
      if (staggerTimer) clearTimeout(staggerTimer);
      if (vncPlayer) vncPlayer.destroy();
      if (camPlayer) camPlayer.destroy();
    }
  };

  const expandBtn = document.createElement('button');
  expandBtn.type = 'button';
  expandBtn.className = 'pdv-expand-btn';
  expandBtn.title = 'Ampliar PDV (duplo clique)';
  expandBtn.textContent = '⤢';
  expandBtn.addEventListener('click', (ev) => {
    ev.stopPropagation();
    openFocusDialog(slot.pdv);
  });

  indicators.append(vncPill, camPill, expandBtn);
  header.appendChild(indicators);

  const panes = document.createElement('div');
  panes.className = 'pdv-panes';
  panes.dataset.split = state.cardSplit || 'horizontal';
  const vncPct = Math.min(80, Math.max(20, Number(state.vncRatio) || 50));
  panes.style.setProperty('--vnc-fr', `${vncPct}fr`);
  panes.style.setProperty('--cam-fr', `${100 - vncPct}fr`);

  // Left/Top Pane: VNC
  const vncPane = document.createElement('div');
  vncPane.className = 'pdv-pane';
  const vncLabel = document.createElement('span');
  vncLabel.className = 'pdv-pane-label';
  vncLabel.textContent = 'TELA PDV';
  const vncMount = document.createElement('div');
  vncMount.className = 'vnc-mount';
  const vncOverlay = document.createElement('div');
  vncOverlay.className = 'pane-overlay';
  vncOverlay.hidden = true;
  vncPane.append(vncLabel, vncMount, vncOverlay);

  // Right/Bottom Pane: Camera
  const camPane = document.createElement('div');
  camPane.className = 'pdv-pane';
  const camLabel = document.createElement('span');
  camLabel.className = 'pdv-pane-label';
  camLabel.textContent = 'CÂMERA';
  const camOverlay = document.createElement('div');
  camOverlay.className = 'pane-overlay';
  camOverlay.hidden = true;

  const videoEl = document.createElement('video');
  videoEl.className = 'cam-video';
  videoEl.autoplay = true;
  videoEl.muted = true;
  videoEl.playsInline = true;
  camPane.append(camLabel, videoEl, camOverlay);

  panes.append(vncPane, camPane);
  card.append(header, panes);
  card.addEventListener('dblclick', () => openFocusDialog(slot.pdv));

  if (!IS_TEST_MODE) {
    const startDelay = startHidden ? slotIndex * 250 : slotIndex * 60;
    staggerTimer = setTimeout(() => {
      if (destroyed) return;

      if (pdv.vncHost) {
        vncPlayer = new VncPlayer({
          containerEl: vncMount,
          wsUrl: buildVncWsUrl(pdv.id),
          password: pdv.vncPassword || '',
          viewOnly: true,
          qualityLevel: 4,
          compressionLevel: 6,
          hidden: isHidden,
          onStatus: (st, msg) => {
            vncPane.dataset.state = st;
            setDotState(vncDot, st, msg);
            setOverlay(vncOverlay, st !== 'online', msg);
          }
        });
        vncPlayer.start();
      } else {
        vncPane.dataset.state = 'offline';
        setDotState(vncDot, 'offline', 'VNC não informado');
        setOverlay(vncOverlay, true, 'VNC não configurado');
      }

      const hasCamera = pdv.cameraMode !== 'none' &&
        (pdv.cameraMode === 'dvr' ? Boolean(pdv.dvrId) : Boolean(pdv.rtspSubUrl || pdv.rtspMainUrl));

      if (hasCamera && runtimeInfo.go2rtcPort) {
        camPlayer = new Go2RtcPlayer({
          videoEl,
          go2rtcPort: runtimeInfo.go2rtcPort,
          streamName: `pdv_${pdv.id}_sub`,
          hidden: isHidden,
          onStatus: (st, msg) => {
            camPane.dataset.state = st;
            setDotState(camDot, st, msg);
            setOverlay(camOverlay, st !== 'online', msg);
          }
        });
        camPlayer.start();
      } else {
        camPane.dataset.state = 'offline';
        setDotState(camDot, 'offline', 'Câmera não configurada');
        setOverlay(camOverlay, true, 'Câmera não configurada');
      }
    }, startDelay);
  }

  return slot;
}

function renderEmptyGrid() {
  const box = document.createElement('div');
  box.className = 'tv-empty-state';
  box.innerHTML = `
    <h2>Nenhum PDV configurado para esta TV</h2>
    <p>Cadastre os caixas (VNC + câmera Hikvision/Intelbras) nas Configurações para iniciar o monitoramento.</p>
  `;
  const actions = document.createElement('div');
  actions.className = 'tv-empty-actions';

  const cfgBtn = document.createElement('button');
  cfgBtn.type = 'button';
  cfgBtn.className = 'btn btn-primary';
  cfgBtn.textContent = '⚙ Abrir Configurações (F2)';
  cfgBtn.addEventListener('click', () => window.monitorApi.openConfig());

  actions.append(cfgBtn);
  box.appendChild(actions);
  emptyStateEl = box;
  gridEl.appendChild(box);
}

function reconcileGrid(state) {
  if (prewarmTimer) {
    clearTimeout(prewarmTimer);
    prewarmTimer = null;
  }

  for (const el of emptySlotEls) {
    el.remove();
  }
  emptySlotEls = [];
  if (emptyStateEl) {
    emptyStateEl.remove();
    emptyStateEl = null;
  }

  const activeIdSet = new Set(state.activePdvIds || (state.pdvs || []).map((p) => p.id));
  const connKeys = state.connectionKeys || {};

  // Drop deleted, disabled, or reconfigured PDVs from the warm pool
  for (const [id, slot] of cardPool.entries()) {
    if (!activeIdSet.has(id) || (connKeys[id] !== undefined && slot.connectionKey !== connKeys[id])) {
      destroyPoolEntry(id);
    }
  }

  gridEl.dataset.layout = state.gridLayout || '2x3';

  if (!state.pdvs || state.pdvs.length === 0) {
    gridEl.style.gridTemplateColumns = '';
    gridEl.style.gridTemplateRows = '';
    if (state.keepStreamsAlive === false) {
      for (const id of [...cardPool.keys()]) {
        destroyPoolEntry(id);
      }
    } else {
      for (const slot of cardPool.values()) {
        slot.el.classList.add('is-warm-hidden');
        slot.el.setAttribute('aria-hidden', 'true');
        slot.el.style.order = '';
        slot.setHidden(true);
      }
    }
    renderEmptyGrid();
    return;
  }

  const targetSlots = Math.max(1, Number(state.pdvsPerTv) || 6);
  if (targetSlots === 6) {
    gridEl.style.gridTemplateColumns = '';
    gridEl.style.gridTemplateRows = '';
  } else {
    const cols = targetSlots <= 2
      ? targetSlots
      : targetSlots <= 4
        ? 2
        : Math.ceil(Math.sqrt(targetSlots));
    const rows = Math.ceil(targetSlots / cols);
    gridEl.style.gridTemplateColumns = `repeat(${cols}, minmax(0, 1fr))`;
    gridEl.style.gridTemplateRows = `repeat(${rows}, minmax(0, 1fr))`;
  }

  const now = Date.now();
  const visibleIdSet = new Set(state.pdvs.map((p) => p.id));
  const keepAlive = state.keepStreamsAlive !== false;
  const maxWarm = targetSlots * 2;
  const focusOpen = Boolean(focusDialog.open);

  let createdCount = 0;
  state.pdvs.forEach((pdv, idx) => {
    const existing = cardPool.get(pdv.id);
    if (existing) {
      existing.pdv = pdv;
      existing.titleEl.textContent = pdv.name;
      existing.lastUsedAt = now;
      existing.el.classList.remove('is-warm-hidden');
      existing.el.removeAttribute('aria-hidden');
      existing.el.style.order = String(idx);
      existing.setHidden(focusOpen);
    } else {
      const slot = createPdvCard(pdv, createdCount++, state, connKeys[pdv.id] || '', focusOpen);
      slot.el.style.order = String(idx);
      gridEl.appendChild(slot.el);
      cardPool.set(pdv.id, slot);
    }
  });

  // Hide or destroy off-page pooled cards without detaching live DOM nodes
  for (const [id, slot] of [...cardPool.entries()]) {
    if (!visibleIdSet.has(id)) {
      if (!keepAlive) {
        destroyPoolEntry(id);
      } else {
        slot.el.classList.add('is-warm-hidden');
        slot.el.setAttribute('aria-hidden', 'true');
        slot.el.style.order = '';
        slot.setHidden(true);
      }
    }
  }

  // Pad remaining grid cells so layout stays symmetric on partial pages
  for (let i = state.pdvs.length; i < targetSlots; i++) {
    const empty = document.createElement('div');
    empty.className = 'pdv-card is-empty-slot';
    empty.style.order = String(i);
    empty.innerHTML = `<header class="pdv-header"><span class="pdv-title">Slot livre</span></header><div class="pdv-pane"></div>`;
    gridEl.appendChild(empty);
    emptySlotEls.push(empty);
  }

  // Evict least recently used off-page cards so warm pool stays capped and next page has room
  const nextPageList = Array.isArray(state.nextPagePdvs) ? state.nextPagePdvs : [];
  const nextIdSet = new Set(nextPageList.map((p) => p?.id).filter(Boolean));
  let missingNextCount = 0;
  for (const nextId of nextIdSet) {
    if (!visibleIdSet.has(nextId) && !cardPool.has(nextId)) {
      missingNextCount += 1;
    }
  }

  if (keepAlive && (cardPool.size > maxWarm || cardPool.size + missingNextCount > maxWarm)) {
    const candidates = [...cardPool.entries()]
      .filter(([id]) => !visibleIdSet.has(id) && !nextIdSet.has(id))
      .sort((a, b) => a[1].lastUsedAt - b[1].lastUsedAt);
    for (const [id] of candidates) {
      if (cardPool.size <= maxWarm && cardPool.size + missingNextCount <= maxWarm) break;
      destroyPoolEntry(id);
    }
  }

  // Pre-warm next page PDVs in the background so even the first rotation is instant
  if (keepAlive && !IS_TEST_MODE && nextPageList.length > 0) {
    prewarmTimer = setTimeout(() => {
      prewarmTimer = null;
      if (!currentState || currentState.keepStreamsAlive === false) return;
      let preIdx = 0;
      for (const nextPdv of currentState.nextPagePdvs) {
        if (!nextPdv || cardPool.has(nextPdv.id) || cardPool.size >= maxWarm) continue;
        const slot = createPdvCard(
          nextPdv,
          preIdx++,
          currentState,
          currentState.connectionKeys?.[nextPdv.id] || '',
          true
        );
        gridEl.appendChild(slot.el);
        cardPool.set(nextPdv.id, slot);
      }
    }, 3000);
  }
}

function updateStatusBar(state) {
  badgeEl.textContent = state.tvLabel || `TV ${TV_INDEX + 1}`;
  hideCursorSeconds = Number(state.hideCursorSeconds ?? 5);

  const count = state.pdvs ? state.pdvs.length : 0;
  if (count === 0) {
    rangeEl.textContent = '0 PDVs';
  } else {
    const first = state.pdvs[0].name;
    const last = state.pdvs[count - 1].name;
    rangeEl.textContent = count === 1 ? first : `${first} — ${last} (${count})`;
  }

  pageEl.textContent = `Página ${state.pageIndex + 1} / ${state.totalPages}`;

  const totalSec = Math.max(1, Number(state.totalSec) || 30);
  const remSec = Math.max(0, Number(state.remainingSec) || 0);
  const pct = state.totalPages <= 1 ? 100 : Math.min(100, Math.max(0, (remSec / totalSec) * 100));

  progressFillEl.style.inlineSize = `${pct}%`;
  progressFillEl.classList.toggle('is-paused', Boolean(state.paused));
  countdownEl.classList.toggle('is-paused', Boolean(state.paused));

  if (state.totalPages <= 1) {
    countdownEl.textContent = 'Fixo (sem troca)';
  } else if (state.paused) {
    countdownEl.textContent = `PAUSADO (${remSec}s)`;
  } else {
    countdownEl.textContent = `Próxima troca em ${remSec}s`;
  }

  btnPause.textContent = state.paused ? '▶' : '⏸';
  if (btnLayout) {
    btnLayout.textContent = state.gridLayout === '3x2' ? '⊞ 3×2' : '⊞ 2×3';
  }
}

function applyLayoutAttributes(state) {
  gridEl.dataset.layout = state.gridLayout || '2x3';
  gridEl.dataset.camFit = state.cameraFit || 'fill';
  gridEl.dataset.vncFill = String(Boolean(state.vncFill));
  document.body.classList.toggle('bar-autohide', Boolean(state.autoHideBar));
  if (!state.autoHideBar) {
    document.body.classList.remove('bar-visible');
  }

  const vncPct = Math.min(80, Math.max(20, Number(state.vncRatio) || 50));
  const panesList = gridEl.querySelectorAll('.pdv-panes');
  panesList.forEach((panes) => {
    panes.dataset.split = state.cardSplit || 'horizontal';
    panes.style.setProperty('--vnc-fr', `${vncPct}fr`);
    panes.style.setProperty('--cam-fr', `${100 - vncPct}fr`);
  });
}

function applyRotationState(state) {
  if (!state || state.tvIndex !== TV_INDEX) return;
  const configChanged = Boolean(currentState && currentState.configRevision !== state.configRevision);
  if (configChanged) {
    window.monitorApi.getRuntimeInfo().then((info) => {
      if (info) runtimeInfo = info;
    }).catch(() => {});
  }
  const needsReconcile =
    !currentState ||
    state.pageChanged ||
    currentState.pdvsPerTv !== state.pdvsPerTv ||
    configChanged ||
    currentState.keepStreamsAlive !== state.keepStreamsAlive;

  currentState = state;
  updateStatusBar(state);

  const layoutKey = [
    state.gridLayout || '2x3',
    state.cameraFit || 'fill',
    Boolean(state.vncFill),
    Boolean(state.autoHideBar),
    state.cardSplit || 'horizontal',
    Number(state.vncRatio) || 50
  ].join('|');

  if (needsReconcile) {
    reconcileGrid(state);
    applyLayoutAttributes(state);
    lastLayoutKey = layoutKey;
  } else if (layoutKey !== lastLayoutKey) {
    applyLayoutAttributes(state);
    lastLayoutKey = layoutKey;
  }
}

async function openFocusDialog(pdv) {
  if (!pdv) return;
  closeFocusSession();

  const pausedBeforeFocus = Boolean(currentState?.selfPaused);
  if (!pausedBeforeFocus) {
    await window.monitorApi.rotationSetPaused(TV_INDEX, true);
  }

  focusTitleEl.textContent = `${pdv.name} — Visão Ampliada`;
  focusStatusEl.textContent = `${pdv.vncHost || 'Sem VNC'}:${pdv.vncPort || 5900}`;
  btnFocusControl.textContent = '🔒 Somente Visualização';

  let vncPlayer = null;
  let camPlayer = null;
  let viewOnly = true;

  focusVncMount.replaceChildren();
  setOverlay(focusVncOverlay, false, '');
  setOverlay(focusCamOverlay, false, '');
  focusCamVideo.hidden = false;

  if (pdv.vncHost) {
    vncPlayer = new VncPlayer({
      containerEl: focusVncMount,
      wsUrl: buildVncWsUrl(pdv.id),
      password: pdv.vncPassword || '',
      viewOnly: true,
      qualityLevel: 6,
      compressionLevel: 2,
      onStatus: (st, msg) => setOverlay(focusVncOverlay, st !== 'online', msg)
    });
    vncPlayer.start();
  } else {
    setOverlay(focusVncOverlay, true, 'VNC não configurado');
  }

  const hasCamera = pdv.cameraMode !== 'none' &&
    (pdv.cameraMode === 'dvr' ? Boolean(pdv.dvrId) : Boolean(pdv.rtspMainUrl || pdv.rtspSubUrl));

  if (hasCamera && runtimeInfo.go2rtcPort) {
    camPlayer = new Go2RtcPlayer({
      videoEl: focusCamVideo,
      go2rtcPort: runtimeInfo.go2rtcPort,
      streamName: `pdv_${pdv.id}_main`,
      onStatus: (st, msg) => setOverlay(focusCamOverlay, st !== 'online', msg)
    });
    camPlayer.start();
  } else {
    setOverlay(focusCamOverlay, true, 'Câmera não configurada');
  }

  focusSession = {
    pdv,
    vncPlayer,
    camPlayer,
    viewOnly,
    pausedBeforeFocus
  };

  document.body.classList.remove('cursor-hidden');
  for (const slot of cardPool.values()) {
    slot.setHidden(true);
  }
  focusDialog.showModal();
}

function closeFocusSession() {
  if (!focusSession) return;
  const session = focusSession;
  focusSession = null;

  if (session.vncPlayer) session.vncPlayer.destroy();
  if (session.camPlayer) session.camPlayer.destroy();
  focusVncMount.replaceChildren();

  for (const slot of cardPool.values()) {
    if (!slot.el.classList.contains('is-warm-hidden')) {
      slot.setHidden(false);
    }
  }

  if (!session.pausedBeforeFocus) {
    window.monitorApi.rotationSetPaused(TV_INDEX, false).catch(() => {});
  }
}

focusDialog.addEventListener('close', () => {
  focusDialog.returnValue = '';
  closeFocusSession();
  scheduleCursorHide();
});

btnFocusControl.addEventListener('click', () => {
  if (!focusSession) return;
  focusSession.viewOnly = !focusSession.viewOnly;
  if (focusSession.vncPlayer) {
    focusSession.vncPlayer.setViewOnly(focusSession.viewOnly);
  }
  btnFocusControl.textContent = focusSession.viewOnly
    ? '🔒 Somente Visualização'
    : '🔓 Controle Ativo (Cuidado!)';
});

btnFocusSnapshot.addEventListener('click', async () => {
  if (!focusSession) return;
  const canvas = document.createElement('canvas');
  canvas.width = 1280;
  canvas.height = 520;
  const ctx = canvas.getContext('2d');
  ctx.fillStyle = '#080b11';
  ctx.fillRect(0, 0, canvas.width, canvas.height);

  const vncSource = focusVncMount.querySelector('canvas');
  if (vncSource && vncSource.width > 0) {
    ctx.drawImage(vncSource, 8, 8, 628, 504);
  }
  const mjpegImg = focusCamVideo.parentElement?.querySelector('img.cam-mjpeg:not([hidden])');
  const camSource = mjpegImg && mjpegImg.naturalWidth > 0 ? mjpegImg : focusCamVideo;
  if (camSource) {
    try {
      ctx.drawImage(camSource, 644, 8, 628, 504);
    } catch {
      // Ignore if video frame isn't ready yet
    }
  }

  try {
    const res = await window.monitorApi.saveSnapshot({
      dataUrl: canvas.toDataURL('image/png'),
      pdvName: focusSession.pdv.name
    });
    focusStatusEl.textContent = `Foto salva: ${res.filePath}`;
  } catch (err) {
    focusStatusEl.textContent = `Erro ao salvar foto: ${err.message}`;
  }
});

// Controls & Shortcuts
btnPrev.addEventListener('click', () => window.monitorApi.rotationPrev(TV_INDEX));
btnNext.addEventListener('click', () => window.monitorApi.rotationNext(TV_INDEX));
btnPause.addEventListener('click', () => {
  const nextPaused = !currentState?.selfPaused;
  window.monitorApi.rotationSetPaused(TV_INDEX, nextPaused);
});
if (btnLayout) {
  btnLayout.addEventListener('click', async () => {
    const cfg = await window.monitorApi.getConfig();
    const curLayout = cfg.tvs?.[TV_INDEX]?.gridLayout || cfg.general?.gridLayout || '2x3';
    const nextLayout = curLayout === '3x2' ? '2x3' : '3x2';
    if (cfg.tvs?.[TV_INDEX] && cfg.tvs[TV_INDEX].gridLayout) {
      cfg.tvs[TV_INDEX].gridLayout = nextLayout;
    } else {
      cfg.general.gridLayout = nextLayout;
    }
    await window.monitorApi.saveConfig(cfg);
  });
}
btnFullscreen.addEventListener('click', () => window.monitorApi.toggleFullscreen(TV_INDEX));
btnConfig.addEventListener('click', () => window.monitorApi.openConfig());

window.addEventListener('keydown', (ev) => {
  if (ev.key === 'F2') {
    ev.preventDefault();
    window.monitorApi.openConfig();
    return;
  }
  if (ev.key === 'F11') {
    ev.preventDefault();
    window.monitorApi.toggleFullscreen(TV_INDEX);
    return;
  }
  if (focusDialog.open) return;

  if (ev.code === 'Space') {
    ev.preventDefault();
    const nextPaused = !currentState?.selfPaused;
    window.monitorApi.rotationSetPaused(TV_INDEX, nextPaused);
  } else if (ev.key === 'ArrowRight') {
    ev.preventDefault();
    window.monitorApi.rotationNext(TV_INDEX);
  } else if (ev.key === 'ArrowLeft') {
    ev.preventDefault();
    window.monitorApi.rotationPrev(TV_INDEX);
  }
});

// Cursor & bottom bar auto-hide
function scheduleCursorHide() {
  document.body.classList.remove('cursor-hidden');
  if (cursorHideTimer) clearTimeout(cursorHideTimer);
  if (hideCursorSeconds > 0 && !focusDialog.open && !IS_TEST_MODE) {
    cursorHideTimer = setTimeout(() => {
      if (!focusDialog.open) {
        document.body.classList.add('cursor-hidden');
      }
    }, hideCursorSeconds * 1000);
  }

  if (document.body.classList.contains('bar-autohide') && !IS_TEST_MODE) {
    document.body.classList.add('bar-visible');
    if (barHideTimer) clearTimeout(barHideTimer);
    barHideTimer = setTimeout(() => {
      document.body.classList.remove('bar-visible');
    }, 3000);
  } else {
    document.body.classList.remove('bar-visible');
  }
}

window.addEventListener('mousemove', scheduleCursorHide, { passive: true });
window.addEventListener('mousedown', scheduleCursorHide, { passive: true });

// Live clock
function updateClock() {
  clockEl.textContent = new Date().toLocaleTimeString('pt-BR');
}
updateClock();
setInterval(updateClock, 1000);

async function init() {
  runtimeInfo = await window.monitorApi.getRuntimeInfo();
  window.monitorApi.onRotationState(applyRotationState);

  const initial = await window.monitorApi.rotationGetState(TV_INDEX);
  if (initial) {
    applyRotationState({ ...initial, pageChanged: true });
  }
  scheduleCursorHide();
}

init().catch((err) => {
  console.error('Erro ao inicializar tela da TV:', err);
});
