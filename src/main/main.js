'use strict';

const fs = require('fs');
const net = require('net');
const path = require('path');
const { execFile } = require('child_process');
const {
  app,
  dialog,
  globalShortcut,
  ipcMain,
  Menu,
  nativeImage,
  powerSaveBlocker,
  Tray
} = require('electron');

const {
  ConfigStore,
  buildRtspUrls,
  exportPdvsToCsv,
  importPdvsFromCsv,
  importDvrsFromIvmsCsv,
  mergeImportedDvrs,
  toBase64Url
} = require('./configStore');
const { Go2RtcManager } = require('./go2rtcManager');
const { LocalServer } = require('./localServer');
const { RotationEngine } = require('./rotationEngine');
const { WindowManager } = require('./windowManager');

// Hardware acceleration & kiosk media flags before ready
app.commandLine.appendSwitch('enable-gpu-rasterization');
app.commandLine.appendSwitch('ignore-gpu-blocklist');
app.commandLine.appendSwitch('enable-features', 'PlatformHEVCDecoderSupport');
app.commandLine.appendSwitch('autoplay-policy', 'no-user-gesture-required');

const isTestStartup = process.argv.includes('--test-startup');

if (!isTestStartup) {
  const gotLock = app.requestSingleInstanceLock();
  if (!gotLock) {
    app.quit();
  }
}

let configStore;
let go2rtcManager;
let localServer;
let rotationEngine;
let windowManager;
let tray = null;
let powerSaveId = null;
let reopeningTvs = false;
let shuttingDown = false;

function resolveIconPath() {
  return path.join(__dirname, '..', '..', 'assets', 'icon.png');
}

function testVncConnection(host, port = 5900) {
  return new Promise((resolve) => {
    const cleanHost = String(host || '').trim();
    const cleanPort = Number.parseInt(port, 10) || 5900;
    if (!cleanHost) {
      resolve({ ok: false, message: 'Informe o IP ou host do VNC.' });
      return;
    }

    const socket = net.createConnection({ host: cleanHost, port: cleanPort });
    let settled = false;
    const finish = (result) => {
      if (settled) return;
      settled = true;
      if (!socket.destroyed) socket.destroy();
      resolve(result);
    };

    socket.setTimeout(4000);
    socket.on('timeout', () => {
      finish({ ok: false, message: `Tempo esgotado conectando a ${cleanHost}:${cleanPort}` });
    });
    socket.on('error', (err) => {
      finish({ ok: false, message: `Erro TCP (${err.code || err.message}) em ${cleanHost}:${cleanPort}` });
    });
    socket.on('connect', () => {
      socket.setTimeout(2500);
    });
    socket.on('data', (chunk) => {
      const txt = chunk.toString('ascii', 0, Math.min(chunk.length, 32)).trim();
      if (txt.startsWith('RFB ')) {
        finish({ ok: true, message: `VNC acessível em ${cleanHost}:${cleanPort} (${txt})` });
      } else {
        finish({ ok: true, message: `Porta ${cleanPort} aberta em ${cleanHost} (resposta: ${txt || 'binário'})` });
      }
    });
  });
}

function resolveHikBridgePath() {
  if (app.isPackaged) {
    return path.join(process.resourcesPath, 'bin', 'hikbridge.exe');
  }
  return path.join(__dirname, '..', '..', 'resources', 'bin', 'hikbridge.exe');
}

