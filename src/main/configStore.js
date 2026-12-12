'use strict';

const fs = require('fs');
const path = require('path');
const crypto = require('crypto');

const DEFAULT_CONFIG = {
  version: 1,
  general: {
    tvCount: 3,
    pdvsPerTv: 6,
    rotationSeconds: 30,
    rotationMode: 'per-tv', // 'per-tv' | 'global'
    gridLayout: '2x3', // '2x3' | '3x2'
    cardSplit: 'horizontal', // 'horizontal' | 'vertical'
    vncRatio: 50, // percentage for VNC pane (25..75)
    fullscreen: true,
    simulateMissingTvs: true,
    autoStartWindows: false,
    forceRtspTcp: true,
    hideCursorSeconds: 5,
    cameraFit: 'fill', // 'fill' | 'cover' | 'contain'
    vncFill: false,
    autoHideBar: false,
    keepStreamsAlive: true
  },
  tvs: [
    { tvIndex: 0, label: 'TV 1', displayId: null, rotationSeconds: null, gridLayout: null },
    { tvIndex: 1, label: 'TV 2', displayId: null, rotationSeconds: null, gridLayout: null },
    { tvIndex: 2, label: 'TV 3', displayId: null, rotationSeconds: null, gridLayout: null }
  ],
  dvrs: [],
  pdvs: []
};

function clone(obj) {
  return JSON.parse(JSON.stringify(obj));
}

function makeId(prefix = 'id') {
  return `${prefix}-${crypto.randomBytes(6).toString('hex')}`;
}

function clampInt(value, min, max, fallback) {
  const n = Number.parseInt(value, 10);
  if (!Number.isFinite(n)) return fallback;
  return Math.min(max, Math.max(min, n));
}

