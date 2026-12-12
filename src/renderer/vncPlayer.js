import RFB from '@novnc/novnc';

const RECONNECT_DELAYS_MS = [3000, 5000, 10000, 15000];

export class VncPlayer {
  constructor({ containerEl, wsUrl, password = '', viewOnly = true, qualityLevel = 4, compressionLevel = 6, hidden = false, onStatus }) {
    this.containerEl = containerEl;
    this.wsUrl = wsUrl;
    this.password = password;
    this.viewOnly = viewOnly;
    this.qualityLevel = qualityLevel;
    this.compressionLevel = compressionLevel;
    this.hidden = Boolean(hidden);
    this.onStatus = onStatus || (() => {});

    this.destroyed = false;
    this.rfb = null;
    this.attempt = 0;
    this.reconnectTimer = null;
    this.authFailed = false;

    this.connected = false;
    this.connectTimeout = null;
    this.watchdogTimer = null;
    this.lastActivityAt = 0;
    this.probeSentAt = 0;
    this.lastFullRefreshAt = 0;
    this.rawWsCleanup = null;
  }

  start() {
    if (this.destroyed) return;
    this.cleanupRfb();

    if (!this.wsUrl) {
      this.onStatus('offline', 'VNC não configurado');
      return;
    }

    this.onStatus('connecting', 'Conectando VNC...');
    this.connectTimeout = setTimeout(() => {
      if (!this.destroyed && !this.connected) {
        this.scheduleReconnect('Timeout conectando VNC');
      }
    }, 15000);

    try {
      const rfb = new RFB(this.containerEl, this.wsUrl, {
        credentials: { password: this.password || '' },
        shared: true,
        wsProtocols: ['binary']
      });
      rfb.viewOnly = this.viewOnly;
      rfb.scaleViewport = true;
      rfb.resizeSession = false;
      rfb.qualityLevel = this.qualityLevel;
      rfb.compressionLevel = this.compressionLevel;
      rfb.background = '#080b11';

      let sentCredentials = false;

      rfb.addEventListener('connect', () => {
        if (this.destroyed || this.rfb !== rfb) return;
        if (this.connectTimeout) {
          clearTimeout(this.connectTimeout);
          this.connectTimeout = null;
        }
        this.connected = true;
        this.attempt = 0;
        this.authFailed = false;
        const now = Date.now();
        this.lastActivityAt = now;
        this.probeSentAt = 0;
        this.lastFullRefreshAt = now;

        const rawWs = rfb._sock?._websocket;
        if (rawWs && typeof rawWs.addEventListener === 'function') {
          const onMsg = () => {
            this.lastActivityAt = Date.now();
            this.probeSentAt = 0;
          };
          rawWs.addEventListener('message', onMsg);
          this.rawWsCleanup = () => {
            try {
              rawWs.removeEventListener('message', onMsg);
            } catch {
              // Ignore
            }
          };
        }

        this.startWatchdog();
        this.onStatus('online', 'VNC conectado');
      });

      rfb.addEventListener('credentialsrequired', () => {
        if (this.destroyed || this.rfb !== rfb) return;
        if (!sentCredentials && this.password) {
          sentCredentials = true;
          rfb.sendCredentials({ password: this.password });
        } else {
          this.authFailed = true;
          this.onStatus('offline', 'Senha VNC necessária ou incorreta');
          try {
            rfb.disconnect();
          } catch {
            // Ignore
          }
        }
      });

      rfb.addEventListener('securityfailure', (ev) => {
        if (this.destroyed || this.rfb !== rfb) return;
        this.authFailed = true;
        const reason = ev?.detail?.reason || 'Falha de autenticação VNC';
        this.onStatus('offline', reason);
      });

      rfb.addEventListener('disconnect', (ev) => {
        if (this.destroyed || this.rfb !== rfb) return;
        if (this.authFailed) return;
        const clean = ev?.detail?.clean;
        this.scheduleReconnect(clean ? 'VNC desconectado' : 'VNC inacessível');
      });

      this.rfb = rfb;
    } catch (err) {
      this.scheduleReconnect(`Erro VNC: ${err.message}`);
    }
  }

