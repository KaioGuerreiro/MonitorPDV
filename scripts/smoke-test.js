'use strict';

const assert = require('assert');
const fs = require('fs');
const os = require('os');
const path = require('path');
const net = require('net');
const http = require('http');
const { execFileSync } = require('child_process');
const WebSocket = require('ws');

const {
  ConfigStore,
  buildRtspUrls,
  exportPdvsToCsv,
  importPdvsFromCsv,
  importDvrsFromIvmsCsv,
  mergeImportedDvrs
} = require('../src/main/configStore');
const { RotationEngine } = require('../src/main/rotationEngine');
const { LocalServer } = require('../src/main/localServer');
const { Go2RtcManager } = require('../src/main/go2rtcManager');

function testConfigStoreAndRtsp() {
  console.log('[1/4] Testando ConfigStore, RTSP URLs e CSV...');
  const tempDir = fs.mkdtempSync(path.join(os.tmpdir(), 'monitorpdv-cfg-'));
  try {
    const store = new ConfigStore({ configDir: tempDir });
    const initial = store.load();
    assert.strictEqual(initial.general.tvCount, 3);
    assert.strictEqual(initial.general.pdvsPerTv, 6);
    assert.strictEqual(initial.general.cameraFit, 'fill');
    assert.strictEqual(initial.general.vncFill, false);
    assert.strictEqual(initial.general.autoHideBar, false);
    assert.strictEqual(initial.general.keepStreamsAlive, true);

    initial.general.cameraFit = 'cover';
    initial.general.vncFill = true;
    initial.general.autoHideBar = true;
    initial.general.keepStreamsAlive = false;
    const savedLayout = store.save(initial);
    assert.strictEqual(savedLayout.general.cameraFit, 'cover');
    assert.strictEqual(savedLayout.general.vncFill, true);
    assert.strictEqual(savedLayout.general.autoHideBar, true);
    assert.strictEqual(savedLayout.general.keepStreamsAlive, false);

    const dvrHik = {
      id: 'dvr-1',
      name: 'DVR Hik',
      ip: '192.168.10.200',
      port: 554,
      user: 'admin',
      pass: 'S@nha#:%!',
      preset: 'hikvision'
    };
    const pdv1 = {
      id: 'pdv-1',
      name: 'PDV 01',
      tvIndex: 0,
      order: 0,
      enabled: true,
      vncHost: '192.168.10.101',
      vncPort: 5900,
      vncPassword: '123',
      cameraMode: 'dvr',
      dvrId: 'dvr-1',
      dvrChannel: 1
    };
    const pdv12 = { ...pdv1, id: 'pdv-12', name: 'PDV 12', dvrChannel: 12 };

    const urls1 = buildRtspUrls(pdv1, [dvrHik]);
    assert.strictEqual(
      urls1.subUrl,
      'rtsp://admin:S%40nha%23%3A%25!@192.168.10.200:554/Streaming/Channels/102'
    );
    assert.strictEqual(
      urls1.mainUrl,
      'rtsp://admin:S%40nha%23%3A%25!@192.168.10.200:554/Streaming/Channels/101'
    );

    const urls12 = buildRtspUrls(pdv12, [dvrHik]);
    assert.strictEqual(
      urls12.subUrl,
      'rtsp://admin:S%40nha%23%3A%25!@192.168.10.200:554/Streaming/Channels/1202'
    );
    assert.strictEqual(
      urls12.mainUrl,
      'rtsp://admin:S%40nha%23%3A%25!@192.168.10.200:554/Streaming/Channels/1201'
    );

    const dvrIntel = { ...dvrHik, id: 'dvr-2', name: 'DVR Intelbras', preset: 'intelbras', pass: 'abc' };
    const urlsIntel = buildRtspUrls({ ...pdv1, dvrId: 'dvr-2', dvrChannel: 4 }, [dvrIntel]);
    assert.strictEqual(
      urlsIntel.subUrl,
      'rtsp://admin:abc@192.168.10.200:554/cam/realmonitor?channel=4&subtype=1'
    );
    assert.strictEqual(
      urlsIntel.mainUrl,
      'rtsp://admin:abc@192.168.10.200:554/cam/realmonitor?channel=4&subtype=0'
    );

    // Atomic save + backup
    initial.dvrs = [dvrHik];
    initial.pdvs = [pdv1, pdv12];
    store.save(initial);
    store.save(initial);
    assert.ok(fs.existsSync(path.join(tempDir, 'config.json')));
    assert.ok(fs.existsSync(path.join(tempDir, 'config.backup.json')));

    // CSV round-trip
    const csv = exportPdvsToCsv([pdv1, pdv12], [dvrHik]);
    const reimported = importPdvsFromCsv(csv, [dvrHik]);
    assert.strictEqual(reimported.length, 2);
    assert.strictEqual(reimported[0].name, 'PDV 01');
    assert.strictEqual(reimported[0].dvrId, 'dvr-1');
    assert.strictEqual(reimported[1].dvrChannel, 12);

    // iVMS-4200 DVR CSV import + merge + hikvision-sdk command URL
    const ivmsCsv = [
      'Device Type,Name,IP Address,Port No.,Serial No.,User Name,Device Password,TLS',
      'Encoding Device,Loja Teste,203.0.113.10,8000,iDS-7232HQHI-M2/XT,demo_user,Demo@12345,0',
      'Encoding Device,Filial 2,198.51.100.20,8001,DS-7104HGHI-F1,admin,secret123,0'
    ].join('\r\n');
    const ivmsDvrs = importDvrsFromIvmsCsv(ivmsCsv);
    assert.strictEqual(ivmsDvrs.length, 2);
    assert.strictEqual(ivmsDvrs[0].name, 'Loja Teste');
    assert.strictEqual(ivmsDvrs[0].ip, '203.0.113.10');
    assert.strictEqual(ivmsDvrs[0].port, 8000);
    assert.strictEqual(ivmsDvrs[0].sdkPort, 8000);
    assert.strictEqual(ivmsDvrs[0].pass, 'Demo@12345');
    assert.strictEqual(ivmsDvrs[0].preset, 'hikvision-sdk');

    const sdkUrls = buildRtspUrls({ cameraMode: 'dvr', dvrId: ivmsDvrs[0].id, dvrChannel: 5 }, ivmsDvrs);
    assert.ok(sdkUrls.subUrl.startsWith('exec:./hikbridge.exe --stream '));
    assert.ok(sdkUrls.subUrl.includes('--port 8000'));
    assert.ok(sdkUrls.subUrl.includes('--channel 5 --subtype 1'));
    assert.ok(!sdkUrls.subUrl.includes('Demo@12345'), 'Credenciais devem ir em base64url');
    assert.ok(sdkUrls.mainUrl.includes('--channel 5 --subtype 0'));

    const existingWithCustomPort = [
      { ...ivmsDvrs[0], id: 'keep-id-1', port: 1554 }
    ];
    const merged = mergeImportedDvrs(existingWithCustomPort, ivmsDvrs);
    assert.strictEqual(merged.updated, 1);
    assert.strictEqual(merged.added, 1);
    assert.strictEqual(merged.dvrs.length, 2);
    assert.strictEqual(merged.dvrs[0].id, 'keep-id-1');
    assert.strictEqual(merged.dvrs[0].port, 1554);

    // Migrates legacy hikvision:554 entry to hikvision-sdk when reimported
    const legacyDvr = [{ ...ivmsDvrs[0], id: 'keep-id-2', preset: 'hikvision', port: 554 }];
    const migrated = mergeImportedDvrs(legacyDvr, ivmsDvrs);
    assert.strictEqual(migrated.dvrs[0].id, 'keep-id-2');
    assert.strictEqual(migrated.dvrs[0].preset, 'hikvision-sdk');
    assert.strictEqual(migrated.dvrs[0].port, 8000);
  } finally {
    fs.rmSync(tempDir, { recursive: true, force: true });
  }
  console.log('  OK!');
}

