const RECONNECT_DELAYS_MS = [3000, 5000, 10000, 15000];
const STREAM_MODE_CACHE = new Map();

const CANDIDATE_MSE_CODECS = [
  'avc1.640029',
  'avc1.4D4029',
  'avc1.42E01E',
  'hvc1.1.6.L93.B0',
  'hvc1.1.6.L120.B0',
  'hvc1.1.6.L153.B0',
  'hev1.1.6.L93.B0',
  'hev1.1.6.L120.B0',
  'hev1.1.6.L153.B0',
  'mp4a.40.2',
  'opus'
];

function getSupportedMseCodecs() {
  if (typeof MediaSource === 'undefined') return '';
  return CANDIDATE_MSE_CODECS.filter((codec) => {
    const type = codec.startsWith('mp4a') || codec === 'opus'
      ? `audio/mp4; codecs="${codec}"`
      : `video/mp4; codecs="${codec}"`;
    try {
      return MediaSource.isTypeSupported(type);
    } catch {
      return false;
    }
  }).join(',');
}

export class Go2RtcPlayer {
  constructor({ videoEl, go2rtcPort, streamName, hidden = false, onStatus }) {
    this.videoEl = videoEl;
    this.go2rtcPort = go2rtcPort;
    this.streamName = streamName;
    this.hidden = Boolean(hidden);
    this.onStatus = onStatus || (() => {});

    this.destroyed = false;
    this.attempt = 0;
    this.preferredMode = STREAM_MODE_CACHE.get(streamName) || 'webrtc'; // 'webrtc' | 'mse' | 'mjpeg'
    this.ws = null;
    this.pc = null;
    this.ms = null;
    this.sb = null;
    this.objectUrl = null;
    this.mseQueue = [];
    this.reconnectTimer = null;
    this.connectTimeout = null;
    this.videoFrameCleanup = null;
    this.mjpegObjectUrl = null;
    this.mjpegDecoding = false;
    this.online = false;
    this.lastFrameAt = 0;
    this.hasRenderedFrame = false;
    this.pendingHiddenFrame = null;
    this.mjpegDecodeTimer = null;
    this.watchdogTimer = null;
    this.lastVideoTime = -1;
    this.lastVideoFrames = -1;

    this.imgEl = null;
    if (this.videoEl && this.videoEl.parentElement) {
      this.imgEl = document.createElement('img');
      this.imgEl.className = `${this.videoEl.className || 'cam-video'} cam-mjpeg`;
      this.imgEl.alt = 'Câmera';
      this.imgEl.hidden = true;
      this.videoEl.insertAdjacentElement('afterend', this.imgEl);
    }
  }

  getActiveStreamName() {
    if (this.preferredMode === 'mjpeg-fallback' && this.streamName && !this.streamName.endsWith('_mjpeg')) {
      return `${this.streamName}_mjpeg`;
    }
    return this.streamName;
  }

  isMjpegMode() {
    return this.preferredMode === 'mjpeg' || this.preferredMode === 'mjpeg-fallback';
  }

  switchToMjpegFallback() {
    if (this.destroyed) return;
    if (this.reconnectTimer) {
      clearTimeout(this.reconnectTimer);
      this.reconnectTimer = null;
    }
    this.preferredMode = 'mjpeg-fallback';
    this.cleanupConnection();
    this.onStatus('connecting', 'Compatibilidade H.265 (MJPEG)...');
    this.reconnectTimer = setTimeout(() => {
      this.reconnectTimer = null;
      if (!this.destroyed) {
        this.start();
      }
    }, 200);
  }

  resetConnectTimeout() {
    this.clearConnectTimeout();
    this.connectTimeout = setTimeout(() => {
      if (!this.destroyed) {
        this.scheduleReconnect('Timeout na câmera');
      }
    }, 15000);
  }

