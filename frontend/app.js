/* MyKeySwitch — интерфейс настроек (Tauri 2 WebView2) */
(function () {
  'use strict';

  const TABS = [
    { key: 'layouts', label: 'Раскладки' },
    { key: 'autocorrect', label: 'Автокоррекция' },
    { key: 'exceptions', label: 'Исключения' },
    { key: 'data', label: 'Слова и история' },
    { key: 'interface', label: 'Интерфейс' },
    { key: 'guide', label: 'Инструкция' },
  ];

  const DATA_MODES = [
    { key: 'history', label: 'История' },
    { key: 'rules', label: 'Правила' },
    { key: 'words', label: 'Свои слова' },
    { key: 'snippets', label: 'Сниппеты' },
  ];

  const DATA_HEADERS = {
    history: {
      title: 'История исправлений',
      sub: 'Поиск по «было» или «стало»; показаны до 500 последних совпадений. Лимит хранения — 100–10 000 записей.',
    },
    rules: {
      title: 'Правила раскладки',
      sub: 'Запомненные двойным нажатием клавиши исправления. Выберите строку и нажмите «Удалить».',
    },
    words: {
      title: 'Свои слова',
      sub: 'Слова, которые автокоррекция считает известными. Введите слово и нажмите «Добавить слово».',
    },
    snippets: {
      title: 'Сниппеты',
      sub: 'Триггер → текст. {date}, {date:ФОРМАТ}, {time}, {datetime}, {clipboard}; {{ }} — литералы.',
    },
  };

  const ACTIONS = [
    { key: 'manual', base: 'Исправить слово', token: 'action:manual' },
    { key: 'undo', base: 'Отменить', token: 'action:undo' },
    { key: 'suspend', base: 'Пауза автокоррекции', token: 'action:suspend' },
    { key: 'selection_layout', base: 'Другая раскладка', token: 'action:selection-layout' },
    { key: 'selection_case', base: 'Регистр выделенного', token: 'action:selection-case' },
    { key: 'selection_translit', base: 'Транслитерация', token: 'action:selection-translit' },
  ];

  const GUIDE_CARDS = [
    {
      title: 'Быстрый старт',
      bullets: [
        'На вкладке «Раскладки» назначьте сочетания клавиш для каждой раскладки.',
        'Автокоррекция уже включена; её настройки — на вкладке «Автокоррекция».',
        'Крестик скрывает окно в трей; выход — меню значка в трее → «Выход».',
      ],
    },
    {
      title: 'Основные клавиши (по умолчанию)',
      bullets: [
        'Pause — исправить слово; Pause ×2 — запомнить правило.',
        'Ctrl+Alt+Z — отменить исправление, Ctrl+Alt+P — пауза до перезапуска.',
        'Оба Shift — вкл/выкл автокоррекции; двойной Shift — другая раскладка.',
      ],
    },
    {
      title: 'Где что искать',
      bullets: [
        '«Исключения» — программы, где автокоррекция не нужна.',
        '«Слова и история» — история, правила, свои слова и сниппеты.',
        '«Интерфейс» — тема, трей, обновления, резервные копии и журнал.',
      ],
    },
    {
      title: 'Если что-то не работает',
      bullets: [
        'Проверьте, что автокоррекция включена и не стоит на паузе.',
        'Убедитесь, что программа не в «Исключениях» и это не поле пароля.',
        'Подробные ответы и примеры — в полной инструкции USER_GUIDE.pdf.',
      ],
    },
  ];

  const MODIFIER_ACTIONS = {
    off: 'выключен',
    switch_layout: 'сменить раскладку',
    translate_word: 'исправить слово',
  };
  const THEME_LABELS = { system: 'системная', dark: 'тёмная', light: 'светлая' };

  const SNIPPET_DISCARD_MESSAGE =
    'В редакторе сниппета есть несохранённые изменения.\nПродолжить и потерять их?';
  const RESET_MESSAGE =
    'Сбросить все настройки MyKeySwitch?\n\nТекущий config.json будет сохранён в резервную копию. История исправлений не удаляется.';
  const BACKUPS_EMPTY_MESSAGE =
    'Резервных копий пока нет. Они создаются перед импортом, сбросом и восстановлением.';

  const appEl = document.getElementById('app');
  const tabsEl = document.getElementById('tabs');
  const pageEl = document.getElementById('page');
  const bottomEl = document.getElementById('bottom');
  const modalRoot = document.getElementById('modal-root');
  const toastRoot = document.getElementById('toast-root');

  let snapshot = null;
  let rendering = false;
  let invokeFn = null;

  const local = {
    dataMode: null,
    selectedIndex: null,
    wordInput: '',
    historyQuery: '',
    historyLimit: '',
    autoFields: { pause: '', undo: '', words: '' },
    snippet: { seq: null, trigger: '', text: '', enabled: true },
  };

  const scrollReset = { layouts: false, data: false, procs: false };

  /* ================= Модальные окна ================= */

  const modalStack = [];

  function baseZ() {
    return 100 + modalStack.length;
  }

  // Перестраиваем z-index всех открытых оверлеев, чтобы верхний был выше.
  function refreshModalZ() {
    modalStack.forEach((entry, index) => {
      entry.overlay.style.zIndex = String(100 + index);
    });
  }

  function confirmDialog(options) {
    const opts = options || {};
    return new Promise((resolve) => {
      const previousFocus = document.activeElement;
      const overlay = document.createElement('div');
      overlay.className = 'modal-overlay';
      overlay.innerHTML =
        '<div class="modal modal-narrow" role="alertdialog" aria-modal="true">' +
        (opts.title ? '<div class="modal-title"></div>' : '') +
        '<div class="modal-message"></div>' +
        '<div class="modal-actions">' +
        '<button type="button" class="btn secondary" data-role="cancel"></button>' +
        '<button type="button" class="btn ' +
        (opts.danger ? 'danger' : 'primary') +
        '" data-role="ok"></button>' +
        '</div></div>';
      if (opts.title) overlay.querySelector('.modal-title').textContent = opts.title;
      overlay.querySelector('.modal-message').textContent = opts.message || '';
      overlay.querySelector('[data-role="cancel"]').textContent = opts.cancelLabel || 'Отмена';
      overlay.querySelector('[data-role="ok"]').textContent = opts.confirmLabel || 'OK';
      overlay.style.zIndex = String(baseZ());
      let done = false;
      const entry = { overlay, onCancel: () => close(false) };
      function close(result) {
        if (done) return;
        done = true;
        const idx = modalStack.indexOf(entry);
        if (idx >= 0) modalStack.splice(idx, 1);
        overlay.remove();
        refreshModalZ();
        if (previousFocus && previousFocus.isConnected && !previousFocus.disabled) {
          try {
            previousFocus.focus({ preventScroll: true });
          } catch (_) {
            /* ignore */
          }
        }
        resolve(result);
      }
      overlay.addEventListener('mousedown', (event) => {
        if (event.target === overlay) close(false);
      });
      overlay.querySelector('[data-role="cancel"]').addEventListener('click', () => close(false));
      overlay.querySelector('[data-role="ok"]').addEventListener('click', () => close(true));
      modalStack.push(entry);
      modalRoot.appendChild(overlay);
      const okBtn = overlay.querySelector('[data-role="ok"]');
      try {
        okBtn.focus({ preventScroll: true });
      } catch (_) {
        okBtn.focus();
      }
    });
  }

  let backupsOverlay = null;

  function openBackupsModal() {
    if (backupsOverlay || !snapshot) return;
    const previousFocus = document.activeElement;
    const overlay = document.createElement('div');
    overlay.className = 'modal-overlay';
    overlay.innerHTML =
      '<div class="modal" role="dialog" aria-modal="true">' +
      '<div class="modal-title">Резервные копии</div>' +
      '<div class="backup-list"></div>' +
      '<div class="modal-actions">' +
      '<button type="button" class="btn secondary" data-backups="folder">Открыть папку</button>' +
      '<button type="button" class="btn secondary" data-backups="close">Закрыть</button>' +
      '</div></div>';
    const entry = {
      overlay,
      onCancel: () => closeBackupsModal(),
    };
    overlay.addEventListener('mousedown', (event) => {
      if (event.target === overlay) closeBackupsModal();
    });
    overlay.querySelector('[data-backups="folder"]').addEventListener('click', () => {
      call('open_backup_folder');
    });
    overlay.querySelector('[data-backups="close"]').addEventListener('click', () => {
      closeBackupsModal();
    });
    overlay.querySelector('.backup-list').addEventListener('click', (event) => {
      const btn = event.target.closest('[data-restore-index]');
      if (!btn || btn.disabled) return;
      handleBackupRestore(Number(btn.dataset.restoreIndex));
    });
    overlay._previousFocus = previousFocus;
    backupsOverlay = overlay;
    modalStack.push(entry);
    overlay.style.zIndex = String(baseZ());
    modalRoot.appendChild(overlay);
    renderBackupList();
    const closeBtn = overlay.querySelector('[data-backups="close"]');
    try {
      closeBtn.focus({ preventScroll: true });
    } catch (_) {
      closeBtn.focus();
    }
  }

  function closeBackupsModal() {
    if (!backupsOverlay) return;
    const overlay = backupsOverlay;
    const entry = modalStack.find((e) => e.overlay === overlay);
    if (entry) {
      const idx = modalStack.indexOf(entry);
      if (idx >= 0) modalStack.splice(idx, 1);
    }
    overlay.remove();
    backupsOverlay = null;
    refreshModalZ();
    const previousFocus = overlay._previousFocus;
    if (previousFocus && previousFocus.isConnected && !previousFocus.disabled) {
      try {
        previousFocus.focus({ preventScroll: true });
      } catch (_) {
        /* ignore */
      }
    }
  }

  function renderBackupList() {
    if (!backupsOverlay || !snapshot) return;
    const list = backupsOverlay.querySelector('.backup-list');
    const backups = snapshot.backups || [];
    if (backups.length === 0) {
      list.innerHTML = '<div class="backup-empty"></div>';
      list.firstChild.textContent = BACKUPS_EMPTY_MESSAGE;
      return;
    }
    list.innerHTML = backups
      .map((backup) => {
        return (
          '<div class="backup-row">' +
          '<div class="backup-label" title="' +
          esc(backup.path || '') +
          '">' +
          esc(backup.label || backup.file_name || '') +
          '</div>' +
          '<button type="button" class="btn secondary" data-restore-index="' +
          Number(backup.index) +
          '">Восстановить</button>' +
          '</div>'
        );
      })
      .join('');
  }

  async function handleBackupRestore(index) {
    const res = await call('prepare_backup_restore', { index });
    if (!res || !res.confirm_restore) return;
    const info = res.confirm_restore;
    const ok = await confirmDialog({
      message: info.message || 'Восстановить настройки из резервной копии?',
      confirmLabel: 'Восстановить',
      cancelLabel: 'Отмена',
      danger: true,
    });
    if (!ok) return;
    const targetIndex = typeof info.index === 'number' ? info.index : index;
    const res2 = await call('restore_backup', { index: targetIndex });
    if (res2 && res2.snapshot) closeBackupsModal();
  }

  /* ================= Утилиты ================= */

  function esc(value) {
    return String(value == null ? '' : value).replace(/[&<>"']/g, (ch) => {
      switch (ch) {
        case '&':
          return '&amp;';
        case '<':
          return '&lt;';
        case '>':
          return '&gt;';
        case '"':
          return '&quot;';
        default:
          return '&#39;';
      }
    });
  }

  function layoutLang(langid) {
    const text = String(langid == null ? '' : langid).trim();
    let value = NaN;
    if (/^0x[0-9a-f]+$/i.test(text)) {
      value = parseInt(text.slice(2), 16);
    } else if (/^\d+$/.test(text)) {
      value = parseInt(text, 10);
    }
    if (!Number.isFinite(value)) return 'other';
    const primary = value & 0x03ff;
    if (primary === 0x19) return 'ru';
    if (primary === 0x09) return 'en';
    return 'other';
  }

  function hotkeyParts(hotkey) {
    let rest = String(hotkey == null ? '' : hotkey);
    if (!rest) return [];
    const mods = ['Ctrl', 'Alt', 'Shift', 'Win'];
    const parts = [];
    let matched = true;
    while (matched && rest) {
      matched = false;
      for (let i = 0; i < mods.length; i += 1) {
        const prefix = mods[i] + '+';
        if (rest.startsWith(prefix)) {
          parts.push(mods[i]);
          rest = rest.slice(prefix.length);
          matched = true;
          break;
        }
      }
    }
    if (rest) parts.push(rest);
    return parts;
  }

  function hotkeyHtml(hotkey) {
    const parts = hotkeyParts(hotkey);
    if (parts.length === 0) return '';
    return (
      '<span class="hotkey-combo" title="' +
      esc(parts.join('+')) +
      '">' +
      parts.map((part) => '<kbd class="keycap">' + esc(part) + '</kbd>').join('<span class="hotkey-plus">+</span>') +
      '</span>'
    );
  }

  function errorText(err) {
    if (typeof err === 'string') return err;
    if (err && typeof err.message === 'string') return err.message;
    try {
      return JSON.stringify(err);
    } catch (_) {
      return String(err);
    }
  }

  function showToast(message) {
    if (!toastRoot) return;
    const el = document.createElement('div');
    el.className = 'toast';
    el.textContent = String(message || 'Ошибка');
    toastRoot.appendChild(el);
    setTimeout(() => {
      el.remove();
    }, 4500);
  }

  function isFocused(fk) {
    const active = document.activeElement;
    return !!(active && active.dataset && active.dataset.fk === fk && document.contains(active));
  }

  function checkboxHtml(opts) {
    const attrs = [];
    attrs.push('type="checkbox"');
    attrs.push('class="chk-input"');
    if (opts.fk) attrs.push('data-fk="' + esc(opts.fk) + '"');
    if (opts.check) attrs.push('data-check="' + esc(opts.check) + '"');
    if (opts.key) attrs.push('data-key="' + esc(opts.key) + '"');
    if (opts.checked) attrs.push('checked');
    if (opts.disabled) attrs.push('disabled');
    return (
      '<label class="check">' +
      '<input ' +
      attrs.join(' ') +
      '>' +
      '<span class="check-inner"><span class="box"></span><span class="lbl">' +
      esc(opts.label) +
      '</span></span>' +
      '</label>'
    );
  }

  /* ================= Просмотр сниппетов (JS-аналог snippets::preview) ================= */

  function pad2(value) {
    return String(value).padStart(2, '0');
  }

  function formatDatePattern(pattern, now) {
    const fields = [
      ['YYYY', () => String(now.getFullYear()).padStart(4, '0')],
      ['YY', () => pad2(((now.getFullYear() % 100) + 100) % 100)],
      ['MM', () => pad2(now.getMonth() + 1)],
      ['DD', () => pad2(now.getDate())],
      ['HH', () => pad2(now.getHours())],
      ['mm', () => pad2(now.getMinutes())],
      ['ss', () => pad2(now.getSeconds())],
    ];
    let out = '';
    let i = 0;
    scan: while (i < pattern.length) {
      for (let f = 0; f < fields.length; f += 1) {
        const token = fields[f][0];
        if (pattern.startsWith(token, i)) {
          out += fields[f][1]();
          i += token.length;
          continue scan;
        }
      }
      out += pattern[i];
      i += 1;
    }
    return out;
  }

  function expandPlaceholder(inner, now) {
    let rawName = inner;
    let argument = null;
    const colon = inner.indexOf(':');
    if (colon >= 0) {
      rawName = inner.slice(0, colon);
      argument = inner.slice(colon + 1);
    }
    const name = rawName.trim().toLowerCase();
    if (name === 'date' || name === 'дата') {
      return formatDatePattern(argument === null ? 'DD.MM.YYYY' : argument, now);
    }
    if (argument !== null) return null;
    if (name === 'time' || name === 'время') return formatDatePattern('HH:mm', now);
    if (name === 'datetime' || name === 'датавремя') {
      return formatDatePattern('DD.MM.YYYY HH:mm', now);
    }
    if (name === 'clipboard' || name === 'буфер') return '[буфер обмена]';
    return null;
  }

  function snippetPreview(template, now) {
    const text = String(template == null ? '' : template)
      .replace(/\r\n/g, '\n')
      .replace(/\r/g, '\n');
    let out = '';
    let i = 0;
    while (i < text.length) {
      if (text.startsWith('{{', i)) {
        out += '{';
        i += 2;
        continue;
      }
      if (text.startsWith('}}', i)) {
        out += '}';
        i += 2;
        continue;
      }
      if (text[i] === '{') {
        const close = text.indexOf('}', i + 1);
        if (close >= 0) {
          const inner = text.slice(i + 1, close);
          const expanded = expandPlaceholder(inner, now);
          out += expanded === null ? '{' + inner + '}' : expanded;
          i = close + 1;
          continue;
        }
        out += '{';
        i += 1;
        continue;
      }
      out += text[i];
      i += 1;
    }
    out = out.replace(/[\u0000-\u0008\u000B\u000C\u000E-\u001F\u007F-\u009F]/g, '');
    return out.replace(/\n/g, ' ↵ ').replace(/\t/g, ' ⇥ ');
  }

  function previewTextFor(text) {
    if (!String(text == null ? '' : text).trim()) return 'Предпросмотр: введите текст замены.';
    return 'Предпросмотр: ' + snippetPreview(text, new Date());
  }

  function updateSnippetPreviewDom() {
    const el = document.getElementById('snippet-preview');
    if (el) el.textContent = previewTextFor(local.snippet.text);
  }

  /* ================= RPC-очередь и снимки ================= */

  let chain = Promise.resolve(null);

  function call(action, payload, opts) {
    const options = opts || {};
    chain = chain.then(async () => {
      try {
        const res = await invokeFn(action, payload || {});
        if (res && res.snapshot) {
          handleResult(action, res, options);
        }
        return res;
      } catch (err) {
        showToast(errorText(err));
        return null;
      }
    });
    return chain;
  }

  function handleResult(action, res, options) {
    const snap = res.snapshot;
    if (action === 'add_custom_word' && res.clear_word) {
      local.wordInput = '';
    }
    if (
      action === 'reset_config' ||
      action === 'import_config' ||
      action === 'restore_backup'
    ) {
      local.wordInput = '';
    }
    if (action === 'set_history_limit') {
      local.historyLimit = String(snap.config.history.limit);
    }
    if (
      action === 'delete_data' ||
      action === 'set_history_query' ||
      action === 'set_data_mode' ||
      action === 'reset_config' ||
      action === 'import_config' ||
      action === 'restore_backup'
    ) {
      scrollReset.data = true;
    }
    if (
      action === 'delete_data' ||
      action === 'reset_config' ||
      action === 'import_config' ||
      action === 'restore_backup'
    ) {
      local.selectedIndex = null;
    }
    applySnapshot(snap, { action });
    if (!options.skipRender) {
      render();
    }
  }

  function applySnapshot(snap, ctx) {
    const context = ctx || {};
    const prev = snapshot;
    snapshot = snap;
    document.documentElement.dataset.theme = snap.dark ? 'dark' : 'light';

    const tab = snap.config.interface.settings_tab;
    const prevTab = prev ? prev.config.interface.settings_tab : null;
    const tabChanged = prev === null || tab !== prevTab;

    if (local.dataMode === null || snap.data_mode !== local.dataMode) {
      local.dataMode = snap.data_mode;
      local.selectedIndex = null;
    }
    if (
      prev &&
      snap.data_mode === 'history' &&
      snap.data_mode === prev.data_mode &&
      snap.history_query !== prev.history_query
    ) {
      local.selectedIndex = null;
    }
    if (
      local.selectedIndex !== null &&
      local.selectedIndex >= (snap.data_items ? snap.data_items.length : 0)
    ) {
      local.selectedIndex = null;
    }

    // История: поле поиска не перезаписываем, пока оно в фокусе.
    if (prev === null || tabChanged || !isFocused('history-query')) {
      local.historyQuery = snap.history_query || '';
    }

    // Лимит истории синхронизируем с конфигом при изменении конфига.
    if (prev === null) {
      local.historyLimit = String(snap.config.history.limit);
    } else if (prev.config.history.limit !== snap.config.history.limit) {
      local.historyLimit = String(snap.config.history.limit);
    }

    // Поля автокоррекции: не трогаем активное поле пользователя.
    const forceAuto =
      prev === null ||
      tabChanged ||
      context.action === 'reset_config' ||
      context.action === 'import_config' ||
      context.action === 'restore_backup';
    ['pause', 'undo', 'words'].forEach((key) => {
      const serverValue = snap.autocorrect_fields ? snap.autocorrect_fields[key] : '';
      if (forceAuto || !isFocused('ac-' + key)) {
        local.autoFields[key] = serverValue == null ? '' : String(serverValue);
      }
    });

    // Редактор сниппета синхронизируем по номеру поколения.
    const editor = snap.snippet_editor;
    if (prev === null || editor.seq !== local.snippet.seq) {
      local.snippet.seq = editor.seq;
      local.snippet.trigger = editor.trigger || '';
      local.snippet.text = editor.text || '';
      local.snippet.enabled = !!editor.enabled;
    }
  }

  /* ================= Сохранение фокуса/каретки/скролла ================= */

  function captureViewState() {
    const state = { fk: null, start: null, end: null, dir: null, scrolls: {} };
    const active = document.activeElement;
    if (active && active.dataset && active.dataset.fk) {
      state.fk = active.dataset.fk;
      try {
        if (typeof active.selectionStart === 'number') {
          state.start = active.selectionStart;
          state.end = active.selectionEnd;
          state.dir = active.selectionDirection;
        }
      } catch (_) {
        /* ignore */
      }
    }
    document.querySelectorAll('[data-scroll-key]').forEach((el) => {
      state.scrolls[el.dataset.scrollKey] = [el.scrollTop, el.scrollLeft];
    });
    return state;
  }

  function restoreViewState(state) {
    if (!state) return;
    if (state.fk) {
      const selector = '[data-fk="' + String(state.fk).replace(/"/g, '\\"') + '"]';
      const el = document.querySelector(selector);
      if (el && !el.disabled) {
        try {
          el.focus({ preventScroll: true });
        } catch (_) {
          /* ignore */
        }
        if (state.start !== null) {
          try {
            el.setSelectionRange(state.start, state.end, state.dir || undefined);
          } catch (_) {
            /* ignore */
          }
        }
      }
    }
    document.querySelectorAll('[data-scroll-key]').forEach((el) => {
      const key = el.dataset.scrollKey;
      if (scrollReset[key]) {
        scrollReset[key] = false;
        el.scrollTop = 0;
        el.scrollLeft = 0;
        return;
      }
      const saved = state.scrolls[key];
      if (saved) {
        el.scrollTop = saved[0];
        el.scrollLeft = saved[1];
      }
    });
  }

  /* ================= Рендер ================= */

  function render() {
    if (!snapshot || rendering) return;
    rendering = true;
    try {
      const view = captureViewState();
      const tab = snapshot.config.interface.settings_tab;
      appEl.classList.toggle('tab-exceptions', tab === 'exceptions');
      renderTabs(tab);
      pageEl.innerHTML = renderPage(tab);
      bottomEl.innerHTML = renderBottom(tab);
      restoreViewState(view);
      renderBackupList();
    } finally {
      rendering = false;
    }
  }

  function renderTabs(activeTab) {
    tabsEl.innerHTML = TABS.map((tab) => {
      const active = tab.key === activeTab;
      return (
        '<button type="button" class="tab' +
        (active ? ' active' : '') +
        '" role="tab" aria-selected="' +
        (active ? 'true' : 'false') +
        '" data-action="tab" data-tab="' +
        tab.key +
        '" data-fk="tab-' +
        tab.key +
        '">' +
        esc(tab.label) +
        '</button>'
      );
    }).join('');
  }

  function headHtml(title, sub, subClass) {
    return (
      '<div class="page-head"><h2 class="page-title">' +
      esc(title) +
      '</h2></div>' +
      '<div class="page-sub' +
      (subClass || '') +
      '">' +
      esc(sub) +
      '</div>'
    );
  }

  function renderPage(tab) {
    switch (tab) {
      case 'layouts':
        return renderLayouts();
      case 'autocorrect':
        return renderAutocorrect();
      case 'exceptions':
        return renderExceptions();
      case 'data':
        return renderData();
      case 'interface':
        return renderInterface();
      case 'guide':
        return renderGuide();
      default:
        return renderLayouts();
    }
  }

  /* ---------- Раскладки ---------- */

  function renderLayouts() {
    const cfg = snapshot.config;
    const layouts = snapshot.layouts || [];
    const selected = snapshot.selected_klid;
    const capture = !!snapshot.capture_active;
    const migrated = !!snapshot.migrated_from_v1 && !cfg.autocorrect.enabled;
    let sub;
    let subClass = '';
    if (layouts.length === 0) {
      sub = 'Раскладки Windows не найдены. Нажмите «Обновить список».';
    } else if (migrated) {
      sub = 'После обновления автокоррекция выключена. Включите её на вкладке «Автокоррекция».';
      subClass = ' accent';
    } else {
      sub =
        'Раскладок Windows: ' +
        layouts.length +
        '. Выберите раскладку и назначьте ей сочетание клавиш.';
    }

    let rowsHtml;
    if (layouts.length === 0) {
      rowsHtml =
        '<div class="empty"><div class="empty-title">Раскладки Windows не найдены</div>' +
        '<div class="empty-sub">Нажмите «Обновить список»</div></div>';
    } else {
      rowsHtml = layouts
        .map((layout, index) => {
          const isSelected = layout.is_selected || (selected && layout.klid === selected);
          const current = !!layout.is_current;
          const capturing = capture && snapshot.capture_target === layout.klid;
          let badge;
          if (capturing) {
            badge = '<span class="layout-badge capturing">нажмите…</span>';
          } else if (layout.hotkey_error) {
            badge =
              '<span class="layout-badge error">⚠ ' +
              esc(layout.hotkey_error_short || layout.hotkey_error) +
              '</span>';
          } else if (layout.hotkey) {
            badge =
              '<span class="layout-badge hotkey" title="' +
              esc(layout.hotkey) +
              '">' +
              hotkeyHtml(layout.hotkey) +
              '</span>';
          } else {
            badge = '<span class="layout-none">не назначено</span>';
          }
          const flagSrc = layout.flag ? esc(layout.flag) : '';
          return (
            '<div class="row layout-row' +
            (isSelected ? ' selected' : '') +
            (current ? ' current' : '') +
            '" data-lang="' +
            layoutLang(layout.langid) +
            '" role="option" aria-selected="' +
            (isSelected ? 'true' : 'false') +
            '" tabindex="0" data-fk="layout-' +
            index +
            '" data-action="select-layout" data-klid="' +
            esc(layout.klid) +
            '">' +
            '<div class="row-pill">' +
            '<span class="layout-dot"></span>' +
            (flagSrc
              ? '<img class="layout-flag" src="' + flagSrc + '" alt="" draggable="false">'
              : '<span class="layout-flag"></span>') +
            '<span class="layout-name">' +
            esc(layout.name) +
            '</span>' +
            badge +
            '</div></div>'
          );
        })
        .join('');
    }

    const selectedLayout = layouts.find((l) => l.is_selected || (selected && l.klid === selected));
    const hasSelection = !!selected || !!selectedLayout;
    const hasHotkey = !!(selectedLayout && selectedLayout.hotkey);

    const assignLabel = capture ? 'Нажмите сочетание…' : 'Назначить сочетание…';
    const assignDisabled = !hasSelection || capture;
    const resetDisabled = !hasSelection || !hasHotkey || capture;

    return (
      headHtml('Раскладки клавиатуры', sub, subClass) +
      '<div class="content layouts-content">' +
      '<div class="card-list layouts-list"><div class="rows" data-scroll-key="layouts">' +
      rowsHtml +
      '</div></div>' +
      '<div class="layouts-actions">' +
      '<button type="button" class="btn primary btn-assign" data-action="assign" data-fk="btn-assign"' +
      (assignDisabled ? ' disabled' : '') +
      '>' +
      esc(assignLabel) +
      '</button>' +
      '<button type="button" class="btn secondary btn-reset" data-action="reset-hotkey" data-fk="btn-reset-hotkey"' +
      (resetDisabled ? ' disabled' : '') +
      '>Сбросить</button>' +
      '<button type="button" class="btn secondary btn-refresh" data-action="reload-layouts" data-fk="btn-reload-layouts"' +
      (capture ? ' disabled' : '') +
      '>Обновить список</button>' +
      '</div>' +
      '<div class="layouts-checks">' +
      checkboxHtml({
        fk: 'chk-autocorrect',
        check: 'autocorrect',
        checked: !!cfg.autocorrect.enabled,
        label: 'Автокоррекция',
        disabled: capture,
      }) +
      checkboxHtml({
        fk: 'chk-autostart',
        check: 'autostart',
        checked: !!snapshot.autostart,
        label: 'Запускать при входе',
        disabled: capture,
      }) +
      '</div>' +
      '</div>'
    );
  }

  /* ---------- Автокоррекция ---------- */

  function renderAutocorrect() {
    const cfg = snapshot.config;
    const auto = cfg.autocorrect;
    const cap = !!snapshot.capture_active;
    const dis = cap ? ' disabled' : '';
    const capTarget = cap ? snapshot.capture_target : null;

    const cb = (key, label, checked) =>
      checkboxHtml({
        fk: 'chk-ac-' + key,
        check: 'toggle',
        key,
        label,
        checked,
        disabled: cap,
      });

    const rows =
      '<div class="ac-row">' +
      cb('early_switch', 'Раннее переключение', auto.early_switch) +
      cb('correct_typos', 'Исправлять опечатки', auto.correct_typos) +
      cb('fix_double_caps', 'Две заглавные в начале', auto.fix_double_caps) +
      '</div>' +
      '<div class="ac-row">' +
      cb('telegram_at', 'Telegram: " → @', auto.telegram_at) +
      cb('double_shift', 'Двойной Shift', auto.double_shift) +
      cb('both_shift_toggle', 'Оба Shift — вкл/выкл', auto.both_shift_toggle) +
      '</div>' +
      '<div class="ac-row">' +
      cb('notifications_enabled', 'Уведомления', cfg.notifications.enabled) +
      cb('notifications_sound', 'Звук уведомлений', cfg.notifications.sound) +
      cb('use_context', 'Учитывать соседние слова', auto.use_context) +
      '</div>' +
      '<div class="ac-row4">' +
      cb('history_enabled', 'Вести историю', cfg.history.enabled) +
      '<button type="button" class="btn danger" data-action="clear-history" data-fk="btn-clear-history"' +
      dis +
      '>Очистить историю</button>' +
      '<button type="button" class="btn danger" data-action="clear-rules" data-fk="btn-clear-rules"' +
      dis +
      '>Очистить правила</button>' +
      '</div>';

    const fields =
      '<div class="ac-fields">' +
      '<span class="ac-label pause">Пауза, мс</span>' +
      '<input class="input ac-pause" type="text" inputmode="numeric" autocomplete="off" data-field="ac-pause" data-fk="ac-pause" value="' +
      esc(local.autoFields.pause) +
      '"' +
      dis +
      '>' +
      '<span class="ac-label undo">Отмена, мс</span>' +
      '<input class="input ac-undo" type="text" inputmode="numeric" autocomplete="off" data-field="ac-undo" data-fk="ac-undo" value="' +
      esc(local.autoFields.undo) +
      '"' +
      dis +
      '>' +
      '</div>';

    const single =
      '<div class="ac-single">' +
      '<button type="button" class="btn secondary" data-action="cycle-single-shift" data-fk="btn-single-shift"' +
      dis +
      '>Одиночный Shift: ' +
      esc(MODIFIER_ACTIONS[auto.single_shift] || 'выключен') +
      '</button>' +
      '<button type="button" class="btn secondary" data-action="cycle-single-ctrl" data-fk="btn-single-ctrl"' +
      dis +
      '>Одиночный Ctrl: ' +
      esc(MODIFIER_ACTIONS[auto.single_ctrl] || 'выключен') +
      '</button>' +
      '</div>';

    const actionButtons = ACTIONS.map((action) => {
      const capturing = cap && capTarget === action.token;
      const hotkey = snapshot.action_hotkeys ? snapshot.action_hotkeys[action.key] : '';
      const text = capturing
        ? action.base + ': нажмите…'
        : action.base + ': ' + (hotkey || 'не назначено');
      let content;
      if (capturing) {
        content = '<span class="btn-label">' + esc(action.base + ': нажмите…') + '</span>';
      } else if (hotkey) {
        content =
          '<span class="btn-label">' +
          esc(action.base + ': ') +
          '</span>' +
          hotkeyHtml(hotkey);
      } else {
        content = '<span class="btn-label">' + esc(action.base + ': не назначено') + '</span>';
      }
      return (
        '<button type="button" class="btn secondary' +
        (capturing ? ' capturing' : '') +
        '" title="' +
        esc(text) +
        '" data-action="action-capture" data-key="' +
        action.key +
        '" data-fk="action-' +
        action.key +
        '"' +
        dis +
        '>' +
        content +
        '</button>'
      );
    }).join('');

    return (
      headHtml(
        'Автокоррекция',
        'Pause — исправить слово, двойное нажатие — запомнить правило, Ctrl+Alt+Z — отмена.'
      ) +
      '<div class="content">' +
      '<div class="card ac-card">' +
      rows +
      fields +
      single +
      '<div class="ac-cap-label">Клавиши действий (нажмите, чтобы переназначить):</div>' +
      '<div class="ac-actions">' +
      actionButtons +
      '</div>' +
      '<div class="ac-cap-label words">Исключения — слова через запятую:</div>' +
      '<textarea class="input ac-words" data-field="ac-words" data-fk="ac-words" spellcheck="false"' +
      dis +
      '>' +
      esc(local.autoFields.words) +
      '</textarea>' +
      '</div>' +
      '</div>'
    );
  }

  /* ---------- Исключения ---------- */

  function renderExceptions() {
    const procs = snapshot.processes || [];
    const cap = !!snapshot.capture_active;
    const dis = cap ? ' disabled' : '';
    const running = procs.filter((p) => p.running).length;

    let rowsHtml;
    if (procs.length === 0) {
      rowsHtml =
        '<div class="empty"><div class="empty-title">Нет доступных программ</div>' +
        '<div class="empty-sub">Нажмите «Обновить список»</div></div>';
    } else {
      rowsHtml = procs
        .map((proc, index) => {
          const name = String(proc.name || '');
          const letter = (name.trim().charAt(0) || '?').toUpperCase();
          let pathText = proc.path || '';
          if (!proc.running) {
            pathText = pathText ? pathText + ' · не запущено' : 'не запущено';
          }
          const excepted = !!proc.excepted;
          return (
            '<div class="proc-row" tabindex="0" role="button" data-proc-index="' +
            index +
            '" data-fk="proc-' +
            index +
            '">' +
            '<div class="proc-card">' +
            '<div class="proc-icon">' +
            esc(letter) +
            '</div>' +
            '<div class="proc-text">' +
            '<div class="proc-name">' +
            esc(name) +
            '</div>' +
            '<div class="proc-path">' +
            esc(pathText) +
            '</div>' +
            '</div>' +
            '<button type="button" class="toggle ' +
            (excepted ? 'off' : 'on') +
            '" role="switch" aria-checked="' +
            (excepted ? 'false' : 'true') +
            '" aria-label="' +
            esc(name) +
            '" data-action="toggle-process" data-index="' +
            index +
            '" data-fk="proc-toggle-' +
            index +
            '"' +
            dis +
            '></button>' +
            '</div></div>'
          );
        })
        .join('');
    }

    return (
      '<div class="ex-head">' +
      '<h2 class="page-title">Исключения по процессам</h2>' +
      '<div class="ex-head-actions">' +
      '<button type="button" class="btn primary btn-add-process" data-action="add-process" data-fk="btn-add-process"' +
      dis +
      '>Добавить программу…</button>' +
      '<button type="button" class="btn secondary btn-refresh-processes" data-action="reload-processes" data-fk="btn-reload-processes"' +
      dis +
      '>Обновить список</button>' +
      '</div></div>' +
      '<div class="ex-sub1">Выключите переключатель у игры, IDE или любого приложения, где автокоррекция не нужна.</div>' +
      '<div class="ex-sub2">Добавить программу вручную можно через проводник. Настройки применяются сразу.</div>' +
      '<div class="ex-content">' +
      '<div class="ex-rows" data-scroll-key="procs">' +
      rowsHtml +
      '</div>' +
      '<div class="ex-count">Процессов с окнами: ' +
      running +
      '</div>' +
      '</div>'
    );
  }

  /* ---------- Слова и история ---------- */

  function renderData() {
    const cfg = snapshot.config;
    const mode = cfg.interface.data_mode || 'history';
    const cap = !!snapshot.capture_active;
    const dis = cap ? ' disabled' : '';
    const header = DATA_HEADERS[mode] || DATA_HEADERS.history;
    const items = snapshot.data_items || [];

    const modeButtons = DATA_MODES.map((m) => {
      return (
        '<button type="button" class="btn mode' +
        (m.key === mode ? ' active' : '') +
        '" data-action="data-mode" data-mode="' +
        m.key +
        '" data-fk="mode-' +
        m.key +
        '"' +
        dis +
        '>' +
        esc(m.label) +
        '</button>'
      );
    }).join('');

    const parts = [headHtml(header.title, header.sub), '<div class="content data-content">', '<div class="mode-row">', modeButtons, '</div>'];

    if (mode === 'history') {
      parts.push(
        '<div class="filters">' +
          '<span class="filter-label search">Поиск:</span>' +
          '<input class="input search-input" type="text" autocomplete="off" spellcheck="false" data-field="history-query" data-fk="history-query" value="' +
          esc(local.historyQuery) +
          '"' +
          dis +
          '>' +
          '<span class="filter-label limit">Лимит:</span>' +
          '<input class="input limit-input" type="text" inputmode="numeric" autocomplete="off" data-field="history-limit" data-fk="history-limit" value="' +
          esc(local.historyLimit) +
          '"' +
          dis +
          '>' +
          '<button type="button" class="btn secondary apply-limit" data-action="apply-limit" data-fk="apply-limit"' +
          dis +
          '>Применить лимит</button>' +
          '</div>'
      );
    }

    if (mode === 'snippets') {
      const editor = snapshot.snippet_editor;
      parts.push(
        '<div class="snippet-row1">' +
          '<span class="slabel">Триггер:</span>' +
          '<input class="input trigger-input" type="text" autocomplete="off" spellcheck="false" maxlength="64" data-field="snippet-trigger" data-fk="snippet-trigger" value="' +
          esc(local.snippet.trigger) +
          '"' +
          dis +
          '>' +
          checkboxHtml({
            fk: 'snippet-enabled',
            check: 'snippet-enabled',
            checked: !!local.snippet.enabled,
            label: 'Включён',
            disabled: cap,
          }) +
          '<div class="spacer"></div>' +
          '<button type="button" class="btn secondary btn-new" data-action="snippet-new" data-fk="snippet-new"' +
          dis +
          '>Новый</button>' +
          '<button type="button" class="btn primary btn-save" data-action="save-snippet" data-fk="snippet-save"' +
          dis +
          '>' +
          esc(editor.add_label || 'Добавить сниппет') +
          '</button>' +
          '</div>' +
          '<div class="snippet-row2">' +
          '<span class="slabel">Текст:</span>' +
          '<textarea class="input snippet-text" spellcheck="false" data-field="snippet-text" data-fk="snippet-text"' +
          dis +
          '>' +
          esc(local.snippet.text) +
          '</textarea>' +
          '</div>' +
          '<div class="snippet-preview" id="snippet-preview">' +
          esc(previewTextFor(local.snippet.text)) +
          '</div>'
      );
    }

    // Список
    let listClass = 'data-list';
    if (mode === 'history') listClass += ' mt-filter';
    else if (mode === 'snippets') listClass += ' mt-snippet';
    else listClass += ' mt-plain';

    let rowsHtml;
    if (items.length === 0) {
      const empty = emptyStateFor(mode);
      rowsHtml =
        '<div class="empty"><div class="empty-title">' +
        esc(empty[0]) +
        '</div><div class="empty-sub">' +
        esc(empty[1]) +
        '</div></div>';
    } else {
      const editingIndex = mode === 'snippets' ? snapshot.snippet_editor.editing_index : null;
      rowsHtml = items
        .map((text, index) => {
          const selected =
            mode === 'snippets'
              ? editingIndex !== null && editingIndex === index
              : local.selectedIndex === index;
          const action = mode === 'snippets' ? 'snippet-select' : 'data-select';
          return (
            '<div class="row data-row' +
            (selected ? ' selected' : '') +
            '" role="option" aria-selected="' +
            (selected ? 'true' : 'false') +
            '" tabindex="0" data-fk="data-row-' +
            index +
            '" data-action="' +
            action +
            '" data-index="' +
            index +
            '">' +
            '<div class="row-pill"><span class="row-text">' +
            esc(text) +
            '</span></div></div>'
          );
        })
        .join('');
    }

    parts.push(
      '<div class="card-list ' + listClass + '"><div class="rows" data-scroll-key="data">' + rowsHtml + '</div></div>'
    );

    // Нижний ряд действий
    const hasSelection = local.selectedIndex !== null && local.selectedIndex < items.length;

    if (mode === 'history') {
      parts.push(
        '<div class="data-actions">' +
          '<button type="button" class="btn secondary half" data-action="add-history-exception" data-fk="btn-add-exception"' +
          (!hasSelection || cap ? ' disabled' : '') +
          '>В исключения</button>' +
          '<button type="button" class="btn danger half" data-action="delete-data" data-fk="btn-delete-data"' +
          (!hasSelection || cap ? ' disabled' : '') +
          '>Удалить</button>' +
          '</div>'
      );
    } else if (mode === 'rules') {
      parts.push(
        '<div class="data-actions">' +
          '<div class="spacer"></div>' +
          '<button type="button" class="btn danger half-right" data-action="delete-data" data-fk="btn-delete-data"' +
          (!hasSelection || cap ? ' disabled' : '') +
          '>Удалить</button>' +
          '</div>'
      );
    } else if (mode === 'words') {
      parts.push(
        '<div class="data-actions">' +
          '<input class="input word-input" type="text" autocomplete="off" spellcheck="false" placeholder="Слово" data-field="word" data-fk="word-input" value="' +
          esc(local.wordInput) +
          '"' +
          dis +
          '>' +
          '<button type="button" class="btn primary btn-add-word" data-action="add-word" data-fk="btn-add-word"' +
          dis +
          '>Добавить слово</button>' +
          '<button type="button" class="btn danger half-right" data-action="delete-data" data-fk="btn-delete-data"' +
          (!hasSelection || cap ? ' disabled' : '') +
          '>Удалить</button>' +
          '</div>'
      );
    } else {
      const editing = snapshot.snippet_editor.editing_index;
      const canDelete = editing !== null && editing !== undefined;
      parts.push(
        '<div class="data-actions">' +
          '<div class="spacer"></div>' +
          '<button type="button" class="btn danger half-right" data-action="delete-data" data-fk="btn-delete-data"' +
          (!canDelete || cap ? ' disabled' : '') +
          '>Удалить</button>' +
          '</div>'
      );
    }

    parts.push('</div>');
    return parts.join('');
  }

  function emptyStateFor(mode) {
    if (mode === 'history') {
      if (!String(snapshot.history_query || '').trim()) {
        return ['История исправлений пуста', 'Исправленные слова появятся здесь'];
      }
      return ['Ничего не найдено', 'Попробуйте изменить запрос'];
    }
    if (mode === 'rules') {
      return ['Правил пока нет', 'Нажмите Pause дважды на слове, чтобы запомнить правило'];
    }
    if (mode === 'words') {
      return ['Своих слов пока нет', 'Добавьте слово в поле ниже'];
    }
    return [
      'Сниппетов пока нет',
      'Заполните триггер и текст замены, затем нажмите «Добавить сниппет»',
    ];
  }

  /* ---------- Интерфейс ---------- */

  function renderInterface() {
    const cfg = snapshot.config;
    const cap = !!snapshot.capture_active;
    const dis = cap ? ' disabled' : '';
    const theme = THEME_LABELS[cfg.interface.theme] || 'системная';
    const tray = cfg.interface.tray_indicator === 'letters' ? 'буквы языка' : 'флаги';

    const notes = [
      'Репозиторий обновлений: ' + (snapshot.update_repo || ''),
      'Проверка идёт в фоне; установщик скачивается и проверяется по SHA-256.',
      'История исправлений хранится локально в %LOCALAPPDATA%\\MyKeySwitch.',
      'Экспорт, импорт и сброс сохраняют резервную копию текущего config.json.',
      'Журнал: %LOCALAPPDATA%\\MyKeySwitch\\logs\\MyKeySwitch.log',
    ]
      .map((line) => '<div class="more-note">' + esc(line) + '</div>')
      .join('');

    return (
      headHtml(
        'Интерфейс и обновления',
        'Тема, трей, обновления, резервные копии и диагностика. Настройки сохраняются автоматически.'
      ) +
      '<div class="content more-content">' +
      '<div class="card more-card">' +
      '<div class="more-row two">' +
      '<button type="button" class="btn secondary" data-action="cycle-theme" data-fk="btn-theme"' +
      dis +
      '>Тема: ' +
      esc(theme) +
      '</button>' +
      '<button type="button" class="btn secondary" data-action="cycle-tray" data-fk="btn-tray"' +
      dis +
      '>Индикатор в трее: ' +
      esc(tray) +
      '</button>' +
      '</div>' +
      '<div class="more-checks">' +
      checkboxHtml({
        fk: 'chk-updates-enabled',
        check: 'toggle',
        key: 'updates_enabled',
        label: 'Проверять обновления',
        checked: !!cfg.updates.enabled,
        disabled: cap,
      }) +
      checkboxHtml({
        fk: 'chk-updates-install',
        check: 'toggle',
        key: 'updates_install_on_exit',
        label: 'Ставить при выходе',
        checked: !!cfg.updates.install_on_exit,
        disabled: cap,
      }) +
      '</div>' +
      '<div class="more-row three">' +
      '<button type="button" class="btn primary" data-action="check-updates" data-fk="btn-check-updates"' +
      dis +
      '>Проверить обновления</button>' +
      '<button type="button" class="btn secondary" data-action="copy-diagnostics" data-fk="btn-copy-diagnostics"' +
      dis +
      '>Копировать диагностику</button>' +
      '<button type="button" class="btn secondary" data-action="open-backups" data-fk="btn-backups"' +
      dis +
      '>Резервные копии (' +
      Number(snapshot.backups_count || 0) +
      ')…</button>' +
      '</div>' +
      '<div class="more-divider"></div>' +
      '<div class="more-row two">' +
      '<button type="button" class="btn secondary" data-action="export-config" data-fk="btn-export"' +
      dis +
      '>Экспорт config.json</button>' +
      '<button type="button" class="btn secondary" data-action="import-config" data-fk="btn-import"' +
      dis +
      '>Импорт config.json</button>' +
      '</div>' +
      '<div class="more-row two">' +
      '<button type="button" class="btn secondary" data-action="open-data-folder" data-fk="btn-open-data"' +
      dis +
      '>Открыть папку данных</button>' +
      '<button type="button" class="btn secondary" data-action="open-config" data-fk="btn-open-config"' +
      dis +
      '>Открыть config.json</button>' +
      '</div>' +
      '<div class="more-row two">' +
      '<button type="button" class="btn secondary" data-action="open-log" data-fk="btn-open-log"' +
      dis +
      '>Открыть журнал</button>' +
      '<button type="button" class="btn danger" data-action="reset-config" data-fk="btn-reset-config"' +
      dis +
      '>Сбросить настройки</button>' +
      '</div>' +
      '</div>' +
      '<div class="more-notes">' +
      notes +
      '</div>' +
      '</div>'
    );
  }

  /* ---------- Инструкция ---------- */

  function renderGuide() {
    const cap = !!snapshot.capture_active;
    const dis = cap ? ' disabled' : '';
    const cards = GUIDE_CARDS.map((card) => {
      return (
        '<div class="card guide-card">' +
        '<div class="guide-title">' +
        esc(card.title) +
        '</div>' +
        '<div class="guide-items">' +
        card.bullets
          .map((bullet) => '<div class="guide-item">' + esc(bullet) + '</div>')
          .join('') +
        '</div></div>'
      );
    }).join('');

    return (
      headHtml(
        'Инструкция по использованию',
        'Краткая справка; полная инструкция с иллюстрациями — в PDF.'
      ) +
      '<div class="content guide-content">' +
      '<div class="guide-buttons">' +
      '<button type="button" class="btn primary" data-action="open-guide" data-fk="btn-open-guide"' +
      dis +
      '>Открыть инструкцию (PDF)</button>' +
      '<button type="button" class="btn secondary" data-action="open-guide-folder" data-fk="btn-open-guide-folder"' +
      dis +
      '>Открыть папку с инструкцией</button>' +
      '</div>' +
      '<div class="guide-grid">' +
      cards +
      '</div>' +
      '</div>'
    );
  }

  /* ---------- Нижняя строка ---------- */

  function statusInfo(tab) {
    const st = snapshot.status || { text: '', error: false };
    let text = st.text || '';
    let error = !!st.error;
    const capture = !!snapshot.capture_active;
    let cls = 'status';
    if (error) {
      cls += ' error';
    } else if (capture) {
      cls += ' capture';
    } else if (tab === 'interface') {
      const busyText = 'Проверка обновлений…';
      const availablePrefix = 'Доступно обновление ' + snapshot.update_available;
      if (snapshot.update_busy && !text.includes(busyText)) {
        text = busyText;
        cls += ' accent';
      } else if (snapshot.update_available && !text.includes(availablePrefix)) {
        text = 'Доступно обновление ' + snapshot.update_available + '.';
        cls += ' accent';
      }
    }
    return { text, cls };
  }

  function renderBottom(tab) {
    const st = statusInfo(tab);
    const statusHtml = '<div class="' + st.cls + '">' + esc(st.text) + '</div>';
    if (tab === 'exceptions') {
      return statusHtml;
    }
    const cfg = snapshot.config;
    let stateText;
    if (!cfg.autocorrect.enabled) {
      stateText = 'автокоррекция выключена';
    } else if (snapshot.suspended) {
      stateText = 'автокоррекция на паузе';
    } else if (!snapshot.running) {
      stateText = 'перехват клавиатуры не установлен';
    } else {
      stateText = 'автокоррекция включена';
    }
    const footerText =
      stateText +
      ' · исправлено слов: ' +
      (snapshot.corrected_words || 0) +
      ' · история: ' +
      (snapshot.history_count || 0) +
      ' · закрытие окна скрывает в трей';
    let footerClass = 'footer-line';
    if (!cfg.autocorrect.enabled) footerClass += ' dim';
    else if (!snapshot.running) footerClass += ' err';
    return (
      statusHtml +
      '<div class="' +
      footerClass +
      '">' +
      esc(footerText) +
      '</div>' +
      '<div class="hint-line">Windows 11: если значок скрыт, закрепите MyKeySwitch в параметрах панели задач.</div>'
    );
  }

  /* ================= Отложенные обновления полей ================= */

  let acTimer = null;
  let acPending = false;
  let acFlush = null;

  function sendAutoUpdate() {
    if (!acPending) return;
    acPending = false;
    acFlush = call(
      'update_autocorrect_fields',
      {
        pause: local.autoFields.pause,
        undo: local.autoFields.undo,
        words: local.autoFields.words,
      },
      { skipRender: true }
    );
  }

  function queueAutoUpdate() {
    acPending = true;
    if (acTimer) clearTimeout(acTimer);
    acTimer = setTimeout(() => {
      acTimer = null;
      sendAutoUpdate();
    }, 100);
  }

  function flushAutoFields() {
    if (acTimer) {
      clearTimeout(acTimer);
      acTimer = null;
    }
    if (acPending) sendAutoUpdate();
    return acFlush || Promise.resolve(null);
  }

  function applyTextEdits() {
    flushAutoFields();
    call('apply_text_edits', {});
  }

  let snippetTimer = null;
  let snippetPending = false;
  let snippetFlush = null;

  function sendSnippetUpdate() {
    if (!snippetPending) return;
    snippetPending = false;
    snippetFlush = call(
      'update_snippet_fields',
      {
        trigger: local.snippet.trigger,
        text: local.snippet.text,
        enabled: local.snippet.enabled,
      },
      { skipRender: true }
    );
  }

  function queueSnippetUpdate(immediate) {
    snippetPending = true;
    if (snippetTimer) {
      clearTimeout(snippetTimer);
      snippetTimer = null;
    }
    if (immediate) {
      sendSnippetUpdate();
      return;
    }
    snippetTimer = setTimeout(() => {
      snippetTimer = null;
      sendSnippetUpdate();
    }, 100);
  }

  function flushSnippetFields() {
    if (snippetTimer) {
      clearTimeout(snippetTimer);
      snippetTimer = null;
    }
    if (snippetPending) sendSnippetUpdate();
    return snippetFlush || Promise.resolve(null);
  }

  let historyTimer = null;

  function sendHistoryQuery() {
    if (!snapshot) return;
    if (local.historyQuery === snapshot.history_query) return;
    local.selectedIndex = null;
    scrollReset.data = true;
    call('set_history_query', { query: local.historyQuery });
  }

  function scheduleHistoryQuery() {
    if (historyTimer) clearTimeout(historyTimer);
    historyTimer = setTimeout(() => {
      historyTimer = null;
      sendHistoryQuery();
    }, 250);
  }

  function flushHistoryQuery() {
    if (historyTimer) {
      clearTimeout(historyTimer);
      historyTimer = null;
    }
    if (snapshot && local.historyQuery !== snapshot.history_query) {
      local.selectedIndex = null;
      scrollReset.data = true;
      call('set_history_query', { query: local.historyQuery });
    }
  }

  /* ================= Действия ================= */

  function switchTab(tab) {
    if (!snapshot) return;
    const current = snapshot.config.interface.settings_tab;
    if (tab === current) return;
    if (current === 'autocorrect') flushAutoFields();
    if (current === 'data') {
      flushHistoryQuery();
      if (snapshot.config.interface.data_mode === 'snippets') flushSnippetFields();
    }
    if (tab === 'data') scrollReset.data = true;
    if (tab === 'layouts') scrollReset.layouts = true;
    if (tab === 'exceptions') scrollReset.procs = true;
    call('set_tab', { tab });
  }

  function switchDataMode(mode) {
    if (!snapshot || snapshot.config.interface.data_mode === mode) return;
    if (snapshot.config.interface.data_mode === 'history') flushHistoryQuery();
    if (snapshot.config.interface.data_mode === 'snippets') flushSnippetFields();
    local.selectedIndex = null;
    scrollReset.data = true;
    call('set_data_mode', { mode });
  }

  function applyHistoryLimit() {
    if (!snapshot) return;
    call('set_history_limit', { value: local.historyLimit });
  }

  function addWord() {
    if (!snapshot) return;
    call('add_custom_word', { word: local.wordInput });
  }

  function deleteSelectedData() {
    if (!snapshot) return;
    const mode = snapshot.config.interface.data_mode;
    let index = null;
    if (mode === 'snippets') {
      index = snapshot.snippet_editor.editing_index;
    } else {
      index = local.selectedIndex;
    }
    if (index === null || index === undefined) return;
    local.selectedIndex = null;
    call('delete_data', { index });
  }

  async function selectSnippet(index) {
    if (!snapshot) return;
    await flushSnippetFields();
    if (!snapshot) return;
    if (snapshot.snippet_editor.dirty) {
      const ok = await confirmDialog({
        message: SNIPPET_DISCARD_MESSAGE,
        confirmLabel: 'Продолжить',
        cancelLabel: 'Отмена',
      });
      if (!ok) return;
    }
    call('snippet_edit', { index });
  }

  async function newSnippet() {
    if (!snapshot) return;
    await flushSnippetFields();
    if (!snapshot) return;
    if (snapshot.snippet_editor.dirty) {
      const ok = await confirmDialog({
        message: SNIPPET_DISCARD_MESSAGE,
        confirmLabel: 'Продолжить',
        cancelLabel: 'Отмена',
      });
      if (!ok) return;
    }
    call('snippet_new');
  }

  function saveSnippet() {
    if (!snapshot) return;
    if (snippetTimer) {
      clearTimeout(snippetTimer);
      snippetTimer = null;
    }
    snippetPending = false;
    call('save_snippet', {
      trigger: local.snippet.trigger,
      text: local.snippet.text,
      enabled: local.snippet.enabled,
    });
  }

  function toggleProcess(index) {
    if (!snapshot || snapshot.capture_active) return;
    if (!Number.isFinite(index)) return;
    call('toggle_process', { index });
  }

  async function resetConfig() {
    if (!snapshot) return;
    const ok = await confirmDialog({
      message: RESET_MESSAGE,
      confirmLabel: 'Сбросить',
      cancelLabel: 'Отмена',
      danger: true,
    });
    if (!ok) return;
    call('reset_config');
  }

  /* ================= Обработчики событий ================= */

  function onClick(event) {
    const target = event.target.closest ? event.target.closest('[data-action]') : null;
    if (!target) return;
    if (target.disabled) return;
    const action = target.dataset.action;
    switch (action) {
      case 'tab':
        switchTab(target.dataset.tab);
        break;
      case 'select-layout':
        if (snapshot) call('select_layout', { klid: target.dataset.klid });
        break;
      case 'assign':
        if (snapshot && !snapshot.capture_active) call('begin_capture');
        break;
      case 'reset-hotkey':
        call('reset_hotkey');
        break;
      case 'reload-layouts':
        call('reload_layouts');
        break;
      case 'cycle-single-shift':
        call('cycle_single_shift');
        break;
      case 'cycle-single-ctrl':
        call('cycle_single_ctrl');
        break;
      case 'clear-history':
        call('clear_history');
        break;
      case 'clear-rules':
        call('clear_rules');
        break;
      case 'action-capture':
        if (snapshot && !snapshot.capture_active) {
          call('begin_action_capture', { action: target.dataset.key });
        }
        break;
      case 'data-mode':
        switchDataMode(target.dataset.mode);
        break;
      case 'apply-limit':
        applyHistoryLimit();
        break;
      case 'data-select':
        local.selectedIndex = Number(target.dataset.index);
        render();
        break;
      case 'add-history-exception':
        if (local.selectedIndex !== null && snapshot) {
          call('add_history_exception', { index: local.selectedIndex });
        }
        break;
      case 'delete-data':
        deleteSelectedData();
        break;
      case 'add-word':
        addWord();
        break;
      case 'snippet-new':
        newSnippet();
        break;
      case 'save-snippet':
        saveSnippet();
        break;
      case 'snippet-select':
        selectSnippet(Number(target.dataset.index));
        break;
      case 'toggle-process':
        if (event.detail <= 1) toggleProcess(Number(target.dataset.index));
        break;
      case 'add-process':
        call('add_process_dialog');
        break;
      case 'reload-processes':
        call('reload_processes');
        break;
      case 'cycle-theme':
        call('cycle_theme');
        break;
      case 'cycle-tray':
        call('cycle_tray');
        break;
      case 'check-updates':
        call('check_updates');
        break;
      case 'copy-diagnostics':
        call('copy_diagnostics');
        break;
      case 'open-backups':
        openBackupsModal();
        break;
      case 'export-config':
        call('export_config');
        break;
      case 'import-config':
        call('import_config');
        break;
      case 'open-data-folder':
        call('open_data_folder');
        break;
      case 'open-config':
        call('open_config');
        break;
      case 'open-log':
        call('open_log');
        break;
      case 'open-guide':
        call('open_guide');
        break;
      case 'open-guide-folder':
        call('open_guide_folder');
        break;
      case 'reset-config':
        resetConfig();
        break;
      default:
        break;
    }
  }

  function onPointerDown(event) {
    if (event.button !== undefined && event.button !== 0) return;
    const target = event.target && event.target.closest ? event.target.closest('.btn, .tab') : null;
    if (!target || target.disabled) return;
    if (
      window.matchMedia &&
      window.matchMedia('(prefers-reduced-motion: reduce)').matches
    ) {
      return;
    }
    const rect = target.getBoundingClientRect();
    if (!rect.width || !rect.height) return;
    const dx = Math.max(event.clientX - rect.left, rect.right - event.clientX);
    const dy = Math.max(event.clientY - rect.top, rect.bottom - event.clientY);
    const size = Math.max(24, Math.ceil(Math.sqrt(dx * dx + dy * dy) * 2.1));
    const ripple = document.createElement('span');
    ripple.className = 'ripple';
    ripple.style.width = size + 'px';
    ripple.style.height = size + 'px';
    ripple.style.left = event.clientX - rect.left + 'px';
    ripple.style.top = event.clientY - rect.top + 'px';
    target.querySelectorAll('.ripple').forEach((node) => node.remove());
    target.appendChild(ripple);
    let removed = false;
    const cleanup = () => {
      if (removed) return;
      removed = true;
      if (ripple.parentNode) ripple.remove();
    };
    ripple.addEventListener('animationend', cleanup, { once: true });
    setTimeout(cleanup, 800);
  }

  function onDblClick(event) {
    if (!snapshot) return;
    const target = event.target;
    if (!target || !target.closest) return;
    if (target.closest('[data-action="toggle-process"]')) return;
    const layoutRow = target.closest('.layout-row');
    if (layoutRow) {
      if (!snapshot.capture_active) call('begin_capture');
      return;
    }
    const procRow = target.closest('.proc-row');
    if (procRow) {
      if (!snapshot.capture_active) toggleProcess(Number(procRow.dataset.procIndex));
    }
  }

  function onKeyDown(event) {
    if (event.key === 'Escape') {
      if (modalStack.length > 0) {
        event.preventDefault();
        event.stopPropagation();
        const top = modalStack[modalStack.length - 1];
        top.onCancel();
        return;
      }
      if (snapshot && snapshot.capture_active) {
        event.preventDefault();
        call('cancel_capture');
      }
      return;
    }
    const target = event.target;
    if (!target || !target.closest) return;

    if (event.key === 'Enter' && target.matches && target.matches('input.input')) {
      const field = target.dataset.field;
      if (field === 'history-limit') {
        event.preventDefault();
        applyHistoryLimit();
        return;
      }
      if (field === 'word') {
        event.preventDefault();
        addWord();
        return;
      }
      if (field === 'history-query') {
        event.preventDefault();
        return;
      }
      if (field === 'snippet-trigger') {
        event.preventDefault();
        saveSnippet();
        return;
      }
    }

    if (event.key !== 'Enter' && event.key !== ' ') return;
    if (target.matches && target.matches('button, input, textarea, select, a')) return;
    if (!snapshot) return;
    const layoutRow = target.closest('.layout-row');
    if (layoutRow) {
      event.preventDefault();
      if (!snapshot.capture_active) call('select_layout', { klid: layoutRow.dataset.klid });
      return;
    }
    const dataRow = target.closest('.data-row');
    if (dataRow) {
      event.preventDefault();
      if (snapshot.capture_active) return;
      if (dataRow.dataset.action === 'snippet-select') {
        selectSnippet(Number(dataRow.dataset.index));
      } else {
        local.selectedIndex = Number(dataRow.dataset.index);
        render();
      }
      return;
    }
    const procRow = target.closest('.proc-row');
    if (procRow) {
      event.preventDefault();
      if (!snapshot.capture_active) toggleProcess(Number(procRow.dataset.procIndex));
    }
  }

  function onChange(event) {
    const target = event.target;
    if (!target || !target.classList || !target.classList.contains('chk-input')) return;
    if (!snapshot) return;
    const kind = target.dataset.check;
    if (kind === 'autocorrect') {
      call('toggle_autocorrect');
    } else if (kind === 'autostart') {
      call('toggle_autostart');
    } else if (kind === 'toggle') {
      call('toggle_checkbox', { key: target.dataset.key });
    } else if (kind === 'snippet-enabled') {
      local.snippet.enabled = !!target.checked;
      queueSnippetUpdate(true);
    }
  }

  function onInput(event) {
    const target = event.target;
    const field = target && target.dataset ? target.dataset.field : null;
    if (!field) return;
    switch (field) {
      case 'ac-pause':
        local.autoFields.pause = target.value;
        queueAutoUpdate();
        break;
      case 'ac-undo':
        local.autoFields.undo = target.value;
        queueAutoUpdate();
        break;
      case 'ac-words':
        local.autoFields.words = target.value;
        queueAutoUpdate();
        break;
      case 'history-query':
        local.historyQuery = target.value;
        scheduleHistoryQuery();
        break;
      case 'history-limit':
        local.historyLimit = target.value;
        break;
      case 'word':
        local.wordInput = target.value;
        break;
      case 'snippet-trigger':
        local.snippet.trigger = target.value;
        queueSnippetUpdate(false);
        break;
      case 'snippet-text':
        local.snippet.text = target.value;
        updateSnippetPreviewDom();
        queueSnippetUpdate(false);
        break;
      default:
        break;
    }
  }

  function onFocusOut(event) {
    if (rendering || !snapshot) return;
    const target = event.target;
    if (!target || !target.dataset) return;
    const field = target.dataset.field;
    if (!field) return;
    if (field === 'ac-pause' || field === 'ac-undo' || field === 'ac-words') {
      if (snapshot.config.interface.settings_tab === 'autocorrect') {
        applyTextEdits();
      }
    } else if (field === 'snippet-trigger' || field === 'snippet-text') {
      flushSnippetFields();
    }
  }

  /* ================= Запуск ================= */

  async function boot() {
    const tauri = window.__TAURI__;
    if (!tauri || !tauri.core || !tauri.event) {
      pageEl.innerHTML =
        '<div class="empty"><div class="empty-title">Не удалось подключиться к ядру приложения</div>' +
        '<div class="empty-sub">Перезапустите MyKeySwitch.</div></div>';
      return;
    }
    invokeFn = function (action, payload) {
      return tauri.core.invoke('request', { action: action, payload: payload == null ? {} : payload });
    };
    try {
      await tauri.event.listen('state', (event) => {
        if (!event || !event.payload) return;
        applySnapshot(event.payload, { external: true });
        render();
      });
    } catch (err) {
      showToast('Не удалось подписаться на события: ' + errorText(err));
    }

    document.addEventListener('click', onClick);
    document.addEventListener('pointerdown', onPointerDown);
    document.addEventListener('dblclick', onDblClick);
    document.addEventListener('keydown', onKeyDown);
    document.addEventListener('change', onChange);
    document.addEventListener('input', onInput);
    document.addEventListener('focusout', onFocusOut);

    await call('init', {}, { skipRender: true });
    render();
  }

  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', boot);
  } else {
    boot();
  }
})();