function toBase64Url(str) {
  return Buffer.from(String(str ?? ''), 'utf8')
    .toString('base64')
    .replace(/\+/g, '-')
    .replace(/\//g, '_')
    .replace(/=+$/, '');
}

function normalizeDvr(raw, index = 0) {
  const preset = ['hikvision-sdk', 'hikvision', 'intelbras', 'custom'].includes(raw?.preset)
    ? raw.preset
    : 'hikvision';
  const rawSdkPort = raw?.sdkPort != null && raw?.sdkPort !== ''
    ? clampInt(raw.sdkPort, 1, 65535, null)
    : null;
  const defaultPort = preset === 'hikvision-sdk' ? (rawSdkPort || 8000) : 554;
  const port = clampInt(raw?.port, 1, 65535, defaultPort);
  const sdkPort = preset === 'hikvision-sdk' ? port : rawSdkPort;
  return {
    id: String(raw?.id || makeId('dvr')),
    name: String(raw?.name || `DVR ${index + 1}`).trim(),
    ip: String(raw?.ip || '').trim(),
    port,
    sdkPort,
    serialNo: String(raw?.serialNo || '').trim(),
    user: String(raw?.user ?? 'admin'),
    pass: String(raw?.pass ?? ''),
    preset,
    customSubTemplate: String(raw?.customSubTemplate || ''),
    customMainTemplate: String(raw?.customMainTemplate || '')
  };
}

function normalizePdv(raw, index = 0) {
  let tvIndex = raw?.tvIndex;
  if (tvIndex !== 'auto') {
    const parsed = Number.parseInt(tvIndex, 10);
    tvIndex = Number.isFinite(parsed) && parsed >= 0 ? parsed : 0;
  }
  const cameraMode = ['dvr', 'url', 'none'].includes(raw?.cameraMode) ? raw.cameraMode : 'dvr';
  return {
    id: String(raw?.id || makeId('pdv')),
    name: String(raw?.name || `PDV ${String(index + 1).padStart(2, '0')}`).trim(),
    tvIndex,
    order: Number.isFinite(Number(raw?.order)) ? Number(raw.order) : index,
    enabled: raw?.enabled !== false,
    vncHost: String(raw?.vncHost || '').trim(),
    vncPort: clampInt(raw?.vncPort, 1, 65535, 5900),
    vncPassword: String(raw?.vncPassword ?? ''),
    cameraMode,
    dvrId: String(raw?.dvrId || ''),
    dvrChannel: clampInt(raw?.dvrChannel, 1, 256, 1),
    rtspSubUrl: String(raw?.rtspSubUrl || '').trim(),
    rtspMainUrl: String(raw?.rtspMainUrl || '').trim()
  };
}

function normalizeConfig(raw) {
  const base = clone(DEFAULT_CONFIG);
  const src = raw && typeof raw === 'object' ? raw : {};

  if (src.general && typeof src.general === 'object') {
    base.general.tvCount = clampInt(src.general.tvCount, 1, 6, 3);
    base.general.pdvsPerTv = clampInt(src.general.pdvsPerTv, 1, 12, 6);
    base.general.rotationSeconds = clampInt(src.general.rotationSeconds, 5, 3600, 30);
    base.general.rotationMode = src.general.rotationMode === 'global' ? 'global' : 'per-tv';
    base.general.gridLayout = src.general.gridLayout === '3x2' ? '3x2' : '2x3';
    base.general.cardSplit = src.general.cardSplit === 'vertical' ? 'vertical' : 'horizontal';
    base.general.vncRatio = clampInt(src.general.vncRatio, 20, 80, 50);
    base.general.fullscreen = src.general.fullscreen !== false;
    base.general.simulateMissingTvs = src.general.simulateMissingTvs !== false;
    base.general.autoStartWindows = Boolean(src.general.autoStartWindows);
    base.general.forceRtspTcp = src.general.forceRtspTcp !== false;
    base.general.hideCursorSeconds = clampInt(src.general.hideCursorSeconds, 0, 300, 5);
    base.general.cameraFit = ['fill', 'cover', 'contain'].includes(src.general.cameraFit)
      ? src.general.cameraFit
      : 'fill';
    base.general.vncFill = Boolean(src.general.vncFill);
    base.general.autoHideBar = Boolean(src.general.autoHideBar);
    base.general.keepStreamsAlive = src.general.keepStreamsAlive !== false;
  }

  const tvCount = base.general.tvCount;
  const rawTvs = Array.isArray(src.tvs) ? src.tvs : [];
  base.tvs = [];
  for (let i = 0; i < tvCount; i++) {
    const existing = rawTvs.find((t) => Number(t?.tvIndex) === i) || rawTvs[i] || {};
    const rot = existing.rotationSeconds != null && existing.rotationSeconds !== ''
      ? clampInt(existing.rotationSeconds, 5, 3600, null)
      : null;
    const grid = existing.gridLayout === '3x2' || existing.gridLayout === '2x3'
      ? existing.gridLayout
      : null;
    base.tvs.push({
      tvIndex: i,
      label: String(existing.label || `TV ${i + 1}`).trim(),
      displayId: existing.displayId != null && existing.displayId !== '' ? Number(existing.displayId) : null,
      rotationSeconds: rot,
      gridLayout: grid
    });
  }

  base.dvrs = Array.isArray(src.dvrs) ? src.dvrs.map((d, idx) => normalizeDvr(d, idx)) : [];
  base.pdvs = Array.isArray(src.pdvs)
    ? src.pdvs.map((p, idx) => normalizePdv(p, idx)).sort((a, b) => a.order - b.order)
    : [];

  return base;
}

function buildRtspUrls(pdv, dvrs = []) {
  if (!pdv || pdv.cameraMode === 'none') {
    return { subUrl: '', mainUrl: '' };
  }

  if (pdv.cameraMode === 'url') {
    const sub = String(pdv.rtspSubUrl || '').trim();
    const main = String(pdv.rtspMainUrl || '').trim();
    return {
      subUrl: sub || main,
      mainUrl: main || sub
    };
  }

  const dvr = (dvrs || []).find((d) => d.id === pdv.dvrId);
  if (!dvr || !dvr.ip) {
    return { subUrl: '', mainUrl: '' };
  }

  const u = encodeURIComponent(dvr.user || '');
  const p = encodeURIComponent(dvr.pass || '');
  const auth = u ? (p ? `${u}:${p}@` : `${u}@`) : '';
  const ch = clampInt(pdv.dvrChannel, 1, 256, 1);
  const defaultPort = dvr.preset === 'hikvision-sdk' ? (dvr.sdkPort || 8000) : 554;
  const port = clampInt(dvr.port, 1, 65535, defaultPort);

  if (dvr.preset === 'hikvision-sdk') {
    const userB64 = toBase64Url(dvr.user || 'admin');
    const passB64 = toBase64Url(dvr.pass || '');
    const baseCmd = `exec:./hikbridge.exe --stream --ip ${dvr.ip} --port ${port} --user-b64 ${userB64} --pass-b64 ${passB64} --channel ${ch}`;
    return {
      subUrl: `${baseCmd} --subtype 1`,
      mainUrl: `${baseCmd} --subtype 0`
    };
  }

  if (dvr.preset === 'intelbras') {
    return {
      subUrl: `rtsp://${auth}${dvr.ip}:${port}/cam/realmonitor?channel=${ch}&subtype=1`,
      mainUrl: `rtsp://${auth}${dvr.ip}:${port}/cam/realmonitor?channel=${ch}&subtype=0`
    };
  }

  if (dvr.preset === 'custom') {
    const applyTemplate = (tpl) => String(tpl || '')
      .replaceAll('{channel}', String(ch))
      .replaceAll('{user}', u)
      .replaceAll('{pass}', p)
      .replaceAll('{ip}', dvr.ip)
      .replaceAll('{port}', String(port))
      .trim();
    const sub = applyTemplate(dvr.customSubTemplate);
    const main = applyTemplate(dvr.customMainTemplate);
    return {
      subUrl: sub || main,
      mainUrl: main || sub
    };
  }

  // Default: Hikvision RTSP scheme
  return {
    subUrl: `rtsp://${auth}${dvr.ip}:${port}/Streaming/Channels/${ch}02`,
    mainUrl: `rtsp://${auth}${dvr.ip}:${port}/Streaming/Channels/${ch}01`
  };
}

function csvEscape(val) {
  const s = String(val ?? '');
  if (/[;"\r\n]/.test(s)) {
    return `"${s.replace(/"/g, '""')}"`;
  }
  return s;
}

function parseCsvLines(text, delimiter = ';') {
  const clean = String(text || '').replace(/^\uFEFF/, '');
  const rows = [];
  let row = [];
  let cell = '';
  let inQuotes = false;

  for (let i = 0; i < clean.length; i++) {
    const ch = clean[i];
    if (inQuotes) {
      if (ch === '"') {
        if (clean[i + 1] === '"') {
          cell += '"';
          i++;
        } else {
          inQuotes = false;
        }
      } else {
        cell += ch;
      }
      continue;
    }

    if (ch === '"') {
      inQuotes = true;
    } else if (ch === delimiter) {
      row.push(cell);
      cell = '';
    } else if (ch === '\r') {
      if (clean[i + 1] === '\n') i++;
      row.push(cell);
      rows.push(row);
      row = [];
      cell = '';
    } else if (ch === '\n') {
      row.push(cell);
      rows.push(row);
      row = [];
      cell = '';
    } else {
      cell += ch;
    }
  }

  if (cell.length > 0 || row.length > 0) {
    row.push(cell);
    rows.push(row);
  }
  return rows.filter((r) => r.some((c) => c.trim() !== ''));
}

function exportPdvsToCsv(pdvs = [], dvrs = []) {
  const header = 'nome;tv;vnc_host;vnc_port;vnc_password;camera_modo;dvr_nome;canal;rtsp_sub;rtsp_main;ativo';
  const lines = [header];
  for (const pdv of pdvs) {
    const dvr = dvrs.find((d) => d.id === pdv.dvrId);
    const tvDisplay = pdv.tvIndex === 'auto' ? 'auto' : String(Number(pdv.tvIndex) + 1);
    const fields = [
      pdv.name,
      tvDisplay,
      pdv.vncHost,
      pdv.vncPort,
      pdv.vncPassword,
      pdv.cameraMode,
      dvr ? dvr.name : '',
      pdv.dvrChannel,
      pdv.rtspSubUrl,
      pdv.rtspMainUrl,
      pdv.enabled ? '1' : '0'
    ];
    lines.push(fields.map(csvEscape).join(';'));
  }
  return lines.join('\r\n');
}

function importPdvsFromCsv(csvText, dvrs = []) {
  const rows = parseCsvLines(csvText);
  if (rows.length === 0) return [];

  let startIdx = 0;
  const firstCell = (rows[0][0] || '').trim().toLowerCase();
  if (firstCell === 'nome' || firstCell === 'name') {
    startIdx = 1;
  }

  const imported = [];
  for (let i = startIdx; i < rows.length; i++) {
    const cols = rows[i];
    const name = (cols[0] || '').trim();
    if (!name) continue;

    const rawTv = (cols[1] || '1').trim().toLowerCase();
    let tvIndex = 0;
    if (rawTv === 'auto') {
      tvIndex = 'auto';
    } else {
      const tvNum = Number.parseInt(rawTv, 10);
      tvIndex = Number.isFinite(tvNum) && tvNum >= 1 ? tvNum - 1 : 0;
    }

    const vncHost = (cols[2] || '').trim();
    const vncPort = clampInt(cols[3], 1, 65535, 5900);
    const vncPassword = cols[4] ?? '';
    const rawCamMode = (cols[5] || 'dvr').trim().toLowerCase();
    const cameraMode = ['dvr', 'url', 'none'].includes(rawCamMode) ? rawCamMode : 'dvr';
    const dvrName = (cols[6] || '').trim().toLowerCase();
    const matchedDvr = dvrName ? dvrs.find((d) => d.name.trim().toLowerCase() === dvrName) : null;
    const dvrChannel = clampInt(cols[7], 1, 256, 1);
    const rtspSubUrl = (cols[8] || '').trim();
    const rtspMainUrl = (cols[9] || '').trim();
    const rawEnabled = (cols[10] ?? '1').trim().toLowerCase();
    const enabled = !['0', 'false', 'nao', 'não', 'no'].includes(rawEnabled);

    imported.push(
      normalizePdv({
        id: makeId('pdv'),
        name,
        tvIndex,
        order: imported.length,
        enabled,
        vncHost,
        vncPort,
        vncPassword,
        cameraMode,
        dvrId: matchedDvr ? matchedDvr.id : '',
        dvrChannel,
        rtspSubUrl,
        rtspMainUrl
      }, imported.length)
    );
  }
  return imported;
}

function importDvrsFromIvmsCsv(csvText) {
  const clean = String(csvText || '').replace(/^\uFEFF/, '');
  const firstNonEmptyLine = clean.split(/\r?\n/).find((l) => l.trim() !== '') || '';
  const commaCount = (firstNonEmptyLine.match(/,/g) || []).length;
  const semiCount = (firstNonEmptyLine.match(/;/g) || []).length;
  const delimiter = commaCount > semiCount ? ',' : ';';

  const rows = parseCsvLines(clean, delimiter);
  if (rows.length < 2) return [];

  const header = rows[0].map((h) => h.trim().toLowerCase());
  const findCol = (aliases) => header.findIndex((h) => aliases.includes(h));

  const nameIdx = findCol(['name', 'nome']);
  const ipIdx = findCol(['ip address', 'ip', 'address', 'domain']);
  const portIdx = findCol(['port no.', 'port no', 'port', 'porta']);
  const serialIdx = findCol(['serial no.', 'serial no', 'serial']);
  const userIdx = findCol(['user name', 'username', 'user', 'usuario', 'usuário']);
  const passIdx = findCol(['device password', 'password', 'senha']);

  if (nameIdx < 0 || ipIdx < 0) {
    throw new Error('Formato de CSV do iVMS-4200 não reconhecido (colunas Name e IP Address obrigatórias).');
  }

  const imported = [];
  for (let i = 1; i < rows.length; i++) {
    const cols = rows[i];
    const ip = (cols[ipIdx] || '').trim();
    if (!ip) continue;

    const rawName = (cols[nameIdx] || '').trim();
    const rawPort = portIdx >= 0 ? (cols[portIdx] || '').trim() : '';
    const sdkPort = rawPort ? clampInt(rawPort, 1, 65535, null) : null;
    const serialNo = serialIdx >= 0 ? (cols[serialIdx] || '').trim() : '';
    const user = userIdx >= 0 ? ((cols[userIdx] || '').trim() || 'admin') : 'admin';
    const pass = passIdx >= 0 ? String(cols[passIdx] ?? '').replace(/\r/g, '') : '';

    const hasSdkPort = Boolean(sdkPort);
    imported.push(
      normalizeDvr({
        id: makeId('dvr'),
        name: rawName || `DVR ${imported.length + 1}`,
        ip,
        port: hasSdkPort ? sdkPort : 554,
        sdkPort,
        serialNo,
        user,
        pass,
        preset: hasSdkPort ? 'hikvision-sdk' : 'hikvision'
      }, imported.length)
    );
  }
  return imported;
}

function mergeImportedDvrs(existingDvrs = [], importedDvrs = []) {
  const dvrs = existingDvrs.map((d, idx) => normalizeDvr(d, idx));
  let added = 0;
  let updated = 0;

  for (const imp of importedDvrs) {
    const impIp = String(imp.ip || '').trim();
    const impName = String(imp.name || '').trim().toLowerCase();
    const matchIdx = dvrs.findIndex((existing) => {
      if (impIp && String(existing.ip || '').trim() === impIp) return true;
      if (impName && String(existing.name || '').trim().toLowerCase() === impName) return true;
      return false;
    });

    if (matchIdx >= 0) {
      const current = dvrs[matchIdx];
      const shouldMigrateToSdk =
        imp.preset === 'hikvision-sdk' &&
        current.preset === 'hikvision' &&
        Number(current.port) === 554;
      dvrs[matchIdx] = normalizeDvr({
        ...current,
        name: imp.name,
        ip: imp.ip,
        port: shouldMigrateToSdk ? imp.port : current.port,
        user: imp.user,
        pass: imp.pass,
        sdkPort: imp.sdkPort ?? current.sdkPort ?? null,
        serialNo: imp.serialNo || current.serialNo || '',
        preset: shouldMigrateToSdk ? 'hikvision-sdk' : (current.preset || imp.preset || 'hikvision')
      }, matchIdx);
      updated++;
    } else {
      dvrs.push(normalizeDvr(imp, dvrs.length));
      added++;
    }
  }

  return { dvrs, added, updated };
}

class ConfigStore {
  constructor({ configDir } = {}) {
    this.configDir = configDir || process.cwd();
    this.configPath = path.join(this.configDir, 'config.json');
    this.backupPath = path.join(this.configDir, 'config.backup.json');
    this.tmpPath = path.join(this.configDir, 'config.json.tmp');
    this.config = clone(DEFAULT_CONFIG);
  }

  load() {
    fs.mkdirSync(this.configDir, { recursive: true });
    const tryParse = (filePath) => {
      if (!fs.existsSync(filePath)) return null;
      const text = fs.readFileSync(filePath, 'utf8');
      return normalizeConfig(JSON.parse(text));
    };

    try {
      const parsed = tryParse(this.configPath);
      if (parsed) {
        this.config = parsed;
        return this.get();
      }
    } catch {
      // Fallback to backup below
    }

    try {
      const backupParsed = tryParse(this.backupPath);
      if (backupParsed) {
        this.config = backupParsed;
        this.save(this.config);
        return this.get();
      }
    } catch {
      // Fallback to default config
    }

    this.config = clone(DEFAULT_CONFIG);
    this.save(this.config);
    return this.get();
  }

  get() {
    return clone(this.config);
  }

  save(nextConfig) {
    fs.mkdirSync(this.configDir, { recursive: true });
    const normalized = normalizeConfig(nextConfig);
    const json = JSON.stringify(normalized, null, 2);

    fs.writeFileSync(this.tmpPath, json, 'utf8');
    if (fs.existsSync(this.configPath)) {
      try {
        fs.copyFileSync(this.configPath, this.backupPath);
      } catch {
        // Non-fatal if backup fails
      }
    }
    fs.renameSync(this.tmpPath, this.configPath);
    this.config = normalized;
    return this.get();
  }

  getPdvById(pdvId) {
    return this.config.pdvs.find((p) => p.id === pdvId) || null;
  }
}

module.exports = {
  ConfigStore,
  DEFAULT_CONFIG,
  normalizeConfig,
  normalizeDvr,
  normalizePdv,
  buildRtspUrls,
  exportPdvsToCsv,
  importPdvsFromCsv,
  importDvrsFromIvmsCsv,
  mergeImportedDvrs,
  toBase64Url,
  makeId
};
