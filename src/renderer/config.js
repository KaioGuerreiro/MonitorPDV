let config = null;
let displays = [];
let editingPdvId = null;
let editingDvrId = null;
let toastTimer = null;

const toastEl = document.getElementById('toast');
const summaryBadgeEl = document.getElementById('summary-badge');
const countPdvsEl = document.getElementById('count-pdvs');
const countDvrsEl = document.getElementById('count-dvrs');

const pdvStoreGroupsEl = document.getElementById('pdv-store-groups');
const btnToggleAllStores = document.getElementById('btn-toggle-all-stores');
const tbodyDvrs = document.getElementById('tbody-dvrs');
const tbodyTvs = document.getElementById('tbody-tvs');
const displaysSummaryEl = document.getElementById('displays-summary');
const cfgMainEl = document.querySelector('.cfg-main');
const pdvReorderLiveEl = document.getElementById('pdv-reorder-live');
const expandedStores = new Set();
const dvrChannelsCache = new Map();
let channelLoadSeq = 0;
let activeDrag = null;
let liveAnnounceTimer = null;
let flipGeneration = 0;

// Tabs
const tabButtons = document.querySelectorAll('.cfg-tab');
const panels = {
  pdvs: document.getElementById('panel-pdvs'),
  dvrs: document.getElementById('panel-dvrs'),
  tvs: document.getElementById('panel-tvs'),
  backup: document.getElementById('panel-backup')
};

tabButtons.forEach((btn) => {
  btn.addEventListener('click', () => {
    const target = btn.dataset.tab;
    tabButtons.forEach((b) => b.setAttribute('aria-selected', String(b === btn)));
    Object.entries(panels).forEach(([key, panel]) => {
      panel.hidden = key !== target;
    });
  });
});

function showToast(msg, isError = false) {
  toastEl.textContent = msg;
  toastEl.classList.toggle('is-error', isError);
  toastEl.hidden = false;
  if (toastTimer) clearTimeout(toastTimer);
  toastTimer = setTimeout(() => {
    toastEl.hidden = true;
  }, 9000);
}

function makeLocalId(prefix) {
  return `${prefix}-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 7)}`;
}

function confirmAction(title, message) {
  return new Promise((resolve) => {
    const dlg = document.getElementById('dlg-confirm');
    document.getElementById('dlg-confirm-title').textContent = title;
    document.getElementById('dlg-confirm-msg').textContent = message;
    dlg.returnValue = '';
    const onClose = () => {
      const val = dlg.returnValue;
      dlg.returnValue = '';
      resolve(val === 'confirm');
    };
    dlg.addEventListener('close', onClose, { once: true });
    dlg.showModal();
  });
}

function updateCounts() {
  const pdvCount = config.pdvs.length;
  const dvrCount = config.dvrs.length;
  countPdvsEl.textContent = String(pdvCount);
  countDvrsEl.textContent = String(dvrCount);
  summaryBadgeEl.textContent = `${pdvCount} PDVs • ${dvrCount} DVRs • ${config.general.tvCount} TVs`;
}

function formatTvLabel(tvIndex) {
  if (tvIndex === 'auto') return 'Auto';
  const idx = Number(tvIndex);
  const tv = config.tvs[idx];
  return tv?.label || `TV ${idx + 1}`;
}

function formatCameraSummary(pdv) {
  if (pdv.cameraMode === 'none') return 'Sem câmera';
  if (pdv.cameraMode === 'url') {
    return pdv.rtspSubUrl || pdv.rtspMainUrl ? 'URL RTSP direta' : 'URL não informada';
  }
  const dvr = config.dvrs.find((d) => d.id === pdv.dvrId);
  if (!dvr) return `DVR não selecionado (Canal ${pdv.dvrChannel || 1})`;
  return `${dvr.name} • Canal ${pdv.dvrChannel || 1}`;
}

function getPdvStoreInfo(pdv) {
  if (pdv.cameraMode === 'dvr' && pdv.dvrId) {
    const dvr = config.dvrs.find((d) => d.id === pdv.dvrId);
    if (dvr) {
      return { key: `dvr:${dvr.id}`, label: dvr.name, dvrId: dvr.id };
    }
  }
  const m = /^(LOJA\s+\d+)/i.exec(pdv.name || '');
  if (m) {
    const norm = m[1].toUpperCase().replace(/\s+/g, ' ');
    return { key: `name:${norm}`, label: norm, dvrId: '' };
  }
  return { key: 'other', label: 'Outros / Sem Loja', dvrId: '' };
}

function groupPdvsByStore() {
  const groups = [];
  const byKey = new Map();
  config.pdvs.forEach((pdv) => {
    const info = getPdvStoreInfo(pdv);
    let grp = byKey.get(info.key);
    if (!grp) {
      grp = { key: info.key, label: info.label, dvrId: info.dvrId, pdvs: [] };
      byKey.set(info.key, grp);
      groups.push(grp);
    }
    grp.pdvs.push(pdv);
  });
  return groups;
}

function formatGroupTvsSummary(pdvs) {
  const labels = [];
  const seen = new Set();
  for (const p of pdvs) {
    const lbl = formatTvLabel(p.tvIndex);
    if (!seen.has(lbl)) {
      seen.add(lbl);
      labels.push(lbl);
    }
  }
  return labels.join(', ');
}

function syncToggleAllStoresBtn() {
  if (!btnToggleAllStores) return;
  const groups = [...pdvStoreGroupsEl.querySelectorAll('details.store-group')];
  if (groups.length === 0) {
    btnToggleAllStores.hidden = true;
    return;
  }
  btnToggleAllStores.hidden = false;
  const allOpen = groups.every((d) => d.open);
  btnToggleAllStores.setAttribute('aria-expanded', String(allOpen));
  btnToggleAllStores.textContent = allOpen ? 'Recolher todas' : 'Expandir todas';
}

function moveStoreGroup(storeKey, delta) {
  const groups = groupPdvsByStore();
  const idx = groups.findIndex((g) => g.key === storeKey);
  const target = idx + delta;
  if (idx < 0 || target < 0 || target >= groups.length) return;

  const [moved] = groups.splice(idx, 1);
  groups.splice(target, 0, moved);
  config.pdvs = groups.flatMap((g) => g.pdvs);
  reindexPdvs();
  renderPdvsTable();
  showToast(`Loja "${moved.label}" movida para a posição #${target + 1}. Clique em "Salvar e Aplicar nas TVs" para confirmar.`);
}

