(() => {
  'use strict';

  // ---------------- IPC Bridge ----------------
  let nextReqId = 1;
  const pending = new Map();
  const eventListeners = new Map();

  window.__miracielResolve = (resp) => {
    const entry = pending.get(resp.id);
    if (!entry) return;
    pending.delete(resp.id);
    if (resp.ok) entry.resolve(resp.data);
    else entry.reject(new Error(resp.error || 'Erro inesperado'));
  };

  window.__miracielEvent = (name, payload) => {
    const list = eventListeners.get(name);
    if (list) list.forEach((fn) => fn(payload));
  };

  function invoke(cmd, payload = {}) {
    return new Promise((resolve, reject) => {
      const id = nextReqId++;
      pending.set(id, { resolve, reject });
      window.ipc.postMessage(JSON.stringify({ id, cmd, payload }));
    });
  }

  function onEvent(name, fn) {
    if (!eventListeners.has(name)) eventListeners.set(name, []);
    eventListeners.get(name).push(fn);
  }

  // ---------------- Helpers ----------------
  const $ = (sel) => document.querySelector(sel);
  const $$ = (sel) => Array.from(document.querySelectorAll(sel));

  function thumbUrl(path, size = 440, version = 0) {
    return `http://miraciel.localhost/thumb?p=${encodeURIComponent(path)}&s=${size}&v=${version || 0}`;
  }

  function fileUrl(path, version = 0) {
    return `http://miraciel.localhost/file?p=${encodeURIComponent(path)}&v=${version || 0}`;
  }

  function formatBytes(bytes) {
    if (!bytes || bytes <= 0) return '0 B';
    const units = ['B', 'KB', 'MB', 'GB'];
    let i = 0;
    let val = bytes;
    while (val >= 1024 && i < units.length - 1) {
      val /= 1024;
      i++;
    }
    return `${val >= 100 || i === 0 ? val.toFixed(0) : val.toFixed(1)} ${units[i]}`;
  }

  function toast(msg, isError = false) {
    const el = document.createElement('div');
    el.className = `toast${isError ? ' error' : ''}`;
    el.textContent = msg;
    $('#toast-stack').appendChild(el);
    setTimeout(() => el.remove(), 3000);
  }

  function esc(str) {
    return String(str ?? '').replace(/[&<>"']/g, (c) => ({
      '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;'
    }[c]));
  }

  // ---------------- Apple Glass Tooltip ----------------
  const tipEl = $('#glass-tooltip');
  let tipTarget = null;
  document.addEventListener('mouseover', (e) => {
    const target = e.target.closest('[data-tip]');
    if (!target || target === tipTarget) return;
    tipTarget = target;
    const text = target.getAttribute('data-tip');
    if (!text) return;
    tipEl.textContent = text;
    tipEl.classList.remove('hidden');
    const r = target.getBoundingClientRect();
    const tw = tipEl.offsetWidth;
    let left = r.left + r.width / 2;
    left = Math.max(tw / 2 + 10, Math.min(window.innerWidth - tw / 2 - 10, left));
    const above = r.top > 44;
    const top = above ? r.top - 32 : r.bottom + 8;
    tipEl.style.left = `${left}px`;
    tipEl.style.top = `${top}px`;
  });
  document.addEventListener('mouseout', (e) => {
    if (tipTarget && !tipTarget.contains(e.relatedTarget)) {
      tipTarget = null;
      tipEl.classList.add('hidden');
    }
  });
  document.addEventListener('mousedown', () => {
    tipTarget = null;
    tipEl.classList.add('hidden');
  });

  // ---------------- App State ----------------
  const state = {
    roots: [],
    tree: [],
    treeLoaded: false,
    expandedPaths: new Set(),
    mode: 'folders',
    currentDir: '',
    currentResult: null,
    visibleItems: [],
    selected: new Set(),
    lastSelectedIdx: -1,
    searchQuery: '',
    extFilter: 'all',
    sortBy: 'date_desc',
    thumbSize: 210,
    theme: 'dark',
    favoritesCount: 0,
    editedCount: 0,
    defaultApp: null,
    pureBoot: false,
  };

  async function ensureTreeLoaded(force = false) {
    if (state.treeLoaded && !force) return;
    try {
      const tr = await invoke('refresh_tree');
      state.roots = tr.roots || state.roots;
      state.tree = tr.tree || [];
      state.treeLoaded = true;
      if (state.roots.length > 0 && state.expandedPaths.size === 0) {
        state.expandedPaths.add(state.roots[0].toLowerCase());
      }
      renderSidebarTree();
    } catch {
      // silent background failure
    }
  }

  // ---------------- Settings Modal (Default Windows Viewer) ----------------
  function renderDefaultAppStatus(st) {
    state.defaultApp = st;
    const badge = $('#default-app-badge');
    const desc = $('#default-app-desc');
    const btnSet = $('#btn-set-default');
    const btnOpen = $('#btn-open-win-settings');

    if (st && (st.is_default_jpg || st.is_default_png)) {
      badge.textContent = 'Padrão ativo';
      badge.classList.add('active');
      desc.textContent = 'O Miraciel já é o visualizador padrão de imagens no Windows.';
      btnSet.textContent = 'Atualizar registro';
      btnSet.classList.remove('primary');
      btnSet.classList.add('subtle');
      btnOpen.classList.remove('hidden');
    } else if (st && st.is_registered) {
      badge.textContent = 'Registrado';
      badge.classList.remove('active');
      desc.textContent = 'Miraciel já está registrado. Selecione-o nas Configurações do Windows.';
      btnSet.textContent = 'Definir Miraciel como padrão';
      btnSet.classList.add('primary');
      btnSet.classList.remove('subtle');
      btnOpen.classList.remove('hidden');
    } else {
      badge.textContent = 'Não definido';
      badge.classList.remove('active');
      desc.textContent = 'Abra fotos direto no Miraciel com um clique no Explorer.';
      btnSet.textContent = 'Definir Miraciel como padrão';
      btnSet.classList.add('primary');
      btnSet.classList.remove('subtle');
      btnOpen.classList.add('hidden');
    }
  }

  async function openSettingsModal() {
    $('#settings-modal').classList.remove('hidden');
    $$('#settings-theme-seg .seg-btn').forEach((b) => {
      b.classList.toggle('active', b.dataset.theme === state.theme);
    });
    if (state.defaultApp) renderDefaultAppStatus(state.defaultApp);
    try {
      const st = await invoke('get_default_app_status');
      renderDefaultAppStatus(st);
    } catch {
      // ignore
    }
  }

  function closeSettingsModal() {
    $('#settings-modal').classList.add('hidden');
  }

  // ---------------- Prompt & Folder Picker Modals ----------------
  let promptCallback = null;
  function openPrompt({ title, value = '', hint = '', okLabel = 'Confirmar', onOk }) {
    $('#prompt-title').textContent = title;
    $('#prompt-input').value = value;
    $('#prompt-hint').textContent = hint;
    $('#prompt-ok').textContent = okLabel;
    promptCallback = onOk;
    $('#prompt-modal').classList.remove('hidden');
    setTimeout(() => {
      const inp = $('#prompt-input');
      inp.focus();
      inp.select();
    }, 20);
  }
  function closePrompt() {
    $('#prompt-modal').classList.add('hidden');
    promptCallback = null;
  }

  let folderActionCtx = null;
  function flattenTree(nodes, depth = 0, out = []) {
    for (const n of nodes) {
      out.push({ path: n.path, name: n.name, photo_count: n.total_count, depth });
      if (n.children && n.children.length) flattenTree(n.children, depth + 1, out);
    }
    return out;
  }

  async function openFolderActionModal(action, paths) {
    if (!paths.length) return;
    await ensureTreeLoaded();
    folderActionCtx = { action, paths };
    $('#fam-title').textContent = action === 'move' ? 'Mover arquivos' : 'Copiar arquivos';
    $('#fam-sub').textContent = `${paths.length} ${paths.length === 1 ? 'arquivo' : 'arquivos'} — escolha uma pasta real`;
    const list = $('#fam-list');
    list.innerHTML = '';
    const flat = flattenTree(state.tree);
    for (const node of flat) {
      const btn = document.createElement('button');
      btn.className = 'folder-pick-item';
      btn.style.paddingLeft = `${10 + node.depth * 14}px`;
      btn.innerHTML = `
        <svg viewBox="0 0 24 24"><path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/></svg>
        <div><div>${esc(node.name)}</div><small>${esc(node.path)}</small></div>
      `;
      btn.onclick = () => executeFolderAction(node.path);
      list.appendChild(btn);
    }
    $('#folder-action-modal').classList.remove('hidden');
  }

  function closeFolderActionModal() {
    $('#folder-action-modal').classList.add('hidden');
    folderActionCtx = null;
  }

  async function executeFolderAction(destDir) {
    if (!folderActionCtx) return;
    const { action, paths } = folderActionCtx;
    closeFolderActionModal();
    try {
      if (action === 'move') {
        const res = await invoke('move_files', { paths, dest: destDir });
        state.tree = res.tree;
        state.treeLoaded = true;
        toast(`${res.moved} ${res.moved === 1 ? 'arquivo movido' : 'arquivos movidos'}`);
        state.selected.clear();
        if (!$('#lightbox').classList.contains('hidden')) await closeLightbox();
        await reloadCurrentView();
      } else {
        const res = await invoke('copy_files', { paths, dest: destDir });
        state.tree = res.tree;
        state.treeLoaded = true;
        toast(`${res.copied} ${res.copied === 1 ? 'arquivo copiado' : 'arquivos copiados'}`);
        await reloadCurrentView();
      }
      renderSidebarTree();
    } catch (err) {
      toast(err.message, true);
    }
  }

  // ---------------- Context Menu ----------------
  const ctxMenu = $('#context-menu');
  function hideContextMenu() {
    ctxMenu.classList.add('hidden');
    ctxMenu.innerHTML = '';
  }

  function showContextMenu(x, y, items) {
    ctxMenu.innerHTML = '';
    for (const item of items) {
      if (item.sep) {
        const sep = document.createElement('div');
        sep.className = 'ctx-sep';
        ctxMenu.appendChild(sep);
        continue;
      }
      const btn = document.createElement('button');
      btn.className = `ctx-item${item.danger ? ' danger' : ''}`;
      btn.textContent = item.label;
      btn.onclick = () => {
        hideContextMenu();
        item.action();
      };
      ctxMenu.appendChild(btn);
    }
    ctxMenu.classList.remove('hidden');
    const vw = window.innerWidth;
    const vh = window.innerHeight;
    const rect = ctxMenu.getBoundingClientRect();
    ctxMenu.style.left = `${Math.min(x, vw - rect.width - 10)}px`;
    ctxMenu.style.top = `${Math.min(y, vh - rect.height - 10)}px`;
  }

  document.addEventListener('click', (e) => {
    if (!ctxMenu.contains(e.target)) hideContextMenu();
  });

  // ---------------- Sidebar Tree ----------------
  function renderSidebarTree() {
    const container = $('#folder-tree');
    container.innerHTML = '';
    const renderNode = (node, depth, isRoot) => {
      const row = document.createElement('div');
      const isActive = state.mode === 'folders' && state.currentDir.toLowerCase() === node.path.toLowerCase();
      row.className = `tree-row${isActive ? ' active' : ''}`;
      row.style.paddingLeft = `${8 + depth * 14}px`;

      const hasKids = node.children && node.children.length > 0;
      const expanded = state.expandedPaths.has(node.path.toLowerCase());

      if (hasKids) {
        const chev = document.createElement('span');
        chev.className = `tree-chevron${expanded ? ' open' : ''}`;
        chev.innerHTML = '<svg viewBox="0 0 24 24"><polyline points="9 18 15 12 9 6"/></svg>';
        chev.onclick = (e) => {
          e.stopPropagation();
          const k = node.path.toLowerCase();
          if (state.expandedPaths.has(k)) state.expandedPaths.delete(k);
          else state.expandedPaths.add(k);
          renderSidebarTree();
        };
        row.appendChild(chev);
      } else {
        const sp = document.createElement('span');
        sp.className = 'tree-spacer';
        row.appendChild(sp);
      }

      const icon = document.createElement('span');
      icon.style.display = 'inline-flex';
      icon.innerHTML = '<svg viewBox="0 0 24 24"><path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/></svg>';
      row.appendChild(icon);

      const label = document.createElement('span');
      label.className = 'tree-label';
      label.textContent = node.name;
      row.appendChild(label);

      const cnt = document.createElement('span');
      cnt.className = 'tree-count';
      cnt.textContent = node.total_count > 0 ? String(node.total_count) : '';
      row.appendChild(cnt);

      row.onclick = () => openFolder(node.path);
      row.oncontextmenu = (e) => {
        e.preventDefault();
        const menu = [
          { label: 'Abrir pasta', action: () => openFolder(node.path) },
          { label: 'Nova subpasta...', action: () => promptCreateFolder(node.path) },
          { label: 'Mostrar no Explorer', action: () => invoke('reveal_in_explorer', { path: node.path }) },
        ];
        if (isRoot) {
          menu.push({ sep: true });
          menu.push({
            label: 'Remover da barra lateral',
            danger: true,
            action: async () => {
              const res = await invoke('remove_root_folder', { path: node.path });
              state.roots = res.roots;
              state.tree = res.tree;
              state.treeLoaded = true;
              renderSidebarTree();
              toast('Pasta removida da lista');
            },
          });
        }
        showContextMenu(e.clientX, e.clientY, menu);
      };

      container.appendChild(row);
      if (hasKids && expanded) {
        for (const ch of node.children) renderNode(ch, depth + 1, false);
      }
    };

    for (const root of state.tree) renderNode(root, 0, true);
    $('#badge-edited').textContent = String(state.editedCount);
    $$('.sidebar-quick').forEach((el) => {
      el.classList.toggle('active', state.mode === el.dataset.quick);
    });
  }

  function promptCreateFolder(parentPath) {
    if (!parentPath || parentPath.startsWith('special:')) {
      toast('Abra uma pasta real para criar uma subpasta.', true);
      return;
    }
    openPrompt({
      title: 'Nova pasta',
      value: '',
      hint: `Será criada dentro de ${parentPath}`,
      okLabel: 'Criar',
      onOk: async (name) => {
        const res = await invoke('create_folder', { parent: parentPath, name });
        state.tree = res.tree;
        state.treeLoaded = true;
        state.expandedPaths.add(parentPath.toLowerCase());
        renderSidebarTree();
        toast(`Pasta "${name}" criada`);
        if (state.mode === 'folders' && state.currentDir.toLowerCase() === parentPath.toLowerCase()) {
          await reloadCurrentView();
        }
      },
    });
  }

  // ---------------- Loading & Filtering ----------------
  function setActiveSegment(mode) {
    state.mode = mode;
    $$('.topbar .seg-btn').forEach((b) => {
      b.classList.toggle('active', b.dataset.mode === mode);
    });
  }

  async function openFolder(path) {
    setActiveSegment('folders');
    state.currentDir = path;
    state.selected.clear();
    state.lastSelectedIdx = -1;
    try {
      const res = await invoke('scan_folder', { path, recursive: false, sort_by: state.sortBy });
      state.currentResult = res;
      state.currentDir = res.current_dir;
      renderSidebarTree();
      renderGallery();
    } catch (err) {
      toast(err.message, true);
    }
  }

  async function openSpecial(mode) {
    setActiveSegment(mode);
    state.selected.clear();
    state.lastSelectedIdx = -1;
    try {
      const res = await invoke('scan_special', { mode, sort_by: state.sortBy });
      state.currentResult = res;
      state.currentDir = res.current_dir;
      renderSidebarTree();
      renderGallery();
    } catch (err) {
      toast(err.message, true);
    }
  }

  async function reloadCurrentView() {
    if (state.mode === 'folders' && state.currentDir && !state.currentDir.startsWith('special:')) {
      await openFolder(state.currentDir);
    } else {
      await openSpecial(state.mode === 'folders' ? 'timeline' : state.mode);
    }
  }

  function applyClientFilters(items) {
    const q = state.searchQuery.trim().toLowerCase();
    return items.filter((it) => {
      if (state.extFilter !== 'all' && it.ext !== state.extFilter) return false;
      if (q) {
        const hay = `${it.name} ${it.ext} ${it.folder}`.toLowerCase();
        if (!hay.includes(q)) return false;
      }
      return true;
    });
  }

  function attachThumbFade(img) {
    if (img.complete && img.naturalWidth > 0) {
      img.classList.add('loaded');
    } else {
      img.addEventListener('load', () => img.classList.add('loaded'), { once: true });
      img.addEventListener('error', () => img.classList.add('loaded'), { once: true });
    }
  }

  function renderGallery() {
    const res = state.currentResult;
    if (!res) return;

    // Breadcrumbs
    const bc = $('#breadcrumbs');
    bc.innerHTML = '';
    res.breadcrumbs.forEach((crumb, idx) => {
      if (idx > 0) {
        const sep = document.createElement('span');
        sep.className = 'crumb-sep';
        sep.textContent = '›';
        bc.appendChild(sep);
      }
      const btn = document.createElement('button');
      btn.className = `crumb-btn${idx === res.breadcrumbs.length - 1 ? ' current' : ''}`;
      btn.textContent = crumb.name;
      btn.onclick = () => {
        if (!crumb.path.startsWith('special:')) openFolder(crumb.path);
      };
      bc.appendChild(btn);
    });

    // Extension filter chips
    const extSet = new Set(res.items.map((i) => i.ext).filter(Boolean));
    const extWrap = $('#ext-filters');
    extWrap.innerHTML = '';
    if (extSet.size > 1) {
      const makeChip = (label, val) => {
        const c = document.createElement('button');
        c.className = `chip${state.extFilter === val ? ' active' : ''}`;
        c.textContent = label;
        c.onclick = () => {
          state.extFilter = val;
          renderGallery();
        };
        extWrap.appendChild(c);
      };
      makeChip('Todos', 'all');
      Array.from(extSet).sort().slice(0, 5).forEach((ext) => makeChip(ext.toUpperCase(), ext));
    } else if (state.extFilter !== 'all') {
      state.extFilter = 'all';
    }

    const filtered = applyClientFilters(res.items);
    state.visibleItems = filtered;

    const totalSize = filtered.reduce((acc, i) => acc + i.size_bytes, 0);
    const subCount = state.mode === 'folders' ? res.subfolders.length : 0;
    const parts = [];
    if (subCount > 0) parts.push(`${subCount} ${subCount === 1 ? 'pasta' : 'pastas'}`);
    parts.push(`${filtered.length} ${filtered.length === 1 ? 'foto' : 'fotos'}`);
    if (totalSize > 0) parts.push(formatBytes(totalSize));
    $('#gallery-meta').textContent = parts.join(' · ');

    $('#btn-new-folder').classList.toggle('hidden', state.mode !== 'folders');

    // Subfolders mosaic cards
    const subSec = $('#subfolders-section');
    const subGrid = $('#subfolders-grid');
    subGrid.innerHTML = '';
    const q = state.searchQuery.trim().toLowerCase();
    const visibleSubs = state.mode === 'folders'
      ? res.subfolders.filter((s) => !q || s.name.toLowerCase().includes(q))
      : [];

    if (visibleSubs.length > 0) {
      subSec.classList.remove('hidden');
      for (const sf of visibleSubs) {
        const card = document.createElement('div');
        card.className = 'folder-card';
        let mosaicHtml = '';
        if (!sf.preview_paths || sf.preview_paths.length === 0) {
          mosaicHtml = '<div class="folder-mosaic-empty"><svg viewBox="0 0 24 24"><path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/></svg></div>';
        } else {
          mosaicHtml = sf.preview_paths
            .slice(0, 4)
            .map((p) => `<img src="${thumbUrl(p, 260)}" loading="lazy" alt="">`)
            .join('');
        }
        const singleCls = sf.preview_paths && sf.preview_paths.length === 1 ? ' single' : '';
        card.innerHTML = `
          <div class="folder-mosaic${singleCls}">${mosaicHtml}</div>
          <div class="folder-card-info">
            <span class="folder-card-name">${esc(sf.name)}</span>
            <span class="folder-card-count">${sf.total_count}</span>
          </div>
        `;
        card.onclick = () => openFolder(sf.path);
        card.oncontextmenu = (e) => {
          e.preventDefault();
          showContextMenu(e.clientX, e.clientY, [
            { label: 'Abrir pasta', action: () => openFolder(sf.path) },
            { label: 'Nova subpasta...', action: () => promptCreateFolder(sf.path) },
            { label: 'Mostrar no Explorer', action: () => invoke('reveal_in_explorer', { path: sf.path }) },
          ]);
        };
        subGrid.appendChild(card);
      }
    } else {
      subSec.classList.add('hidden');
    }

    // Photos container
    const photosEl = $('#photos-container');
    photosEl.innerHTML = '';
    photosEl.style.setProperty('--thumb-size', `${state.thumbSize}px`);

    const isEmpty = filtered.length === 0 && visibleSubs.length === 0;
    $('#empty-state').classList.toggle('hidden', !isEmpty);
    if (isEmpty) {
      if (state.mode === 'favorites') {
        $('#empty-title').textContent = 'Nenhuma favorita ainda';
        $('#empty-desc').textContent = 'Clique na estrela ou pressione F ao ver uma imagem.';
      } else if (state.mode === 'edited') {
        $('#empty-title').textContent = 'Nenhuma edição salva';
        $('#empty-desc').textContent = 'Abra uma foto, clique em Editar e salve a receita.';
      } else {
        $('#empty-title').textContent = 'Nenhuma imagem por aqui';
        $('#empty-desc').textContent = 'Adicione uma pasta do seu computador ou arraste fotos para esta janela.';
      }
      updateSelectionIsland();
      return;
    }

    const useGroups = state.mode !== 'folders' && (state.sortBy === 'date_desc' || state.sortBy === 'date_asc');
    if (useGroups) {
      const groups = new Map();
      filtered.forEach((item, idx) => {
        if (!groups.has(item.date_group)) groups.set(item.date_group, []);
        groups.get(item.date_group).push({ item, idx });
      });
      for (const [label, entries] of groups.entries()) {
        const heading = document.createElement('div');
        heading.className = 'date-group-title';
        heading.textContent = label;
        photosEl.appendChild(heading);

        const grid = document.createElement('div');
        grid.className = 'photo-grid';
        for (const { item, idx } of entries) grid.appendChild(createPhotoTile(item, idx));
        photosEl.appendChild(grid);
      }
    } else if (filtered.length > 0) {
      if (visibleSubs.length > 0) {
        const heading = document.createElement('div');
        heading.className = 'section-heading';
        heading.textContent = 'Imagens';
        photosEl.appendChild(heading);
      }
      const grid = document.createElement('div');
      grid.className = 'photo-grid';
      filtered.forEach((item, idx) => grid.appendChild(createPhotoTile(item, idx)));
      photosEl.appendChild(grid);
    }

    updateSelectionIsland();
  }

  function createPhotoTile(item, idx) {
    const tile = document.createElement('div');
    const isSel = state.selected.has(item.path);
    tile.className = `photo-tile${isSel ? ' selected' : ''}`;
    tile.dataset.path = item.path;

    const dims = item.width && item.height ? `${item.width}×${item.height}` : item.ext.toUpperCase();
    tile.innerHTML = `
      <img src="${thumbUrl(item.path, 460, item.modified_ms)}" loading="lazy" alt="${esc(item.name)}" draggable="false">
      <div class="tile-overlay"></div>
      <div class="tile-check" role="checkbox" aria-checked="${isSel}">
        ${isSel ? '<svg viewBox="0 0 24 24"><polyline points="20 6 9 17 4 12"/></svg>' : ''}
      </div>
      <div class="tile-badges">
        ${item.has_recipe ? '<span class="badge-dot edited" title="Edição salva"><svg viewBox="0 0 24 24"><path d="M12 3l1.8 5.2L19 10l-5.2 1.8L12 17l-1.8-5.2L5 10l5.2-1.8z"/></svg></span>' : ''}
        ${item.is_favorite ? '<span class="badge-dot star" title="Favorita"><svg viewBox="0 0 24 24"><path d="M12 3l2.7 5.5 6.1.9-4.4 4.3 1 6.1-5.4-2.9-5.4 2.9 1-6.1-4.4-4.3 6.1-.9z"/></svg></span>' : ''}
      </div>
      <div class="tile-caption">
        <span>${esc(item.name)}</span>
        <span class="num">${esc(dims)}</span>
      </div>
    `;

    attachThumbFade(tile.querySelector('img'));

    tile.querySelector('.tile-check').onclick = (e) => {
      e.stopPropagation();
      toggleSelect(item.path, idx, e.shiftKey);
    };

    tile.onclick = (e) => {
      if (e.ctrlKey || e.metaKey || e.shiftKey || state.selected.size > 0) {
        toggleSelect(item.path, idx, e.shiftKey);
      } else {
        openLightbox(idx, false);
      }
    };

    tile.oncontextmenu = (e) => {
      e.preventDefault();
      if (!state.selected.has(item.path)) {
        state.selected.clear();
        state.selected.add(item.path);
        state.lastSelectedIdx = idx;
        refreshSelectionVisuals();
      }
      const targets = Array.from(state.selected);
      const single = targets.length === 1;
      const items = [
        { label: 'Abrir', action: () => openLightbox(idx, false) },
        { label: 'Editar no Estúdio', action: () => openEditor(item) },
        { sep: true },
        { label: item.is_favorite ? 'Remover dos favoritos' : 'Favoritar', action: () => toggleFavoritePaths(targets) },
        { label: 'Reformular em lote...', action: () => openBatchModal(targets) },
        { sep: true },
        { label: 'Mover para pasta...', action: () => openFolderActionModal('move', targets) },
        { label: 'Copiar para pasta...', action: () => openFolderActionModal('copy', targets) },
      ];
      if (single) {
        items.push({ label: 'Copiar imagem', action: () => copyImage(item.path) });
        items.push({ label: 'Renomear...', action: () => promptRename(item) });
        items.push({ label: 'Mostrar no Explorer', action: () => invoke('reveal_in_explorer', { path: item.path }) });
      }
      items.push({ sep: true });
      items.push({ label: 'Enviar para a Lixeira', danger: true, action: () => trashPaths(targets) });
      showContextMenu(e.clientX, e.clientY, items);
    };

    return tile;
  }

  function toggleSelect(path, idx, isRange) {
    if (isRange && state.lastSelectedIdx >= 0) {
      const a = Math.min(state.lastSelectedIdx, idx);
      const b = Math.max(state.lastSelectedIdx, idx);
      for (let i = a; i <= b; i++) {
        state.selected.add(state.visibleItems[i].path);
      }
    } else if (state.selected.has(path)) {
      state.selected.delete(path);
    } else {
      state.selected.add(path);
    }
    state.lastSelectedIdx = idx;
    refreshSelectionVisuals();
  }

  function refreshSelectionVisuals() {
    $$('.photo-tile').forEach((tile) => {
      const isSel = state.selected.has(tile.dataset.path);
      tile.classList.toggle('selected', isSel);
      const chk = tile.querySelector('.tile-check');
      if (chk) {
        chk.setAttribute('aria-checked', String(isSel));
        chk.innerHTML = isSel ? '<svg viewBox="0 0 24 24"><polyline points="20 6 9 17 4 12"/></svg>' : '';
      }
    });
    updateSelectionIsland();
  }

  function updateSelectionIsland() {
    const island = $('#selection-island');
    const n = state.selected.size;
    island.classList.toggle('hidden', n === 0);
    $('#selection-count').textContent = String(n);
  }

  async function toggleFavoritePaths(paths, { skipReload = false } = {}) {
    try {
      const res = await invoke('toggle_favorite', { paths });
      state.favoritesCount = res.favorites_count;
      if (!skipReload) await reloadCurrentView();
      toast(res.is_favorite ? 'Favoritada' : 'Removida das favoritas');
      return res.is_favorite;
    } catch (err) {
      toast(err.message, true);
      return null;
    }
  }

  async function copyImage(path) {
    try {
      await invoke('copy_image', { path });
      toast('Imagem copiada');
    } catch (err) {
      toast(err.message, true);
    }
  }

  function promptRename(item) {
    const dot = item.name.lastIndexOf('.');
    const base = dot > 0 ? item.name.slice(0, dot) : item.name;
    openPrompt({
      title: 'Renomear arquivo',
      value: base,
      hint: 'A extensão será mantida se você não informar outra.',
      okLabel: 'Renomear',
      onOk: async (newName) => {
        const res = await invoke('rename_file', { path: item.path, new_name: newName });
        toast('Renomeado');
        const oldPath = item.path;
        item.path = res.path;
        const slash = Math.max(res.path.lastIndexOf('\\'), res.path.lastIndexOf('/'));
        item.name = slash >= 0 ? res.path.slice(slash + 1) : res.path;
        if (!$('#lightbox').classList.contains('hidden')) {
          $('#lb-name').textContent = item.name;
        }
        if (state.currentResult) {
          const hit = state.currentResult.items.find((i) => i.path === oldPath);
          if (hit) { hit.path = res.path; hit.name = item.name; }
          renderGallery();
        }
      },
    });
  }

  async function trashPaths(paths) {
    if (!paths.length) return;
    try {
      const res = await invoke('trash_files', { paths });
      state.tree = res.tree;
      state.treeLoaded = true;
      state.selected.clear();
      toast(`${res.trashed} ${res.trashed === 1 ? 'item na Lixeira' : 'itens na Lixeira'}`);
      if (!$('#lightbox').classList.contains('hidden')) {
        const deletedSet = new Set(paths.map((p) => p.toLowerCase()));
        state.visibleItems = state.visibleItems.filter((it) => !deletedSet.has(it.path.toLowerCase()));
        if (state.currentResult) {
          state.currentResult.items = state.currentResult.items.filter((it) => !deletedSet.has(it.path.toLowerCase()));
        }
        if (state.visibleItems.length > 0) {
          openLightbox(Math.min(lb.index, state.visibleItems.length - 1), lb.pureMode);
        } else {
          await closeLightbox();
        }
      }
      renderSidebarTree();
      if (!state.pureBoot) renderGallery();
    } catch (err) {
      toast(err.message, true);
    }
  }

  // ---------------- Ultra-Minimal Pure Photo Viewer (Lightbox) ----------------
  const lb = {
    index: -1,
    zoom: 1,
    panX: 0,
    panY: 0,
    dragging: false,
    movedDuringDrag: false,
    startX: 0,
    startY: 0,
    infoOpen: false,
    stripOpen: false,
    pureMode: false,
    idleTimer: 0,
    chromePinned: false,
  };

  function currentLbItem() {
    return state.visibleItems[lb.index] || null;
  }

  function showLbChrome() {
    const box = $('#lightbox');
    box.classList.remove('chrome-hidden');
    document.body.classList.remove('lb-chrome-hidden');
    clearTimeout(lb.idleTimer);
    if (!lb.infoOpen && !lb.stripOpen && !lb.chromePinned) {
      lb.idleTimer = setTimeout(() => {
        if (!$('#lightbox').classList.contains('hidden') && !lb.infoOpen && !lb.stripOpen && !lb.dragging) {
          $('#lightbox').classList.add('chrome-hidden');
          document.body.classList.add('lb-chrome-hidden');
        }
      }, 2200);
    }
  }

  function toggleLbChrome() {
    const box = $('#lightbox');
    if (box.classList.contains('chrome-hidden')) {
      showLbChrome();
    } else {
      clearTimeout(lb.idleTimer);
      box.classList.add('chrome-hidden');
      document.body.classList.add('lb-chrome-hidden');
    }
  }

  function updateLbTransform() {
    const img = $('#lb-img');
    img.style.transform = `translate(${lb.panX}px, ${lb.panY}px) scale(${lb.zoom})`;
    img.classList.toggle('zoomed', lb.zoom > 1.02);
    $('#lb-zoom-reset').textContent = `${Math.round(lb.zoom * 100)}%`;
  }

  function resetLbZoom() {
    lb.zoom = 1;
    lb.panX = 0;
    lb.panY = 0;
    updateLbTransform();
  }

  function zoomAtPoint(factor, clientX, clientY) {
    const stageRect = $('#lb-stage').getBoundingClientRect();
    const cx = clientX !== undefined ? clientX - (stageRect.left + stageRect.width / 2) : 0;
    const cy = clientY !== undefined ? clientY - (stageRect.top + stageRect.height / 2) : 0;

    const prevZoom = lb.zoom;
    const nextZoom = Math.max(0.5, Math.min(8, prevZoom * factor));
    if (Math.abs(nextZoom - prevZoom) < 0.001) return;

    if (nextZoom <= 1.02 && factor < 1) {
      resetLbZoom();
      return;
    }

    const ratio = nextZoom / prevZoom;
    lb.panX = cx - (cx - lb.panX) * ratio;
    lb.panY = cy - (cy - lb.panY) * ratio;
    lb.zoom = nextZoom;
    updateLbTransform();
  }

  function preloadNeighbors() {
    const total = state.visibleItems.length;
    if (total < 2) return;
    [lb.index - 1, lb.index + 1].forEach((raw) => {
      const idx = (raw + total) % total;
      const it = state.visibleItems[idx];
      if (it) {
        const pre = new Image();
        pre.src = fileUrl(it.path, it.modified_ms);
      }
    });
  }

  function updateLbMeta(item) {
    $('#lb-name').textContent = item.name;
    const dims = item.width && item.height ? `${item.width} × ${item.height}` : '';
    $('#lb-sub').textContent = [dims, formatBytes(item.size_bytes)].filter(Boolean).join(' · ');
    $('#lb-fav').classList.toggle('active-star', !!item.is_favorite);
  }

  function updateLbNavVisibility() {
    const multi = state.visibleItems.length > 1;
    $('#lb-prev').classList.toggle('hidden', !multi);
    $('#lb-next').classList.toggle('hidden', !multi);
    $('#lb-strip-toggle').classList.toggle('hidden', !multi);
  }

  function openLightbox(idx, pureMode = false) {
    if (idx < 0 || idx >= state.visibleItems.length) return;
    lb.index = idx;
    lb.pureMode = pureMode;
    const item = currentLbItem();

    $('#lightbox').classList.remove('hidden');
    resetLbZoom();
    updateLbMeta(item);
    updateLbNavVisibility();

    const img = $('#lb-img');
    const url = fileUrl(item.path, item.modified_ms);
    if (img.dataset.currentUrl !== url) {
      img.classList.add('switching');
      const loader = new Image();
      loader.onload = () => {
        if (lb.index !== idx) return;
        img.src = url;
        img.dataset.currentUrl = url;
        requestAnimationFrame(() => img.classList.remove('switching'));
        preloadNeighbors();
      };
      loader.onerror = () => {
        img.src = url;
        img.dataset.currentUrl = url;
        img.classList.remove('switching');
      };
      loader.src = url;
    } else {
      img.classList.remove('switching');
      preloadNeighbors();
    }

    if (lb.stripOpen) renderFilmstrip();
    if (lb.infoOpen) loadLbInfo(item.path);
    showLbChrome();
  }

  async function closeLightbox() {
    clearTimeout(lb.idleTimer);
    $('#lightbox').classList.add('hidden');
    $('#lightbox').classList.remove('chrome-hidden');
    document.body.classList.remove('lb-chrome-hidden');
    lb.infoOpen = false;
    $('#lb-info-drawer').classList.add('hidden');
    const exitingItem = currentLbItem();
    lb.index = -1;

    if (state.pureBoot) {
      state.pureBoot = false;
      document.body.classList.remove('pure-boot');
      const targetFolder = exitingItem?.folder || state.roots[0];
      if (targetFolder) await openFolder(targetFolder);
      else await openSpecial('timeline');
      ensureTreeLoaded();
    }
  }

  function stepLightbox(delta) {
    if (state.visibleItems.length < 2) return;
    const next = (lb.index + delta + state.visibleItems.length) % state.visibleItems.length;
    openLightbox(next, lb.pureMode);
  }

  function renderFilmstrip() {
    const wrap = $('#lb-filmstrip-wrap');
    wrap.classList.toggle('hidden', !lb.stripOpen || state.visibleItems.length < 2);
    $('#lb-strip-toggle').classList.toggle('active-toggle', lb.stripOpen);
    if (!lb.stripOpen) return;

    const strip = $('#lb-filmstrip');
    strip.innerHTML = '';
    const total = state.visibleItems.length;
    const start = Math.max(0, lb.index - 20);
    const end = Math.min(total, start + 41);
    for (let i = start; i < end; i++) {
      const it = state.visibleItems[i];
      const div = document.createElement('div');
      div.className = `film-thumb${i === lb.index ? ' active' : ''}`;
      div.innerHTML = `<img src="${thumbUrl(it.path, 120, it.modified_ms)}" alt="">`;
      div.onclick = () => openLightbox(i, lb.pureMode);
      strip.appendChild(div);
    }
    const activeEl = strip.querySelector('.film-thumb.active');
    if (activeEl) activeEl.scrollIntoView({ inline: 'center', behavior: 'smooth' });
  }

  async function loadLbInfo(path) {
    const content = $('#lb-info-content');
    content.innerHTML = '<div class="pane-note">Lendo detalhes...</div>';
    try {
      const info = await invoke('get_image_info', { path });
      const paletteHtml = (info.palette || []).map(
        (hex) => `<div class="swatch" style="background:${hex}" title="Copiar ${hex}" data-hex="${hex}"></div>`
      ).join('');
      const row = (k, v) => v ? `<div class="info-row"><span>${esc(k)}</span><span>${esc(v)}</span></div>` : '';
      content.innerHTML = `
        <div class="info-group">
          <div class="info-group-title">Arquivo</div>
          ${row('Nome', info.name)}
          ${row('Formato', info.format)}
          ${row('Dimensões', `${info.width} × ${info.height} px`)}
          ${row('Resolução', `${info.megapixels} MP`)}
          ${row('Tamanho', formatBytes(info.size_bytes))}
          ${row('Modificado', info.modified_display)}
          ${row('Pasta', info.folder)}
        </div>
        ${(info.camera || info.lens || info.aperture || info.shutter_speed || info.iso || info.focal_length || info.date_taken) ? `
        <div class="info-group">
          <div class="info-group-title">Câmera (EXIF)</div>
          ${row('Câmera', info.camera)}
          ${row('Lente', info.lens)}
          ${row('Data original', info.date_taken)}
          ${row('Abertura', info.aperture)}
          ${row('Exposição', info.shutter_speed)}
          ${row('ISO', info.iso)}
          ${row('Dist. focal', info.focal_length)}
        </div>` : ''}
        <div class="info-group">
          <div class="info-group-title">Paleta dominante</div>
          <div class="palette-row">${paletteHtml}</div>
        </div>
      `;
      content.querySelectorAll('.swatch').forEach((sw) => {
        sw.onclick = () => {
          navigator.clipboard?.writeText(sw.dataset.hex);
          toast(`Cor ${sw.dataset.hex} copiada`);
        };
      });
    } catch (err) {
      content.innerHTML = `<div class="pane-note">${esc(err.message)}</div>`;
    }
  }

  // Lightbox Mouse Activity / Auto-Hide
  $('#lightbox').addEventListener('mousemove', () => {
    if (!$('#lightbox').classList.contains('hidden')) showLbChrome();
  });
  $$('.lb-capsule, .lb-icon-dock, .nav-orb, .lb-filmstrip-wrap, .win-controls').forEach((el) => {
    el.addEventListener('mouseenter', () => { lb.chromePinned = true; showLbChrome(); });
    el.addEventListener('mouseleave', () => { lb.chromePinned = false; showLbChrome(); });
  });

  // Lightbox Zoom & Pan
  const lbStage = $('#lb-stage');
  lbStage.addEventListener('wheel', (e) => {
    if ($('#lightbox').classList.contains('hidden')) return;
    e.preventDefault();
    const factor = e.deltaY < 0 ? 1.16 : 0.86;
    zoomAtPoint(factor, e.clientX, e.clientY);
    showLbChrome();
  }, { passive: false });

  const lbImg = $('#lb-img');
  lbImg.addEventListener('dblclick', (e) => {
    e.stopPropagation();
    if (lb.zoom > 1.1) resetLbZoom();
    else zoomAtPoint(2.2, e.clientX, e.clientY);
  });
  lbImg.addEventListener('mousedown', (e) => {
    lb.movedDuringDrag = false;
    if (lb.zoom <= 1.02) return;
    lb.dragging = true;
    lb.startX = e.clientX - lb.panX;
    lb.startY = e.clientY - lb.panY;
    lbImg.classList.add('dragging');
  });
  lbImg.addEventListener('click', (e) => {
    e.stopPropagation();
    if (!lb.movedDuringDrag && lb.zoom <= 1.02) {
      toggleLbChrome();
    }
  });
  window.addEventListener('mousemove', (e) => {
    if (!lb.dragging) return;
    lb.movedDuringDrag = true;
    lb.panX = e.clientX - lb.startX;
    lb.panY = e.clientY - lb.startY;
    updateLbTransform();
  });
  window.addEventListener('mouseup', () => {
    if (lb.dragging) {
      lb.dragging = false;
      lbImg.classList.remove('dragging');
    }
  });

  async function quickRotateCurrent() {
    const item = currentLbItem();
    if (!item) return;
    try {
      const res = await invoke('quick_rotate', { path: item.path, clockwise: true });
      item.width = res.width;
      item.height = res.height;
      item.modified_ms = res.modified_ms;
      item.has_recipe = false;
      state.editedCount = res.edited_count;
      updateLbMeta(item);
      const url = fileUrl(item.path, item.modified_ms);
      $('#lb-img').dataset.currentUrl = url;
      $('#lb-img').src = url;
      if (!state.pureBoot) renderGallery();
      if (lb.stripOpen) renderFilmstrip();
      toast('Girada 90°');
    } catch (err) {
      toast(err.message, true);
    }
  }

  // ---------------- Pro Studio Non-Destructive Editor ----------------
  const SLIDERS = [
    { key: 'exposure', label: 'Exposição', min: -100, max: 100 },
    { key: 'contrast', label: 'Contraste', min: -100, max: 100 },
    { key: 'brightness', label: 'Brilho', min: -100, max: 100 },
    { key: 'highlights', label: 'Realces', min: -100, max: 100 },
    { key: 'shadows', label: 'Sombras', min: -100, max: 100 },
    { key: 'saturation', label: 'Saturação', min: -100, max: 100 },
    { key: 'vibrance', label: 'Vibração', min: -100, max: 100 },
    { key: 'temperature', label: 'Temperatura', min: -100, max: 100 },
    { key: 'tint', label: 'Matiz', min: -100, max: 100 },
    { key: 'sharpness', label: 'Nitidez', min: 0, max: 100 },
    { key: 'vignette', label: 'Vinheta', min: 0, max: 100 },
  ];

  const FILTERS = [
    { id: 'none', name: 'Original' },
    { id: 'vivid', name: 'Vívido' },
    { id: 'dramatic', name: 'Dramático' },
    { id: 'noir', name: 'Mono Noir' },
    { id: 'silver', name: 'Prata' },
    { id: 'warm_cinema', name: 'Cinema Quente' },
    { id: 'cool_studio', name: 'Frio Estúdio' },
    { id: 'film35', name: 'Filme 35mm' },
    { id: 'sunset', name: 'Entardecer' },
    { id: 'emerald', name: 'Esmeralda' },
  ];

  function defaultRecipe() {
    return {
      rotate_90: 0, straighten: 0, flip_h: false, flip_v: false, crop: null,
      exposure: 0, contrast: 0, brightness: 0, highlights: 0, shadows: 0,
      saturation: 0, vibrance: 0, temperature: 0, tint: 0, sharpness: 0, vignette: 0,
      filter_id: 'none', filter_intensity: 1, redactions: [],
    };
  }

  const ed = {
    item: null,
    srcImg: null,
    recipe: defaultRecipe(),
    history: [],
    future: [],
    activeTab: 'adjust',
    compareOriginal: false,
    cropAspect: 'free',
    pendingCrop: { x: 0, y: 0, w: 1, h: 1 },
    redactKind: 'blur',
    redactStrength: 0.65,
    redactColor: '#101014',
    renderRaf: 0,
    isDraggingSlider: false,
    geomKey: '',
    geomCanvas: document.createElement('canvas'),
    geomPixels: null,
    blurScratch: document.createElement('canvas'),
  };

  function setCompare(on) {
    if (ed.compareOriginal === on) return;
    ed.compareOriginal = on;
    $('#compare-badge').classList.toggle('hidden', !on);
    scheduleRender();
  }

  function cloneRecipe(r) {
    return JSON.parse(JSON.stringify(r));
  }

  function pushHistory() {
    ed.history.push(cloneRecipe(ed.recipe));
    if (ed.history.length > 40) ed.history.shift();
    ed.future = [];
    updateUndoRedoButtons();
  }

  function updateUndoRedoButtons() {
    $('#ed-undo').disabled = ed.history.length === 0;
    $('#ed-redo').disabled = ed.future.length === 0;
  }

  function buildAdjustSliders() {
    const host = $('#adjust-sliders');
    host.innerHTML = '';
    for (const s of SLIDERS) {
      const row = document.createElement('div');
      row.className = 'slider-row';
      row.innerHTML = `
        <div class="slider-head">
          <span>${s.label}</span>
          <span class="num" data-val="${s.key}" title="Clique para zerar">0</span>
        </div>
        <input type="range" data-key="${s.key}" min="${s.min}" max="${s.max}" step="1" value="0">
      `;
      const input = row.querySelector('input');
      const valSpan = row.querySelector('.num');
      input.addEventListener('pointerdown', () => {
        pushHistory();
        ed.isDraggingSlider = true;
      });
      input.addEventListener('input', () => {
        const v = Number(input.value);
        ed.recipe[s.key] = v;
        valSpan.textContent = v > 0 ? `+${v}` : String(v);
        scheduleRender();
      });
      input.addEventListener('change', () => {
        ed.isDraggingSlider = false;
        scheduleRender();
      });
      input.addEventListener('pointerup', () => {
        ed.isDraggingSlider = false;
        scheduleRender();
      });
      valSpan.addEventListener('click', () => {
        pushHistory();
        ed.recipe[s.key] = 0;
        syncEditorControls();
        scheduleRender();
      });
      host.appendChild(row);
    }
  }

  function syncEditorControls() {
    for (const s of SLIDERS) {
      const v = Math.round(ed.recipe[s.key] || 0);
      const inp = $(`#adjust-sliders input[data-key="${s.key}"]`);
      const sp = $(`#adjust-sliders span[data-val="${s.key}"]`);
      if (inp) inp.value = String(v);
      if (sp) sp.textContent = v > 0 ? `+${v}` : String(v);
    }
    const st = Number(ed.recipe.straighten || 0);
    $('#straighten-slider').value = String(st);
    $('#straighten-val').textContent = `${st.toFixed(1)}°`;
    const fi = Math.round((ed.recipe.filter_intensity ?? 1) * 100);
    $('#filter-intensity').value = String(fi);
    $('#filter-int-val').textContent = `${fi}%`;
    $$('#filter-grid .filter-card').forEach((card) => {
      card.classList.toggle('active', card.dataset.filter === (ed.recipe.filter_id || 'none'));
    });
    renderRedactList();
    updateExportDimensionDefaults();
  }

  function clamp01(v) {
    return v < 0 ? 0 : v > 1 ? 1 : v;
  }

  function applyFilterPixel(id, r, g, b) {
    const lum = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    switch (id) {
      case 'vivid': {
        const sr = clamp01(lum + (r - lum) * 1.32);
        const sg = clamp01(lum + (g - lum) * 1.32);
        const sb = clamp01(lum + (b - lum) * 1.32);
        return [clamp01((sr - 0.5) * 1.12 + 0.5), clamp01((sg - 0.5) * 1.12 + 0.5), clamp01((sb - 0.5) * 1.12 + 0.5)];
      }
      case 'dramatic': {
        const cr = clamp01((r - 0.5) * 1.28 + 0.46);
        const cg = clamp01((g - 0.5) * 1.28 + 0.46);
        const cb = clamp01((b - 0.5) * 1.28 + 0.46);
        const cl = 0.2126 * cr + 0.7152 * cg + 0.0722 * cb;
        return [clamp01(cl + (cr - cl) * 0.72), clamp01(cl + (cg - cl) * 0.72), clamp01(cl + (cb - cl) * 0.72)];
      }
      case 'noir': {
        const n = clamp01((lum - 0.5) * 1.38 + 0.48);
        return [n, n, n];
      }
      case 'silver': {
        const s = clamp01((lum - 0.5) * 1.12 + 0.53);
        return [clamp01(s * 0.99), s, clamp01(s * 1.03)];
      }
      case 'warm_cinema': {
        const nr = clamp01(r * 1.08 + 0.03), ng = clamp01(g * 1.01 + 0.01), nb = clamp01(b * 0.88 - 0.02);
        return [clamp01((nr - 0.5) * 1.08 + 0.5), clamp01((ng - 0.5) * 1.08 + 0.5), clamp01((nb - 0.5) * 1.08 + 0.5)];
      }
      case 'cool_studio': {
        const nr = clamp01(r * 0.92 - 0.01), ng = clamp01(g), nb = clamp01(b * 1.12 + 0.02);
        return [clamp01((nr - 0.5) * 1.06 + 0.5), clamp01((ng - 0.5) * 1.06 + 0.5), clamp01((nb - 0.5) * 1.06 + 0.5)];
      }
      case 'film35': {
        const lift = 0.045;
        const nr = clamp01(lift + r * 0.92 + 0.02), ng = clamp01(lift + g * 0.90 + 0.01), nb = clamp01(lift + b * 0.85);
        const fl = 0.2126 * nr + 0.7152 * ng + 0.0722 * nb;
        return [clamp01(fl + (nr - fl) * 0.88), clamp01(fl + (ng - fl) * 0.88), clamp01(fl + (nb - fl) * 0.88)];
      }
      case 'sunset':
        return [clamp01(r * 1.14 + 0.05), clamp01(g * 0.96 + 0.01), clamp01(b * 0.82 + 0.03)];
      case 'emerald':
        return [clamp01(r * 0.89), clamp01(g * 1.08 + 0.02), clamp01(b * 0.98 + 0.01)];
      default:
        return [r, g, b];
    }
  }

  function renderFilterThumbnails() {
    if (!ed.srcImg) return;
    const grid = $('#filter-grid');
    grid.innerHTML = '';
    const tmp = document.createElement('canvas');
    const tw = 120;
    const th = Math.max(68, Math.round((ed.srcImg.naturalHeight / Math.max(1, ed.srcImg.naturalWidth)) * tw));
    tmp.width = tw;
    tmp.height = Math.min(96, th);
    const tctx = tmp.getContext('2d');
    tctx.drawImage(ed.srcImg, 0, 0, tmp.width, tmp.height);
    const baseData = tctx.getImageData(0, 0, tmp.width, tmp.height);

    for (const f of FILTERS) {
      const card = document.createElement('div');
      card.className = `filter-card${(ed.recipe.filter_id || 'none') === f.id ? ' active' : ''}`;
      card.dataset.filter = f.id;
      const cv = document.createElement('canvas');
      cv.width = tmp.width;
      cv.height = tmp.height;
      const ctx = cv.getContext('2d');
      const imgData = new ImageData(new Uint8ClampedArray(baseData.data), tmp.width, tmp.height);
      if (f.id !== 'none') {
        const d = imgData.data;
        for (let i = 0; i < d.length; i += 4) {
          const [nr, ng, nb] = applyFilterPixel(f.id, d[i] / 255, d[i + 1] / 255, d[i + 2] / 255);
          d[i] = Math.round(nr * 255);
          d[i + 1] = Math.round(ng * 255);
          d[i + 2] = Math.round(nb * 255);
        }
      }
      ctx.putImageData(imgData, 0, 0);
      const sp = document.createElement('span');
      sp.textContent = f.name;
      card.appendChild(cv);
      card.appendChild(sp);
      card.onclick = () => {
        pushHistory();
        ed.recipe.filter_id = f.id;
        syncEditorControls();
        scheduleRender();
      };
      grid.appendChild(card);
    }
  }

  function scheduleRender() {
    if (ed.renderRaf) return;
    ed.renderRaf = requestAnimationFrame(() => {
      ed.renderRaf = 0;
      renderEditorCanvas();
    });
  }

  function computePostRotateSize(srcW, srcH, rot90, straighten) {
    const r = ((rot90 % 360) + 360) % 360;
    let w = r === 90 || r === 270 ? srcH : srcW;
    let h = r === 90 || r === 270 ? srcW : srcH;
    if (Math.abs(straighten) >= 0.05) {
      const rad = straighten * Math.PI / 180;
      const ac = Math.abs(Math.cos(rad));
      const as = Math.abs(Math.sin(rad));
      const scale = Math.min(w / (w * ac + h * as), h / (w * as + h * ac));
      w = Math.max(1, Math.floor(w * scale));
      h = Math.max(1, Math.floor(h * scale));
    }
    return { w, h };
  }

  function applyQuickSharpen(data, w, h, amount) {
    if (amount <= 0.01) return;
    const src = new Uint8ClampedArray(data);
    const k = amount * 0.65;
    for (let y = 1; y < h - 1; y++) {
      for (let x = 1; x < w - 1; x++) {
        const i = (y * w + x) * 4;
        const up = i - w * 4;
        const dn = i + w * 4;
        const lf = i - 4;
        const rt = i + 4;
        for (let c = 0; c < 3; c++) {
          const avg = (src[up + c] + src[dn + c] + src[lf + c] + src[rt + c]) * 0.25;
          const v = src[i + c] + (src[i + c] - avg) * k;
          data[i + c] = v < 0 ? 0 : v > 255 ? 255 : Math.round(v);
        }
      }
    }
  }

  function renderEditorCanvas() {
    if (!ed.srcImg) return;
    const outCanvas = $('#ed-canvas');
    const outCtx = outCanvas.getContext('2d');
    const recipe = ed.compareOriginal ? defaultRecipe() : ed.recipe;

    // 120fps proxy while dragging slider, crisp 1440px when idle
    const maxPreview = ed.isDraggingSlider ? 840 : 1440;
    const natW = ed.srcImg.naturalWidth;
    const natH = ed.srcImg.naturalHeight;
    const pScale = Math.min(1, maxPreview / Math.max(natW, natH));
    const sw = Math.max(1, Math.round(natW * pScale));
    const sh = Math.max(1, Math.round(natH * pScale));
    const rot = ((recipe.rotate_90 % 360) + 360) % 360;
    const cropKey = (ed.activeTab !== 'crop' && !ed.compareOriginal && recipe.crop)
      ? `${recipe.crop.x.toFixed(3)},${recipe.crop.y.toFixed(3)},${recipe.crop.w.toFixed(3)},${recipe.crop.h.toFixed(3)}`
      : 'full';
    const nextGeomKey = `${maxPreview}|${rot}|${(recipe.straighten || 0).toFixed(2)}|${recipe.flip_h}|${recipe.flip_v}|${cropKey}|${ed.compareOriginal}`;

    // Cache geometry pass so slider drags skip expensive canvas rotation/resample
    if (ed.geomKey !== nextGeomKey) {
      const geom = computePostRotateSize(sw, sh, rot, recipe.straighten || 0);
      const gc = ed.geomCanvas;
      gc.width = geom.w;
      gc.height = geom.h;
      const gctx = gc.getContext('2d');
      gctx.save();
      gctx.translate(geom.w / 2, geom.h / 2);
      if (Math.abs(recipe.straighten) >= 0.05) {
        gctx.rotate(-(recipe.straighten * Math.PI) / 180);
      }
      if (recipe.flip_h) gctx.scale(-1, 1);
      if (recipe.flip_v) gctx.scale(1, -1);
      gctx.rotate((rot * Math.PI) / 180);
      gctx.drawImage(ed.srcImg, -sw / 2, -sh / 2, sw, sh);
      gctx.restore();

      let sx = 0, sy = 0, cw = geom.w, ch = geom.h;
      if (ed.activeTab !== 'crop' && !ed.compareOriginal && recipe.crop) {
        const c = recipe.crop;
        sx = Math.round(clamp01(c.x) * geom.w);
        sy = Math.round(clamp01(c.y) * geom.h);
        cw = Math.max(1, Math.min(geom.w - sx, Math.round(clamp01(c.w) * geom.w)));
        ch = Math.max(1, Math.min(geom.h - sy, Math.round(clamp01(c.h) * geom.h)));
      }
      outCanvas.width = cw;
      outCanvas.height = ch;
      outCtx.drawImage(gc, sx, sy, cw, ch, 0, 0, cw, ch);
      ed.geomPixels = outCtx.getImageData(0, 0, cw, ch);
      ed.geomKey = nextGeomKey;
    }

    const cw = ed.geomPixels.width;
    const ch = ed.geomPixels.height;
    if (outCanvas.width !== cw || outCanvas.height !== ch) {
      outCanvas.width = cw;
      outCanvas.height = ch;
    }

    if (ed.compareOriginal) {
      outCtx.putImageData(ed.geomPixels, 0, 0);
    } else {
      const expMul = Math.pow(2, (recipe.exposure || 0) / 55);
      const conMul = 1 + ((recipe.contrast || 0) / 100) * 0.85;
      const brOff = (recipe.brightness || 0) / 260;
      const hiAmt = ((recipe.highlights || 0) / 100) * 0.45;
      const shAmt = ((recipe.shadows || 0) / 100) * 0.45;
      const satMul = 1 + (recipe.saturation || 0) / 100;
      const vibAmt = (recipe.vibrance || 0) / 100;
      const tempAmt = ((recipe.temperature || 0) / 100) * 0.16;
      const tintAmt = ((recipe.tint || 0) / 100) * 0.12;
      const sharpAmt = clamp01((recipe.sharpness || 0) / 100);
      const fId = recipe.filter_id || 'none';
      const fMix = fId === 'none' ? 0 : clamp01(recipe.filter_intensity ?? 1);
      const vigAmt = clamp01((recipe.vignette || 0) / 100);

      const needsPass =
        Math.abs(expMul - 1) > 0.001 || Math.abs(conMul - 1) > 0.001 || Math.abs(brOff) > 0.001 ||
        Math.abs(hiAmt) > 0.001 || Math.abs(shAmt) > 0.001 || Math.abs(satMul - 1) > 0.001 ||
        Math.abs(vibAmt) > 0.001 || Math.abs(tempAmt) > 0.001 || Math.abs(tintAmt) > 0.001 ||
        fMix > 0.001 || vigAmt > 0.001 || sharpAmt > 0.01;

      if (needsPass) {
        const buf = new Uint8ClampedArray(ed.geomPixels.data);
        for (let y = 0; y < ch; y++) {
          const ny = (y / ch - 0.5) * 2;
          for (let x = 0; x < cw; x++) {
            const i = (y * cw + x) * 4;
            let r = (buf[i] / 255) * expMul + brOff;
            let g = (buf[i + 1] / 255) * expMul + brOff;
            let b = (buf[i + 2] / 255) * expMul + brOff;

            const lum = clamp01(0.2126 * r + 0.7152 * g + 0.0722 * b);
            if (shAmt !== 0) {
              const m = (1 - lum) * (1 - lum);
              r += shAmt * m; g += shAmt * m; b += shAmt * m;
            }
            if (hiAmt !== 0) {
              const m = lum * lum;
              r += hiAmt * m; g += hiAmt * m; b += hiAmt * m;
            }

            r = clamp01((r - 0.5) * conMul + 0.5 + tempAmt);
            g = clamp01((g - 0.5) * conMul + 0.5 + tintAmt);
            b = clamp01((b - 0.5) * conMul + 0.5 - tempAmt);

            const l2 = 0.2126 * r + 0.7152 * g + 0.0722 * b;
            const curSat = Math.max(r, g, b) - Math.min(r, g, b);
            const effSat = satMul * (1 + vibAmt * (1 - curSat));
            r = clamp01(l2 + (r - l2) * effSat);
            g = clamp01(l2 + (g - l2) * effSat);
            b = clamp01(l2 + (b - l2) * effSat);

            if (fMix > 0.001) {
              const [fr, fg, fb] = applyFilterPixel(fId, r, g, b);
              r += (fr - r) * fMix;
              g += (fg - g) * fMix;
              b += (fb - b) * fMix;
            }

            if (vigAmt > 0.001) {
              const nx = (x / cw - 0.5) * 2;
              const dist = Math.sqrt(nx * nx + ny * ny);
              const fall = clamp01((dist - 0.45) / 1.05);
              const mul = 1 - vigAmt * 0.72 * fall * fall;
              r *= mul; g *= mul; b *= mul;
            }

            buf[i] = Math.round(clamp01(r) * 255);
            buf[i + 1] = Math.round(clamp01(g) * 255);
            buf[i + 2] = Math.round(clamp01(b) * 255);
          }
        }
        if (sharpAmt > 0.01) applyQuickSharpen(buf, cw, ch, sharpAmt);
        outCtx.putImageData(new ImageData(buf, cw, ch), 0, 0);
      } else {
        outCtx.putImageData(ed.geomPixels, 0, 0);
      }

      // Redactions (FIXED blur uses offscreen copy, never self-draw!)
      if (recipe.redactions && recipe.redactions.length > 0) {
        const scratch = ed.blurScratch;
        scratch.width = cw;
        scratch.height = ch;
        const sctx = scratch.getContext('2d');
        sctx.drawImage(outCanvas, 0, 0);

        for (const r of recipe.redactions) {
          const rx = Math.round(clamp01(r.x) * cw);
          const ry = Math.round(clamp01(r.y) * ch);
          const rw = Math.max(2, Math.min(cw - rx, Math.round(clamp01(r.w) * cw)));
          const rh = Math.max(2, Math.min(ch - ry, Math.round(clamp01(r.h) * ch)));
          const strength = clamp01(r.strength ?? 0.65);

          if (r.kind === 'solid') {
            outCtx.fillStyle = r.color || '#101014';
            outCtx.fillRect(rx, ry, rw, rh);
          } else if (r.kind === 'mosaic') {
            const block = Math.max(6, Math.round(Math.min(rw, rh) * (0.06 + strength * 0.14)));
            const sub = outCtx.getImageData(rx, ry, rw, rh);
            const sd = sub.data;
            for (let by = 0; by < sub.height; by += block) {
              for (let bx = 0; bx < sub.width; bx += block) {
                let sr = 0, sg = 0, sb = 0, c = 0;
                for (let y = by; y < Math.min(by + block, sub.height); y++) {
                  for (let x = bx; x < Math.min(bx + block, sub.width); x++) {
                    const p = (y * sub.width + x) * 4;
                    sr += sd[p]; sg += sd[p + 1]; sb += sd[p + 2]; c++;
                  }
                }
                const ar = Math.round(sr / c), ag = Math.round(sg / c), ab = Math.round(sb / c);
                for (let y = by; y < Math.min(by + block, sub.height); y++) {
                  for (let x = bx; x < Math.min(bx + block, sub.width); x++) {
                    const p = (y * sub.width + x) * 4;
                    sd[p] = ar; sd[p + 1] = ag; sd[p + 2] = ab;
                  }
                }
              }
            }
            outCtx.putImageData(sub, rx, ry);
          } else {
            outCtx.save();
            outCtx.beginPath();
            outCtx.rect(rx, ry, rw, rh);
            outCtx.clip();
            outCtx.filter = `blur(${Math.round(5 + strength * 22)}px)`;
            outCtx.drawImage(scratch, 0, 0);
            outCtx.restore();
          }
        }
      }
    }

    const fullGeom = computePostRotateSize(natW, natH, ed.recipe.rotate_90, ed.recipe.straighten);
    const crop = ed.recipe.crop;
    const outW = crop ? Math.round(fullGeom.w * crop.w) : fullGeom.w;
    const outH = crop ? Math.round(fullGeom.h * crop.h) : fullGeom.h;
    $('#ed-dims').textContent = `${outW} × ${outH} px`;

    if (ed.activeTab === 'crop') updateCropBoxUI();
  }

  function updateExportDimensionDefaults() {
    if (!ed.srcImg) return;
    const fullGeom = computePostRotateSize(ed.srcImg.naturalWidth, ed.srcImg.naturalHeight, ed.recipe.rotate_90, ed.recipe.straighten);
    const c = ed.recipe.crop;
    const w = c ? Math.round(fullGeom.w * c.w) : fullGeom.w;
    const h = c ? Math.round(fullGeom.h * c.h) : fullGeom.h;
    $('#exp-width').value = String(w);
    $('#exp-height').value = String(h);
  }

  function syncExportQualityVisibility() {
    const fmt = $('#exp-format').value;
    $('#exp-quality-row').classList.toggle('hidden', fmt === 'png' || fmt === 'bmp' || fmt === 'webp');
  }

  async function openEditor(item) {
    if (!item) return;
    clearTimeout(lb.idleTimer);
    document.body.classList.remove('lb-chrome-hidden');
    ed.item = item;
    ed.history = [];
    ed.future = [];
    ed.compareOriginal = false;
    ed.geomKey = '';
    $('#compare-badge').classList.add('hidden');
    $('#ed-filename').textContent = item.name;
    $('#editor').classList.remove('hidden');
    updateUndoRedoButtons();

    try {
      const saved = await invoke('get_recipe', { path: item.path });
      ed.recipe = Object.assign(defaultRecipe(), saved || {});
    } catch {
      ed.recipe = defaultRecipe();
    }
    ed.pendingCrop = ed.recipe.crop ? { ...ed.recipe.crop } : { x: 0, y: 0, w: 1, h: 1 };

    const img = new Image();
    img.onload = () => {
      ed.srcImg = img;
      switchEditorTab('adjust');
      syncEditorControls();
      renderFilterThumbnails();
      renderEditorCanvas();
    };
    img.src = fileUrl(item.path, item.modified_ms);
  }

  function closeEditor() {
    $('#editor').classList.add('hidden');
    ed.srcImg = null;
    ed.item = null;
    ed.geomKey = '';
    if (!$('#lightbox').classList.contains('hidden')) showLbChrome();
  }

  function switchEditorTab(tab) {
    ed.activeTab = tab;
    $$('.dock-tab').forEach((b) => b.classList.toggle('active', b.dataset.tab === tab));
    $$('.dock-pane').forEach((p) => p.classList.toggle('hidden', p.id !== `tab-${tab}`));
    $('#crop-overlay').classList.toggle('hidden', tab !== 'crop');
    $('#straighten-bar').classList.toggle('hidden', tab !== 'crop');
    $('#redact-overlay').classList.toggle('hidden', tab !== 'redact');
    if (tab === 'crop') {
      ed.pendingCrop = ed.recipe.crop ? { ...ed.recipe.crop } : { x: 0, y: 0, w: 1, h: 1 };
    }
    if (tab === 'export') {
      updateExportDimensionDefaults();
      syncExportQualityVisibility();
      $('#exp-estimate').textContent = '—';
    }
    scheduleRender();
  }

  // Crop Box Interaction (FIXED aspect-ratio lock)
  function updateCropBoxUI() {
    const c = ed.pendingCrop;
    const box = $('#crop-box');
    box.style.left = `${c.x * 100}%`;
    box.style.top = `${c.y * 100}%`;
    box.style.width = `${c.w * 100}%`;
    box.style.height = `${c.h * 100}%`;
  }

  function targetAspectRatioValue() {
    if (ed.cropAspect === 'free') return null;
    if (ed.cropAspect === 'original' && ed.srcImg) {
      const g = computePostRotateSize(ed.srcImg.naturalWidth, ed.srcImg.naturalHeight, ed.recipe.rotate_90, ed.recipe.straighten);
      return g.w / Math.max(1, g.h);
    }
    const map = { '1:1': 1, '4:5': 4 / 5, '4:3': 4 / 3, '3:2': 3 / 2, '16:9': 16 / 9, '9:16': 9 / 16 };
    return map[ed.cropAspect] || null;
  }

  function applyAspectToPendingCrop() {
    const target = targetAspectRatioValue();
    if (!target || !ed.srcImg) return;
    const cv = $('#ed-canvas');
    const cAspect = cv.width / Math.max(1, cv.height);
    let w = 0.9, h = (w * cAspect) / target;
    if (h > 0.9) {
      h = 0.9;
      w = (h * target) / cAspect;
    }
    ed.pendingCrop = { x: (1 - w) / 2, y: (1 - h) / 2, w, h };
    updateCropBoxUI();
  }

  let cropDrag = null;
  $('#crop-box').addEventListener('mousedown', (e) => {
    e.stopPropagation();
    const handle = e.target.dataset.h || 'move';
    cropDrag = {
      handle,
      startX: e.clientX,
      startY: e.clientY,
      orig: { ...ed.pendingCrop },
      rect: $('#crop-overlay').getBoundingClientRect(),
    };
  });

  window.addEventListener('mousemove', (e) => {
    if (!cropDrag) return;
    const dx = (e.clientX - cropDrag.startX) / Math.max(1, cropDrag.rect.width);
    const dy = (e.clientY - cropDrag.startY) / Math.max(1, cropDrag.rect.height);
    const o = cropDrag.orig;
    let x = o.x, y = o.y, w = o.w, h = o.h;
    const hnd = cropDrag.handle;
    const target = targetAspectRatioValue();
    const cAspect = cropDrag.rect.width / Math.max(1, cropDrag.rect.height);

    if (hnd === 'move') {
      x = Math.max(0, Math.min(1 - w, o.x + dx));
      y = Math.max(0, Math.min(1 - h, o.y + dy));
    } else {
      if (hnd.includes('w')) { x = Math.max(0, Math.min(o.x + o.w - 0.05, o.x + dx)); w = o.x + o.w - x; }
      if (hnd.includes('e')) { w = Math.max(0.05, Math.min(1 - o.x, o.w + dx)); }
      if (hnd.includes('n')) { y = Math.max(0, Math.min(o.y + o.h - 0.05, o.y + dy)); h = o.y + o.h - y; }
      if (hnd.includes('s')) { h = Math.max(0.05, Math.min(1 - o.y, o.h + dy)); }

      if (target) {
        if (hnd === 'n' || hnd === 's') {
          w = (h * target) / cAspect;
          if (x + w > 1) { w = 1 - x; h = (w * cAspect) / target; }
        } else {
          h = (w * cAspect) / target;
          if (y + h > 1) { h = 1 - y; w = (h * target) / cAspect; }
        }
        if (hnd.includes('w')) x = Math.max(0, o.x + o.w - w);
        if (hnd.includes('n')) y = Math.max(0, o.y + o.h - h);
      }
    }
    ed.pendingCrop = { x, y, w: Math.min(w, 1 - x), h: Math.min(h, 1 - y) };
    updateCropBoxUI();
  });

  window.addEventListener('mouseup', () => { cropDrag = null; });

  // Redaction Drawing Interaction
  let redactDrag = null;
  const redactOverlay = $('#redact-overlay');
  redactOverlay.addEventListener('mousedown', (e) => {
    const rect = redactOverlay.getBoundingClientRect();
    const sx = (e.clientX - rect.left) / Math.max(1, rect.width);
    const sy = (e.clientY - rect.top) / Math.max(1, rect.height);
    const preview = document.createElement('div');
    preview.className = 'redact-preview';
    redactOverlay.appendChild(preview);
    redactDrag = { sx, sy, rect, preview, cx: sx, cy: sy };
  });
  window.addEventListener('mousemove', (e) => {
    if (!redactDrag) return;
    const cx = clamp01((e.clientX - redactDrag.rect.left) / Math.max(1, redactDrag.rect.width));
    const cy = clamp01((e.clientY - redactDrag.rect.top) / Math.max(1, redactDrag.rect.height));
    redactDrag.cx = cx;
    redactDrag.cy = cy;
    redactDrag.preview.style.left = `${Math.min(redactDrag.sx, cx) * 100}%`;
    redactDrag.preview.style.top = `${Math.min(redactDrag.sy, cy) * 100}%`;
    redactDrag.preview.style.width = `${Math.abs(cx - redactDrag.sx) * 100}%`;
    redactDrag.preview.style.height = `${Math.abs(cy - redactDrag.sy) * 100}%`;
  });
  window.addEventListener('mouseup', () => {
    if (!redactDrag) return;
    const { sx, sy, cx, cy, preview } = redactDrag;
    preview.remove();
    redactDrag = null;
    const w = Math.abs(cx - sx);
    const h = Math.abs(cy - sy);
    if (w > 0.015 && h > 0.015) {
      pushHistory();
      ed.recipe.redactions.push({
        kind: ed.redactKind,
        x: Math.min(sx, cx),
        y: Math.min(sy, cy),
        w,
        h,
        strength: ed.redactStrength,
        color: ed.redactKind === 'solid' ? ed.redactColor : null,
      });
      renderRedactList();
      scheduleRender();
    }
  });

  function renderRedactList() {
    const list = $('#redact-list');
    list.innerHTML = '';
    const labels = { blur: 'Desfoque', mosaic: 'Pixelar', solid: 'Tarja' };
    (ed.recipe.redactions || []).forEach((r, idx) => {
      const div = document.createElement('div');
      div.className = 'redact-item';
      div.innerHTML = `<span>${labels[r.kind] || r.kind} #${idx + 1}</span><button class="icon-btn small" title="Remover">×</button>`;
      div.querySelector('button').onclick = () => {
        pushHistory();
        ed.recipe.redactions.splice(idx, 1);
        renderRedactList();
        scheduleRender();
      };
      list.appendChild(div);
    });
  }

  function currentExportOptions(modeOverride) {
    return {
      format: $('#exp-format').value,
      quality: Number($('#exp-quality').value),
      resize_width: Number($('#exp-width').value) || null,
      resize_height: Number($('#exp-height').value) || null,
      mode: modeOverride || 'copy',
      target_path: null,
    };
  }

  async function runExport(mode) {
    if (!ed.item) return;
    if (mode === 'overwrite') {
      const ok = confirm('Substituir o arquivo original permanentemente com esta edição?');
      if (!ok) return;
    }
    try {
      toast('Exportando...');
      const res = await invoke('export_edited', {
        path: ed.item.path,
        recipe: ed.recipe,
        options: currentExportOptions(mode),
      });
      if (res.cancelled) return;
      toast(`Salvo (${res.width}×${res.height}, ${formatBytes(res.size_bytes)})`);
      if (mode === 'overwrite') {
        ed.recipe = defaultRecipe();
        ed.item.modified_ms = Date.now();
        ed.item.width = res.width;
        ed.item.height = res.height;
        if (!$('#lightbox').classList.contains('hidden')) {
          const url = fileUrl(ed.item.path, ed.item.modified_ms);
          $('#lb-img').dataset.currentUrl = url;
          $('#lb-img').src = url;
          updateLbMeta(ed.item);
        }
      }
      if (!state.pureBoot) await reloadCurrentView();
    } catch (err) {
      toast(err.message, true);
    }
  }

  // ---------------- Batch Studio Modal ----------------
  let batchPaths = [];
  function syncBatchResizeUI() {
    const m = $('#batch-resize-mode').value;
    $('#batch-resize-val-group').classList.toggle('hidden', m === 'keep');
    $('#batch-aspect-group').classList.toggle('hidden', m !== 'aspect_crop');
    if (m === 'percent') {
      $('#batch-resize-label').textContent = 'Porcentagem (%)';
      $('#batch-resize-val').value = '50';
    } else if (m === 'aspect_crop') {
      $('#batch-resize-label').textContent = 'Largura máx. (0 = livre)';
      $('#batch-resize-val').value = '1080';
    } else {
      $('#batch-resize-label').textContent = 'Pixels';
      $('#batch-resize-val').value = '1920';
    }
  }

  function openBatchModal(paths) {
    batchPaths = paths.slice();
    if (batchPaths.length === 0) {
      toast('Selecione ao menos uma imagem.', true);
      return;
    }
    $('#batch-subtitle').textContent = `${batchPaths.length} ${batchPaths.length === 1 ? 'imagem' : 'imagens'}`;
    $('#batch-progress-wrap').classList.add('hidden');
    $('#batch-summary').classList.add('hidden');
    $('#batch-run').disabled = false;
    syncBatchResizeUI();
    updateBatchPreview();
    $('#batch-modal').classList.remove('hidden');
  }

  function updateBatchPreview() {
    const first = batchPaths[0] || 'foto.jpg';
    const base = first.split('\\').pop().split('/').pop();
    const dot = base.lastIndexOf('.');
    const stem = dot > 0 ? base.slice(0, dot) : base;
    const origExt = dot > 0 ? base.slice(dot + 1) : 'jpg';
    const fmt = $('#batch-format').value;
    const ext = fmt === 'keep' ? origExt : (fmt === 'jpeg' ? 'jpg' : fmt);
    const pat = ($('#batch-pattern').value || '{nome}').trim();
    const now = new Date().toISOString().slice(0, 10);
    const sample = pat
      .replaceAll('{nome}', stem)
      .replaceAll('{seq}', '001')
      .replaceAll('{data}', now)
      .replaceAll('{largura}', '1920')
      .replaceAll('{altura}', '1080');
    $('#batch-preview').textContent = `Exemplo: ${sample}.${ext}`;
  }

  onEvent('batch_progress', (prog) => {
    const pct = prog.total > 0 ? Math.round((prog.done / prog.total) * 100) : 0;
    $('#batch-progress-fill').style.width = `${pct}%`;
    $('#batch-progress-text').textContent = `Processando ${prog.done}/${prog.total}: ${prog.current}`;
  });

  // ---------------- Wire UI Controls ----------------
  function bindEvents() {
    // Custom Window Controls & Frameless Drag
    $('#win-min').onclick = () => invoke('win_minimize');
    $('#win-max').onclick = () => invoke('win_toggle_maximize');
    $('#win-close').onclick = () => invoke('win_close');

    onEvent('window_maximized', (p) => {
      const isMax = !!(p && p.maximized);
      $('#win-icon-max').classList.toggle('hidden', isMax);
      $('#win-icon-restore').classList.toggle('hidden', !isMax);
      $('#win-max').setAttribute('title', isMax ? 'Restaurar' : 'Maximizar');
      $('#win-max').setAttribute('aria-label', isMax ? 'Restaurar' : 'Maximizar');
    });

    const interactiveSel = 'button, input, select, a, label, .icon-btn, .pill-btn, .seg-btn, .lb-capsule, .search-pill, .win-controls';
    $$('[data-drag-region]').forEach((region) => {
      region.addEventListener('mousedown', (e) => {
        if (e.button !== 0 || e.target.closest(interactiveSel)) return;
        invoke('win_drag');
      });
      region.addEventListener('dblclick', (e) => {
        if (e.target.closest(interactiveSel)) return;
        invoke('win_toggle_maximize');
      });
    });

    // Theme toggle
    const switchTheme = async (next) => {
      state.theme = next;
      applyTheme(next);
      $$('#settings-theme-seg .seg-btn').forEach((b) => {
        b.classList.toggle('active', b.dataset.theme === next);
      });
      await invoke('set_theme', { theme: next });
    };
    $('#btn-theme').onclick = () => switchTheme(state.theme === 'dark' ? 'light' : 'dark');
    $$('#settings-theme-seg .seg-btn').forEach((b) => {
      b.onclick = () => switchTheme(b.dataset.theme);
    });

    // Settings Modal
    $('#btn-settings').onclick = openSettingsModal;
    $('#settings-close').onclick = closeSettingsModal;
    $('#settings-modal').addEventListener('click', (e) => {
      if (e.target === $('#settings-modal')) closeSettingsModal();
    });
    $('#btn-set-default').onclick = async () => {
      try {
        const st = await invoke('register_default_app');
        renderDefaultAppStatus(st);
        toast('Miraciel registrado — confirme nas Configurações do Windows');
      } catch (err) {
        toast(err.message, true);
      }
    };
    $('#btn-open-win-settings').onclick = async () => {
      try {
        await invoke('open_default_apps_settings');
      } catch (err) {
        toast(err.message, true);
      }
    };

    // Sidebar toggle
    $('#btn-toggle-sidebar').onclick = () => {
      $('#sidebar').classList.toggle('collapsed');
      if (!$('#sidebar').classList.contains('collapsed')) ensureTreeLoaded();
    };

    // Mode segmented
    $$('.topbar .seg-btn').forEach((btn) => {
      btn.onclick = () => {
        const mode = btn.dataset.mode;
        if (mode === 'folders') {
          const target = state.roots[0];
          if (target) openFolder(target);
          else openSpecial('timeline');
        } else {
          openSpecial(mode);
        }
      };
    });

    $$('.sidebar-quick').forEach((btn) => {
      btn.onclick = () => openSpecial(btn.dataset.quick);
    });

    // Search
    const searchInput = $('#search-input');
    searchInput.oninput = () => {
      state.searchQuery = searchInput.value;
      $('#btn-clear-search').classList.toggle('hidden', !state.searchQuery);
      renderGallery();
    };
    $('#btn-clear-search').onclick = () => {
      searchInput.value = '';
      state.searchQuery = '';
      $('#btn-clear-search').classList.add('hidden');
      renderGallery();
    };

    // Sort
    $('#sort-select').onchange = async () => {
      state.sortBy = $('#sort-select').value;
      invoke('set_prefs', { sort_by: state.sortBy });
      await reloadCurrentView();
    };

    // Thumb size
    $('#thumb-size-slider').oninput = (e) => {
      state.thumbSize = Number(e.target.value);
      $('#photos-container').style.setProperty('--thumb-size', `${state.thumbSize}px`);
    };
    $('#thumb-size-slider').onchange = () => {
      invoke('set_prefs', { thumb_size: state.thumbSize });
    };

    // Add root folder
    const addRoot = async () => {
      const res = await invoke('add_root_folder');
      if (res.added) {
        state.roots = res.roots;
        state.tree = res.tree;
        state.treeLoaded = true;
        state.expandedPaths.add(res.path.toLowerCase());
        renderSidebarTree();
        await openFolder(res.path);
        toast('Pasta adicionada');
      }
    };
    $('#btn-add-root').onclick = addRoot;
    $('#btn-empty-add').onclick = addRoot;
    $('#btn-empty-timeline').onclick = () => openSpecial('timeline');

    $('#btn-new-folder').onclick = () => promptCreateFolder(state.currentDir);
    $('#btn-refresh').onclick = async () => {
      await ensureTreeLoaded(true);
      await reloadCurrentView();
      toast('Atualizado');
    };
    $('#btn-batch-open').onclick = () => {
      const paths = state.selected.size > 0
        ? Array.from(state.selected)
        : state.visibleItems.map((i) => i.path);
      openBatchModal(paths);
    };

    // Selection Island
    $('#sel-select-all').onclick = () => {
      state.visibleItems.forEach((i) => state.selected.add(i.path));
      refreshSelectionVisuals();
    };
    $('#sel-clear').onclick = () => {
      state.selected.clear();
      refreshSelectionVisuals();
    };
    $('#sel-fav').onclick = () => toggleFavoritePaths(Array.from(state.selected));
    $('#sel-move').onclick = () => openFolderActionModal('move', Array.from(state.selected));
    $('#sel-copy').onclick = () => openFolderActionModal('copy', Array.from(state.selected));
    $('#sel-batch').onclick = () => openBatchModal(Array.from(state.selected));
    $('#sel-trash').onclick = () => trashPaths(Array.from(state.selected));

    // Lightbox buttons (FIXED favorite keeps session intact!)
    $('#lb-close').onclick = closeLightbox;
    $('#lb-prev').onclick = () => stepLightbox(-1);
    $('#lb-next').onclick = () => stepLightbox(1);
    $('#lb-fav').onclick = async () => {
      const item = currentLbItem();
      if (!item) return;
      const fav = await toggleFavoritePaths([item.path], { skipReload: true });
      if (fav === null) return;
      item.is_favorite = fav;
      if (state.currentResult) {
        const hit = state.currentResult.items.find((i) => i.path === item.path);
        if (hit) hit.is_favorite = fav;
      }
      $('#lb-fav').classList.toggle('active-star', fav);
      if (!state.pureBoot) renderGallery();
    };
    $('#lb-copy').onclick = () => { const it = currentLbItem(); if (it) copyImage(it.path); };
    $('#lb-rename').onclick = () => { const it = currentLbItem(); if (it) promptRename(it); };
    $('#lb-move').onclick = () => { const it = currentLbItem(); if (it) openFolderActionModal('move', [it.path]); };
    $('#lb-explorer').onclick = () => { const it = currentLbItem(); if (it) invoke('reveal_in_explorer', { path: it.path }); };
    $('#lb-trash').onclick = () => { const it = currentLbItem(); if (it) trashPaths([it.path]); };
    $('#lb-edit').onclick = () => { const it = currentLbItem(); if (it) openEditor(it); };
    $('#lb-rotate').onclick = quickRotateCurrent;
    $('#lb-zoom-in').onclick = () => zoomAtPoint(1.25);
    $('#lb-zoom-out').onclick = () => zoomAtPoint(0.8);
    $('#lb-zoom-reset').onclick = resetLbZoom;
    $('#lb-strip-toggle').onclick = () => {
      lb.stripOpen = !lb.stripOpen;
      renderFilmstrip();
      showLbChrome();
    };
    $('#lb-info').onclick = () => {
      lb.infoOpen = !lb.infoOpen;
      $('#lb-info-drawer').classList.toggle('hidden', !lb.infoOpen);
      $('#lb-info').classList.toggle('active-toggle', lb.infoOpen);
      const it = currentLbItem();
      if (lb.infoOpen && it) loadLbInfo(it.path);
      showLbChrome();
    };
    $('#lb-info-close').onclick = () => {
      lb.infoOpen = false;
      $('#lb-info-drawer').classList.add('hidden');
      $('#lb-info').classList.remove('active-toggle');
      showLbChrome();
    };

    // Editor buttons
    $('#ed-close').onclick = closeEditor;
    $('#ed-undo').onclick = () => {
      if (!ed.history.length) return;
      ed.future.push(cloneRecipe(ed.recipe));
      ed.recipe = ed.history.pop();
      updateUndoRedoButtons();
      syncEditorControls();
      scheduleRender();
    };
    $('#ed-redo').onclick = () => {
      if (!ed.future.length) return;
      ed.history.push(cloneRecipe(ed.recipe));
      ed.recipe = ed.future.pop();
      updateUndoRedoButtons();
      syncEditorControls();
      scheduleRender();
    };
    const cmpBtn = $('#ed-compare');
    cmpBtn.onmousedown = () => setCompare(true);
    cmpBtn.onmouseup = () => setCompare(false);
    cmpBtn.onmouseleave = () => setCompare(false);

    $('#ed-auto').onclick = async () => {
      if (!ed.item) return;
      try {
        pushHistory();
        const autoR = await invoke('auto_enhance', { path: ed.item.path });
        ed.recipe = Object.assign(defaultRecipe(), ed.recipe, {
          exposure: autoR.exposure,
          contrast: autoR.contrast,
          highlights: autoR.highlights,
          shadows: autoR.shadows,
          vibrance: autoR.vibrance,
          temperature: autoR.temperature,
          sharpness: autoR.sharpness,
        });
        syncEditorControls();
        scheduleRender();
        toast('Ajuste automático aplicado');
      } catch (err) {
        toast(err.message, true);
      }
    };
    $('#ed-reset').onclick = () => {
      pushHistory();
      ed.recipe = defaultRecipe();
      syncEditorControls();
      scheduleRender();
      toast('Original restaurado');
    };
    $('#ed-copy-img').onclick = async () => {
      if (!ed.item) return;
      try {
        await invoke('copy_edited', { path: ed.item.path, recipe: ed.recipe });
        toast('Imagem editada copiada');
      } catch (err) {
        toast(err.message, true);
      }
    };
    $('#ed-save-recipe').onclick = async () => {
      if (!ed.item) return;
      try {
        const res = await invoke('save_recipe', { path: ed.item.path, recipe: ed.recipe });
        state.editedCount = res.edited_count;
        ed.item.has_recipe = res.has_recipe;
        renderSidebarTree();
        toast('Receita salva');
        if (!state.pureBoot) await reloadCurrentView();
      } catch (err) {
        toast(err.message, true);
      }
    };
    $('#ed-save-copy').onclick = () => runExport('copy');

    $$('.dock-tab').forEach((tab) => {
      tab.onclick = () => switchEditorTab(tab.dataset.tab);
    });

    $('#filter-intensity').addEventListener('pointerdown', () => { pushHistory(); ed.isDraggingSlider = true; });
    $('#filter-intensity').oninput = (e) => {
      const v = Number(e.target.value);
      ed.recipe.filter_intensity = v / 100;
      $('#filter-int-val').textContent = `${v}%`;
      scheduleRender();
    };
    $('#filter-intensity').addEventListener('pointerup', () => { ed.isDraggingSlider = false; scheduleRender(); });

    $('#st-rot-l').onclick = () => { pushHistory(); ed.recipe.rotate_90 = (ed.recipe.rotate_90 - 90) % 360; scheduleRender(); };
    $('#st-rot-r').onclick = () => { pushHistory(); ed.recipe.rotate_90 = (ed.recipe.rotate_90 + 90) % 360; scheduleRender(); };
    $('#st-flip-h').onclick = () => { pushHistory(); ed.recipe.flip_h = !ed.recipe.flip_h; scheduleRender(); };
    $('#st-flip-v').onclick = () => { pushHistory(); ed.recipe.flip_v = !ed.recipe.flip_v; scheduleRender(); };
    $('#straighten-slider').addEventListener('pointerdown', () => { pushHistory(); ed.isDraggingSlider = true; });
    $('#straighten-slider').oninput = (e) => {
      const v = Number(e.target.value);
      ed.recipe.straighten = v;
      $('#straighten-val').textContent = `${v.toFixed(1)}°`;
      scheduleRender();
    };
    $('#straighten-slider').addEventListener('pointerup', () => { ed.isDraggingSlider = false; scheduleRender(); });

    $$('#crop-aspects .chip').forEach((chip) => {
      chip.onclick = () => {
        ed.cropAspect = chip.dataset.aspect;
        $$('#crop-aspects .chip').forEach((c) => c.classList.toggle('active', c === chip));
        applyAspectToPendingCrop();
      };
    });
    $('#btn-apply-crop').onclick = () => {
      pushHistory();
      ed.recipe.crop = { ...ed.pendingCrop };
      switchEditorTab('adjust');
      toast('Recorte aplicado');
    };
    $('#btn-reset-crop').onclick = () => {
      pushHistory();
      ed.recipe.crop = null;
      ed.pendingCrop = { x: 0, y: 0, w: 1, h: 1 };
      updateCropBoxUI();
      scheduleRender();
    };

    $$('#redact-kind-seg .seg-btn').forEach((btn) => {
      btn.onclick = () => {
        ed.redactKind = btn.dataset.kind;
        $$('#redact-kind-seg .seg-btn').forEach((b) => b.classList.toggle('active', b === btn));
        $('#redact-color-row').classList.toggle('hidden', ed.redactKind !== 'solid');
      };
    });
    $('#redact-strength').oninput = (e) => {
      const v = Number(e.target.value);
      ed.redactStrength = v / 100;
      $('#redact-strength-val').textContent = `${v}%`;
    };
    $('#redact-color').oninput = (e) => { ed.redactColor = e.target.value; };
    $('#btn-clear-redactions').onclick = () => {
      if (!ed.recipe.redactions.length) return;
      pushHistory();
      ed.recipe.redactions = [];
      renderRedactList();
      scheduleRender();
    };

    $('#exp-format').onchange = () => {
      syncExportQualityVisibility();
      $('#exp-estimate').textContent = '—';
    };
    $('#exp-quality').oninput = (e) => { $('#exp-quality-val').textContent = `${e.target.value}%`; };
    $('#exp-width').oninput = () => {
      if ($('#exp-lock-ratio').checked && ed.srcImg) {
        const g = computePostRotateSize(ed.srcImg.naturalWidth, ed.srcImg.naturalHeight, ed.recipe.rotate_90, ed.recipe.straighten);
        const rw = ed.recipe.crop ? g.w * ed.recipe.crop.w : g.w;
        const rh = ed.recipe.crop ? g.h * ed.recipe.crop.h : g.h;
        const w = Number($('#exp-width').value);
        if (w > 0) $('#exp-height').value = String(Math.max(1, Math.round((w * rh) / Math.max(1, rw))));
      }
    };
    $('#exp-height').oninput = () => {
      if ($('#exp-lock-ratio').checked && ed.srcImg) {
        const g = computePostRotateSize(ed.srcImg.naturalWidth, ed.srcImg.naturalHeight, ed.recipe.rotate_90, ed.recipe.straighten);
        const rw = ed.recipe.crop ? g.w * ed.recipe.crop.w : g.w;
        const rh = ed.recipe.crop ? g.h * ed.recipe.crop.h : g.h;
        const h = Number($('#exp-height').value);
        if (h > 0) $('#exp-width').value = String(Math.max(1, Math.round((h * rw) / Math.max(1, rh))));
      }
    };
    $('#btn-calc-estimate').onclick = async () => {
      if (!ed.item) return;
      $('#exp-estimate').textContent = '...';
      try {
        const res = await invoke('estimate_export', {
          path: ed.item.path,
          recipe: ed.recipe,
          options: currentExportOptions('copy'),
        });
        $('#exp-estimate').textContent = formatBytes(res.size_bytes);
      } catch (err) {
        $('#exp-estimate').textContent = 'Erro';
        toast(err.message, true);
      }
    };
    $('#btn-exp-copy').onclick = () => runExport('copy');
    $('#btn-exp-as').onclick = () => runExport('custom_path');
    $('#btn-exp-overwrite').onclick = () => runExport('overwrite');

    // Batch Modal
    $('#batch-close').onclick = () => $('#batch-modal').classList.add('hidden');
    $('#batch-cancel').onclick = () => $('#batch-modal').classList.add('hidden');
    $('#batch-format').onchange = updateBatchPreview;
    $('#batch-pattern').oninput = updateBatchPreview;
    $('#batch-quality').oninput = (e) => { $('#batch-quality-val').textContent = `${e.target.value}%`; };
    $('#batch-resize-mode').onchange = syncBatchResizeUI;
    $$('.token-chip').forEach((ch) => {
      ch.onclick = () => {
        const inp = $('#batch-pattern');
        inp.value += ch.dataset.token;
        updateBatchPreview();
      };
    });
    $('#batch-pick-dir').onclick = async () => {
      const res = await invoke('pick_folder', { title: 'Escolher pasta de saída' });
      if (res.path) {
        $('#batch-outdir').value = res.path;
        $('#batch-clear-dir').classList.remove('hidden');
      }
    };
    $('#batch-clear-dir').onclick = () => {
      $('#batch-outdir').value = '';
      $('#batch-clear-dir').classList.add('hidden');
    };
    $('#batch-run').onclick = async () => {
      $('#batch-run').disabled = true;
      $('#batch-progress-wrap').classList.remove('hidden');
      $('#batch-progress-fill').style.width = '0%';
      $('#batch-summary').classList.add('hidden');
      try {
        const sum = await invoke('run_batch', {
          paths: batchPaths,
          format: $('#batch-format').value,
          quality: Number($('#batch-quality').value),
          resize_mode: $('#batch-resize-mode').value,
          resize_value: Number($('#batch-resize-val').value) || 0,
          aspect_ratio: $('#batch-aspect').value,
          rename_pattern: $('#batch-pattern').value,
          output_dir: $('#batch-outdir').value || null,
          apply_saved_recipes: $('#batch-apply-recipes').checked,
        });
        const diff = sum.bytes_before - sum.bytes_after;
        const pct = sum.bytes_before > 0 ? Math.round((diff / sum.bytes_before) * 100) : 0;
        const econ = diff > 0
          ? `Economia de ${formatBytes(diff)} (${pct}%)`
          : `Tamanho final: ${formatBytes(sum.bytes_after)}`;
        $('#batch-summary').innerHTML = `
          <strong>${sum.succeeded} de ${sum.total} imagens processadas</strong><br>
          ${econ}${sum.failed > 0 ? `<br>Falhas: ${sum.failed}` : ''}
        `;
        $('#batch-summary').classList.remove('hidden');
        $('#batch-progress-fill').style.width = '100%';
        $('#batch-progress-text').textContent = 'Concluído!';
        await reloadCurrentView();
      } catch (err) {
        toast(err.message, true);
      } finally {
        $('#batch-run').disabled = false;
      }
    };

    // Folder action modal
    $('#fam-close').onclick = closeFolderActionModal;
    $('#fam-browse').onclick = async () => {
      const res = await invoke('pick_folder', { title: 'Escolher pasta de destino' });
      if (res.path) executeFolderAction(res.path);
    };

    // Prompt modal
    $('#prompt-close').onclick = closePrompt;
    $('#prompt-cancel').onclick = closePrompt;
    $('#prompt-ok').onclick = async () => {
      const val = $('#prompt-input').value.trim();
      const cb = promptCallback;
      closePrompt();
      if (val && cb) {
        try { await cb(val); } catch (err) { toast(err.message, true); }
      }
    };
    $('#prompt-input').onkeydown = (e) => {
      if (e.key === 'Enter') $('#prompt-ok').click();
      if (e.key === 'Escape') closePrompt();
    };

    // Drag & drop events from Rust
    onEvent('drop_folder', async (p) => {
      state.pureBoot = false;
      document.body.classList.remove('pure-boot');
      await ensureTreeLoaded(true);
      state.expandedPaths.add(p.path.toLowerCase());
      await openFolder(p.path);
      toast('Pasta aberta');
    });
    onEvent('drop_file', async (p) => {
      const res = await invoke('scan_folder', { path: p.folder, recursive: false, sort_by: state.sortBy });
      state.currentResult = res;
      state.visibleItems = res.items;
      const idx = state.visibleItems.findIndex((i) => i.path.toLowerCase() === p.path.toLowerCase());
      if (idx >= 0) openLightbox(idx, false);
    });

    // Global Keyboard Shortcuts
    window.addEventListener('keydown', (e) => {
      const tag = (e.target.tagName || '').toLowerCase();
      const typing = tag === 'input' || tag === 'textarea' || tag === 'select';

      if (!$('#settings-modal').classList.contains('hidden') && e.key === 'Escape') {
        closeSettingsModal();
        return;
      }

      if (e.ctrlKey && e.key.toLowerCase() === 'b') {
        e.preventDefault();
        $('#sidebar').classList.toggle('collapsed');
        return;
      }

      if (!$('#editor').classList.contains('hidden')) {
        if (e.key === 'Escape') closeEditor();
        else if (e.ctrlKey && e.key.toLowerCase() === 'z' && !e.shiftKey) { e.preventDefault(); $('#ed-undo').click(); }
        else if (e.ctrlKey && (e.key.toLowerCase() === 'y' || (e.shiftKey && e.key.toLowerCase() === 'z'))) { e.preventDefault(); $('#ed-redo').click(); }
        else if (e.code === 'Space' && !typing && !e.repeat) { e.preventDefault(); setCompare(true); }
        return;
      }

      if (!$('#lightbox').classList.contains('hidden')) {
        if (typing) return;
        showLbChrome();
        if (e.key === 'Escape') closeLightbox();
        else if (e.key === 'ArrowRight') stepLightbox(1);
        else if (e.key === 'ArrowLeft') stepLightbox(-1);
        else if (e.key.toLowerCase() === 'f') $('#lb-fav').click();
        else if (e.key.toLowerCase() === 'e') $('#lb-edit').click();
        else if (e.key.toLowerCase() === 'r') quickRotateCurrent();
        else if (e.key.toLowerCase() === 'i') $('#lb-info').click();
        else if (e.key.toLowerCase() === 't') $('#lb-strip-toggle').click();
        else if (e.key === 'Delete') $('#lb-trash').click();
        else if (e.key === 'F2') $('#lb-rename').click();
        else if (e.ctrlKey && e.key.toLowerCase() === 'c') { e.preventDefault(); $('#lb-copy').click(); }
        else if (e.key === '+' || e.key === '=') zoomAtPoint(1.22);
        else if (e.key === '-') zoomAtPoint(0.82);
        else if (e.key === '0') resetLbZoom();
        return;
      }

      if (typing) return;
      if (e.key === 'F5') { e.preventDefault(); $('#btn-refresh').click(); }
      else if (e.key === 'Delete' && state.selected.size > 0) trashPaths(Array.from(state.selected));
      else if (e.key === 'Escape' && state.selected.size > 0) {
        state.selected.clear();
        refreshSelectionVisuals();
      } else if (e.ctrlKey && e.key.toLowerCase() === 'a') {
        e.preventDefault();
        state.visibleItems.forEach((i) => state.selected.add(i.path));
        refreshSelectionVisuals();
      }
    });
    window.addEventListener('keyup', (e) => {
      if (e.code === 'Space' && ed.compareOriginal) setCompare(false);
    });
  }

  function applyTheme(theme) {
    document.documentElement.setAttribute('data-theme', theme);
    $('#icon-theme-sun').classList.toggle('hidden', theme === 'light');
    $('#icon-theme-moon').classList.toggle('hidden', theme !== 'light');
  }

  // ---------------- Boot ----------------
  async function boot() {
    buildAdjustSliders();
    bindEvents();
    try {
      const init = await invoke('get_init');
      state.roots = init.roots || [];
      state.theme = init.theme || 'dark';
      state.thumbSize = init.thumb_size || 210;
      state.sortBy = init.sort_by || 'date_desc';
      state.favoritesCount = init.favorites_count || 0;
      state.editedCount = init.edited_count || 0;
      if (init.default_app) state.defaultApp = init.default_app;

      applyTheme(state.theme);
      $('#sort-select').value = state.sortBy;
      $('#thumb-size-slider').value = String(state.thumbSize);

      const launch = init.launch;
      if (launch && launch.kind === 'file') {
        // INSTANT PURE PHOTO MODE: show only the photo + icon pill
        state.pureBoot = true;
        document.body.classList.add('pure-boot');
        state.visibleItems = [launch];
        openLightbox(0, true);

        // Silently load neighbor files in background for ← / → navigation
        if (launch.folder) {
          invoke('scan_folder', { path: launch.folder, recursive: false, sort_by: state.sortBy })
            .then((res) => {
              if (!res || !res.items || res.items.length === 0) return;
              state.currentResult = res;
              state.currentDir = res.current_dir;
              state.visibleItems = res.items;
              const newIdx = res.items.findIndex((i) => i.path.toLowerCase() === launch.path.toLowerCase());
              if (newIdx >= 0 && lb.index >= 0) {
                lb.index = newIdx;
                updateLbNavVisibility();
                preloadNeighbors();
                if (lb.stripOpen) renderFilmstrip();
              }
            })
            .catch(() => {});
        }
        return;
      }

      // Normal gallery launch: load folder immediately, tree in parallel
      if (launch && launch.kind === 'folder') {
        openFolder(launch.path);
      } else if (state.roots.length > 0) {
        openFolder(state.roots[0]);
      } else {
        openSpecial('timeline');
      }
      ensureTreeLoaded();
    } catch (err) {
      toast(`Falha ao inicializar: ${err.message}`, true);
    }
  }

  boot();
})();
