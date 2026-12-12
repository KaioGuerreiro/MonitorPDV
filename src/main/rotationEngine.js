'use strict';

const crypto = require('crypto');
const EventEmitter = require('events');

function computePdvConnectionKey(pdv, dvrById) {
  const dvr = pdv?.cameraMode === 'dvr' ? dvrById.get(pdv.dvrId) : null;
  const payload = {
    vncHost: pdv?.vncHost || '',
    vncPort: pdv?.vncPort || 5900,
    vncPassword: pdv?.vncPassword || '',
    cameraMode: pdv?.cameraMode || 'dvr',
    dvrId: pdv?.dvrId || '',
    dvrChannel: pdv?.dvrChannel || 1,
    rtspSubUrl: pdv?.rtspSubUrl || '',
    rtspMainUrl: pdv?.rtspMainUrl || '',
    dvr: dvr
      ? {
          ip: dvr.ip || '',
          port: dvr.port || '',
          user: dvr.user || '',
          pass: dvr.pass || '',
          preset: dvr.preset || '',
          customSubTemplate: dvr.customSubTemplate || '',
          customMainTemplate: dvr.customMainTemplate || ''
        }
      : null
  };
  return crypto.createHash('sha1').update(JSON.stringify(payload)).digest('hex').slice(0, 16);
}

class RotationEngine extends EventEmitter {
  constructor() {
    super();
    this.config = null;
    this.timer = null;
    this.tvStates = [];
    this.lastEmittedKeys = new Map();
    this.globalPageIndex = 0;
    this.globalRemainingSec = 30;
    this.globalTotalSec = 30;
    this.configRevision = 0;
    this.connectionKeys = new Map();
  }

  configure(config) {
    this.config = config;
    this.configRevision += 1;
    const general = config.general || {};
    const tvCount = Math.max(1, Number(general.tvCount) || 3);
    const pdvsPerTv = Math.max(1, Number(general.pdvsPerTv) || 6);
    const defaultRotSec = Math.max(5, Number(general.rotationSeconds) || 30);
    const mode = general.rotationMode === 'global' ? 'global' : 'per-tv';
    const keepStreamsAlive = general.keepStreamsAlive !== false;

    const previousStates = new Map(this.tvStates.map((s) => [s.tvIndex, s]));
    const enabledPdvs = (config.pdvs || []).filter((p) => p && p.enabled !== false);
    const dvrById = new Map((config.dvrs || []).map((d) => [d.id, d]));
    this.connectionKeys = new Map();
    for (const pdv of enabledPdvs) {
      this.connectionKeys.set(pdv.id, computePdvConnectionKey(pdv, dvrById));
    }

    this.tvStates = [];
    this.globalTotalSec = defaultRotSec;

    if (mode === 'global') {
      const batchSize = tvCount * pdvsPerTv;
      const totalPages = Math.max(1, Math.ceil(enabledPdvs.length / batchSize));
      if (this.globalPageIndex >= totalPages) {
        this.globalPageIndex = 0;
      }
      this.globalRemainingSec = defaultRotSec;

      for (let tvIndex = 0; tvIndex < tvCount; tvIndex++) {
        const tvCfg = (config.tvs || [])[tvIndex] || {};
        const prev = previousStates.get(tvIndex);
        this.tvStates.push({
          tvIndex,
          tvLabel: tvCfg.label || `TV ${tvIndex + 1}`,
          mode,
          pdvsPerTv,
          gridLayout: tvCfg.gridLayout || general.gridLayout || '2x3',
          cardSplit: general.cardSplit || 'horizontal',
          vncRatio: Number(general.vncRatio) || 50,
          hideCursorSeconds: Number(general.hideCursorSeconds ?? 5),
          cameraFit: general.cameraFit || 'fill',
          vncFill: Boolean(general.vncFill),
          autoHideBar: Boolean(general.autoHideBar),
          keepStreamsAlive,
          pageIndex: this.globalPageIndex,
          totalPages,
          totalSec: defaultRotSec,
          remainingSec: defaultRotSec,
          paused: Boolean(prev?.paused),
          allPdvs: enabledPdvs,
          pdvs: [],
          nextPagePdvs: []
        });
      }
      this.recomputeGlobalSlices();
    } else {
      const buckets = Array.from({ length: tvCount }, () => []);
      let autoCounter = 0;
      for (const pdv of enabledPdvs) {
        if (pdv.tvIndex === 'auto' || pdv.tvIndex == null) {
          buckets[autoCounter % tvCount].push(pdv);
          autoCounter++;
        } else {
          const idx = Number.parseInt(pdv.tvIndex, 10);
          if (Number.isFinite(idx) && idx >= 0 && idx < tvCount) {
            buckets[idx].push(pdv);
          } else {
            buckets[autoCounter % tvCount].push(pdv);
            autoCounter++;
          }
        }
      }

      for (let tvIndex = 0; tvIndex < tvCount; tvIndex++) {
        const tvCfg = (config.tvs || [])[tvIndex] || {};
        const prev = previousStates.get(tvIndex);
        const list = buckets[tvIndex];
        const totalPages = Math.max(1, Math.ceil(list.length / pdvsPerTv));
        const totalSec = Math.max(5, Number(tvCfg.rotationSeconds || defaultRotSec));
        const pageIndex = prev && prev.pageIndex < totalPages ? prev.pageIndex : 0;

        const state = {
          tvIndex,
          tvLabel: tvCfg.label || `TV ${tvIndex + 1}`,
          mode,
          pdvsPerTv,
          gridLayout: tvCfg.gridLayout || general.gridLayout || '2x3',
          cardSplit: general.cardSplit || 'horizontal',
          vncRatio: Number(general.vncRatio) || 50,
          hideCursorSeconds: Number(general.hideCursorSeconds ?? 5),
          cameraFit: general.cameraFit || 'fill',
          vncFill: Boolean(general.vncFill),
          autoHideBar: Boolean(general.autoHideBar),
          keepStreamsAlive,
          pageIndex,
          totalPages,
          totalSec,
          remainingSec: totalSec,
          paused: Boolean(prev?.paused),
          allPdvs: list,
          pdvs: [],
          nextPagePdvs: []
        };
        this.recomputePerTvSlice(state);
        this.tvStates.push(state);
      }
    }

    for (const state of this.tvStates) {
      this.emitTvState(state);
    }
  }