function buildPdvRowElement(pdv, indexInGroup, groupSize, tbody) {
  const tr = document.createElement('tr');
  tr.className = 'pdv-row';
  tr.dataset.pdvId = pdv.id;

  // Order controls (drag handle + up/down within store)
  const tdOrder = document.createElement('td');
  const orderWrap = document.createElement('div');
  orderWrap.className = 'row-actions';

  const dragBtn = document.createElement('button');
  dragBtn.type = 'button';
  dragBtn.className = 'btn btn-sm drag-handle';
  dragBtn.textContent = '⋮⋮';
  dragBtn.title = 'Arraste para reordenar';
  dragBtn.setAttribute('aria-label', `Arrastar ${pdv.name} para reordenar`);
  dragBtn.disabled = groupSize < 2;
  dragBtn.addEventListener('pointerdown', (ev) => startRowDrag(ev, tr, dragBtn, tbody));

  const upBtn = document.createElement('button');
  upBtn.type = 'button';
  upBtn.className = 'btn btn-sm';
  upBtn.textContent = '↑';
  upBtn.title = 'Mover para cima';
  upBtn.setAttribute('aria-label', `Mover ${pdv.name} para cima`);
  upBtn.disabled = indexInGroup === 0;
  upBtn.addEventListener('click', () => movePdvById(pdv.id, -1, upBtn, tbody));

  const downBtn = document.createElement('button');
  downBtn.type = 'button';
  downBtn.className = 'btn btn-sm';
  downBtn.textContent = '↓';
  downBtn.title = 'Mover para baixo';
  downBtn.setAttribute('aria-label', `Mover ${pdv.name} para baixo`);
  downBtn.disabled = indexInGroup === groupSize - 1;
  downBtn.addEventListener('click', () => movePdvById(pdv.id, 1, downBtn, tbody));
  orderWrap.append(dragBtn, upBtn, downBtn);
  tdOrder.appendChild(orderWrap);

  const tdName = document.createElement('td');
  tdName.innerHTML = `<strong>${escapeHtml(pdv.name)}</strong>`;

  const tdTv = document.createElement('td');
  tdTv.textContent = formatTvLabel(pdv.tvIndex);

  const tdVnc = document.createElement('td');
  tdVnc.textContent = pdv.vncHost ? `${pdv.vncHost}:${pdv.vncPort || 5900}` : '—';

  const tdCam = document.createElement('td');
  tdCam.textContent = formatCameraSummary(pdv);

  const tdActive = document.createElement('td');
  const chk = document.createElement('input');
  chk.type = 'checkbox';
  chk.checked = pdv.enabled !== false;
  chk.addEventListener('change', () => {
    pdv.enabled = chk.checked;
  });
  tdActive.appendChild(chk);

  const tdActions = document.createElement('td');
  const actWrap = document.createElement('div');
  actWrap.className = 'row-actions';

  const testBtn = document.createElement('button');
  testBtn.type = 'button';
  testBtn.className = 'btn btn-sm';
  testBtn.textContent = 'Testar';
  testBtn.addEventListener('click', async () => {
    showToast(`Testando ${pdv.name}...`);
    const vncRes = pdv.vncHost
      ? await window.monitorApi.testVnc({ host: pdv.vncHost, port: pdv.vncPort })
      : { ok: false, message: 'VNC não informado' };
    const rtspRes = pdv.cameraMode !== 'none'
      ? await window.monitorApi.testRtsp({ pdv, dvrs: config.dvrs })
      : { ok: true, message: 'Sem câmera' };
    const allOk = vncRes.ok && rtspRes.ok;
    showToast(`${pdv.name} — VNC: ${vncRes.message} | CAM: ${rtspRes.message}`, !allOk);
  });

  const editBtn = document.createElement('button');
  editBtn.type = 'button';
  editBtn.className = 'btn btn-sm';
  editBtn.textContent = 'Editar';
  editBtn.addEventListener('click', () => openPdvModal(pdv));

  const delBtn = document.createElement('button');
  delBtn.type = 'button';
  delBtn.className = 'btn btn-sm btn-danger';
  delBtn.textContent = 'Excluir';
  delBtn.addEventListener('click', async () => {
    if (await confirmAction('Excluir PDV', `Deseja remover "${pdv.name}"?`)) {
      const idx = config.pdvs.findIndex((p) => p.id === pdv.id);
      if (idx >= 0) config.pdvs.splice(idx, 1);
      reindexPdvs();
      renderAll();
    }
  });

  actWrap.append(testBtn, editBtn, delBtn);
  tdActions.appendChild(actWrap);

  tr.append(tdOrder, tdName, tdTv, tdVnc, tdCam, tdActive, tdActions);
  return tr;
}

function renderPdvsTable() {
  if (activeDrag) {
    activeDrag.cancel();
  }
  pdvStoreGroupsEl.replaceChildren();
  if (config.pdvs.length === 0) {
    const box = document.createElement('div');
    box.className = 'card-box';
    box.style.textAlign = 'center';
    box.style.color = 'var(--text-secondary)';
    box.innerHTML = 'Nenhum PDV cadastrado. Clique em <strong>+ Novo PDV</strong> ou <strong>⚡ Gerar PDVs em Lote</strong>.';
    pdvStoreGroupsEl.appendChild(box);
    syncToggleAllStoresBtn();
    return;
  }

  const groups = groupPdvsByStore();
  groups.forEach((group, groupIdx) => {
    const details = document.createElement('details');
    details.className = 'store-group';
    details.dataset.storeKey = group.key;
    details.open = expandedStores.has(group.key);
    details.addEventListener('toggle', () => {
      if (details.open) expandedStores.add(group.key);
      else expandedStores.delete(group.key);
      syncToggleAllStoresBtn();
    });

    const summary = document.createElement('summary');
    summary.className = 'store-summary';

    const storeName = document.createElement('span');
    storeName.className = 'store-name';
    storeName.textContent = group.label;

    const activeCount = group.pdvs.filter((p) => p.enabled !== false).length;
    const tvsSummary = formatGroupTvsSummary(group.pdvs);
    const storeMeta = document.createElement('span');
    storeMeta.className = 'store-meta';
    storeMeta.textContent = `${group.pdvs.length} PDV(s) • ${activeCount} ativo(s) • ${tvsSummary}`;

    const actions = document.createElement('div');
    actions.className = 'store-actions';

    const addBtn = document.createElement('button');
    addBtn.type = 'button';
    addBtn.className = 'btn btn-sm';
    addBtn.textContent = '+ PDV';
    addBtn.title = `Adicionar PDV em ${group.label}`;
    addBtn.addEventListener('click', (ev) => {
      ev.preventDefault();
      ev.stopPropagation();
      expandedStores.add(group.key);
      openPdvModal(null, {
        dvrId: group.dvrId,
        storeLabel: group.label,
        tvIndex: group.pdvs[0]?.tvIndex ?? 0
      });
    });

    const grpUpBtn = document.createElement('button');
    grpUpBtn.type = 'button';
    grpUpBtn.className = 'btn btn-sm';
    grpUpBtn.textContent = '↑';
    grpUpBtn.title = `Mover loja ${group.label} para cima`;
    grpUpBtn.disabled = groupIdx === 0;
    grpUpBtn.addEventListener('click', (ev) => {
      ev.preventDefault();
      ev.stopPropagation();
      moveStoreGroup(group.key, -1);
    });

    const grpDownBtn = document.createElement('button');
    grpDownBtn.type = 'button';
    grpDownBtn.className = 'btn btn-sm';
    grpDownBtn.textContent = '↓';
    grpDownBtn.title = `Mover loja ${group.label} para baixo`;
    grpDownBtn.disabled = groupIdx === groups.length - 1;
    grpDownBtn.addEventListener('click', (ev) => {
      ev.preventDefault();
      ev.stopPropagation();
      moveStoreGroup(group.key, 1);
    });

    actions.append(addBtn, grpUpBtn, grpDownBtn);
    summary.append(storeName, storeMeta, actions);

    const wrap = document.createElement('div');
    wrap.className = 'store-table-wrap';
    const table = document.createElement('table');
    table.className = 'data-table';
    table.innerHTML = `
      <thead>
        <tr>
          <th>Ordem</th>
          <th>PDV</th>
          <th>TV</th>
          <th>VNC (Tela)</th>
          <th>Câmera</th>
          <th>Ativo</th>
          <th>Ações</th>
        </tr>
      </thead>
    `;
    const tbody = document.createElement('tbody');
    tbody.className = 'store-tbody';

    group.pdvs.forEach((pdv, idxInGroup) => {
      tbody.appendChild(buildPdvRowElement(pdv, idxInGroup, group.pdvs.length, tbody));
    });

    table.appendChild(tbody);
    wrap.appendChild(table);
    details.append(summary, wrap);
    pdvStoreGroupsEl.appendChild(details);
  });

  syncToggleAllStoresBtn();
}

