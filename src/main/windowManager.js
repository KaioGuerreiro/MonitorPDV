'use strict';

const fs = require('fs');
const path = require('path');
const { app, BrowserWindow, screen } = require('electron');

function getSortedDisplays() {
  return [...screen.getAllDisplays()].sort((a, b) => {
    if (a.bounds.x !== b.bounds.x) return a.bounds.x - b.bounds.x;
    return a.bounds.y - b.bounds.y;
  });
}

function sanitizeFilename(name) {
  return String(name || 'pdv')
    .replace(/[^a-zA-Z0-9_-]+/g, '_')
    .replace(/^_+|_+$/g, '')
    .slice(0, 48) || 'pdv';
}

class WindowManager {
  constructor({ configStore, localServer, rotationEngine, iconPath }) {
    this.configStore = configStore;
    this.localServer = localServer;
    this.rotationEngine = rotationEngine;
    this.iconPath = iconPath;
    this.tvWindows = new Map(); // tvIndex -> BrowserWindow
    this.configWindow = null;
    this.identifyWindows = [];
    this.realignTimer = null;
    this.quitting = false;

    this.onDisplayChanged = this.onDisplayChanged.bind(this);
  }

  initDisplayListeners() {
    screen.on('display-added', this.onDisplayChanged);
    screen.on('display-removed', this.onDisplayChanged);
    screen.on('display-metrics-changed', this.onDisplayChanged);
  }

  disposeDisplayListeners() {
    if (this.realignTimer) {
      clearTimeout(this.realignTimer);
      this.realignTimer = null;
    }
    screen.removeListener('display-added', this.onDisplayChanged);
    screen.removeListener('display-removed', this.onDisplayChanged);
    screen.removeListener('display-metrics-changed', this.onDisplayChanged);
  }

  onDisplayChanged() {
    if (this.quitting) return;
    if (this.realignTimer) clearTimeout(this.realignTimer);
    this.realignTimer = setTimeout(() => {
      this.realignTimer = null;
      if (!this.quitting && this.tvWindows.size > 0) {
        this.openTvWindows();
      }
    }, 1000);
  }

  listDisplays() {
    const displays = getSortedDisplays();
    const primaryId = screen.getPrimaryDisplay().id;
    return displays.map((d, idx) => ({
      id: d.id,
      index: idx + 1,
      primary: d.id === primaryId,
      bounds: d.bounds,
      workArea: d.workArea,
      scaleFactor: d.scaleFactor,
      label: d.label || `Monitor ${idx + 1}`,
      summary: `Monitor ${idx + 1}${d.id === primaryId ? ' (Principal)' : ''} — ${d.bounds.width}×${d.bounds.height}`
    }));
  }

  assignDisplays(config) {
    const displays = getSortedDisplays();
    const tvCount = Math.max(1, Number(config.general?.tvCount) || 3);
    const usedDisplayIds = new Set();
    const assignments = new Array(tvCount).fill(null);

    // Pass 1: honor explicit saved displayId
    for (let i = 0; i < tvCount; i++) {
      const savedId = config.tvs?.[i]?.displayId;
      if (savedId != null) {
        const match = displays.find((d) => d.id === savedId && !usedDisplayIds.has(d.id));
        if (match) {
          assignments[i] = { display: match, dedicated: true };
          usedDisplayIds.add(match.id);
        }
      }
    }

    // Pass 2: assign remaining unused displays in left-to-right order
    for (let i = 0; i < tvCount; i++) {
      if (assignments[i]) continue;
      const free = displays.find((d) => !usedDisplayIds.has(d.id));
      if (free) {
        assignments[i] = { display: free, dedicated: true };
        usedDisplayIds.add(free.id);
      }
    }

    // Pass 3: simulated windows if fewer displays than TVs
    if (config.general?.simulateMissingTvs !== false && displays.length > 0) {
      for (let i = 0; i < tvCount; i++) {
        if (!assignments[i]) {
          assignments[i] = { display: displays[0], dedicated: false };
        }
      }
    }

    return { displays, assignments };
  }

  closeTvWindows() {
    for (const [, win] of this.tvWindows) {
      if (win && !win.isDestroyed()) {
        win.destroy();
      }
    }
    this.tvWindows.clear();
  }