  recomputePerTvSlice(state) {
    const start = state.pageIndex * state.pdvsPerTv;
    state.pdvs = state.allPdvs.slice(start, start + state.pdvsPerTv);
    if (state.totalPages > 1) {
      const nextIdx = (state.pageIndex + 1) % state.totalPages;
      const nextStart = nextIdx * state.pdvsPerTv;
      state.nextPagePdvs = state.allPdvs.slice(nextStart, nextStart + state.pdvsPerTv);
    } else {
      state.nextPagePdvs = [];
    }
  }

  recomputeGlobalSlices() {
    if (this.tvStates.length === 0) return;
    const tvCount = this.tvStates.length;
    const pdvsPerTv = this.tvStates[0].pdvsPerTv;
    const batchSize = tvCount * pdvsPerTv;
    const enabledPdvs = this.tvStates[0].allPdvs;
    const totalPages = Math.max(1, Math.ceil(enabledPdvs.length / batchSize));
    if (this.globalPageIndex >= totalPages) {
      this.globalPageIndex = 0;
    }

    const baseOffset = this.globalPageIndex * batchSize;
    const nextPageIdx = totalPages > 1 ? (this.globalPageIndex + 1) % totalPages : -1;
    const anyPaused = this.tvStates.some((s) => s.paused);

    for (const state of this.tvStates) {
      const start = baseOffset + state.tvIndex * pdvsPerTv;
      state.pageIndex = this.globalPageIndex;
      state.totalPages = totalPages;
      state.remainingSec = this.globalRemainingSec;
      state.totalSec = this.globalTotalSec;
      state.effectivePaused = anyPaused;
      state.pdvs = enabledPdvs.slice(start, start + pdvsPerTv);
      if (nextPageIdx >= 0) {
        const nextStart = nextPageIdx * batchSize + state.tvIndex * pdvsPerTv;
        state.nextPagePdvs = enabledPdvs.slice(nextStart, nextStart + pdvsPerTv);
      } else {
        state.nextPagePdvs = [];
      }
    }
  }

  buildPublicState(state, pageChanged) {
    const connectionKeys = {};
    for (const pdv of state.allPdvs) {
      connectionKeys[pdv.id] = this.connectionKeys.get(pdv.id) || '';
    }
    return {
      tvIndex: state.tvIndex,
      tvLabel: state.tvLabel,
      mode: state.mode,
      pdvsPerTv: state.pdvsPerTv,
      gridLayout: state.gridLayout,
      cardSplit: state.cardSplit,
      vncRatio: state.vncRatio,
      hideCursorSeconds: state.hideCursorSeconds,
      cameraFit: state.cameraFit || 'fill',
      vncFill: Boolean(state.vncFill),
      autoHideBar: Boolean(state.autoHideBar),
      keepStreamsAlive: state.keepStreamsAlive !== false,
      configRevision: this.configRevision,
      pageIndex: state.pageIndex,
      totalPages: state.totalPages,
      totalPdvsOnTv: state.allPdvs.length,
      pdvs: state.pdvs,
      nextPagePdvs: state.nextPagePdvs || [],
      activePdvIds: state.allPdvs.map((p) => p.id),
      connectionKeys,
      remainingSec: state.remainingSec,
      totalSec: state.totalSec,
      paused: state.mode === 'global' ? Boolean(state.effectivePaused) : Boolean(state.paused),
      selfPaused: Boolean(state.paused),
      pageChanged
    };
  }