function rebuildPdvsOrderFromDom() {
  const pdvById = new Map(config.pdvs.map((p) => [p.id, p]));
  const allRows = [...pdvStoreGroupsEl.querySelectorAll('tr.pdv-row')];
  const next = allRows.map((r) => pdvById.get(r.dataset.pdvId)).filter(Boolean);
  if (next.length === config.pdvs.length) {
    config.pdvs = next;
    reindexPdvs();
  }
}

function reindexPdvs() {
  config.pdvs.forEach((p, idx) => {
    p.order = idx;
  });
}

function prefersReducedMotion() {
  return window.matchMedia && window.matchMedia('(prefers-reduced-motion: reduce)').matches;
}

function announceReorder(message) {
  if (!pdvReorderLiveEl) return;
  if (liveAnnounceTimer) {
    clearTimeout(liveAnnounceTimer);
    liveAnnounceTimer = null;
  }
  pdvReorderLiveEl.textContent = '';
  liveAnnounceTimer = setTimeout(() => {
    liveAnnounceTimer = null;
    if (pdvReorderLiveEl) pdvReorderLiveEl.textContent = message;
  }, 500);
}

function moveNodeBefore(container, item, referenceNode) {
  if ('moveBefore' in Element.prototype) {
    container.moveBefore(item, referenceNode);
  } else if (referenceNode) {
    referenceNode.before(item);
  } else {
    container.append(item);
  }
}

function syncPdvRowButtons(tbody) {
  const rows = [...tbody.querySelectorAll('tr.pdv-row')];
  const disableDrag = rows.length < 2;
  rows.forEach((row, idx) => {
    const btns = row.querySelectorAll('td:first-child button');
    const dragBtn = btns[0];
    const upBtn = btns[1];
    const downBtn = btns[2];
    if (dragBtn) dragBtn.disabled = disableDrag;
    if (upBtn) upBtn.disabled = idx === 0;
    if (downBtn) downBtn.disabled = idx === rows.length - 1;
  });
}

function animateRowFlip(rows, beforeRects, draggedRow = null, draggedReleaseRect = null) {
  if (prefersReducedMotion()) {
    if (draggedRow) draggedRow.classList.remove('is-dragging');
    return;
  }
  const gen = ++flipGeneration;
  for (const row of rows) {
    for (const anim of row.getAnimations()) {
      anim.finish();
    }
  }
  for (const row of rows) {
    const afterRect = row.getBoundingClientRect();
    const startRect = row === draggedRow && draggedReleaseRect ? draggedReleaseRect : beforeRects.get(row);
    if (!startRect) continue;
    const dx = startRect.left - afterRect.left;
    const dy = startRect.top - afterRect.top;
    if (Math.abs(dx) < 0.5 && Math.abs(dy) < 0.5) {
      if (row === draggedRow) row.classList.remove('is-dragging');
      continue;
    }
    const anim = row.animate(
      [
        { translate: `${dx}px ${dy}px` },
        { translate: '0px 0px' }
      ],
      { duration: 180, easing: 'cubic-bezier(0.2, 0, 0, 1)' }
    );
    if (row === draggedRow) {
      anim.finished.then(() => {
        if ((!activeDrag || activeDrag.row !== draggedRow) && flipGeneration === gen) {
          draggedRow.classList.remove('is-dragging');
        }
      }).catch(() => {
        if (!activeDrag || activeDrag.row !== draggedRow) {
          draggedRow.classList.remove('is-dragging');
        }
      });
    }
  }
}

function movePdvById(pdvId, delta, triggerBtn, tbody) {
  const rows = [...tbody.querySelectorAll('tr.pdv-row')];
  const index = rows.findIndex((r) => r.dataset.pdvId === pdvId);
  const target = index + delta;
  if (index < 0 || target < 0 || target >= rows.length) return;

  const row = rows[index];
  const beforeRects = new Map(rows.map((r) => [r, r.getBoundingClientRect()]));

  const refNode = delta > 0 ? (rows[target]?.nextElementSibling || null) : rows[target];
  moveNodeBefore(tbody, row, refNode);
  rebuildPdvsOrderFromDom();
  syncPdvRowButtons(tbody);
  row.scrollIntoView({ block: 'nearest', inline: 'nearest' });

  const btns = row.querySelectorAll('td:first-child button');
  const focusTarget = triggerBtn && !triggerBtn.disabled
    ? triggerBtn
    : (delta < 0 ? btns[2] : btns[1]);
  if (focusTarget) focusTarget.focus({ preventScroll: true });

  animateRowFlip([...tbody.querySelectorAll('tr.pdv-row')], beforeRects);
  const item = config.pdvs.find((p) => p.id === pdvId);
  if (item) {
    announceReorder(`${item.name} movido para a posição ${target + 1} de ${rows.length}.`);
  }
}