  start() {
    if (this.destroyed) return;
    if (this.reconnectTimer) {
      clearTimeout(this.reconnectTimer);
      this.reconnectTimer = null;
    }
    this.cleanupConnection();

    const activeStream = this.getActiveStreamName();
    if (!this.go2rtcPort || !activeStream) {
      this.onStatus('offline', 'Sem stream configurado');
      return;
    }

    this.onStatus('connecting', 'Conectando câmera...');
    this.resetConnectTimeout();

    const wsUrl = `ws://127.0.0.1:${this.go2rtcPort}/api/ws?src=${encodeURIComponent(activeStream)}`;
    let ws;
    try {
      ws = new WebSocket(wsUrl);
    } catch (err) {
      this.scheduleReconnect(`Erro WebSocket: ${err.message}`);
      return;
    }

    this.ws = ws;
    ws.binaryType = 'arraybuffer';

    ws.addEventListener('open', () => {
      if (this.destroyed || this.ws !== ws) return;
      if (this.isMjpegMode()) {
        this.startMjpeg();
      } else if (this.preferredMode === 'mse') {
        this.startMse();
      } else {
        this.startWebRtc();
      }
    });

    ws.addEventListener('message', (ev) => {
      if (this.destroyed || this.ws !== ws) return;
      if (typeof ev.data === 'string') {
        this.handleTextMessage(ev.data);
      } else if (ev.data instanceof ArrayBuffer) {
        if (this.isMjpegMode()) {
          this.handleMjpegFrame(ev.data);
        } else {
          this.handleBinaryFrame(ev.data);
        }
      }
    });

    ws.addEventListener('error', () => {
      if (this.destroyed || this.ws !== ws) return;
      this.scheduleReconnect('Falha na conexão com câmera');
    });

    ws.addEventListener('close', () => {
      if (this.destroyed || this.ws !== ws) return;
      this.scheduleReconnect('Reconectando câmera...');
    });
  }

  waitForVideoFrame(statusLabel) {
    this.clearVideoFrameListener();
    if (!this.videoEl) return;

    const markOnline = () => {
      if (this.destroyed || !this.videoEl) return;
      if (this.videoEl.videoWidth > 0 && this.videoEl.readyState >= 2) {
        this.clearVideoFrameListener();
        this.clearConnectTimeout();
        this.attempt = 0;
        this.online = true;
        this.lastFrameAt = Date.now();
        this.lastVideoTime = this.videoEl.currentTime || 0;
        this.lastVideoFrames = this.videoEl.getVideoPlaybackQuality?.()?.totalVideoFrames ?? -1;
        this.startWatchdog();
        if (this.streamName) STREAM_MODE_CACHE.set(this.streamName, this.preferredMode);
        this.onStatus('online', statusLabel);
      }
    };

    if (this.videoEl.videoWidth > 0 && this.videoEl.readyState >= 2) {
      markOnline();
      return;
    }

    const onFrame = () => markOnline();
    this.videoEl.addEventListener('loadeddata', onFrame);
    this.videoEl.addEventListener('playing', onFrame);
    this.videoEl.addEventListener('resize', onFrame);
    this.videoFrameCleanup = () => {
      if (this.videoEl) {
        this.videoEl.removeEventListener('loadeddata', onFrame);
        this.videoEl.removeEventListener('playing', onFrame);
        this.videoEl.removeEventListener('resize', onFrame);
      }
    };
  }

  clearVideoFrameListener() {
    if (this.videoFrameCleanup) {
      this.videoFrameCleanup();
      this.videoFrameCleanup = null;
    }
  }