  openTvWindows() {
    const config = this.configStore.get();
    const general = config.general || {};
    const tvCount = Math.max(1, Number(general.tvCount) || 3);
    const { displays, assignments } = this.assignDisplays(config);

    this.closeTvWindows();

    const singleDisplayTileMode =
      displays.length === 1 && tvCount > 1 && general.simulateMissingTvs !== false;

    const preloadPath = path.join(__dirname, '..', 'preload', 'preload.js');
    const baseUrl = `http://127.0.0.1:${this.localServer.port}/tv.html`;

    for (let tvIndex = 0; tvIndex < tvCount; tvIndex++) {
      const assign = assignments[tvIndex];
      if (!assign) continue;

      const tvCfg = config.tvs?.[tvIndex] || { label: `TV ${tvIndex + 1}` };
      const display = assign.display;
      const shouldFullscreen =
        Boolean(general.fullscreen) &&
        assign.dedicated &&
        !singleDisplayTileMode;

      let bounds;
      if (shouldFullscreen) {
        bounds = { ...display.bounds };
      } else if (!assign.dedicated && displays.length > 1) {
        // Floating test window on primary workArea for missing 3rd TV
        const wa = display.workArea;
        const w = Math.min(960, Math.floor(wa.width * 0.72));
        const h = Math.min(600, Math.floor(wa.height * 0.72));
        bounds = {
          x: wa.x + Math.floor((wa.width - w) / 2),
          y: wa.y + Math.floor((wa.height - h) / 2),
          width: w,
          height: h
        };
      } else {
        // Neatly tile across primary workArea when testing multiple TVs on 1 monitor
        const wa = display.workArea;
        const cols = tvCount <= 2 ? tvCount : Math.ceil(tvCount / 2);
        const rows = Math.ceil(tvCount / cols);
        const col = tvIndex % cols;
        const row = Math.floor(tvIndex / cols);
        const cellW = Math.floor(wa.width / cols);
        const cellH = Math.floor(wa.height / rows);
        bounds = {
          x: wa.x + col * cellW + 4,
          y: wa.y + row * cellH + 4,
          width: Math.max(480, cellW - 8),
          height: Math.max(320, cellH - 8)
        };
      }

      const win = new BrowserWindow({
        x: bounds.x,
        y: bounds.y,
        width: bounds.width,
        height: bounds.height,
        frame: !shouldFullscreen,
        fullscreenable: true,
        autoHideMenuBar: true,
        backgroundColor: '#080b11',
        title: `MonitorPDV — ${tvCfg.label || `TV ${tvIndex + 1}`}`,
        icon: this.iconPath,
        show: false,
        webPreferences: {
          preload: preloadPath,
          contextIsolation: true,
          nodeIntegration: false,
          sandbox: false,
          backgroundThrottling: false
        }
      });

      win.setMenuBarVisibility(false);

      win.once('ready-to-show', () => {
        if (win.isDestroyed()) return;
        win.setBounds(bounds);
        if (shouldFullscreen) {
          win.setFullScreen(true);
        }
        win.show();
      });

      win.webContents.on('did-finish-load', () => {
        const state = this.rotationEngine.getTvState(tvIndex);
        if (state && !win.isDestroyed()) {
          win.webContents.send('rotation:state', { ...state, pageChanged: true });
        }
      });

      win.on('closed', () => {
        if (this.tvWindows.get(tvIndex) === win) {
          this.tvWindows.delete(tvIndex);
        }
      });

      this.tvWindows.set(tvIndex, win);
      win.loadURL(`${baseUrl}?tv=${tvIndex}`);
    }
  }

  broadcastRotationState(state) {
    const win = this.tvWindows.get(state.tvIndex);
    if (win && !win.isDestroyed() && !win.webContents.isLoading()) {
      win.webContents.send('rotation:state', state);
    }
  }

  toggleTvFullscreen(tvIndex) {
    const win = this.tvWindows.get(Number(tvIndex));
    if (!win || win.isDestroyed()) return false;
    const next = !win.isFullScreen();
    win.setFullScreen(next);
    return next;
  }