function startRowDrag(ev, row, handle, tbody) {
  if (ev.button !== 0 || activeDrag) return;
  const groupRows = [...tbody.querySelectorAll('tr.pdv-row')];
  if (groupRows.length < 2) return;
  ev.preventDefault();

  for (const anim of row.getAnimations()) {
    anim.finish();
  }

  const pointerId = ev.pointerId;
  const startY = ev.clientY;
  const startScrollTop = cfgMainEl ? cfgMainEl.scrollTop : 0;
  let lastClientY = ev.clientY;
  let beforeRow = row.nextElementSibling;
  let rafId = 0;
  let lastFrameTs = 0;
  let cleaned = false;

  try {
    handle.setPointerCapture(pointerId);
  } catch {
    // Fallback works with document pointer listeners
  }

  row.classList.add('is-dragging');
  document.documentElement.classList.add('is-dragging-pdvs');

  const computeDropTarget = (clientY) => {
    const siblings = [...tbody.querySelectorAll('tr.pdv-row')].filter((r) => r !== row);
    const bodyRect = tbody.getBoundingClientRect();
    const clampedY = Math.min(bodyRect.bottom, Math.max(bodyRect.top, clientY));

    let nextSibling = null;
    for (const sib of siblings) {
      const r = sib.getBoundingClientRect();
      if (clampedY < r.top + r.height / 2) {
        nextSibling = sib;
        break;
      }
    }

    beforeRow = nextSibling;
    const isNoOp = beforeRow === row.nextElementSibling;
    if (isNoOp || siblings.length === 0) {
      delete tbody.dataset.drop;
      tbody.style.removeProperty('--drop-x');
      tbody.style.removeProperty('--drop-y');
      tbody.style.removeProperty('--drop-w');
      return;
    }

    let dropY;
    if (beforeRow) {
      const idx = siblings.indexOf(beforeRow);
      if (idx > 0) {
        const prevRect = siblings[idx - 1].getBoundingClientRect();
        const nextRect = beforeRow.getBoundingClientRect();
        dropY = (prevRect.bottom + nextRect.top) / 2;
      } else {
        dropY = beforeRow.getBoundingClientRect().top;
      }
    } else {
      dropY = siblings[siblings.length - 1].getBoundingClientRect().bottom;
    }

    tbody.dataset.drop = 'true';
    tbody.style.setProperty('--drop-x', `${bodyRect.left}px`);
    tbody.style.setProperty('--drop-y', `${dropY}px`);
    tbody.style.setProperty('--drop-w', `${bodyRect.width}px`);
  };

  const updateDraggedPosition = () => {
    const scrollDelta = (cfgMainEl ? cfgMainEl.scrollTop : 0) - startScrollTop;
    const dy = (lastClientY - startY) + scrollDelta;
    row.style.translate = `0px ${dy}px`;
    computeDropTarget(lastClientY);
  };

  const autoScrollStep = (ts) => {
    if (cleaned) return;
    const dt = lastFrameTs ? Math.min(48, ts - lastFrameTs) : 16;
    lastFrameTs = ts;

    if (cfgMainEl) {
      const rect = cfgMainEl.getBoundingClientRect();
      const rowH = row.getBoundingClientRect().height || 42;
      const zone = Math.min(rect.height / 3, Math.max(44, rowH * 1.4));
      let speed = 0;

      if (lastClientY < rect.top + zone) {
        const dist = (rect.top + zone) - lastClientY;
        const ratio = Math.min(2.2, dist / zone);
        speed = -ratio * 0.55;
      } else if (lastClientY > rect.bottom - zone) {
        const dist = lastClientY - (rect.bottom - zone);
        const ratio = Math.min(2.2, dist / zone);
        speed = ratio * 0.55;
      }

      if (speed !== 0) {
        const prevTop = cfgMainEl.scrollTop;
        cfgMainEl.scrollTop += speed * dt;
        if (cfgMainEl.scrollTop !== prevTop) {
          updateDraggedPosition();
        }
      }
    }

    rafId = requestAnimationFrame(autoScrollStep);
  };

  const cleanupDrag = () => {
    if (cleaned) return;
    cleaned = true;
    activeDrag = null;
    if (rafId) cancelAnimationFrame(rafId);
    document.removeEventListener('pointermove', onPointerMove);
    document.removeEventListener('pointerup', onPointerUp);
    document.removeEventListener('pointercancel', onPointerCancel);
    document.removeEventListener('keydown', onKeyDown, true);
    handle.removeEventListener('lostpointercapture', onLostCapture);
    delete tbody.dataset.drop;
    tbody.style.removeProperty('--drop-x');
    tbody.style.removeProperty('--drop-y');
    tbody.style.removeProperty('--drop-w');
    document.documentElement.classList.remove('is-dragging-pdvs');
    try {
      if (handle.hasPointerCapture(pointerId)) {
        handle.releasePointerCapture(pointerId);
      }
    } catch {
      // Ignore
    }
  };

  const cancelDrag = (announce = true) => {
    if (cleaned) return;
    const releaseRect = row.getBoundingClientRect();
    cleanupDrag();
    row.style.translate = '';
    row.scrollIntoView({ block: 'nearest', inline: 'nearest' });
    handle.focus({ preventScroll: true });
    animateRowFlip([row], new Map(), row, releaseRect);
    if (announce) {
      announceReorder('Reordenação cancelada.');
    }
  };

  const onPointerMove = (e) => {
    if (e.pointerId !== pointerId || cleaned) return;
    lastClientY = e.clientY;
    updateDraggedPosition();
  };

  const onPointerUp = (e) => {
    if (e.pointerId !== pointerId || cleaned) return;
    const releaseRect = row.getBoundingClientRect();
    const targetBefore = beforeRow;
    const changed = targetBefore !== row.nextElementSibling;
    const rows = [...tbody.querySelectorAll('tr.pdv-row')];
    const beforeRects = new Map(rows.map((r) => [r, r.getBoundingClientRect()]));

    cleanupDrag();
    row.style.translate = '';

    if (changed) {
      moveNodeBefore(tbody, row, targetBefore);
      const orderedRows = [...tbody.querySelectorAll('tr.pdv-row')];
      rebuildPdvsOrderFromDom();
      syncPdvRowButtons(tbody);
      row.scrollIntoView({ block: 'nearest', inline: 'nearest' });
      handle.focus({ preventScroll: true });
      animateRowFlip(orderedRows, beforeRects, row, releaseRect);

      const movedPdv = config.pdvs.find((p) => p.id === row.dataset.pdvId);
      const newPos = orderedRows.findIndex((r) => r.dataset.pdvId === row.dataset.pdvId) + 1;
      if (movedPdv) {
        announceReorder(`${movedPdv.name} movido para a posição ${newPos} de ${orderedRows.length}.`);
        showToast(`${movedPdv.name} movido para #${newPos}. Clique em "Salvar e Aplicar nas TVs" para confirmar.`);
      }
    } else {
      handle.focus({ preventScroll: true });
      animateRowFlip([row], new Map(), row, releaseRect);
    }
  };

  const onPointerCancel = (e) => {
    if (e.pointerId !== pointerId) return;
    cancelDrag(true);
  };

  const onLostCapture = () => {
    if (!cleaned) cancelDrag(false);
  };

  const onKeyDown = (e) => {
    if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      cancelDrag(true);
    }
  };

  activeDrag = { row, cancel: () => cancelDrag(false) };
  updateDraggedPosition();
  rafId = requestAnimationFrame(autoScrollStep);

  document.addEventListener('pointermove', onPointerMove);
  document.addEventListener('pointerup', onPointerUp);
  document.addEventListener('pointercancel', onPointerCancel);
  document.addEventListener('keydown', onKeyDown, true);
  handle.addEventListener('lostpointercapture', onLostCapture);
}

function renderDvrsTable() {
  tbodyDvrs.replaceChildren();
  if (config.dvrs.length === 0) {
    const tr = document.createElement('tr');
    tr.innerHTML = `<td colspan="5" style="text-align:center;color:var(--text-secondary);padding:24px;">Nenhum DVR/NVR cadastrado. Clique em <strong>+ Novo DVR / NVR</strong> para cadastrar.</td>`;
    tbodyDvrs.appendChild(tr);
    return;
  }

  config.dvrs.forEach((dvr, index) => {
    const tr = document.createElement('tr');
    const presetLabel = dvr.preset === 'hikvision-sdk'
      ? 'Hikvision SDK (iVMS)'
      : dvr.preset === 'hikvision'
        ? 'Hikvision RTSP'
        : dvr.preset === 'intelbras'
          ? 'Intelbras / Dahua'
          : 'Personalizado';

    const sdkNote = dvr.sdkPort && dvr.preset !== 'hikvision-sdk'
      ? `<div style="font-size:11px;color:var(--text-secondary);">SDK iVMS: ${dvr.sdkPort}</div>`
      : '';

    tr.innerHTML = `
      <td><strong>${escapeHtml(dvr.name)}</strong></td>
      <td>${escapeHtml(presetLabel)}</td>
      <td>${escapeHtml(dvr.ip)}:${dvr.port}${sdkNote}</td>
      <td>${escapeHtml(dvr.user)}</td>
      <td></td>
    `;

    const actCell = tr.lastElementChild;
    const wrap = document.createElement('div');
    wrap.className = 'row-actions';

    const testBtn = document.createElement('button');
    testBtn.type = 'button';
    testBtn.className = 'btn btn-sm';
    testBtn.textContent = 'Testar DVR';
    testBtn.addEventListener('click', async () => {
      showToast(`Testando conexão com ${dvr.name} (${dvr.ip}:${dvr.port})...`);
      const res = await window.monitorApi.testRtsp({ dvr });
      showToast(`${dvr.name} — ${res.message}`, !res.ok);
    });

    const editBtn = document.createElement('button');
    editBtn.type = 'button';
    editBtn.className = 'btn btn-sm';
    editBtn.textContent = 'Editar';
    editBtn.addEventListener('click', () => openDvrModal(dvr));

    const delBtn = document.createElement('button');
    delBtn.type = 'button';
    delBtn.className = 'btn btn-sm btn-danger';
    delBtn.textContent = 'Excluir';
    delBtn.addEventListener('click', async () => {
      if (await confirmAction('Excluir DVR', `Deseja remover "${dvr.name}"?`)) {
        config.dvrs.splice(index, 1);
        renderAll();
      }
    });

    wrap.append(testBtn, editBtn, delBtn);
    actCell.appendChild(wrap);
    tbodyDvrs.appendChild(tr);
  });
}