function makeTestPdvs(count = 24, tvCount = 3) {
  const perTv = Math.ceil(count / Math.max(1, tvCount));
  const pdvs = [];
  for (let i = 0; i < count; i++) {
    const num = String(i + 1).padStart(2, '0');
    pdvs.push({
      id: `test-pdv-${num}`,
      name: `PDV ${num}`,
      tvIndex: Math.min(tvCount - 1, Math.floor(i / perTv)),
      order: i,
      enabled: true,
      vncHost: `192.168.1.${101 + i}`,
      vncPort: 5900,
      vncPassword: '',
      cameraMode: 'none'
    });
  }
  return pdvs;
}

function testRotationEngine() {
  console.log('[2/4] Testando RotationEngine (modos per-tv e global)...');
  const demoPdvs = makeTestPdvs(24, 3); // 8 per TV

  // Mode 1: per-tv
  const enginePerTv = new RotationEngine();
  const events = [];
  enginePerTv.on('state', (st) => events.push(st));
  enginePerTv.configure({
    general: { tvCount: 3, pdvsPerTv: 6, rotationSeconds: 10, rotationMode: 'per-tv' },
    tvs: [
      { tvIndex: 0, label: 'TV 1' },
      { tvIndex: 1, label: 'TV 2' },
      { tvIndex: 2, label: 'TV 3' }
    ],
    pdvs: demoPdvs
  });

  for (let tv = 0; tv < 3; tv++) {
    const st = enginePerTv.getTvState(tv);
    assert.strictEqual(st.pageIndex, 0);
    assert.strictEqual(st.totalPages, 2);
    assert.strictEqual(st.pdvs.length, 6);
    assert.strictEqual(st.nextPagePdvs.length, 2);
    assert.strictEqual(st.activePdvIds.length, 8);
    assert.strictEqual(st.keepStreamsAlive, true);
    assert.ok(st.configRevision >= 1);
    assert.ok(st.connectionKeys[st.pdvs[0].id] && st.connectionKeys[st.pdvs[0].id].length === 16);
  }

  // Pause TV 0 only
  enginePerTv.setPaused(0, true);
  events.length = 0;

  for (let i = 0; i < 10; i++) {
    enginePerTv.tick();
  }

  // TV 0 remained at page 0 & 10s, while TV 1 and TV 2 rotated to page 1 (2 PDVs)
  assert.strictEqual(enginePerTv.getTvState(0).pageIndex, 0);
  assert.strictEqual(enginePerTv.getTvState(0).pdvs.length, 6);
  assert.strictEqual(enginePerTv.getTvState(1).pageIndex, 1);
  assert.strictEqual(enginePerTv.getTvState(1).pdvs.length, 2);
  assert.strictEqual(enginePerTv.getTvState(1).nextPagePdvs.length, 6);
  assert.strictEqual(enginePerTv.getTvState(2).pageIndex, 1);
  assert.strictEqual(enginePerTv.getTvState(2).pdvs.length, 2);

  // Confirm intermediate ticks set pageChanged: false
  const tv1Ticks = events.filter((e) => e.tvIndex === 1);
  assert.strictEqual(tv1Ticks.filter((e) => e.pageChanged).length, 1);
  assert.strictEqual(tv1Ticks.filter((e) => !e.pageChanged).length, 9);

  // Mode 2: global pool
  const engineGlobal = new RotationEngine();
  engineGlobal.configure({
    general: { tvCount: 3, pdvsPerTv: 6, rotationSeconds: 5, rotationMode: 'global' },
    tvs: [
      { tvIndex: 0, label: 'TV 1' },
      { tvIndex: 1, label: 'TV 2' },
      { tvIndex: 2, label: 'TV 3' }
    ],
    pdvs: demoPdvs
  });

  // Page 0: 1..6, 7..12, 13..18
  assert.strictEqual(engineGlobal.getTvState(0).pdvs[0].name, 'PDV 01');
  assert.strictEqual(engineGlobal.getTvState(0).pdvs[5].name, 'PDV 06');
  assert.strictEqual(engineGlobal.getTvState(1).pdvs[0].name, 'PDV 07');
  assert.strictEqual(engineGlobal.getTvState(2).pdvs[5].name, 'PDV 18');

  for (let i = 0; i < 5; i++) engineGlobal.tick();

  // Page 1: 19..24 on TV 0, empty on TV 1 & TV 2
  assert.strictEqual(engineGlobal.getTvState(0).pageIndex, 1);
  assert.strictEqual(engineGlobal.getTvState(0).pdvs.length, 6);
  assert.strictEqual(engineGlobal.getTvState(0).pdvs[0].name, 'PDV 19');
  assert.strictEqual(engineGlobal.getTvState(1).pdvs.length, 0);
  assert.strictEqual(engineGlobal.getTvState(2).pdvs.length, 0);

  for (let i = 0; i < 5; i++) engineGlobal.tick();
  // Wraps back to Page 0
  assert.strictEqual(engineGlobal.getTvState(0).pageIndex, 0);
  assert.strictEqual(engineGlobal.getTvState(0).pdvs[0].name, 'PDV 01');

  console.log('  OK!');
}