  emitTvState(state) {
    const key = `${state.pageIndex}:${state.pdvs.map((p) => p.id).join(',')}`;
    const prevKey = this.lastEmittedKeys.get(state.tvIndex);
    const pageChanged = key !== prevKey;
    this.lastEmittedKeys.set(state.tvIndex, key);
    this.emit('state', this.buildPublicState(state, pageChanged));
  }

  start() {
    if (this.timer) return;
    this.timer = setInterval(() => this.tick(), 1000);
  }

  stop() {
    if (this.timer) {
      clearInterval(this.timer);
      this.timer = null;
    }
  }

  tick() {
    if (this.tvStates.length === 0) return;
    const mode = this.tvStates[0].mode;

    if (mode === 'global') {
      const first = this.tvStates[0];
      const anyPaused = this.tvStates.some((s) => s.paused);
      if (first.totalPages <= 1 || anyPaused) {
        return;
      }
      this.globalRemainingSec -= 1;
      if (this.globalRemainingSec <= 0) {
        this.globalPageIndex = (this.globalPageIndex + 1) % first.totalPages;
        this.globalRemainingSec = this.globalTotalSec;
      }
      this.recomputeGlobalSlices();
      for (const state of this.tvStates) {
        this.emitTvState(state);
      }
      return;
    }

    for (const state of this.tvStates) {
      if (state.totalPages <= 1 || state.paused) {
        continue;
      }
      state.remainingSec -= 1;
      if (state.remainingSec <= 0) {
        state.pageIndex = (state.pageIndex + 1) % state.totalPages;
        state.remainingSec = state.totalSec;
        this.recomputePerTvSlice(state);
      }
      this.emitTvState(state);
    }
  }

  nextPage(tvIndex = 0) {
    if (this.tvStates.length === 0) return;
    const mode = this.tvStates[0].mode;

    if (mode === 'global') {
      const totalPages = this.tvStates[0].totalPages;
      if (totalPages > 1) {
        this.globalPageIndex = (this.globalPageIndex + 1) % totalPages;
      }
      this.globalRemainingSec = this.globalTotalSec;
      this.recomputeGlobalSlices();
      for (const state of this.tvStates) {
        this.emitTvState(state);
      }
      return;
    }

    const state = this.tvStates.find((s) => s.tvIndex === Number(tvIndex));
    if (!state) return;
    if (state.totalPages > 1) {
      state.pageIndex = (state.pageIndex + 1) % state.totalPages;
    }
    state.remainingSec = state.totalSec;
    this.recomputePerTvSlice(state);
    this.emitTvState(state);
  }

  prevPage(tvIndex = 0) {
    if (this.tvStates.length === 0) return;
    const mode = this.tvStates[0].mode;

    if (mode === 'global') {
      const totalPages = this.tvStates[0].totalPages;
      if (totalPages > 1) {
        this.globalPageIndex = (this.globalPageIndex - 1 + totalPages) % totalPages;
      }
      this.globalRemainingSec = this.globalTotalSec;
      this.recomputeGlobalSlices();
      for (const state of this.tvStates) {
        this.emitTvState(state);
      }
      return;
    }

    const state = this.tvStates.find((s) => s.tvIndex === Number(tvIndex));
    if (!state) return;
    if (state.totalPages > 1) {
      state.pageIndex = (state.pageIndex - 1 + state.totalPages) % state.totalPages;
    }
    state.remainingSec = state.totalSec;
    this.recomputePerTvSlice(state);
    this.emitTvState(state);
  }

  setPaused(tvIndex, paused) {
    if (this.tvStates.length === 0) return;
    const state = this.tvStates.find((s) => s.tvIndex === Number(tvIndex));
    if (!state) return;
    state.paused = Boolean(paused);

    if (state.mode === 'global') {
      this.recomputeGlobalSlices();
      for (const s of this.tvStates) {
        this.emitTvState(s);
      }
    } else {
      this.emitTvState(state);
    }
  }

  togglePaused(tvIndex) {
    const state = this.tvStates.find((s) => s.tvIndex === Number(tvIndex));
    if (!state) return false;
    const next = !state.paused;
    this.setPaused(tvIndex, next);
    return next;
  }

  toggleGlobalPause() {
    if (this.tvStates.length === 0) return false;
    const anyPaused = this.tvStates.some((s) => s.paused);
    const nextPaused = !anyPaused;
    for (const s of this.tvStates) {
      s.paused = nextPaused;
    }
    if (this.tvStates[0].mode === 'global') {
      this.recomputeGlobalSlices();
    }
    for (const s of this.tvStates) {
      this.emitTvState(s);
    }
    return nextPaused;
  }

  isAnyPaused() {
    return this.tvStates.some((s) => s.paused);
  }

  getTvState(tvIndex = 0) {
    const state = this.tvStates.find((s) => s.tvIndex === Number(tvIndex));
    if (!state) return null;
    return this.buildPublicState(state, false);
  }
}

module.exports = {
  RotationEngine
};