function syncTvArrayToCount(tvCount) {
  const next = [];
  for (let i = 0; i < tvCount; i++) {
    const existing = config.tvs[i] || {};
    next.push({
      tvIndex: i,
      label: existing.label || `TV ${i + 1}`,
      displayId: existing.displayId ?? null,
      rotationSeconds: existing.rotationSeconds ?? null,
      gridLayout: existing.gridLayout ?? null
    });
  }
  config.tvs = next;
}

function renderGeneralAndTvs() {
  const g = config.general;
  document.getElementById('cfg-tv-count').value = g.tvCount;
  document.getElementById('cfg-pdvs-per-tv').value = g.pdvsPerTv;
  document.getElementById('cfg-rotation-sec').value = g.rotationSeconds;
  document.getElementById('cfg-rotation-mode').value = g.rotationMode;
  document.getElementById('cfg-grid-layout').value = g.gridLayout;
  document.getElementById('cfg-card-split').value = g.cardSplit;
  document.getElementById('cfg-vnc-ratio').value = String(g.vncRatio || 50);
  document.getElementById('cfg-cam-fit').value = g.cameraFit || 'fill';
  document.getElementById('cfg-hide-cursor').value = g.hideCursorSeconds ?? 5;
  document.getElementById('cfg-keep-streams-alive').checked = g.keepStreamsAlive !== false;
  document.getElementById('cfg-vnc-fill').checked = Boolean(g.vncFill);
  document.getElementById('cfg-autohide-bar').checked = Boolean(g.autoHideBar);
  document.getElementById('cfg-fullscreen').checked = g.fullscreen !== false;
  document.getElementById('cfg-simulate-tvs').checked = g.simulateMissingTvs !== false;
  document.getElementById('cfg-autostart').checked = Boolean(g.autoStartWindows);

  displaysSummaryEl.textContent = displays.length === 0
    ? 'Nenhum monitor detectado.'
    : `Detectados ${displays.length} monitor(es): ${displays.map((d) => d.summary).join(' | ')}`;

  syncTvArrayToCount(g.tvCount);
  tbodyTvs.replaceChildren();

  config.tvs.forEach((tv) => {
    const tr = document.createElement('tr');

    const tdIdx = document.createElement('td');
    tdIdx.innerHTML = `<strong>TV ${tv.tvIndex + 1}</strong>`;

    const tdLabel = document.createElement('td');
    const lblInput = document.createElement('input');
    lblInput.type = 'text';
    lblInput.value = tv.label;
    lblInput.style.width = '120px';
    lblInput.addEventListener('input', () => {
      tv.label = lblInput.value.trim() || `TV ${tv.tvIndex + 1}`;
    });
    tdLabel.appendChild(lblInput);

    const tdDisplay = document.createElement('td');
    const dispSel = document.createElement('select');
    const autoOpt = document.createElement('option');
    autoOpt.value = '';
    autoOpt.textContent = 'Automático (ordem esquerda → direita)';
    dispSel.appendChild(autoOpt);
    displays.forEach((d) => {
      const opt = document.createElement('option');
      opt.value = String(d.id);
      opt.textContent = d.summary;
      dispSel.appendChild(opt);
    });
    dispSel.value = tv.displayId != null ? String(tv.displayId) : '';
    dispSel.addEventListener('change', () => {
      tv.displayId = dispSel.value ? Number(dispSel.value) : null;
    });
    tdDisplay.appendChild(dispSel);

    const tdRot = document.createElement('td');
    const rotInput = document.createElement('input');
    rotInput.type = 'number';
    rotInput.min = '5';
    rotInput.max = '3600';
    rotInput.placeholder = `Padrão (${g.rotationSeconds}s)`;
    rotInput.value = tv.rotationSeconds != null ? String(tv.rotationSeconds) : '';
    rotInput.style.width = '130px';
    rotInput.addEventListener('input', () => {
      tv.rotationSeconds = rotInput.value ? Number.parseInt(rotInput.value, 10) : null;
    });
    tdRot.appendChild(rotInput);

    const tdGrid = document.createElement('td');
    const gridSel = document.createElement('select');
    gridSel.innerHTML = `
      <option value="">Padrão geral</option>
      <option value="2x3">2×3 (2 col × 3 lin)</option>
      <option value="3x2">3×2 (3 col × 2 lin)</option>
    `;
    gridSel.value = tv.gridLayout || '';
    gridSel.addEventListener('change', () => {
      tv.gridLayout = gridSel.value || null;
    });
    tdGrid.appendChild(gridSel);

    tr.append(tdIdx, tdLabel, tdDisplay, tdRot, tdGrid);
    tbodyTvs.appendChild(tr);
  });
}

function renderAll() {
  updateCounts();
  renderPdvsTable();
  renderDvrsTable();
  renderGeneralAndTvs();
}

function escapeHtml(str) {
  return String(str ?? '')
    .replaceAll('&', '&amp;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;')
    .replaceAll('"', '&quot;');
}

// General field listeners
document.getElementById('cfg-tv-count').addEventListener('change', (e) => {
  config.general.tvCount = Math.min(6, Math.max(1, Number.parseInt(e.target.value, 10) || 3));
  renderAll();
});
document.getElementById('cfg-pdvs-per-tv').addEventListener('change', (e) => {
  config.general.pdvsPerTv = Math.min(12, Math.max(1, Number.parseInt(e.target.value, 10) || 6));
});
document.getElementById('cfg-rotation-sec').addEventListener('change', (e) => {
  config.general.rotationSeconds = Math.min(3600, Math.max(5, Number.parseInt(e.target.value, 10) || 30));
});
document.getElementById('cfg-rotation-mode').addEventListener('change', (e) => {
  config.general.rotationMode = e.target.value === 'global' ? 'global' : 'per-tv';
});
document.getElementById('cfg-grid-layout').addEventListener('change', (e) => {
  config.general.gridLayout = e.target.value === '3x2' ? '3x2' : '2x3';
});
document.getElementById('cfg-card-split').addEventListener('change', (e) => {
  config.general.cardSplit = e.target.value === 'vertical' ? 'vertical' : 'horizontal';
});
document.getElementById('cfg-vnc-ratio').addEventListener('change', (e) => {
  config.general.vncRatio = Number.parseInt(e.target.value, 10) || 50;
});
document.getElementById('cfg-cam-fit').addEventListener('change', (e) => {
  config.general.cameraFit = ['fill', 'cover', 'contain'].includes(e.target.value) ? e.target.value : 'fill';
});
document.getElementById('cfg-hide-cursor').addEventListener('change', (e) => {
  config.general.hideCursorSeconds = Math.max(0, Number.parseInt(e.target.value, 10) || 0);
});
document.getElementById('cfg-keep-streams-alive').addEventListener('change', (e) => {
  config.general.keepStreamsAlive = e.target.checked;
});
document.getElementById('cfg-vnc-fill').addEventListener('change', (e) => {
  config.general.vncFill = e.target.checked;
});
document.getElementById('cfg-autohide-bar').addEventListener('change', (e) => {
  config.general.autoHideBar = e.target.checked;
});
document.getElementById('cfg-fullscreen').addEventListener('change', (e) => {
  config.general.fullscreen = e.target.checked;
});
document.getElementById('cfg-simulate-tvs').addEventListener('change', (e) => {
  config.general.simulateMissingTvs = e.target.checked;
});
document.getElementById('cfg-autostart').addEventListener('change', (e) => {
  config.general.autoStartWindows = e.target.checked;
});