  async startWebRtc() {
    if (this.destroyed || !this.ws || this.ws.readyState !== WebSocket.OPEN) return;

    try {
      const pc = new RTCPeerConnection({ iceServers: [] });
      this.pc = pc;
      pc.addTransceiver('video', { direction: 'recvonly' });

      pc.ontrack = (ev) => {
        if (this.destroyed || this.pc !== pc) return;
        const stream = ev.streams && ev.streams[0] ? ev.streams[0] : new MediaStream([ev.track]);
        this.videoEl.srcObject = stream;
        this.videoEl.muted = true;
        this.videoEl.play().catch(() => {});
        this.waitForVideoFrame('WebRTC ao vivo');
      };

      pc.onicecandidate = (ev) => {
        if (this.destroyed || this.pc !== pc || !this.ws || this.ws.readyState !== WebSocket.OPEN) return;
        this.ws.send(JSON.stringify({
          type: 'webrtc/candidate',
          value: ev.candidate ? ev.candidate.candidate : ''
        }));
      };

      pc.onconnectionstatechange = () => {
        if (this.destroyed || this.pc !== pc) return;
        const state = pc.connectionState;
        if (state === 'failed' || state === 'disconnected' || state === 'closed') {
          this.scheduleReconnect('Stream WebRTC desconectado');
        }
      };

      const offer = await pc.createOffer();
      await pc.setLocalDescription(offer);
      if (this.destroyed || this.pc !== pc || !this.ws || this.ws.readyState !== WebSocket.OPEN) return;

      this.ws.send(JSON.stringify({
        type: 'webrtc/offer',
        value: pc.localDescription.sdp
      }));
    } catch {
      this.preferredMode = 'mse';
      this.cleanupPeer();
      this.startMse();
    }
  }

  startMse() {
    if (this.destroyed || !this.ws || this.ws.readyState !== WebSocket.OPEN) return;
    const codecs = getSupportedMseCodecs();
    if (!codecs) {
      this.preferredMode = 'mjpeg';
      this.startMjpeg();
      return;
    }
    this.preferredMode = 'mse';
    this.ws.send(JSON.stringify({ type: 'mse', value: codecs }));
  }

  startMjpeg() {
    if (this.destroyed || !this.imgEl || !this.ws || this.ws.readyState !== WebSocket.OPEN) {
      this.scheduleReconnect('MJPEG indisponível');
      return;
    }

    this.preferredMode = this.preferredMode === 'mjpeg-fallback' ? 'mjpeg-fallback' : 'mjpeg';
    this.cleanupPeer();
    this.cleanupMediaSource();
    this.clearVideoFrameListener();
    this.resetConnectTimeout();

    if (this.videoEl) {
      this.videoEl.hidden = true;
      this.videoEl.removeAttribute('src');
    }

    this.imgEl.hidden = false;
    this.ws.send(JSON.stringify({ type: 'mjpeg' }));
  }

  handleMjpegFrame(buf) {
    if (this.destroyed || !this.imgEl || !buf || buf.byteLength < 4) {
      return;
    }
    const view = new Uint8Array(buf);
    if (view[0] !== 0xff || view[1] !== 0xd8) {
      return;
    }

    this.lastFrameAt = Date.now();

    if (this.hidden && this.hasRenderedFrame) {
      this.pendingHiddenFrame = buf;
      return;
    }
    if (this.mjpegDecoding) {
      if (this.hidden) {
        this.pendingHiddenFrame = buf;
      }
      return;
    }

    this.mjpegDecoding = true;
    this.clearMjpegDecodeTimer();
    this.mjpegDecodeTimer = setTimeout(() => {
      this.mjpegDecodeTimer = null;
      this.mjpegDecoding = false;
    }, 2000);

    const nextUrl = URL.createObjectURL(new Blob([buf], { type: 'image/jpeg' }));
    const prevUrl = this.mjpegObjectUrl;
    this.mjpegObjectUrl = nextUrl;

    const img = this.imgEl;
    img.onload = () => {
      this.clearMjpegDecodeTimer();
      this.mjpegDecoding = false;
      if (prevUrl) URL.revokeObjectURL(prevUrl);
      if (this.destroyed || this.imgEl !== img) return;
      if (img.naturalWidth > 0) {
        this.hasRenderedFrame = true;
        this.lastFrameAt = Date.now();
        this.clearConnectTimeout();
        this.attempt = 0;
        if (!this.online) {
          this.online = true;
          this.startWatchdog();
        }
        if (this.streamName) STREAM_MODE_CACHE.set(this.streamName, this.preferredMode);
        this.onStatus('online', 'MJPEG ao vivo');
      }
    };
    img.onerror = () => {
      this.clearMjpegDecodeTimer();
      this.mjpegDecoding = false;
      if (prevUrl) URL.revokeObjectURL(prevUrl);
    };
    img.src = nextUrl;
  }

