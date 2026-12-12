'use strict';

const { contextBridge, ipcRenderer } = require('electron');

contextBridge.exposeInMainWorld('monitorApi', {
  getConfig: () => ipcRenderer.invoke('config:get'),
  saveConfig: (config) => ipcRenderer.invoke('config:save', config),
  exportJson: () => ipcRenderer.invoke('config:exportJson'),
  importJson: () => ipcRenderer.invoke('config:importJson'),
  exportCsv: () => ipcRenderer.invoke('config:exportCsv'),
  importCsv: () => ipcRenderer.invoke('config:importCsv'),
  importIvmsCsv: () => ipcRenderer.invoke('config:importIvmsCsv'),

  listDisplays: () => ipcRenderer.invoke('displays:list'),
  identifyDisplays: () => ipcRenderer.invoke('displays:identify'),
  relaunchTvs: () => ipcRenderer.invoke('windows:relaunchTvs'),
  openConfig: () => ipcRenderer.invoke('windows:openConfig'),
  toggleFullscreen: (tvIndex) => ipcRenderer.invoke('windows:toggleFullscreen', tvIndex),

  rotationNext: (tvIndex) => ipcRenderer.invoke('rotation:next', tvIndex),
  rotationPrev: (tvIndex) => ipcRenderer.invoke('rotation:prev', tvIndex),
  rotationSetPaused: (tvIndex, paused) => ipcRenderer.invoke('rotation:setPaused', { tvIndex, paused }),
  rotationGetState: (tvIndex) => ipcRenderer.invoke('rotation:getState', tvIndex),

  testVnc: (payload) => ipcRenderer.invoke('test:vnc', payload),
  testRtsp: (payload) => ipcRenderer.invoke('test:rtsp', payload),
  listDvrChannels: (payload) => ipcRenderer.invoke('dvr:listChannels', payload),
  saveSnapshot: (payload) => ipcRenderer.invoke('snapshot:save', payload),
  getRuntimeInfo: () => ipcRenderer.invoke('runtime:info'),

  onRotationState: (callback) => {
    const listener = (_event, state) => callback(state);
    ipcRenderer.on('rotation:state', listener);
    return () => ipcRenderer.removeListener('rotation:state', listener);
  },
  onConfigUpdated: (callback) => {
    const listener = (_event, cfg) => callback(cfg);
    ipcRenderer.on('config:updated', listener);
    return () => ipcRenderer.removeListener('config:updated', listener);
  }
});
