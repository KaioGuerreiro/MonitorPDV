'use strict';

const fs = require('fs');
const os = require('os');
const path = require('path');
const net = require('net');
const http = require('http');
const { spawn, execFile } = require('child_process');
const { buildRtspUrls } = require('./configStore');

function findFreePort(preferredPort = 19840) {
  const tryPort = (port) => new Promise((resolve, reject) => {
    const srv = net.createServer();
    srv.unref();
    srv.once('error', reject);
    srv.listen(port, '127.0.0.1', () => {
      const addr = srv.address();
      const chosen = addr && typeof addr === 'object' ? addr.port : port;
      srv.close(() => resolve(chosen));
    });
  });

  return tryPort(preferredPort).catch(() => tryPort(0));
}

function httpRequest(port, method, reqPath) {
  return new Promise((resolve, reject) => {
    const req = http.request({
      hostname: '127.0.0.1',
      port,
      path: reqPath,
      method,
      timeout: 3000
    }, (res) => {
      const chunks = [];
      res.on('data', (c) => chunks.push(c));
      res.on('end', () => {
        const body = Buffer.concat(chunks).toString('utf8');
        resolve({ status: res.statusCode || 0, body });
      });
    });
    req.on('error', reject);
    req.on('timeout', () => {
      req.destroy(new Error(`Timeout na API go2rtc (${method} ${reqPath})`));
    });
    req.end();
  });
}

function resolveDefaultBinaryPath() {
  if (process.versions.electron) {
    const { app } = require('electron');
    if (app && app.isPackaged) {
      return path.join(process.resourcesPath, 'bin', 'go2rtc.exe');
    }
  }
  return path.join(__dirname, '..', '..', 'resources', 'bin', 'go2rtc.exe');
}

class Go2RtcManager {
  constructor({ binaryPath, preferredPort = 19840 } = {}) {
    this.binaryPath = binaryPath || resolveDefaultBinaryPath();
    this.preferredPort = preferredPort;
    this.apiPort = null;
    this.yamlPath = null;
    this.child = null;
    this.stopping = false;
    this.started = false;
    this.restartTimer = null;
    this.logs = [];
    this.registeredStreams = new Map();
    this.yamlExecStreams = new Map();
    this.lastSyncData = null;
  }

  appendLog(line) {
    const trimmed = String(line || '').trim();
    if (!trimmed) return;
    this.logs.push(`[${new Date().toISOString()}] ${trimmed}`);
    if (this.logs.length > 200) {
      this.logs.shift();
    }
  }

  getLogs() {
    return [...this.logs];
  }

  async start() {
    if (this.child && this.started) {
      return this.apiPort;
    }

    if (!fs.existsSync(this.binaryPath)) {
      throw new Error(`Executável go2rtc não encontrado em: ${this.binaryPath}`);
    }

    this.stopping = false;
    this.apiPort = await findFreePort(this.preferredPort);
    this.yamlPath = path.join(
      os.tmpdir(),
      `monitorpdv-go2rtc-${process.pid}-${Date.now()}.yaml`
    );

    const yamlLines = [
      'api:',
      `  listen: "127.0.0.1:${this.apiPort}"`,
      '  origin: "*"',
      'rtsp:',
      '  listen: ""',
      'webrtc:',
      '  listen: ":0"',
      'log:',
      '  level: warn'
    ];
    if (this.yamlExecStreams.size > 0) {
      yamlLines.push('streams:');
      for (const [key, url] of this.yamlExecStreams) {
        yamlLines.push(`  ${key}: ${JSON.stringify(url)}`);
      }
    }
    yamlLines.push('');
    const yamlContent = yamlLines.join('\n');

    fs.writeFileSync(this.yamlPath, yamlContent, 'utf8');

    const child = spawn(this.binaryPath, ['-config', this.yamlPath], {
      cwd: path.dirname(this.binaryPath),
      windowsHide: true,
      stdio: ['ignore', 'pipe', 'pipe']
    });
    this.child = child;

    child.stdout.on('data', (d) => this.appendLog(d.toString('utf8')));
    child.stderr.on('data', (d) => this.appendLog(d.toString('utf8')));

    let earlyExitError = null;
    child.once('exit', (code, signal) => {
      if (this.child === child) {
        this.child = null;
      }
      if (!this.started) {
        earlyExitError = new Error(`go2rtc encerrou antes de iniciar (code=${code}, signal=${signal}).`);
        return;
      }
      if (!this.stopping) {
        this.appendLog(`go2rtc caiu inesperadamente (code=${code}, signal=${signal}); reiniciando...`);
        this.started = false;
        this.registeredStreams.clear();
        this.scheduleRestart();
      }
    });

    const deadline = Date.now() + 10000;
    while (Date.now() < deadline) {
      if (earlyExitError) throw earlyExitError;
      try {
        const res = await httpRequest(this.apiPort, 'GET', '/api');
        if (res.status >= 200 && res.status < 300) {
          this.started = true;
          return this.apiPort;
        }
      } catch {
        // Still booting
      }
      await new Promise((r) => setTimeout(r, 150));
    }

    await this.stop();
    throw new Error(`Tempo esgotado aguardando go2rtc na porta ${this.apiPort}. Logs: ${this.logs.slice(-5).join(' | ')}`);
  }