// PDV Modal
const dlgPdv = document.getElementById('dlg-pdv');
const pdvCamModeEl = document.getElementById('pdv-cam-mode');
const pdvDvrIdEl = document.getElementById('pdv-dvr-id');
const pdvDvrChannelEl = document.getElementById('pdv-dvr-channel');
const pdvChannelStatusEl = document.getElementById('pdv-channel-status');
const btnRefreshDvrChannels = document.getElementById('btn-refresh-dvr-channels');
const pdvDvrFields = document.getElementById('pdv-dvr-fields');
const pdvUrlFields = document.getElementById('pdv-url-fields');
const pdvTestOutput = document.getElementById('pdv-test-output');

function formatChannelOptionLabel(ch) {
  const numStr = String(ch.id).padStart(2, '0');
  const rawName = String(ch.name || '').trim();
  const isGeneric = !rawName || rawName === `Canal ${numStr}` || rawName === `Canal ${ch.id}`;
  if (ch.type === 'ip') {
    return isGeneric ? `Canal ${numStr} (IP)` : `Canal ${numStr} — ${rawName} (IP)`;
  }
  return isGeneric ? `Canal ${numStr}` : `Canal ${numStr} — ${rawName}`;
}

function renderChannelOptions(channels, selectedChannel) {
  const target = Number.parseInt(selectedChannel, 10) || 1;
  const list = Array.isArray(channels) ? [...channels] : [];
  pdvDvrChannelEl.replaceChildren();

  let hasTarget = false;
  for (const ch of list) {
    if (Number(ch.id) === target) hasTarget = true;
    const opt = document.createElement('option');
    opt.value = String(ch.id);
    opt.textContent = formatChannelOptionLabel(ch);
    pdvDvrChannelEl.appendChild(opt);
  }

  if (!hasTarget) {
    const opt = document.createElement('option');
    opt.value = String(target);
    opt.textContent = `Canal ${String(target).padStart(2, '0')} (selecionado)`;
    pdvDvrChannelEl.prepend(opt);
  }

  pdvDvrChannelEl.value = String(target);
}

async function loadDvrChannelsForModal(dvrId, selectedChannel, forceRefresh = false) {
  const seq = ++channelLoadSeq;
  const target = Number.parseInt(selectedChannel, 10) || 1;
  const dvr = config.dvrs.find((d) => d.id === dvrId) || null;

  if (!dvr) {
    renderChannelOptions([], target);
    if (pdvChannelStatusEl) pdvChannelStatusEl.textContent = 'Selecione um DVR acima';
    return;
  }

  if (!forceRefresh && dvrChannelsCache.has(dvrId)) {
    const cached = dvrChannelsCache.get(dvrId);
    renderChannelOptions(cached.channels, target);
    if (pdvChannelStatusEl) pdvChannelStatusEl.textContent = cached.message || '';
    return;
  }

  renderChannelOptions([], target);
  if (pdvChannelStatusEl) pdvChannelStatusEl.textContent = 'Buscando câmeras no DVR...';
  if (btnRefreshDvrChannels) btnRefreshDvrChannels.disabled = true;

  try {
    const res = await window.monitorApi.listDvrChannels({ dvrId, dvr });
    if (seq !== channelLoadSeq) return;
    if (res && Array.isArray(res.channels) && res.channels.length > 0) {
      if (res.source === 'sdk' || res.source === 'count') {
        dvrChannelsCache.set(dvrId, res);
      }
      renderChannelOptions(res.channels, target);
    }
    if (pdvChannelStatusEl) pdvChannelStatusEl.textContent = res?.message || '';
  } catch (err) {
    if (seq !== channelLoadSeq) return;
    renderChannelOptions([], target);
    if (pdvChannelStatusEl) pdvChannelStatusEl.textContent = `Erro ao carregar canais (${err.message})`;
  } finally {
    if (seq === channelLoadSeq && btnRefreshDvrChannels) {
      btnRefreshDvrChannels.disabled = false;
    }
  }
}

function syncPdvCamModeUi() {
  const mode = pdvCamModeEl.value;
  pdvDvrFields.hidden = mode !== 'dvr';
  pdvUrlFields.hidden = mode !== 'url';
}
pdvCamModeEl.addEventListener('change', () => {
  syncPdvCamModeUi();
  if (pdvCamModeEl.value === 'dvr') {
    loadDvrChannelsForModal(pdvDvrIdEl.value, pdvDvrChannelEl.value, false);
  }
});
pdvDvrIdEl.addEventListener('change', () => {
  loadDvrChannelsForModal(pdvDvrIdEl.value, pdvDvrChannelEl.value, false);
});
if (btnRefreshDvrChannels) {
  btnRefreshDvrChannels.addEventListener('click', () => {
    dvrChannelsCache.delete(pdvDvrIdEl.value);
    loadDvrChannelsForModal(pdvDvrIdEl.value, pdvDvrChannelEl.value, true);
  });
}

function populateDvrSelect(selectEl, selectedId) {
  selectEl.replaceChildren();
  const noneOpt = document.createElement('option');
  noneOpt.value = '';
  noneOpt.textContent = config.dvrs.length === 0 ? 'Cadastre um DVR na aba 2 primeiro' : 'Selecione o DVR...';
  selectEl.appendChild(noneOpt);
  config.dvrs.forEach((dvr) => {
    const opt = document.createElement('option');
    opt.value = dvr.id;
    opt.textContent = `${dvr.name} (${dvr.ip})`;
    selectEl.appendChild(opt);
  });
  selectEl.value = selectedId || '';
}

function openPdvModal(pdv = null, preset = null) {
  editingPdvId = pdv ? pdv.id : null;
  document.getElementById('dlg-pdv-title').textContent = pdv ? `Editar ${pdv.name}` : 'Novo PDV';

  const tvSelect = document.getElementById('pdv-tv');
  tvSelect.replaceChildren();
  for (let i = 0; i < config.general.tvCount; i++) {
    const opt = document.createElement('option');
    opt.value = String(i);
    opt.textContent = config.tvs[i]?.label || `TV ${i + 1}`;
    tvSelect.appendChild(opt);
  }
  const autoOpt = document.createElement('option');
  autoOpt.value = 'auto';
  autoOpt.textContent = 'Automático (distribuir entre TVs)';
  tvSelect.appendChild(autoOpt);

  const selectedDvrId = pdv?.dvrId ?? preset?.dvrId ?? config.dvrs[0]?.id ?? '';
  populateDvrSelect(pdvDvrIdEl, selectedDvrId);

  const nextNum = String(config.pdvs.length + 1).padStart(2, '0');
  const defaultName = preset?.storeLabel ? `${preset.storeLabel} PDV ${nextNum}` : `PDV ${nextNum}`;
  document.getElementById('pdv-name').value = pdv ? pdv.name : defaultName;
  tvSelect.value = pdv ? String(pdv.tvIndex) : String(preset?.tvIndex ?? 0);
  document.getElementById('pdv-vnc-host').value = pdv ? pdv.vncHost : '';
  document.getElementById('pdv-vnc-port').value = pdv ? (pdv.vncPort || 5900) : 5900;
  document.getElementById('pdv-vnc-pass').value = pdv ? (pdv.vncPassword || '') : '';
  document.getElementById('pdv-enabled').checked = pdv ? pdv.enabled !== false : true;
  pdvCamModeEl.value = pdv
    ? (pdv.cameraMode || 'dvr')
    : (selectedDvrId || config.dvrs.length > 0 ? 'dvr' : 'url');

  const initialChannel = pdv ? (pdv.dvrChannel || 1) : 1;
  document.getElementById('pdv-rtsp-sub').value = pdv ? (pdv.rtspSubUrl || '') : '';
  document.getElementById('pdv-rtsp-main').value = pdv ? (pdv.rtspMainUrl || '') : '';

  pdvTestOutput.hidden = true;
  syncPdvCamModeUi();
  dlgPdv.showModal();

  if (pdvCamModeEl.value === 'dvr') {
    loadDvrChannelsForModal(pdvDvrIdEl.value, initialChannel, false);
  } else {
    renderChannelOptions([], initialChannel);
    if (pdvChannelStatusEl) pdvChannelStatusEl.textContent = '';
  }
}