  sendFbUpdate(incremental, x, y, w, h) {
    if (!this.rfb || !this.connected || !this.rfb._sock || this.rfb._sock.readyState !== 'open') {
      return false;
    }
    if (typeof RFB.messages?.fbUpdateRequest !== 'function') {
      return false;
    }
    try {
      RFB.messages.fbUpdateRequest(this.rfb._sock, incremental, x, y, w, h);
      return true;
    } catch {
      return false;
    }
  }

  requestRefresh() {
    if (!this.rfb || !this.connected) return false;
    const w = this.rfb._fbWidth;
    const h = this.rfb._fbHeight;
    if (w > 0 && h > 0 && this.sendFbUpdate(false, 0, 0, w, h)) {
      this.lastFullRefreshAt = Date.now();
      return true;
    }
    return false;
  }

  startWatchdog() {
    if (this.watchdogTimer) {
      clearInterval(this.watchdogTimer);
      this.watchdogTimer = null;
    }
    this.watchdogTimer = setInterval(() => {
      if (this.destroyed || !this.connected || !this.rfb) return;
      const now = Date.now();

      if (this.probeSentAt > 0 && (now - this.probeSentAt) >= 10000) {
        this.scheduleReconnect('VNC congelado — reconectando...');
        return;
      }

      if (this.probeSentAt === 0 && (now - this.lastActivityAt) >= 12000) {
        if (this.sendFbUpdate(false, 0, 0, 1, 1)) {
          this.probeSentAt = now;
        }
        return;
      }

      if (!this.hidden && (now - this.lastFullRefreshAt) >= 30000 && this.rfb._fbWidth > 0 && this.rfb._fbHeight > 0) {
        this.requestRefresh();
      }
    }, 5000);
  }

  setHidden(hidden) {
    const next = Boolean(hidden);
    const wasHidden = this.hidden;
    this.hidden = next;
    if (wasHidden && !next && this.connected) {
      this.requestRefresh();
    }
  }

  setViewOnly(viewOnly) {
    this.viewOnly = Boolean(viewOnly);
    if (this.rfb) {
      this.rfb.viewOnly = this.viewOnly;
    }
  }

  scheduleReconnect(reason) {
    if (this.destroyed) return;
    this.cleanupRfb();
    if (this.reconnectTimer) return;

    const delay = RECONNECT_DELAYS_MS[Math.min(this.attempt, RECONNECT_DELAYS_MS.length - 1)];
    this.attempt += 1;
    this.onStatus('offline', reason || 'VNC offline');

    this.reconnectTimer = setTimeout(() => {
      this.reconnectTimer = null;
      if (!this.destroyed) {
        this.start();
      }
    }, delay);
  }

  cleanupRfb() {
    this.connected = false;
    this.probeSentAt = 0;
    if (this.connectTimeout) {
      clearTimeout(this.connectTimeout);
      this.connectTimeout = null;
    }
    if (this.watchdogTimer) {
      clearInterval(this.watchdogTimer);
      this.watchdogTimer = null;
    }
    if (this.rawWsCleanup) {
      this.rawWsCleanup();
      this.rawWsCleanup = null;
    }

    if (this.rfb) {
      const rfb = this.rfb;
      this.rfb = null;
      try {
        rfb.disconnect();
      } catch {
        // Ignore
      }
    }
    if (this.containerEl) {
      this.containerEl.replaceChildren();
    }
  }

  destroy() {
    this.destroyed = true;
    if (this.reconnectTimer) {
      clearTimeout(this.reconnectTimer);
      this.reconnectTimer = null;
    }
    this.cleanupRfb();
  }
}