  setHidden(hidden) {
    const next = Boolean(hidden);
    const wasHidden = this.hidden;
    this.hidden = next;
    if (!wasHidden || next || this.destroyed) return;

    if (this.isMjpegMode()) {
      if (this.pendingHiddenFrame) {
        const buf = this.pendingHiddenFrame;
        this.pendingHiddenFrame = null;
        this.handleMjpegFrame(buf);
      }
    } else if (this.videoEl && this.online) {
      this.videoEl.play().catch(() => {});
      if (this.preferredMode === 'mse' && this.sb && !this.sb.updating && this.sb.buffered.length > 0) {
        try {
          const start = this.sb.buffered.start(0);
          const end = this.sb.buffered.end(this.sb.buffered.length - 1);
          if (end - this.videoEl.currentTime > 1.0 || this.videoEl.currentTime < start) {
            this.videoEl.currentTime = Math.max(start, end - 0.25);
          }
        } catch {
          // Ignore transient SourceBuffer range errors
        }
      }
    }
  }

  clearMjpegDecodeTimer() {
    if (this.mjpegDecodeTimer) {
      clearTimeout(this.mjpegDecodeTimer);
      this.mjpegDecodeTimer = null;
    }
  }

  clearWatchdog() {
    if (this.watchdogTimer) {
      clearInterval(this.watchdogTimer);
      this.watchdogTimer = null;
    }
  }

  startWatchdog() {
    this.clearWatchdog();
    this.watchdogTimer = setInterval(() => {
      if (this.destroyed || !this.online) return;
      const now = Date.now();

      if (!this.isMjpegMode() && this.videoEl) {
        const curTime = Number(this.videoEl.currentTime) || 0;
        const totalFrames = this.videoEl.getVideoPlaybackQuality?.()?.totalVideoFrames;
        const hasTotalFrames = typeof totalFrames === 'number' && Number.isFinite(totalFrames);

        if (curTime > this.lastVideoTime || (hasTotalFrames && totalFrames > this.lastVideoFrames)) {
          this.lastVideoTime = curTime;
          if (hasTotalFrames) this.lastVideoFrames = totalFrames;
          this.lastFrameAt = now;
        } else {
          if (this.videoEl.paused) {
            this.videoEl.play().catch(() => {});
          }
          if (this.preferredMode === 'mse' && this.sb && !this.sb.updating && this.sb.buffered.length > 0) {
            try {
              const start = this.sb.buffered.start(0);
              const end = this.sb.buffered.end(this.sb.buffered.length - 1);
              if (end - curTime > 1.5 || curTime < start) {
                this.videoEl.currentTime = Math.max(start, end - 0.25);
              }
            } catch {
              // Ignore transient SourceBuffer range errors
            }
          }
        }
      }

      if (this.lastFrameAt > 0 && (now - this.lastFrameAt) >= 15000) {
        this.scheduleReconnect('Câmera congelada — reconectando...');
      }
    }, 5000);
  }

