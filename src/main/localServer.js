'use strict';

const fs = require('fs');
const path = require('path');
const http = require('http');
const net = require('net');
const crypto = require('crypto');
const { WebSocketServer, WebSocket } = require('ws');
const { findFreePort } = require('./go2rtcManager');

const MIME_TYPES = {
  '.html': 'text/html; charset=utf-8',
  '.css': 'text/css; charset=utf-8',
  '.js': 'application/javascript; charset=utf-8',
  '.map': 'application/json; charset=utf-8',
  '.png': 'image/png',
  '.ico': 'image/x-icon'
};

class LocalServer {
  constructor({
    preferredPort = 19841,
    rendererDir = path.join(__dirname, '..', 'renderer'),
    distRendererDir = path.join(__dirname, '..', '..', 'dist-renderer'),
    assetsDir = path.join(__dirname, '..', '..', 'assets'),
    getPdvById
  } = {}) {
    this.preferredPort = preferredPort;
    this.rendererDir = rendererDir;
    this.distRendererDir = distRendererDir;
    this.assetsDir = assetsDir;
    this.getPdvById = getPdvById || (() => null);

    this.port = null;
    this.wsToken = crypto.randomBytes(32).toString('hex');
    this.server = null;
    this.wss = null;
    this.activeSockets = new Set();

    this.staticRoutes = new Map([
      ['/', path.join(this.rendererDir, 'tv.html')],
      ['/tv.html', path.join(this.rendererDir, 'tv.html')],
      ['/config.html', path.join(this.rendererDir, 'config.html')],
      ['/styles.css', path.join(this.rendererDir, 'styles.css')],
      ['/tv.bundle.js', path.join(this.distRendererDir, 'tv.bundle.js')],
      ['/tv.bundle.js.map', path.join(this.distRendererDir, 'tv.bundle.js.map')],
      ['/config.bundle.js', path.join(this.distRendererDir, 'config.bundle.js')],
      ['/config.bundle.js.map', path.join(this.distRendererDir, 'config.bundle.js.map')],
      ['/icon.png', path.join(this.assetsDir, 'icon.png')]
    ]);
  }

  async start() {
    if (this.server) {
      return { port: this.port, wsToken: this.wsToken };
    }

    this.port = await findFreePort(this.preferredPort);

    this.wss = new WebSocketServer({
      noServer: true,
      handleProtocols: (protocols) => (protocols.has('binary') ? 'binary' : false)
    });

    this.server = http.createServer((req, res) => {
      if (req.method !== 'GET' && req.method !== 'HEAD') {
        res.writeHead(405, { 'Content-Type': 'text/plain; charset=utf-8' });
        res.end('Method Not Allowed');
        return;
      }

      let pathname = '/';
      try {
        const parsed = new URL(req.url || '/', `http://127.0.0.1:${this.port}`);
        pathname = parsed.pathname;
      } catch {
        res.writeHead(400);
        res.end('Bad Request');
        return;
      }

      const filePath = this.staticRoutes.get(pathname);
      if (!filePath || !fs.existsSync(filePath)) {
        res.writeHead(404, { 'Content-Type': 'text/plain; charset=utf-8' });
        res.end('Not Found');
        return;
      }

      const ext = path.extname(filePath).toLowerCase();
      const contentType = MIME_TYPES[ext] || 'application/octet-stream';

      res.writeHead(200, {
        'Content-Type': contentType,
        'Cache-Control': 'no-store'
      });

      if (req.method === 'HEAD') {
        res.end();
        return;
      }

      const stream = fs.createReadStream(filePath);
      stream.on('error', () => {
        if (!res.headersSent) res.writeHead(500);
        res.end();
      });
      stream.pipe(res);
    });

    this.server.on('upgrade', (req, socket, head) => {
      let urlObj;
      try {
        urlObj = new URL(req.url || '/', `http://127.0.0.1:${this.port}`);
      } catch {
        socket.write('HTTP/1.1 400 Bad Request\r\n\r\n');
        socket.destroy();
        return;
      }

      if (urlObj.pathname !== '/vnc') {
        socket.write('HTTP/1.1 404 Not Found\r\n\r\n');
        socket.destroy();
        return;
      }

      const token = urlObj.searchParams.get('token') || '';
      const pdvId = urlObj.searchParams.get('pdvId') || '';

      if (!token || token.length !== this.wsToken.length) {
        socket.write('HTTP/1.1 403 Forbidden\r\n\r\n');
        socket.destroy();
        return;
      }

      const tokenValid = crypto.timingSafeEqual(
        Buffer.from(token, 'utf8'),
        Buffer.from(this.wsToken, 'utf8')
      );
      if (!tokenValid) {
        socket.write('HTTP/1.1 403 Forbidden\r\n\r\n');
        socket.destroy();
        return;
      }

      const pdv = this.getPdvById(pdvId);
      if (!pdv || !pdv.vncHost) {
        socket.write('HTTP/1.1 404 PDV Not Found\r\n\r\n');
        socket.destroy();
        return;
      }

      this.wss.handleUpgrade(req, socket, head, (ws) => {
        this.bridgeVnc(ws, pdv);
      });
    });

    await new Promise((resolve, reject) => {
      this.server.once('error', reject);
      this.server.listen(this.port, '127.0.0.1', resolve);
    });

    return { port: this.port, wsToken: this.wsToken };
  }

