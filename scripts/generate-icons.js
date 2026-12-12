'use strict';

const fs = require('fs');
const path = require('path');
const zlib = require('zlib');

/**
 * Compute CRC32 for PNG chunks.
 */
function makeCrcTable() {
  const table = new Uint32Array(256);
  for (let n = 0; n < 256; n++) {
    let c = n;
    for (let k = 0; k < 8; k++) {
      c = (c & 1) ? (0xedb88320 ^ (c >>> 1)) : (c >>> 1);
    }
    table[n] = c >>> 0;
  }
  return table;
}

const CRC_TABLE = makeCrcTable();

function crc32(buf) {
  let c = 0xffffffff;
  for (let i = 0; i < buf.length; i++) {
    c = CRC_TABLE[(c ^ buf[i]) & 0xff] ^ (c >>> 8);
  }
  return (c ^ 0xffffffff) >>> 0;
}

function pngChunk(type, data) {
  const lenBuf = Buffer.alloc(4);
  lenBuf.writeUInt32BE(data.length, 0);
  const typeBuf = Buffer.from(type, 'ascii');
  const crcBuf = Buffer.alloc(4);
  const crcInput = Buffer.concat([typeBuf, data]);
  crcBuf.writeUInt32BE(crc32(crcInput), 0);
  return Buffer.concat([lenBuf, typeBuf, data, crcBuf]);
}

function encodePngRgba(width, height, rgba) {
  const signature = Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]);

  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(width, 0);
  ihdr.writeUInt32BE(height, 4);
  ihdr[8] = 8; // bit depth
  ihdr[9] = 6; // RGBA
  ihdr[10] = 0;
  ihdr[11] = 0;
  ihdr[12] = 0;

  const stride = width * 4;
  const raw = Buffer.alloc((stride + 1) * height);
  for (let y = 0; y < height; y++) {
    const rowStart = y * (stride + 1);
    raw[rowStart] = 0; // filter type None
    rgba.copy(raw, rowStart + 1, y * stride, (y + 1) * stride);
  }

  const compressed = zlib.deflateSync(raw, { level: 9 });
  return Buffer.concat([
    signature,
    pngChunk('IHDR', ihdr),
    pngChunk('IDAT', compressed),
    pngChunk('IEND', Buffer.alloc(0))
  ]);
}

function encodeIcoFromPng(pngBuf, size = 256) {
  const header = Buffer.alloc(6);
  header.writeUInt16LE(0, 0); // reserved
  header.writeUInt16LE(1, 2); // ICO type
  header.writeUInt16LE(1, 4); // 1 image

  const entry = Buffer.alloc(16);
  entry[0] = size >= 256 ? 0 : size;
  entry[1] = size >= 256 ? 0 : size;
  entry[2] = 0; // color count
  entry[3] = 0; // reserved
  entry.writeUInt16LE(1, 4); // color planes
  entry.writeUInt16LE(32, 6); // bpp
  entry.writeUInt32LE(pngBuf.length, 8);
  entry.writeUInt32LE(22, 12); // offset = 6 + 16

  return Buffer.concat([header, entry, pngBuf]);
}

function blendPixel(buf, width, height, x, y, r, g, b, a) {
  if (x < 0 || y < 0 || x >= width || y >= height || a <= 0) return;
  const idx = (y * width + x) * 4;
  const sa = Math.min(1, Math.max(0, a));
  const da = buf[idx + 3] / 255;
  const outA = sa + da * (1 - sa);
  if (outA <= 0) return;
  buf[idx] = Math.round((r * sa + buf[idx] * da * (1 - sa)) / outA);
  buf[idx + 1] = Math.round((g * sa + buf[idx + 1] * da * (1 - sa)) / outA);
  buf[idx + 2] = Math.round((b * sa + buf[idx + 2] * da * (1 - sa)) / outA);
  buf[idx + 3] = Math.round(outA * 255);
}

function roundedRectSdf(px, py, x, y, w, h, radius) {
  const cx = x + w / 2;
  const cy = y + h / 2;
  const dx = Math.abs(px - cx) - (w / 2 - radius);
  const dy = Math.abs(py - cy) - (h / 2 - radius);
  const outDist = Math.hypot(Math.max(dx, 0), Math.max(dy, 0));
  const inDist = Math.min(Math.max(dx, dy), 0);
  return outDist + inDist - radius;
}

function fillRoundedRect(buf, width, height, x, y, w, h, radius, colorFn) {
  const x0 = Math.max(0, Math.floor(x - 2));
  const y0 = Math.max(0, Math.floor(y - 2));
  const x1 = Math.min(width - 1, Math.ceil(x + w + 2));
  const y1 = Math.min(height - 1, Math.ceil(y + h + 2));
  for (let py = y0; py <= y1; py++) {
    for (let px = x0; px <= x1; px++) {
      const d = roundedRectSdf(px + 0.5, py + 0.5, x, y, w, h, radius);
      const coverage = Math.min(1, Math.max(0, 0.5 - d));
      if (coverage > 0) {
        const [r, g, b, a] = colorFn(px, py);
        blendPixel(buf, width, height, px, py, r, g, b, a * coverage);
      }
    }
  }
}