async function testLocalServerAndVncBridge() {
  console.log('[3/4] Testando LocalServer HTTP + Ponte WebSocket VNC autenticada...');
  // Start mock TCP echo VNC server
  const mockTcp = net.createServer((sock) => {
    sock.write(Buffer.from('RFB 003.008\n', 'ascii'));
    sock.on('data', (chunk) => sock.write(chunk));
  });
  await new Promise((resolve) => mockTcp.listen(0, '127.0.0.1', resolve));
  const mockPort = mockTcp.address().port;

  const mockPdv = {
    id: 'test-pdv-1',
    name: 'PDV Teste',
    vncHost: '127.0.0.1',
    vncPort: mockPort
  };

  const server = new LocalServer({
    preferredPort: 0,
    getPdvById: (id) => (id === mockPdv.id ? mockPdv : null)
  });

  try {
    const { port, wsToken } = await server.start();

    // Check HTTP static asset
    const httpRes = await new Promise((resolve, reject) => {
      http.get(`http://127.0.0.1:${port}/tv.bundle.js`, (res) => {
        res.resume();
        resolve(res.statusCode);
      }).on('error', reject);
    });
    assert.strictEqual(httpRes, 200);

    // Check valid VNC WebSocket relay
    const validWsUrl = `ws://127.0.0.1:${port}/vnc?token=${wsToken}&pdvId=${mockPdv.id}`;
    const received = [];
    await new Promise((resolve, reject) => {
      const ws = new WebSocket(validWsUrl, ['binary']);
      ws.on('error', reject);
      ws.on('message', (data) => {
        received.push(Buffer.from(data).toString('ascii'));
        if (received.length === 1) {
          ws.send(Buffer.from('PING_VNC', 'ascii'));
        } else if (received.length === 2) {
          ws.close();
          resolve();
        }
      });
    });
    assert.strictEqual(received[0], 'RFB 003.008\n');
    assert.strictEqual(received[1], 'PING_VNC');

    // Check invalid token rejected
    const badTokenRejected = await new Promise((resolve) => {
      const ws = new WebSocket(`ws://127.0.0.1:${port}/vnc?token=invalid_token&pdvId=${mockPdv.id}`, ['binary']);
      ws.on('unexpected-response', (_req, res) => {
        resolve(res.statusCode === 403);
      });
      ws.on('error', () => resolve(true));
      ws.on('open', () => {
        ws.close();
        resolve(false);
      });
    });
    assert.strictEqual(badTokenRejected, true);
  } finally {
    await server.stop();
    await new Promise((resolve) => mockTcp.close(resolve));
  }
  console.log('  OK!');
}