  scheduleRestart() {
    if (this.stopping || this.restartTimer) return;
    this.restartTimer = setTimeout(async () => {
      this.restartTimer = null;
      if (this.stopping) return;
      try {
        await this.start();
        if (this.lastSyncData) {
          await this.syncStreams(this.lastSyncData.pdvs, this.lastSyncData.dvrs);
        }
      } catch (err) {
        this.appendLog(`Falha ao reiniciar go2rtc: ${err.message}`);
        this.scheduleRestart();
      }
    }, 1500);
  }

  async putStream(name, srcUrl) {
    const q = `/api/streams?name=${encodeURIComponent(name)}&src=${encodeURIComponent(srcUrl)}`;
    const res = await httpRequest(this.apiPort, 'PUT', q);
    if (res.status < 200 || res.status >= 300) {
      throw new Error(`Falha ao registrar stream ${name} (HTTP ${res.status}): ${res.body}`);
    }
  }

  async deleteStream(name) {
    const q = `/api/streams?src=${encodeURIComponent(name)}`;
    const res = await httpRequest(this.apiPort, 'DELETE', q);
    if (res.status < 200 || res.status >= 300) {
      throw new Error(`Falha ao remover stream ${name} (HTTP ${res.status}): ${res.body}`);
    }
  }

  async getStreams() {
    if (!this.started) return {};
    const res = await httpRequest(this.apiPort, 'GET', '/api/streams');
    if (res.status < 200 || res.status >= 300) {
      throw new Error(`Falha ao listar streams (HTTP ${res.status})`);
    }
    return JSON.parse(res.body || '{}');
  }

  async syncStreams(pdvs = [], dvrs = []) {
    this.lastSyncData = { pdvs, dvrs };

    const desiredExec = new Map();
    const desiredApi = new Map();
    for (const pdv of pdvs) {
      if (!pdv || !pdv.enabled) continue;
      const { subUrl, mainUrl } = buildRtspUrls(pdv, dvrs);
      if (subUrl) {
        if (subUrl.startsWith('exec:')) {
          desiredExec.set(`pdv_${pdv.id}_sub`, subUrl);
          if (!subUrl.includes(' --mjpeg')) {
            desiredExec.set(`pdv_${pdv.id}_sub_mjpeg`, `${subUrl} --mjpeg`);
          }
        } else {
          desiredApi.set(`pdv_${pdv.id}_sub`, subUrl);
        }
      }
      if (mainUrl) {
        if (mainUrl.startsWith('exec:')) {
          desiredExec.set(`pdv_${pdv.id}_main`, mainUrl);
          if (!mainUrl.includes(' --mjpeg')) {
            desiredExec.set(`pdv_${pdv.id}_main_mjpeg`, `${mainUrl} --mjpeg`);
          }
        } else {
          desiredApi.set(`pdv_${pdv.id}_main`, mainUrl);
        }
      }
    }

    let execChanged = desiredExec.size !== this.yamlExecStreams.size;
    if (!execChanged) {
      for (const [key, url] of desiredExec) {
        if (this.yamlExecStreams.get(key) !== url) {
          execChanged = true;
          break;
        }
      }
    }

    if (execChanged) {
      this.yamlExecStreams = desiredExec;
      if (this.started) {
        if (this.apiPort) {
          this.preferredPort = this.apiPort;
        }
        await this.stop();
        await this.start();
      }
    }

    if (!this.started || !this.apiPort) return;

    for (const [key] of this.registeredStreams) {
      if (!desiredApi.has(key)) {
        try {
          await this.deleteStream(key);
        } catch (err) {
          this.appendLog(err.message);
        }
        this.registeredStreams.delete(key);
      }
    }

    for (const [key, url] of desiredApi) {
      if (this.registeredStreams.get(key) !== url) {
        try {
          await this.putStream(key, url);
          this.registeredStreams.set(key, url);
        } catch (err) {
          this.appendLog(err.message);
        }
      }
    }
  }

  async stop() {
    this.stopping = true;
    this.started = false;
    if (this.restartTimer) {
      clearTimeout(this.restartTimer);
      this.restartTimer = null;
    }

    const child = this.child;
    this.child = null;

    if (child && child.pid) {
      const pid = child.pid;
      await new Promise((resolve) => {
        let settled = false;
        let failsafeTimer = null;
        const done = () => {
          if (!settled) {
            settled = true;
            if (failsafeTimer) clearTimeout(failsafeTimer);
            resolve();
          }
        };

        child.once('exit', done);

        if (process.platform === 'win32') {
          execFile('taskkill', ['/pid', String(pid), '/T', '/F'], { windowsHide: true }, () => done());
          failsafeTimer = setTimeout(() => {
            try {
              child.kill();
            } catch {
              // Ignore if already dead
            }
            done();
          }, 1500);
        } else {
          try {
            child.kill();
          } catch {
            // Ignore if already dead
          }
          failsafeTimer = setTimeout(() => {
            try {
              process.kill(pid, 'SIGKILL');
            } catch {
              // Ignore
            }
            done();
          }, 500);
        }
      });
    }

    if (this.yamlPath) {
      try {
        if (fs.existsSync(this.yamlPath)) fs.unlinkSync(this.yamlPath);
      } catch {
        // Ignore cleanup failure
      }
      this.yamlPath = null;
    }

    this.registeredStreams.clear();
  }
}

module.exports = {
  Go2RtcManager,
  findFreePort
};