function testHikvisionSdkConnection(dvr) {
  return new Promise((resolve) => {
    const ip = String(dvr?.ip || '').trim();
    const port = Number.parseInt(dvr?.port || dvr?.sdkPort, 10) || 8000;
    if (!ip) {
      resolve({ ok: false, message: 'Informe o IP do DVR.' });
      return;
    }

    const bridgePath = resolveHikBridgePath();
    if (!fs.existsSync(bridgePath)) {
      resolve({ ok: false, message: `hikbridge.exe não encontrado em ${bridgePath}` });
      return;
    }

    const args = [
      '--test',
      '--ip', ip,
      '--port', String(port),
      '--user-b64', toBase64Url(dvr?.user || 'admin'),
      '--pass-b64', toBase64Url(dvr?.pass || ''),
      '--timeout', '6000'
    ];

    execFile(bridgePath, args, { windowsHide: true, timeout: 12000, encoding: 'utf8' }, (err, stdout, stderr) => {
      const rawOut = String(stdout || '').replace(/[\x00-\x1F]/g, ' ').trim();
      if (rawOut) {
        try {
          const parsed = JSON.parse(rawOut);
          resolve({
            ok: Boolean(parsed.ok),
            analogChannels: Number(parsed.analogChannels) || 0,
            ipChannels: Number(parsed.ipChannels) || 0,
            channels: Array.isArray(parsed.channels) ? parsed.channels : [],
            message: String(parsed.message || (parsed.ok ? 'DVR conectado via Hikvision SDK.' : 'Falha na conexão SDK.'))
          });
          return;
        } catch {
          // Fall through
        }
      }
      const errText = String(stderr || rawOut || err?.message || 'Falha desconhecida no Hikvision SDK.').trim();
      resolve({ ok: false, message: errText });
    });
  });
}

function testRtspConnection(rtspUrl) {
  return new Promise((resolve) => {
    const cleanUrl = String(rtspUrl || '').trim();
    if (!cleanUrl) {
      resolve({ ok: false, message: 'URL RTSP não informada ou DVR inválido.' });
      return;
    }

    let parsed;
    try {
      parsed = new URL(cleanUrl);
    } catch {
      resolve({ ok: false, message: 'Formato de URL RTSP inválido.' });
      return;
    }

    const host = parsed.hostname;
    const port = Number.parseInt(parsed.port, 10) || 554;
    const sanitizedUrl = `rtsp://${host}:${port}${parsed.pathname}${parsed.search}`;

    const socket = net.createConnection({ host, port });
    let settled = false;
    let connected = false;
    const finish = (result) => {
      if (settled) return;
      settled = true;
      if (!socket.destroyed) socket.destroy();
      resolve(result);
    };

    socket.setTimeout(4000);
    socket.on('timeout', () => {
      if (connected) {
        finish({
          ok: false,
          message: `Porta ${port} aberta em ${host}, mas não respondeu RTSP (se for porta do iVMS-4200, use o padrão "Hikvision SDK / iVMS-4200").`
        });
      } else {
        finish({ ok: false, message: `Tempo esgotado conectando ao RTSP ${host}:${port}` });
      }
    });
    socket.on('error', (err) => {
      finish({ ok: false, message: `Erro TCP (${err.code || err.message}) em ${host}:${port}` });
    });
    socket.on('connect', () => {
      connected = true;
      socket.write(`OPTIONS ${sanitizedUrl} RTSP/1.0\r\nCSeq: 1\r\nUser-Agent: MonitorPDV/1.0\r\n\r\n`);
    });
    socket.on('data', (chunk) => {
      const firstLine = chunk.toString('utf8').split(/\r?\n/)[0] || '';
      if (firstLine.startsWith('RTSP/')) {
        finish({ ok: true, message: `Câmera/DVR respondeu: ${firstLine}` });
      } else {
        finish({ ok: true, message: `Porta RTSP ${host}:${port} acessível.` });
      }
    });
  });
}

function applyAutoStartSetting(config) {
  if (!app.isPackaged) return;
  try {
    app.setLoginItemSettings({
      openAtLogin: Boolean(config.general?.autoStartWindows)
    });
  } catch {
    // Ignore on platforms/policies that disallow login item changes
  }
}

async function applyConfigChanges(nextConfig) {
  const saved = configStore.save(nextConfig);
  applyAutoStartSetting(saved);
  await go2rtcManager.syncStreams(saved.pdvs, saved.dvrs);
  rotationEngine.configure(saved);

  if (windowManager.configWindow && !windowManager.configWindow.isDestroyed()) {
    windowManager.configWindow.webContents.send('config:updated', saved);
  }
  return saved;
}