function isPidAlive(pid) {
  if (!pid) return false;
  try {
    const out = execFileSync('tasklist', ['/FI', `PID eq ${pid}`, '/NH'], { encoding: 'utf8' });
    return out.includes(String(pid));
  } catch {
    return false;
  }
}

async function testGo2RtcManager() {
  console.log('[4/4] Testando Go2RtcManager (start, PUT/GET/DELETE stream, stop limpo)...');
  const mgr = new Go2RtcManager({ preferredPort: 0 });
  let spawnedPid = null;
  try {
    const port = await mgr.start();
    assert.ok(port > 0);
    spawnedPid = mgr.child?.pid;
    assert.ok(spawnedPid > 0);

    await mgr.syncStreams(
      [
        {
          id: 'cam1',
          name: 'PDV 01',
          enabled: true,
          cameraMode: 'dvr',
          dvrId: 'dvr1',
          dvrChannel: 1
        }
      ],
      [
        {
          id: 'dvr1',
          name: 'DVR 1',
          ip: '127.0.0.1',
          port: 554,
          user: 'admin',
          pass: '1234',
          preset: 'hikvision'
        }
      ]
    );

    const streams = await mgr.getStreams();
    assert.ok(streams.pdv_cam1_sub, 'Stream pdv_cam1_sub deve existir em /api/streams');
    assert.ok(streams.pdv_cam1_main, 'Stream pdv_cam1_main deve existir em /api/streams');

    // Sync with empty list should delete registered streams
    await mgr.syncStreams([], []);
    const afterDelete = await mgr.getStreams();
    assert.strictEqual(afterDelete.pdv_cam1_sub, undefined);
    assert.strictEqual(afterDelete.pdv_cam1_main, undefined);

    // Sync with hikvision-sdk (exec:./hikbridge.exe) should reload YAML preserving API port
    await mgr.syncStreams(
      [
        {
          id: 'cam_sdk',
          name: 'PDV SDK',
          enabled: true,
          cameraMode: 'dvr',
          dvrId: 'dvr_sdk',
          dvrChannel: 5
        }
      ],
      [
        {
          id: 'dvr_sdk',
          name: 'DVR SDK',
          ip: '127.0.0.1',
          port: 8000,
          user: 'admin',
          pass: '1234',
          preset: 'hikvision-sdk'
        }
      ]
    );
    assert.strictEqual(mgr.apiPort, port, 'Go2RtcManager deve preservar a porta da API após recarregar YAML');
    spawnedPid = mgr.child?.pid;
    const sdkStreams = await mgr.getStreams();
    assert.ok(sdkStreams.pdv_cam_sdk_sub, 'Stream exec hikvision-sdk sub deve existir em /api/streams');
    assert.ok(sdkStreams.pdv_cam_sdk_main, 'Stream exec hikvision-sdk main deve existir em /api/streams');
    assert.ok(sdkStreams.pdv_cam_sdk_sub_mjpeg, 'Stream fallback exec _mjpeg sub deve existir em /api/streams');
    assert.ok(sdkStreams.pdv_cam_sdk_main_mjpeg, 'Stream fallback exec _mjpeg main deve existir em /api/streams');

    await mgr.syncStreams([], []);
    spawnedPid = mgr.child?.pid;
    const afterSdkClear = await mgr.getStreams();
    assert.strictEqual(afterSdkClear.pdv_cam_sdk_sub, undefined);
    assert.strictEqual(afterSdkClear.pdv_cam_sdk_main, undefined);
    assert.strictEqual(afterSdkClear.pdv_cam_sdk_sub_mjpeg, undefined);
    assert.strictEqual(afterSdkClear.pdv_cam_sdk_main_mjpeg, undefined);
  } finally {
    await mgr.stop();
  }

  assert.strictEqual(isPidAlive(spawnedPid), false, 'Processo go2rtc.exe deve encerrar completamente');
  console.log('  OK!');
}

async function main() {
  testConfigStoreAndRtsp();
  testRotationEngine();
  await testLocalServerAndVncBridge();
  await testGo2RtcManager();
  console.log('\nTodos os testes de smoke passaram!');
}

main().catch((err) => {
  console.error('\nFALHA NO SMOKE TEST:', err);
  process.exit(1);
});