  async handleTextMessage(raw) {
    let msg;
    try {
      msg = JSON.parse(raw);
    } catch {
      return;
    }

    if (msg.type === 'mjpeg') {
      return;
    }

    if (msg.type === 'webrtc/answer' && this.pc) {
      try {
        await this.pc.setRemoteDescription({ type: 'answer', sdp: msg.value });
      } catch {
        this.preferredMode = 'mse';
        this.cleanupPeer();
        this.resetConnectTimeout();
        this.startMse();
      }
      return;
    }

    if (msg.type === 'webrtc/candidate' && this.pc && msg.value) {
      try {
        await this.pc.addIceCandidate({ candidate: msg.value, sdpMid: '0' });
      } catch {
        // Ignore late ICE candidates
      }
      return;
    }

    if (msg.type === 'mse' && typeof msg.value === 'string') {
      this.initMediaSource(msg.value);
      return;
    }

    if (msg.type === 'error') {
      const errText = String(msg.value || 'Erro no stream');
      const isSourceJpeg = /video:JPEG\s*=>/i.test(errText);
      const isSourceH265 = /video:H265\s*=>/i.test(errText);

      if (this.preferredMode === 'webrtc') {
        if (isSourceJpeg) {
          this.preferredMode = 'mjpeg';
          this.cleanupPeer();
          this.resetConnectTimeout();
          this.startMjpeg();
        } else {
          const mseCodecs = getSupportedMseCodecs();
          const hasHevcMse = mseCodecs.includes('hvc1') || mseCodecs.includes('hev1');
          if (isSourceH265 && !hasHevcMse) {
            this.switchToMjpegFallback();
          } else {
            this.preferredMode = 'mse';
            this.cleanupPeer();
            this.resetConnectTimeout();
            this.startMse();
          }
        }
      } else if (this.preferredMode === 'mse') {
        if (isSourceJpeg) {
          this.preferredMode = 'mjpeg';
          this.resetConnectTimeout();
          this.startMjpeg();
        } else if (isSourceH265 || /codecs not matched/i.test(errText)) {
          this.switchToMjpegFallback();
        } else {
          this.preferredMode = 'mjpeg';
          this.resetConnectTimeout();
          this.startMjpeg();
        }
      } else if (this.preferredMode === 'mjpeg') {
        if (!isSourceJpeg && /codecs not matched/i.test(errText) && this.streamName && !this.streamName.endsWith('_mjpeg')) {
          this.switchToMjpegFallback();
        } else {
          this.scheduleReconnect(errText);
        }
      } else {
        this.scheduleReconnect(errText);
      }
    }
  }

  initMediaSource(mimeType) {
    if (this.destroyed || typeof MediaSource === 'undefined') return;
    if (!MediaSource.isTypeSupported(mimeType)) {
      this.preferredMode = 'mjpeg';
      this.startMjpeg();
      return;
    }

    this.cleanupMediaSource();
    this.ms = new MediaSource();
    this.objectUrl = URL.createObjectURL(this.ms);
    this.videoEl.srcObject = null;
    this.videoEl.src = this.objectUrl;
    this.videoEl.muted = true;
    this.waitForVideoFrame('MSE ao vivo');

    this.ms.addEventListener('sourceopen', () => {
      if (this.destroyed || !this.ms || this.ms.readyState !== 'open') return;
      try {
        this.sb = this.ms.addSourceBuffer(mimeType);
        this.sb.mode = 'segments';
        this.sb.addEventListener('updateend', () => {
          this.trimMseBuffer();
          this.flushMseQueue();
        });
        this.flushMseQueue();
        this.videoEl.play().catch(() => {});
      } catch (err) {
        this.scheduleReconnect(`Erro MSE: ${err.message}`);
      }
    }, { once: true });
  }

  handleBinaryFrame(buf) {
    if (this.destroyed) return;
    if (this.mseQueue.length > 60) {
      this.mseQueue.shift();
    }
    this.mseQueue.push(buf);
    this.flushMseQueue();
  }

  flushMseQueue() {
    if (this.destroyed || !this.sb || this.sb.updating || this.mseQueue.length === 0) return;
    if (!this.ms || this.ms.readyState !== 'open') return;
    const next = this.mseQueue.shift();
    try {
      this.sb.appendBuffer(next);
    } catch {
      this.scheduleReconnect('Reiniciando buffer de vídeo');
    }
  }