  bridgeVnc(ws, pdv) {
    const port = Number.parseInt(pdv.vncPort, 10) || 5900;
    const tcpSocket = net.createConnection({
      host: pdv.vncHost,
      port
    });
    tcpSocket.setNoDelay(true);
    tcpSocket.setKeepAlive(true, 15000);
    tcpSocket.setTimeout(10000);

    this.activeSockets.add(tcpSocket);
    this.activeSockets.add(ws);

    let closed = false;
    let resumeTimer = null;
    let pingTimer = null;
    let wsAlive = true;

    const cleanup = () => {
      if (closed) return;
      closed = true;
      if (resumeTimer) {
        clearInterval(resumeTimer);
        resumeTimer = null;
      }
      if (pingTimer) {
        clearInterval(pingTimer);
        pingTimer = null;
      }
      this.activeSockets.delete(tcpSocket);
      this.activeSockets.delete(ws);
      if (!tcpSocket.destroyed) {
        tcpSocket.destroy();
      }
      if (ws.readyState === WebSocket.OPEN || ws.readyState === WebSocket.CONNECTING) {
        try {
          ws.close();
        } catch {
          ws.terminate();
        }
      }
    };

    tcpSocket.once('connect', () => {
      tcpSocket.setTimeout(0);
    });

    tcpSocket.on('timeout', () => {
      cleanup();
    });

    tcpSocket.on('data', (chunk) => {
      if (ws.readyState !== WebSocket.OPEN) {
        cleanup();
        return;
      }
      if (ws.bufferedAmount > 2 * 1024 * 1024 && !tcpSocket.isPaused()) {
        tcpSocket.pause();
        if (!resumeTimer) {
          resumeTimer = setInterval(() => {
            if (closed || tcpSocket.destroyed) {
              clearInterval(resumeTimer);
              resumeTimer = null;
              return;
            }
            if (ws.bufferedAmount < 512 * 1024) {
              clearInterval(resumeTimer);
              resumeTimer = null;
              if (tcpSocket.isPaused()) tcpSocket.resume();
            }
          }, 100);
        }
      }
      ws.send(chunk, { binary: true }, () => {
        if (!closed && tcpSocket.isPaused() && ws.bufferedAmount < 512 * 1024) {
          if (resumeTimer) {
            clearInterval(resumeTimer);
            resumeTimer = null;
          }
          tcpSocket.resume();
        }
      });
    });

    tcpSocket.on('end', cleanup);
    tcpSocket.on('error', cleanup);
    tcpSocket.on('close', cleanup);

    ws.on('pong', () => {
      wsAlive = true;
    });

    pingTimer = setInterval(() => {
      if (closed || ws.readyState !== WebSocket.OPEN || !wsAlive) {
        cleanup();
        return;
      }
      wsAlive = false;
      try {
        ws.ping();
      } catch {
        cleanup();
      }
    }, 20000);

    ws.on('message', (data, isBinary) => {
      if (closed || tcpSocket.destroyed) return;
      const buf = Buffer.isBuffer(data) ? data : Buffer.from(data);
      if (isBinary || buf.length > 0) {
        tcpSocket.write(buf);
      }
    });

    ws.on('error', cleanup);
    ws.on('close', cleanup);
  }

  async stop() {
    for (const item of this.activeSockets) {
      try {
        if (typeof item.destroy === 'function') item.destroy();
        else if (typeof item.terminate === 'function') item.terminate();
      } catch {
        // Ignore
      }
    }
    this.activeSockets.clear();

    if (this.wss) {
      await new Promise((resolve) => this.wss.close(() => resolve()));
      this.wss = null;
    }

    if (this.server) {
      await new Promise((resolve) => this.server.close(() => resolve()));
      this.server = null;
    }
  }
}

module.exports = {
  LocalServer
};