function createTray() {
  const icon = nativeImage.createFromPath(resolveIconPath());
  tray = new Tray(icon.isEmpty() ? nativeImage.createEmpty() : icon);
  tray.setToolTip('MonitorPDV — Monitoramento de Caixas');

  const buildMenu = () => {
    const paused = rotationEngine ? rotationEngine.isAnyPaused() : false;
    return Menu.buildFromTemplate([
      {
        label: 'Abrir Configurações (F2)',
        click: () => windowManager.openConfigWindow()
      },
      {
        label: 'Reabrir Telas das TVs',
        click: () => {
          reopeningTvs = true;
          windowManager.openTvWindows();
          reopeningTvs = false;
        }
      },
      {
        label: 'Identificar Monitores',
        click: () => windowManager.identifyDisplays()
      },
      {
        label: paused ? 'Retomar Rotação' : 'Pausar Rotação',
        click: () => {
          rotationEngine.toggleGlobalPause();
          tray.setContextMenu(buildMenu());
        }
      },
      { type: 'separator' },
      {
        label: 'Sair',
        click: () => app.quit()
      }
    ]);
  };

  tray.setContextMenu(buildMenu());
  tray.on('double-click', () => windowManager.openConfigWindow());
}

function registerIpcHandlers() {
  ipcMain.handle('runtime:info', () => ({
    go2rtcPort: go2rtcManager.apiPort,
    localPort: localServer.port,
    wsToken: localServer.wsToken,
    isPackaged: app.isPackaged
  }));

  ipcMain.handle('config:get', () => configStore.get());
  ipcMain.handle('config:save', (_e, nextConfig) => applyConfigChanges(nextConfig));

  ipcMain.handle('config:exportJson', async () => {
    const parent = windowManager.configWindow && !windowManager.configWindow.isDestroyed()
      ? windowManager.configWindow
      : undefined;
    const { canceled, filePath } = await dialog.showSaveDialog(parent, {
      title: 'Exportar Configuração MonitorPDV (JSON)',
      defaultPath: 'monitorpdv-config.json',
      filters: [{ name: 'JSON', extensions: ['json'] }]
    });
    if (canceled || !filePath) return { canceled: true };
    fs.writeFileSync(filePath, JSON.stringify(configStore.get(), null, 2), 'utf8');
    return { canceled: false, filePath };
  });

  ipcMain.handle('config:importJson', async () => {
    const parent = windowManager.configWindow && !windowManager.configWindow.isDestroyed()
      ? windowManager.configWindow
      : undefined;
    const { canceled, filePaths } = await dialog.showOpenDialog(parent, {
      title: 'Importar Configuração MonitorPDV (JSON)',
      properties: ['openFile'],
      filters: [{ name: 'JSON', extensions: ['json'] }]
    });
    if (canceled || !filePaths || !filePaths[0]) return { canceled: true };
    const parsed = JSON.parse(fs.readFileSync(filePaths[0], 'utf8'));
    const saved = await applyConfigChanges(parsed);
    return { canceled: false, config: saved };
  });

  ipcMain.handle('config:exportCsv', async () => {
    const parent = windowManager.configWindow && !windowManager.configWindow.isDestroyed()
      ? windowManager.configWindow
      : undefined;
    const { canceled, filePath } = await dialog.showSaveDialog(parent, {
      title: 'Exportar Lista de PDVs (CSV)',
      defaultPath: 'pdvs-monitorpdv.csv',
      filters: [{ name: 'CSV', extensions: ['csv'] }]
    });
    if (canceled || !filePath) return { canceled: true };
    const cfg = configStore.get();
    const csv = '\uFEFF' + exportPdvsToCsv(cfg.pdvs, cfg.dvrs);
    fs.writeFileSync(filePath, csv, 'utf8');
    return { canceled: false, filePath };
  });

  ipcMain.handle('config:importCsv', async () => {
    const parent = windowManager.configWindow && !windowManager.configWindow.isDestroyed()
      ? windowManager.configWindow
      : undefined;
    const { canceled, filePaths } = await dialog.showOpenDialog(parent, {
      title: 'Importar Lista de PDVs (CSV)',
      properties: ['openFile'],
      filters: [{ name: 'CSV', extensions: ['csv'] }]
    });
    if (canceled || !filePaths || !filePaths[0]) return { canceled: true };
    const current = configStore.get();
    const rawCsv = fs.readFileSync(filePaths[0], 'utf8');
    const imported = importPdvsFromCsv(rawCsv, current.dvrs);
    if (imported.length === 0) {
      throw new Error('Nenhum PDV válido encontrado no arquivo CSV.');
    }
    current.pdvs = imported;
    const saved = await applyConfigChanges(current);
    return { canceled: false, count: imported.length, config: saved };
  });

  ipcMain.handle('config:importIvmsCsv', async () => {
    const parent = windowManager.configWindow && !windowManager.configWindow.isDestroyed()
      ? windowManager.configWindow
      : undefined;
    const { canceled, filePaths } = await dialog.showOpenDialog(parent, {
      title: 'Importar DVRs do iVMS-4200 (CSV)',
      properties: ['openFile'],
      filters: [{ name: 'CSV', extensions: ['csv'] }]
    });
    if (canceled || !filePaths || !filePaths[0]) return { canceled: true };

    const rawCsv = fs.readFileSync(filePaths[0], 'utf8');
    const imported = importDvrsFromIvmsCsv(rawCsv);
    if (imported.length === 0) {
      throw new Error('Nenhum DVR válido encontrado no arquivo CSV do iVMS-4200.');
    }

    const current = configStore.get();
    const { dvrs, added, updated } = mergeImportedDvrs(current.dvrs, imported);
    current.dvrs = dvrs;
    const saved = await applyConfigChanges(current);
    return {
      canceled: false,
      added,
      updated,
      total: imported.length,
      config: saved
    };
  });

  ipcMain.handle('displays:list', () => windowManager.listDisplays());
  ipcMain.handle('displays:identify', () => {
    windowManager.identifyDisplays();
    return true;
  });

  ipcMain.handle('windows:relaunchTvs', () => {
    reopeningTvs = true;
    try {
      windowManager.openTvWindows();
    } finally {
      reopeningTvs = false;
    }
    return true;
  });

  ipcMain.handle('windows:openConfig', () => {
    windowManager.openConfigWindow();
    return true;
  });

  ipcMain.handle('windows:toggleFullscreen', (_e, tvIndex) => {
    return windowManager.toggleTvFullscreen(tvIndex);
  });

  ipcMain.handle('rotation:next', (_e, tvIndex) => {
    rotationEngine.nextPage(tvIndex);
    return rotationEngine.getTvState(tvIndex);
  });

  ipcMain.handle('rotation:prev', (_e, tvIndex) => {
    rotationEngine.prevPage(tvIndex);
    return rotationEngine.getTvState(tvIndex);
  });

  ipcMain.handle('rotation:setPaused', (_e, { tvIndex, paused }) => {
    rotationEngine.setPaused(tvIndex, paused);
    return rotationEngine.getTvState(tvIndex);
  });

  ipcMain.handle('rotation:getState', (_e, tvIndex) => {
    return rotationEngine.getTvState(tvIndex);
  });

  ipcMain.handle('test:vnc', (_e, payload) => {
    return testVncConnection(payload?.host, payload?.port);
  });

  ipcMain.handle('test:rtsp', (_e, payload) => {
    const cfg = configStore.get();
    const dvrsList = payload?.dvrs || cfg.dvrs || [];
    if (payload?.dvr) {
      if (payload.dvr.preset === 'hikvision-sdk') {
        return testHikvisionSdkConnection(payload.dvr);
      }
      const urls = buildRtspUrls({ cameraMode: 'dvr', dvrId: payload.dvr.id, dvrChannel: 1 }, [payload.dvr]);
      return testRtspConnection(urls.subUrl || urls.mainUrl);
    }

    let url = payload?.url || '';
    if (!url && payload?.pdv) {
      if (payload.pdv.cameraMode === 'dvr') {
        const dvr = dvrsList.find((d) => d.id === payload.pdv.dvrId);
        if (dvr?.preset === 'hikvision-sdk') {
          return testHikvisionSdkConnection(dvr);
        }
      }
      const urls = buildRtspUrls(payload.pdv, dvrsList);
      url = urls.subUrl || urls.mainUrl;
    }
    return testRtspConnection(url);
  });

  ipcMain.handle('dvr:listChannels', async (_e, payload) => {
    const buildDefaultChannels = (count = 32) => {
      const list = [];
      for (let i = 1; i <= count; i++) {
        list.push({ id: i, name: `Canal ${String(i).padStart(2, '0')}`, type: 'default' });
      }
      return list;
    };

    const cfg = configStore.get();
    const dvr = payload?.dvr || (cfg.dvrs || []).find((d) => d.id === payload?.dvrId);
    if (!dvr) {
      return { ok: false, source: 'fallback', channels: buildDefaultChannels(32), message: 'Selecione um DVR' };
    }

    if (dvr.preset === 'hikvision-sdk') {
      const res = await testHikvisionSdkConnection(dvr);
      if (res.ok && res.channels && res.channels.length > 0) {
        return {
          ok: true,
          source: 'sdk',
          channels: res.channels,
          message: `${res.channels.length} câmera(s) encontrada(s) no DVR`
        };
      }
      if (res.ok) {
        const total = Math.max(1, (res.analogChannels || 0) + (res.ipChannels || 0)) || 32;
        return {
          ok: true,
          source: 'count',
          channels: buildDefaultChannels(total),
          message: `${total} canal(is) detectado(s) no DVR`
        };
      }
      return {
        ok: false,
        source: 'fallback',
        channels: buildDefaultChannels(32),
        message: `DVR indisponível (${res.message}) — lista padrão 1–32`
      };
    }

    return { ok: true, source: 'fallback', channels: buildDefaultChannels(32), message: 'Lista padrão (canais 1–32)' };
  });

  ipcMain.handle('snapshot:save', (_e, { dataUrl, pdvName }) => {
    const filePath = windowManager.saveSnapshot(dataUrl, pdvName);
    return { ok: true, filePath };
  });
}