  trimMseBuffer() {
    if (this.destroyed || !this.sb || this.sb.updating) return;
    try {
      if (this.sb.buffered.length === 0) return;
      const start = this.sb.buffered.start(0);
      const end = this.sb.buffered.end(this.sb.buffered.length - 1);
      if (end - this.videoEl.currentTime > 1.5) {
        this.videoEl.currentTime = Math.max(start, end - 0.25);
      }
      if (end - start > 8) {
        this.sb.remove(start, end - 3);
      }
    } catch {
      // Ignore transient SourceBuffer range errors
    }
  }

  clearConnectTimeout() {
    if (this.connectTimeout) {
      clearTimeout(this.connectTimeout);
      this.connectTimeout = null;
    }
  }

  scheduleReconnect(reason) {
    if (this.destroyed) return;
    this.cleanupConnection();
    if (this.reconnectTimer) return;

    const delay = RECONNECT_DELAYS_MS[Math.min(this.attempt, RECONNECT_DELAYS_MS.length - 1)];
    this.attempt += 1;
    if (this.attempt >= 6 && this.streamName && STREAM_MODE_CACHE.has(this.streamName)) {
      STREAM_MODE_CACHE.delete(this.streamName);
      this.preferredMode = 'webrtc';
    }
    this.onStatus('offline', reason || 'Câmera offline');

    this.reconnectTimer = setTimeout(() => {
      this.reconnectTimer = null;
      if (!this.destroyed) {
        this.start();
      }
    }, delay);
  }

  closeWs() {
    const ws = this.ws;
    this.ws = null;
    if (ws) {
      try {
        ws.close();
      } catch {
        // Ignore
      }
    }
  }

  cleanupPeer() {
    const pc = this.pc;
    this.pc = null;
    if (pc) {
      try {
        pc.ontrack = null;
        pc.onicecandidate = null;
        pc.onconnectionstatechange = null;
        pc.close();
      } catch {
        // Ignore
      }
    }

    const srcStream = this.videoEl?.srcObject;
    if (srcStream && typeof srcStream.getTracks === 'function') {
      for (const track of srcStream.getTracks()) {
        try {
          track.stop();
        } catch {
          // Ignore
        }
      }
    }
    if (this.videoEl) {
      this.videoEl.srcObject = null;
    }
  }

  cleanupMediaSource() {
    this.mseQueue = [];
    this.sb = null;
    if (this.ms) {
      try {
        if (this.ms.readyState === 'open') {
          this.ms.endOfStream();
        }
      } catch {
        // Ignore
      }
      this.ms = null;
    }
    if (this.objectUrl) {
      URL.revokeObjectURL(this.objectUrl);
      this.objectUrl = null;
    }
  }

  cleanupConnection() {
    this.clearConnectTimeout();
    this.clearWatchdog();
    this.clearMjpegDecodeTimer();
    this.clearVideoFrameListener();
    this.closeWs();
    this.cleanupPeer();
    this.cleanupMediaSource();
    this.mjpegDecoding = false;
    this.online = false;
    this.hasRenderedFrame = false;
    this.pendingHiddenFrame = null;
    this.lastFrameAt = 0;
    this.lastVideoTime = -1;
    this.lastVideoFrames = -1;

    if (this.imgEl) {
      this.imgEl.onload = null;
      this.imgEl.onerror = null;
      this.imgEl.src = '';
      this.imgEl.hidden = true;
    }

    if (this.mjpegObjectUrl) {
      URL.revokeObjectURL(this.mjpegObjectUrl);
      this.mjpegObjectUrl = null;
    }

    if (this.videoEl) {
      this.videoEl.hidden = false;
      this.videoEl.removeAttribute('src');
      try {
        this.videoEl.load();
      } catch {
        // Ignore
      }
    }
  }

  destroy() {
    this.destroyed = true;
    if (this.reconnectTimer) {
      clearTimeout(this.reconnectTimer);
      this.reconnectTimer = null;
    }
    this.cleanupConnection();
    if (this.imgEl) {
      this.imgEl.remove();
      this.imgEl = null;
    }
  }
}