function readPdvModalData() {
  const tvRaw = document.getElementById('pdv-tv').value;
  return {
    id: editingPdvId || makeLocalId('pdv'),
    name: document.getElementById('pdv-name').value.trim() || 'PDV',
    tvIndex: tvRaw === 'auto' ? 'auto' : Number.parseInt(tvRaw, 10),
    order: editingPdvId ? (config.pdvs.find((p) => p.id === editingPdvId)?.order ?? config.pdvs.length) : config.pdvs.length,
    enabled: document.getElementById('pdv-enabled').checked,
    vncHost: document.getElementById('pdv-vnc-host').value.trim(),
    vncPort: Number.parseInt(document.getElementById('pdv-vnc-port').value, 10) || 5900,
    vncPassword: document.getElementById('pdv-vnc-pass').value,
    cameraMode: pdvCamModeEl.value,
    dvrId: pdvDvrIdEl.value,
    dvrChannel: Number.parseInt(pdvDvrChannelEl.value, 10) || 1,
    rtspSubUrl: document.getElementById('pdv-rtsp-sub').value.trim(),
    rtspMainUrl: document.getElementById('pdv-rtsp-main').value.trim()
  };
}

document.getElementById('btn-modal-test-vnc').addEventListener('click', async () => {
  const data = readPdvModalData();
  pdvTestOutput.hidden = false;
  pdvTestOutput.className = 'test-result';
  pdvTestOutput.textContent = 'Testando VNC...';
  const res = await window.monitorApi.testVnc({ host: data.vncHost, port: data.vncPort });
  pdvTestOutput.className = `test-result ${res.ok ? 'ok' : 'fail'}`;
  pdvTestOutput.textContent = res.message;
});

document.getElementById('btn-modal-test-rtsp').addEventListener('click', async () => {
  const data = readPdvModalData();
  pdvTestOutput.hidden = false;
  pdvTestOutput.className = 'test-result';
  pdvTestOutput.textContent = 'Testando RTSP...';
  const res = await window.monitorApi.testRtsp({ pdv: data, dvrs: config.dvrs });
  pdvTestOutput.className = `test-result ${res.ok ? 'ok' : 'fail'}`;
  pdvTestOutput.textContent = res.message;
});

document.getElementById('btn-pdv-save').addEventListener('click', () => {
  const data = readPdvModalData();
  if (editingPdvId) {
    const idx = config.pdvs.findIndex((p) => p.id === editingPdvId);
    if (idx >= 0) config.pdvs[idx] = data;
  } else {
    config.pdvs.push(data);
  }
  expandedStores.add(getPdvStoreInfo(data).key);
  reindexPdvs();
  dlgPdv.close();
  renderAll();
});

document.getElementById('btn-pdv-cancel').addEventListener('click', () => dlgPdv.close());
document.getElementById('btn-pdv-x').addEventListener('click', () => dlgPdv.close());

// Batch PDV Modal
const dlgBatch = document.getElementById('dlg-batch');
document.getElementById('btn-batch-pdv').addEventListener('click', () => {
  populateDvrSelect(document.getElementById('batch-dvr-id'), config.dvrs[0]?.id || '');
  dlgBatch.showModal();
});
document.getElementById('btn-batch-cancel').addEventListener('click', () => dlgBatch.close());
document.getElementById('btn-batch-x').addEventListener('click', () => dlgBatch.close());

document.getElementById('btn-batch-generate').addEventListener('click', () => {
  const prefix = document.getElementById('batch-prefix').value.trim() || 'PDV';
  const startNum = Math.max(1, Number.parseInt(document.getElementById('batch-start-num').value, 10) || 1);
  const count = Math.min(100, Math.max(1, Number.parseInt(document.getElementById('batch-count').value, 10) || 18));
  const dist = document.getElementById('batch-tv-dist').value;
  const baseIp = document.getElementById('batch-vnc-ip').value.trim();
  const incIp = document.getElementById('batch-inc-ip').checked;
  const vncPort = Number.parseInt(document.getElementById('batch-vnc-port').value, 10) || 5900;
  const vncPass = document.getElementById('batch-vnc-pass').value;
  const dvrId = document.getElementById('batch-dvr-id').value;
  const startCh = Math.max(1, Number.parseInt(document.getElementById('batch-start-ch').value, 10) || 1);
  const replace = document.getElementById('batch-replace').checked;

  const tvCount = Math.max(1, config.general.tvCount);
  const perTv = Math.max(1, config.general.pdvsPerTv || 6);
  const ipMatch = /^(\d+\.\d+\.\d+)\.(\d+)$/.exec(baseIp);

  const created = [];
  for (let i = 0; i < count; i++) {
    const numStr = String(startNum + i).padStart(2, '0');
    let tvIndex = 0;
    if (dist === 'auto') tvIndex = 'auto';
    else if (dist === 'round-robin') tvIndex = i % tvCount;
    else tvIndex = Math.floor(i / perTv) % tvCount;

    let vncHost = baseIp;
    if (incIp && ipMatch) {
      const lastOctet = Math.min(254, Number.parseInt(ipMatch[2], 10) + i);
      vncHost = `${ipMatch[1]}.${lastOctet}`;
    }

    created.push({
      id: makeLocalId('pdv'),
      name: `${prefix} ${numStr}`,
      tvIndex,
      order: i,
      enabled: true,
      vncHost,
      vncPort,
      vncPassword: vncPass,
      cameraMode: dvrId ? 'dvr' : 'none',
      dvrId,
      dvrChannel: startCh + i,
      rtspSubUrl: '',
      rtspMainUrl: ''
    });
  }

  config.pdvs = replace ? created : [...config.pdvs, ...created];
  reindexPdvs();
  dlgBatch.close();
  renderAll();
  showToast(`${created.length} PDVs gerados! Clique em "Salvar e Aplicar nas TVs" para ativar.`);
});

// DVR Modal
const dlgDvr = document.getElementById('dlg-dvr');
const dvrPresetEl = document.getElementById('dvr-preset');
const dvrCustomFields = document.getElementById('dvr-custom-fields');
const dvrPortLabelEl = document.getElementById('dvr-port-label');
const dvrPortInputEl = document.getElementById('dvr-port');

function syncDvrPresetUi(fromChange = false) {
  const isCustom = dvrPresetEl.value === 'custom';
  const isSdk = dvrPresetEl.value === 'hikvision-sdk';
  dvrCustomFields.hidden = !isCustom;
  dvrPortLabelEl.textContent = isSdk ? 'Porta SDK (iVMS / 8000)' : 'Porta RTSP';
  if (fromChange) {
    const currentPort = Number.parseInt(dvrPortInputEl.value, 10);
    if (isSdk && (!currentPort || currentPort === 554)) {
      dvrPortInputEl.value = 8000;
    } else if (!isSdk && (!currentPort || currentPort === 8000)) {
      dvrPortInputEl.value = 554;
    }
  }
}
dvrPresetEl.addEventListener('change', () => syncDvrPresetUi(true));