  openConfigWindow() {
    if (this.configWindow && !this.configWindow.isDestroyed()) {
      if (this.configWindow.isMinimized()) this.configWindow.restore();
      this.configWindow.focus();
      return this.configWindow;
    }

    const preloadPath = path.join(__dirname, '..', 'preload', 'preload.js');
    const win = new BrowserWindow({
      width: 1180,
      height: 780,
      minWidth: 900,
      minHeight: 620,
      autoHideMenuBar: true,
      backgroundColor: '#080b11',
      title: 'MonitorPDV — Configurações',
      icon: this.iconPath,
      show: false,
      webPreferences: {
        preload: preloadPath,
        contextIsolation: true,
        nodeIntegration: false,
        sandbox: false
      }
    });

    win.setMenuBarVisibility(false);
    win.once('ready-to-show', () => {
      if (!win.isDestroyed()) win.show();
    });
    win.on('closed', () => {
      this.configWindow = null;
    });

    this.configWindow = win;
    win.loadURL(`http://127.0.0.1:${this.localServer.port}/config.html`);
    return win;
  }

  identifyDisplays() {
    for (const w of this.identifyWindows) {
      if (w && !w.isDestroyed()) w.destroy();
    }
    this.identifyWindows = [];

    const displays = getSortedDisplays();
    displays.forEach((d, idx) => {
      const boxW = 340;
      const boxH = 210;
      const win = new BrowserWindow({
        x: d.bounds.x + Math.floor((d.bounds.width - boxW) / 2),
        y: d.bounds.y + Math.floor((d.bounds.height - boxH) / 2),
        width: boxW,
        height: boxH,
        frame: false,
        transparent: true,
        alwaysOnTop: true,
        skipTaskbar: true,
        focusable: false,
        resizable: false,
        webPreferences: {
          contextIsolation: true,
          nodeIntegration: false
        }
      });

      const html = `<!doctype html><html><body style="margin:0;height:100vh;display:grid;place-content:center;background:rgba(8,13,24,0.94);border:3px solid #38bdf8;border-radius:18px;color:#f8fafc;font-family:Segoe UI,sans-serif;text-align:center;">
        <div style="font-size:84px;font-weight:800;line-height:1;color:#38bdf8;">${idx + 1}</div>
        <div style="font-size:15px;color:#cbd5e1;margin-top:8px;">Monitor ${idx + 1} • ${d.bounds.width}×${d.bounds.height}</div>
      </body></html>`;

      win.loadURL(`data:text/html;charset=utf-8,${encodeURIComponent(html)}`);
      this.identifyWindows.push(win);
    });

    setTimeout(() => {
      for (const w of this.identifyWindows) {
        if (w && !w.isDestroyed()) w.destroy();
      }
      this.identifyWindows = [];
    }, 4000);
  }

  saveSnapshot(dataUrl, pdvName) {
    const match = /^data:image\/png;base64,([A-Za-z0-9+/=]+)$/.exec(String(dataUrl || ''));
    if (!match) {
      throw new Error('Formato de imagem inválido para captura.');
    }

    const picturesDir = app.getPath('pictures');
    const outDir = path.join(picturesDir, 'MonitorPDV');
    fs.mkdirSync(outDir, { recursive: true });

    const now = new Date();
    const stamp = now.toISOString().replace(/[:.]/g, '-').slice(0, 19);
    const filename = `${sanitizeFilename(pdvName)}-${stamp}.png`;
    const filePath = path.join(outDir, filename);

    fs.writeFileSync(filePath, Buffer.from(match[1], 'base64'));
    return filePath;
  }

  async runStartupTestWindow() {
    const preloadPath = path.join(__dirname, '..', 'preload', 'preload.js');
    const win = new BrowserWindow({
      width: 800,
      height: 600,
      show: false,
      webPreferences: {
        preload: preloadPath,
        contextIsolation: true,
        nodeIntegration: false,
        sandbox: false
      }
    });

    const errors = [];
    win.webContents.on('render-process-gone', (_e, details) => {
      errors.push(`render-process-gone: ${details.reason}`);
    });
    win.webContents.on('console-message', (event) => {
      if (event && (event.level >= 3 || event.level === 'error')) {
        errors.push(`console-error: ${event.message}`);
      }
    });

    try {
      await win.loadURL(`http://127.0.0.1:${this.localServer.port}/tv.html?tv=0&test=1`);
      await new Promise((r) => setTimeout(r, 300));
      await win.loadURL(`http://127.0.0.1:${this.localServer.port}/config.html`);
      await new Promise((r) => setTimeout(r, 300));
      if (errors.length > 0) {
        throw new Error(errors.join('; '));
      }
    } finally {
      if (!win.isDestroyed()) win.destroy();
    }
  }
}

module.exports = {
  WindowManager,
  getSortedDisplays
};
