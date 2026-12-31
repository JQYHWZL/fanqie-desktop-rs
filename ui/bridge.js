/* 极薄 IPC 桥：页面结构全部由 Rust 生成，这里只负责事件转发、视频与弹幕播放。 */
(function () {
  const invoke = (cmd, args = {}) => window.__TAURI__.core.invoke(cmd, args);
  let state = {};
  let qrTimer = null;
  let pollTimer = null;
  let danmakuItems = [];
  let danmakuOn = true;
  let lastDmTime = 0;
  let dmSeq = 0;

  const $ = (sel, root = document) => root.querySelector(sel);
  const $$ = (sel, root = document) => Array.from(root.querySelectorAll(sel));

  function toast(msg) {
    const el = $('#toast');
    if (!el) return;
    el.textContent = String(msg || '');
    el.classList.remove('hidden');
    clearTimeout(toast._t);
    toast._t = setTimeout(() => el.classList.add('hidden'), 3200);
  }

  function setView(html) {
    const view = $('#view');
    if (!view) return;
    view.innerHTML = html || '';
    $('#crumb').textContent = (view.querySelector('h1') || {}).textContent || '番茄小说';
    bindView();
  }

  function setModal(html) {
    const m = $('#modal');
    if (!m) return;
    m.innerHTML = html || '';
    m.classList.toggle('hidden', !html);
  }

  function argsOf(el) {
    const d = el.dataset;
    const args = {};
    for (const [k, v] of Object.entries(d)) {
      if (k === 'cmd') continue;
      args[k] = v;
    }
    for (const k of ['page', 'delta', 'rate', 'from', 'to', 'algo']) {
      if (args[k] !== undefined && args[k] !== '') args[k] = Number(args[k]);
    }
    return args;
  }

  async function showLogin() {
    try {
      const qr = await invoke('account_qrcode');
      setModal(`<div class="modal">
        <h3>扫码登录番茄账号</h3>
        <p class="muted">打开番茄小说 App → 我的 → 扫一扫</p>
        <img src="${qr.image}" alt="登录二维码">
        <p id="qr-status" class="muted">等待扫码…</p>
        <button data-cmd="close_modal">取消</button>
      </div>`);
      clearInterval(qrTimer);
      const token = qr.token;
      let tries = 0;
      qrTimer = setInterval(async () => {
        tries++;
        if (tries > 90) { clearInterval(qrTimer); const s = $('#qr-status'); if (s) s.textContent = '二维码已过期，请重新获取'; return; }
        try {
          const r = await invoke('account_check_qrcode', { token });
          if (r && (r.status === 'success' || r.loggedIn || r.status === 2)) {
            clearInterval(qrTimer);
            setModal('');
            state.loggedIn = true;
            const btn = $('#login-btn'); if (btn) btn.textContent = '✅ 已登录';
            toast('登录成功，已解锁登录内容');
            await refresh();
          } else if (r && r.message) {
            const s = $('#qr-status'); if (s) s.textContent = r.message;
          }
        } catch (_) {}
      }, 2000);
    } catch (e) {
      toast('获取二维码失败：' + e);
    }
  }

  async function refresh() {
    const boot = await invoke('ui_boot');
    state = boot.state;
    $('#root').innerHTML = boot.shell;
    setView(boot.view);
    const mig = state.migration || {};
    if (mig.hasChanges) {
      toast(`已自动承接旧版数据：${mig.booksMerged || 0} 本书、${mig.settingsMerged || 0} 项设置`);
    }
  }

  async function nav(view, param) {
    clearInterval(qrTimer);
    const html = await invoke('ui_view', { view, param: param || '', book: null });
    setView(html);
    $$('#nav button').forEach(b => b.classList.toggle('on', (b.dataset.nav || '') === `${view}${param ? ':' + param : ''}`));
    window.scrollTo(0, 0);
  }

  function formArgs(form) {
    const out = {};
    for (const el of $$('input,select,textarea', form)) {
      if (!el.name) continue;
      out[el.name] = el.type === 'number' ? Number(el.value || 0) : el.value;
    }
    return out;
  }

  function startDanmaku() {
    danmakuItems = [];
    lastDmTime = 0;
    const holder = $('#danmaku-state');
    const v = $('#drama-video');
    if (!holder || !v) return;
    const series = holder.dataset.series, vid = holder.dataset.vid;
    if (!series || !vid) return;
    v.addEventListener('error', () => {
      const err = $('#player-err');
      if (err) {
        err.textContent = '视频流加载失败，请点重试或检查日志；弹幕可以独立显示。';
        err.classList.remove('hidden');
      }
    });
    v.addEventListener('ended', () => {
      const next = $('[data-cmd="drama_next"]');
      if (next) next.click();
    });
    v.addEventListener('timeupdate', async () => {
      const t = v.currentTime;
      if (t < lastDmTime) lastDmTime = 0;
      const layer = $('#danmaku-layer');
      if (layer) {
        layer.style.display = danmakuOn ? '' : 'none';
        for (const d of danmakuItems) {
          if (d.t > lastDmTime && d.t <= t) {
            const span = document.createElement('span');
            span.className = 'dm';
            span.textContent = d.text;
            span.style.top = (6 + (dmSeq++ % 8) * 8) + '%';
            layer.appendChild(span);
            setTimeout(() => span.remove(), 8200);
          }
        }
      }
      lastDmTime = t;
      if (danmakuItems.length === 0 && t < 1) {
        try {
          let start = 0, cursor = '';
          for (let i = 0; i < 12; i++) {
            const page = await invoke('drama_danmaku', {
              series, vid, startMs: Math.round(start * 1000),
              durationMs: Math.round((v.duration || 120) * 1000 + 2000), cursor
            });
            for (const it of (page.items || [])) danmakuItems.push({ t: (it.offsetMs || 0) / 1000, text: it.text || '' });
            if (!page.hasMore || (page.nextMs <= start && page.cursor === cursor)) break;
            start = page.nextMs; cursor = page.cursor || '';
          }
          danmakuItems.sort((a, b) => a.t - b.t);
        } catch (_) {}
      }
    });
  }

  function bindView() {
    startDanmaku();
    if ($('#dl-form')) {
      $('#dl-form').addEventListener('submit', async e => {
        e.preventDefault();
        const a = formArgs(e.target);
        try {
          const r = await invoke('download_start', a);
          toast(r.message || '下载已开始');
          startPoll();
        } catch (err) { toast('下载失败：' + err); }
      });
    }
    if ($('#agent-form')) {
      $('#agent-form').addEventListener('submit', async e => {
        e.preventDefault();
        const a = formArgs(e.target);
        if (!a.message) return;
        e.target.reset();
        const chat = $('#agent-chat');
        const u = document.createElement('div'); u.className = 'chat-msg user';
        u.innerHTML = `<b>你</b><div class="chat-text">${escapeHtml(a.message)}</div>`;
        chat.appendChild(u);
        const ai = document.createElement('div'); ai.className = 'chat-msg ai';
        ai.innerHTML = '<b>Agent</b><div class="chat-text">思考中…</div>';
        chat.appendChild(ai);
        chat.scrollTop = chat.scrollHeight;
        try {
          const r = await invoke('agent_chat', a);
          $('.chat-text', ai).innerHTML = escapeHtml(r.reply || '').replace(/\n/g, '<br>');
          const traces = $('#agent-traces');
          if (traces) traces.innerHTML = (r.traces || []).map(t =>
            `<details class="panel"><summary>工具调用：${escapeHtml(t.tool)}</summary><pre>${escapeHtml(JSON.stringify(t.result, null, 2))}</pre></details>`
          ).join('');
        } catch (err) { $('.chat-text', ai).textContent = 'Agent 出错：' + err; }
        chat.scrollTop = chat.scrollHeight;
      });
    }
    for (const form of $$('#settings-form, #agent-config-form')) {
      form.addEventListener('submit', async e => {
        e.preventDefault();
        try {
          await invoke('settings_save', formArgs(e.target));
          toast('设置已保存');
          setView(await invoke('ui_view', { view: 'settings', param: '', book: null }));
        } catch (err) { toast('保存失败：' + err); }
      });
    }
  }

  function escapeHtml(s) {
    return String(s || '').replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;');
  }

  function startPoll() {
    if (pollTimer) return;
    pollTimer = setInterval(async () => {
      const tasks = await invoke('download_status').catch(() => []);
      const running = (tasks || []).some(t => t.status === 'running');
      // 下载页可见且用户没在输入时刷新任务进度
      if ($('#dl-form') && !['INPUT', 'SELECT'].includes((document.activeElement || {}).tagName)) {
        setView(await invoke('ui_view', { view: 'downloads', param: '', book: null }));
      }
      if (!running) { clearInterval(pollTimer); pollTimer = null; }
    }, 2500);
  }

  async function dispatch(cmd, el) {
    const a = argsOf(el);
    try {
      switch (cmd) {
        case 'open_login': return showLogin();
        case 'close_modal': clearInterval(qrTimer); return setModal('');
        case 'ui_view': return nav(a.view, a.param || '');
        case 'open_data_dir': return invoke('open_data_dir');
        case 'open_download_dir': return invoke('open_download_dir');
        case 'open_log_dir': return invoke('open_log_dir');
        case 'open_settings': return nav('settings');
        case 'open_book': return nav('book', a.id);
        case 'read_book': return nav('reader', a.id);
        case 'read_chapter': return nav('reader', `${a.book}|${a.id}`);
        case 'home_board': return setView(await invoke('home_board', { id: a.id }));
        case 'open_toc': return $('#toc-slot').innerHTML = await invoke('open_toc', { book: a.book, id: a.id });
        case 'close_toc': return $('#toc-slot').innerHTML = '';
        case 'channel_rank': {
          const html = await invoke('channel_rank', { tab: a.tab, cell: a.cell, algo: a.algo });
          const sec = el.closest('.sect');
          const grid = sec && $('.grid', sec);
          if (grid) grid.innerHTML = html;
          return;
        }
        case 'search_do': {
          const q = ($('#search-q') || {}).value || '';
          const tab = ($('#search-tabs .chip.on') || {}).dataset?.tab || 'book';
          return setView(await invoke('search_do', { query: q, tab }));
        }
        case 'search_tab': {
          return setView(await invoke('search_do', { query: a.q || '', tab: a.tab }));
        }
        case 'search_more': {
          const r = await invoke('search_more', { query: a.q, page: a.page });
          const grid = $('.grid'); const tail = $('.more, .end', $('#view'));
          if (grid && tail) { tail.remove(); grid.insertAdjacentHTML('beforeend', r.html); }
          else if (grid) grid.insertAdjacentHTML('beforeend', r.html);
          return;
        }
        case 'search_more_drama': {
          const html = await invoke('search_more_drama', { query: a.q, offset: a.offset });
          const grid = $('.drama-grid'); const tail = $('.more, .end', $('#view'));
          if (tail) tail.remove();
          if (grid) grid.insertAdjacentHTML('beforeend', html);
          return;
        }
        case 'drama_do_search': {
          const q = ($('#drama-q') || {}).value || '';
          return setView(await invoke('drama_do_search', { query: q }));
        }
        case 'open_drama': return nav('drama', `${a.series}|${a.vid || ''}`);
        case 'drama_ep':
        case 'drama_next': {
          if (cmd === 'drama_next') {
            const eps = $$('[data-cmd="drama_ep"]');
            const idx = eps.findIndex(x => x.classList.contains('on'));
            if (idx >= 0 && idx + 1 < eps.length) return nav('drama', `${a.series}|${eps[idx + 1].dataset.vid}`);
            return toast('已经是最后一集');
          }
          return nav('drama', `${a.series}|${a.vid}`);
        }
        case 'drama_quality': {
          const r = await invoke('drama_quality', { videoId: a.vid, q: a.q });
          const v = $('#drama-video'); if (v) { v.src = r.src; v.play().catch(() => {}); }
          return toast('已切换到 ' + r.definition);
        }
        case 'drama_speed': {
          const v = $('#drama-video'); if (v) v.playbackRate = a.rate;
          return toast('倍速 ' + a.rate + 'x');
        }
        case 'drama_danmaku_toggle': {
          danmakuOn = !danmakuOn;
          el.textContent = '弹幕：' + (danmakuOn ? '开' : '关');
          const layer = $('#danmaku-layer'); if (layer) layer.style.display = danmakuOn ? '' : 'none';
          return;
        }
        case 'drama_retry': {
          const r = await invoke('drama_retry', { vid: a.vid });
          const v = $('#drama-video'); if (v && r.streams && r.streams[0]) { v.src = r.streams[0].src; v.play().catch(() => {}); }
          return toast('已重新获取播放地址');
        }
        case 'quick_download': {
          const r = await invoke('quick_download', { id: a.id });
          toast(r.message || '已开始后台下载');
          return startPoll();
        }
        case 'download_cancel': {
          await invoke('download_cancel', { id: a.id });
          toast('已取消');
          return setView(await invoke('ui_view', { view: 'downloads', param: '', book: null }));
        }
        case 'reader_font': {
          await invoke('reader_font', { delta: a.delta });
          const art = $('.reader');
          const cur = parseInt(getComputedStyle($('.reader-body')).fontSize) || 19;
          if (art) art.style.setProperty('--font-size', Math.max(12, Math.min(36, cur + a.delta)) + 'px');
          return;
        }
        case 'appearance': {
          await invoke('appearance', { mode: a.mode });
          return setView(await invoke('ui_view', { view: 'settings', param: '', book: null }));
        }
        case 'shelf_add': {
          await invoke('shelf_add', { id: a.id, title: a.title || '', author: a.author || '', cover: a.cover || '' });
          return toast('已加入书架');
        }
        case 'sync_cloud': {
          const r = await invoke('sync_cloud');
          toast(`已同步云书架 ${r.count} 本`);
          return setView(await invoke('ui_view', { view: 'shelf', param: '', book: null }));
        }
        case 'account_logout': {
          await invoke('account_logout');
          state.loggedIn = false;
          const btn = $('#login-btn'); if (btn) btn.textContent = '🔑 登录番茄账号';
          return setView(await invoke('ui_view', { view: 'settings', param: '', book: null }));
        }
        case 'agent_clear': {
          await invoke('agent_clear');
          return setView(await invoke('ui_view', { view: 'agent', param: '', book: null }));
        }
        case 'reader_reload': return setView(await invoke('ui_view', { view: 'book', param: '', book: null }));
        default: {
          const res = await invoke(cmd, a);
          if (typeof res === 'string' && res.trim().startsWith('<')) return setView(res);
          if (res && res.message) return toast(res.message);
        }
      }
    } catch (err) {
      toast(typeof err === 'string' ? err : (err.message || JSON.stringify(err)));
    }
  }

  window.__boot = async function () {
    try {
      await refresh();
      document.addEventListener('click', e => {
        const navBtn = e.target.closest('[data-nav]');
        if (navBtn && !e.target.closest('[data-cmd]')) {
          const [v, p] = (navBtn.dataset.nav || '').split(':');
          return nav(v, p);
        }
        const cmdEl = e.target.closest('[data-cmd]');
        if (cmdEl && cmdEl.tagName !== 'FORM' && cmdEl.tagName !== 'INPUT') {
          e.preventDefault();
          e.stopPropagation();
          dispatch(cmdEl.dataset.cmd, cmdEl);
        }
      });
    } catch (e) {
      $('#root').innerHTML = `<div class="loading">启动失败：${escapeHtml(e)}</div>`;
    }
  };
})();