function openDvrModal(dvr = null) {
  editingDvrId = dvr ? dvr.id : null;
  document.getElementById('dlg-dvr-title').textContent = dvr ? `Editar ${dvr.name}` : 'Novo DVR / NVR';
  document.getElementById('dvr-name').value = dvr ? dvr.name : `DVR ${config.dvrs.length + 1}`;
  dvrPresetEl.value = dvr ? dvr.preset : 'hikvision-sdk';
  document.getElementById('dvr-ip').value = dvr ? dvr.ip : '';
  dvrPortInputEl.value = dvr ? (dvr.port || (dvr.preset === 'hikvision-sdk' ? 8000 : 554)) : 8000;
  document.getElementById('dvr-user').value = dvr ? dvr.user : 'admin';
  document.getElementById('dvr-pass').value = dvr ? (dvr.pass || '') : '';
  document.getElementById('dvr-custom-sub').value = dvr ? (dvr.customSubTemplate || '') : '';
  document.getElementById('dvr-custom-main').value = dvr ? (dvr.customMainTemplate || '') : '';
  syncDvrPresetUi(false);
  dlgDvr.showModal();
}

document.getElementById('btn-dvr-save').addEventListener('click', () => {
  const existingDvr = editingDvrId ? config.dvrs.find((d) => d.id === editingDvrId) : null;
  const preset = dvrPresetEl.value;
  const port = Number.parseInt(dvrPortInputEl.value, 10) || (preset === 'hikvision-sdk' ? 8000 : 554);
  const data = {
    id: editingDvrId || makeLocalId('dvr'),
    name: document.getElementById('dvr-name').value.trim() || 'DVR',
    preset,
    ip: document.getElementById('dvr-ip').value.trim(),
    port,
    sdkPort: preset === 'hikvision-sdk' ? port : (existingDvr?.sdkPort ?? null),
    serialNo: existingDvr?.serialNo || '',
    user: document.getElementById('dvr-user').value.trim(),
    pass: document.getElementById('dvr-pass').value,
    customSubTemplate: document.getElementById('dvr-custom-sub').value.trim(),
    customMainTemplate: document.getElementById('dvr-custom-main').value.trim()
  };

  if (editingDvrId) {
    const idx = config.dvrs.findIndex((d) => d.id === editingDvrId);
    if (idx >= 0) config.dvrs[idx] = data;
  } else {
    config.dvrs.push(data);
  }
  dvrChannelsCache.delete(data.id);
  dlgDvr.close();
  renderAll();
});

document.getElementById('btn-dvr-cancel').addEventListener('click', () => dlgDvr.close());
document.getElementById('btn-dvr-x').addEventListener('click', () => dlgDvr.close());

async function handleImportIvmsCsv() {
  try {
    const res = await window.monitorApi.importIvmsCsv();
    if (!res.canceled && res.config) {
      config = res.config;
      renderAll();
      showToast(
        `iVMS-4200 importado: ${res.added} novo(s), ${res.updated} atualizado(s) no modo Hikvision SDK prontos para teste.`
      );
    }
  } catch (err) {
    showToast(`Erro ao importar CSV do iVMS-4200: ${err.message}`, true);
  }
}

// Main toolbar & footer buttons
document.getElementById('btn-new-pdv').addEventListener('click', () => openPdvModal(null));
if (btnToggleAllStores) {
  btnToggleAllStores.addEventListener('click', () => {
    const groups = [...pdvStoreGroupsEl.querySelectorAll('details.store-group')];
    const shouldOpen = groups.some((d) => !d.open);
    for (const d of groups) {
      d.open = shouldOpen;
      const key = d.dataset.storeKey;
      if (key) {
        if (shouldOpen) expandedStores.add(key);
        else expandedStores.delete(key);
      }
    }
    syncToggleAllStoresBtn();
  });
}
document.getElementById('btn-new-dvr').addEventListener('click', () => openDvrModal(null));
document.getElementById('btn-import-ivms').addEventListener('click', handleImportIvmsCsv);
document.getElementById('btn-import-ivms-backup').addEventListener('click', handleImportIvmsCsv);

document.getElementById('btn-clear-pdvs').addEventListener('click', async () => {
  if (config.pdvs.length === 0) return;
  if (await confirmAction('Limpar todos os PDVs', 'Deseja remover todos os PDVs da lista?')) {
    config.pdvs = [];
    renderAll();
  }
});

document.getElementById('btn-refresh-displays').addEventListener('click', async () => {
  displays = await window.monitorApi.listDisplays();
  renderGeneralAndTvs();
  showToast(`${displays.length} monitor(es) detectado(s).`);
});

document.getElementById('btn-identify-displays').addEventListener('click', () => {
  window.monitorApi.identifyDisplays();
});

document.getElementById('btn-export-json').addEventListener('click', async () => {
  const res = await window.monitorApi.exportJson();
  if (!res.canceled) showToast(`Configuração exportada: ${res.filePath}`);
});

document.getElementById('btn-import-json').addEventListener('click', async () => {
  try {
    const res = await window.monitorApi.importJson();
    if (!res.canceled && res.config) {
      config = res.config;
      renderAll();
      showToast('Configuração JSON importada e aplicada!');
    }
  } catch (err) {
    showToast(`Erro ao importar JSON: ${err.message}`, true);
  }
});

document.getElementById('btn-export-csv').addEventListener('click', async () => {
  const res = await window.monitorApi.exportCsv();
  if (!res.canceled) showToast(`CSV exportado: ${res.filePath}`);
});

document.getElementById('btn-import-csv').addEventListener('click', async () => {
  try {
    const res = await window.monitorApi.importCsv();
    if (!res.canceled && res.config) {
      config = res.config;
      renderAll();
      showToast(`${res.count} PDVs importados do CSV e aplicados!`);
    }
  } catch (err) {
    showToast(`Erro ao importar CSV: ${err.message}`, true);
  }
});

document.getElementById('btn-save-apply').addEventListener('click', async () => {
  try {
    const prev = await window.monitorApi.getConfig();
    const prevDisplaysKey = (prev.tvs || []).map((t) => t.displayId ?? '').join(',');
    config = await window.monitorApi.saveConfig(config);
    const nextDisplaysKey = (config.tvs || []).map((t) => t.displayId ?? '').join(',');

    const windowLayoutChanged =
      prev.general.tvCount !== config.general.tvCount ||
      prev.general.fullscreen !== config.general.fullscreen ||
      prev.general.simulateMissingTvs !== config.general.simulateMissingTvs ||
      prevDisplaysKey !== nextDisplaysKey;

    if (windowLayoutChanged) {
      await window.monitorApi.relaunchTvs();
    }
    renderAll();
    showToast('Configurações salvas e aplicadas nas TVs!');
  } catch (err) {
    showToast(`Erro ao salvar: ${err.message}`, true);
  }
});

document.getElementById('btn-relaunch-tvs').addEventListener('click', async () => {
  config = await window.monitorApi.saveConfig(config);
  await window.monitorApi.relaunchTvs();
  renderAll();
  showToast('Janelas das TVs reabertas nos monitores configurados.');
});

async function init() {
  config = await window.monitorApi.getConfig();
  displays = await window.monitorApi.listDisplays();
  renderAll();

  window.monitorApi.onConfigUpdated((nextCfg) => {
    config = nextCfg;
    renderAll();
  });
}

init().catch((err) => {
  showToast(`Erro ao carregar configurações: ${err.message}`, true);
});