function fillCircle(buf, width, height, cx, cy, radius, r, g, b, a) {
  const x0 = Math.max(0, Math.floor(cx - radius - 2));
  const y0 = Math.max(0, Math.floor(cy - radius - 2));
  const x1 = Math.min(width - 1, Math.ceil(cx + radius + 2));
  const y1 = Math.min(height - 1, Math.ceil(cy + radius + 2));
  for (let py = y0; py <= y1; py++) {
    for (let px = x0; px <= x1; px++) {
      const d = Math.hypot(px + 0.5 - cx, py + 0.5 - cy) - radius;
      const coverage = Math.min(1, Math.max(0, 0.5 - d));
      if (coverage > 0) {
        blendPixel(buf, width, height, px, py, r, g, b, a * coverage);
      }
    }
  }
}

function generateIcon(size = 256) {
  const rgba = Buffer.alloc(size * size * 4);

  // Outer rounded dark-slate tile with subtle vertical gradient
  fillRoundedRect(rgba, size, size, 12, 12, size - 24, size - 24, 46, (px, py) => {
    const t = py / size;
    const r = Math.round(13 + t * 8);
    const g = Math.round(21 + t * 14);
    const b = Math.round(38 + t * 22);
    return [r, g, b, 1];
  });

  // Subtle cyan border highlight
  fillRoundedRect(rgba, size, size, 16, 16, size - 32, size - 32, 42, () => [56, 189, 248, 0.22]);
  fillRoundedRect(rgba, size, size, 20, 20, size - 40, size - 40, 38, (px, py) => {
    const t = py / size;
    return [Math.round(11 + t * 6), Math.round(17 + t * 10), Math.round(32 + t * 16), 1];
  });

  // Monitor frame
  fillRoundedRect(rgba, size, size, 38, 46, 180, 130, 16, () => [30, 41, 59, 1]);
  fillRoundedRect(rgba, size, size, 44, 52, 168, 118, 12, () => [8, 13, 24, 1]);

  // 2x3 PDV monitoring grid tiles inside the monitor
  const cols = 3;
  const rows = 2;
  const gx = 54;
  const gy = 62;
  const gap = 8;
  const cellW = (148 - gap * (cols - 1)) / cols;
  const cellH = (98 - gap * (rows - 1)) / rows;

  for (let row = 0; row < rows; row++) {
    for (let col = 0; col < cols; col++) {
      const cx = gx + col * (cellW + gap);
      const cy = gy + row * (cellH + gap);
      // Tile card
      fillRoundedRect(rgba, size, size, cx, cy, cellW, cellH, 6, () => [18, 30, 50, 1]);
      // Left half: VNC (cyan tint)
      fillRoundedRect(rgba, size, size, cx + 3, cy + 10, (cellW - 8) / 2, cellH - 13, 3, () => [56, 189, 248, 0.85]);
      // Right half: Camera (teal/emerald tint)
      fillRoundedRect(rgba, size, size, cx + 5 + (cellW - 8) / 2, cy + 10, (cellW - 8) / 2, cellH - 13, 3, () => [20, 184, 166, 0.88]);
      // Status dot
      fillCircle(rgba, size, size, cx + cellW - 6, cy + 5, 2.2, 34, 197, 94, 1);
    }
  }

  // Stand neck & base
  fillRoundedRect(rgba, size, size, 112, 176, 32, 22, 4, () => [51, 65, 85, 1]);
  fillRoundedRect(rgba, size, size, 84, 196, 88, 12, 6, () => [56, 189, 248, 0.9]);

  // Live indicator badge in top-right corner
  fillCircle(rgba, size, size, 210, 48, 16, 8, 13, 24, 1);
  fillCircle(rgba, size, size, 210, 48, 11, 34, 197, 94, 1);

  return encodePngRgba(size, size, rgba);
}

function main() {
  const assetsDir = path.join(__dirname, '..', 'assets');
  fs.mkdirSync(assetsDir, { recursive: true });

  const png256 = generateIcon(256);
  const pngPath = path.join(assetsDir, 'icon.png');
  const icoPath = path.join(assetsDir, 'icon.ico');

  fs.writeFileSync(pngPath, png256);
  fs.writeFileSync(icoPath, encodeIcoFromPng(png256, 256));

  console.log(`Ícones gerados: ${pngPath} (${png256.length} bytes), ${icoPath}`);
}

main();