async function shutdownServices() {
  if (shuttingDown) return;
  shuttingDown = true;

  if (windowManager) {
    windowManager.quitting = true;
    windowManager.disposeDisplayListeners();
  }
  if (rotationEngine) {
    rotationEngine.stop();
  }
  if (powerSaveId != null && powerSaveBlocker.isStarted(powerSaveId)) {
    powerSaveBlocker.stop(powerSaveId);
    powerSaveId = null;
  }
  globalShortcut.unregisterAll();
  if (tray) {
    tray.destroy();
    tray = null;
  }
  if (go2rtcManager) {
    await go2rtcManager.stop();
  }
  if (localServer) {
    await localServer.stop();
  }
}

app.on('second-instance', () => {
  if (windowManager) {
    windowManager.openConfigWindow();
  }
});

app.on('window-all-closed', () => {
  if (isTestStartup || reopeningTvs) return;
  app.quit();
});

app.on('before-quit', async (e) => {
  if (shuttingDown) return;
  e.preventDefault();
  try {
    await shutdownServices();
  } finally {
    app.exit(0);
  }
});

app.whenReady().then(async () => {
  try {
    const userDataDir = app.getPath('userData');
    configStore = new ConfigStore({ configDir: userDataDir });
    const config = configStore.load();

    go2rtcManager = new Go2RtcManager();
    await go2rtcManager.start();

    localServer = new LocalServer({
      getPdvById: (id) => configStore.getPdvById(id)
    });
    await localServer.start();

    rotationEngine = new RotationEngine();
    windowManager = new WindowManager({
      configStore,
      localServer,
      rotationEngine,
      iconPath: resolveIconPath()
    });

    rotationEngine.on('state', (state) => {
      windowManager.broadcastRotationState(state);
    });

    registerIpcHandlers();
    await go2rtcManager.syncStreams(config.pdvs, config.dvrs);
    rotationEngine.configure(config);

    if (isTestStartup) {
      await windowManager.runStartupTestWindow();
      await shutdownServices();
      app.exit(0);
      return;
    }

    powerSaveId = powerSaveBlocker.start('prevent-display-sleep');
    applyAutoStartSetting(config);
    createTray();
    windowManager.initDisplayListeners();

    globalShortcut.register('CommandOrControl+Shift+F2', () => {
      windowManager.openConfigWindow();
    });

    windowManager.openTvWindows();
    if (!config.pdvs || config.pdvs.length === 0) {
      windowManager.openConfigWindow();
    }
    rotationEngine.start();
  } catch (err) {
    console.error('Erro fatal na inicialização do MonitorPDV:', err);
    await shutdownServices();
    if (isTestStartup) {
      app.exit(1);
    } else {
      dialog.showErrorBox('Erro ao iniciar MonitorPDV', err.stack || err.message);
      app.exit(1);
    }
  }
});
