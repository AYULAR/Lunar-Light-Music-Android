/**
 * Context menu rendering, action wiring, and viewport-clamped positioning.
 */
export function createContextMenuController(deps) {
  const {
    menuEl,
    optimisticPlay,
    serializeQueueItem,
    getQueuePanel,
    showToast,
    getPanelType,
    openPlaylistPicker,
    currentPlaylistOwned,
    getCurrentNav,
    invalidatePageCache,
    barePlId,
    refreshCurrentPlaylistPage,
    getPlayerControls,
    openItem,
    getMyPlaylistIds,
    togglePlaylistLibrary,
  } = deps;

  let openedAt = 0;
  const backdropEl = document.getElementById('ctxBackdrop');

  function hide() {
    if (menuEl) menuEl.hidden = true;
    if (backdropEl) backdropEl.hidden = true;
  }

  async function playNext(item) {
    const queuePanel = getQueuePanel();
    queuePanel.setPanelQueue(await window.lunar.playNextQueue(serializeQueueItem(item)));
    queuePanel.setFlashId(item.id);
    showToast({ title: '次に再生に追加しました', artist: item.title, artwork: item.thumbnail });
    if (getPanelType() === 'queue') queuePanel.renderContent();
  }

  async function enqueue(item) {
    const queuePanel = getQueuePanel();
    queuePanel.setPanelQueue(await window.lunar.enqueueQueue(serializeQueueItem(item)));
    queuePanel.setFlashId(item.id);
    showToast({ title: 'キューに追加しました', artist: item.title, artwork: item.thumbnail });
    if (getPanelType() === 'queue') queuePanel.renderContent();
  }

  function open(item, anchor, pos, extraOpts = null) {
    const menu = menuEl;
    if (!menu) return;
    openedAt = performance.now();
    menu.textContent = '';
    menu.hidden = false;
    if (document.body.classList.contains('is-mobile') && backdropEl) {
      backdropEl.hidden = false;
    }
    const playable = item.kind === 'song' || item.kind === 'video';
    const panelType = getPanelType();
    const currentNav = getCurrentNav();
    const queuePanel = getQueuePanel();
    const playerControls = getPlayerControls();
    const myPlaylistIds = getMyPlaylistIds();

    const add = (label, fn) => {
      const b = document.createElement('button');
      b.type = 'button';
      b.textContent = label;
      b.addEventListener('click', () => { hide(); fn(); });
      menu.appendChild(b);
    };

    if (playable) {
      add('再生', () => {
        optimisticPlay(item);
        window.lunar.playVideo(item.id, item.playlistId || '', serializeQueueItem(item), { index: item.queueIndex });
      });
      add('ラジオを開始', () => {
        optimisticPlay(item);
        window.lunar.playVideo(item.id, `RDAMVM${item.id}`, serializeQueueItem(item));
      });
      add('次に再生', () => playNext(item));
      add('キューに追加', () => enqueue(item));
      add('プレイリストに追加', () => openPlaylistPicker(item));
      const qDispIdx = item.queueIndex ?? queuePanel.getDisplayIndex(item.id);
      if (panelType === 'queue' && qDispIdx > queuePanel.getCurrentIndex()) {
        add('先頭に移動', async () => {
          queuePanel.setPanelQueue(await window.lunar.moveQueueFront(item.id, item.queueIndex).catch(() => queuePanel.getPanelQueue()));
          queuePanel.setFlashId(item.id);
          queuePanel.renderContent();
        });
        add('キューから削除', async () => {
          queuePanel.setPanelQueue(await window.lunar.removeFromQueue(item.id, item.queueIndex).catch(() => queuePanel.getPanelQueue()));
          queuePanel.renderContent();
        });
      }
      if (panelType !== 'queue' && currentPlaylistOwned()) {
        add('プレイリストから削除', async () => {
          const res = await window.lunar.removeFromPlaylist(currentNav.id, [item.id]).catch((err) => ({ ok: false, error: err.message }));
          showToast({
            title: res && res.ok ? 'プレイリストから削除しました' : '削除できませんでした',
            artist: res && res.ok ? item.title : (res && res.error) || item.title,
            artwork: item.thumbnail || '',
          });
          if (res && res.ok) {
            invalidatePageCache(`playlist:${currentNav.id}`);
            invalidatePageCache(`playlist:${barePlId(currentNav.id)}`);
            refreshCurrentPlaylistPage();
          }
        });
      }
      if (!document.body.classList.contains('is-mobile')) {
        add('ダウンロード', async () => {
          playerControls.setDownloadStatus('ダウンロード中…');
          const res = await window.lunar.downloadTrack(item.id).catch((err) => ({ ok: false, error: err.message }));
          playerControls.setDownloadStatus(
            res.ok ? `保存しました: ${res.path || res.dir || ''}` : `ダウンロード失敗: ${res.error || ''}`,
            { autoClear: res.ok },
          );
          showToast({
            title: res.ok ? 'ダウンロード完了' : 'ダウンロード失敗',
            artist: res.ok ? item.title : (res.error || item.title),
            artwork: item.thumbnail,
          });
        });
      }
    }

    const artistId = item.kind === 'artist' ? item.id : item.artistId;
    if (artistId) add('アーティストへ移動', () => openItem({ kind: 'artist', id: artistId }));
    const albumId = item.kind === 'album' ? item.id : item.albumId;
    if (albumId) add('アルバムへ移動', () => openItem({ kind: 'album', id: albumId }));
    if (item.kind === 'playlist') {
      add('プレイリストを開く', () => openItem(item));
      const inLib = myPlaylistIds.has(barePlId(item.id));
      add(inLib ? 'ライブラリから削除' : 'ライブラリに追加', () => togglePlaylistLibrary(item.id, item.title, item.thumbnail || ''));
    }

    if (extraOpts && typeof extraOpts.onDeleteItem === 'function') {
      add('履歴から削除', () => extraOpts.onDeleteItem(item, extraOpts.rowEl));
    }

    add(document.body.classList.contains('is-mobile') ? '共有' : 'リンクをコピー', () => {
      const url = playable
        ? `https://music.youtube.com/watch?v=${item.id}`
        : item.kind === 'playlist'
          ? `https://music.youtube.com/playlist?list=${barePlId(item.id)}`
          : item.kind === 'album'
            ? `https://music.youtube.com/browse/${item.id}`
            : `https://music.youtube.com/channel/${item.id}`;
      return playerControls.shareLink({ url, title: item.title, artwork: item.thumbnail });
    });

    if (window.innerWidth <= 640) {
      menu.style.left = '';
      menu.style.top = '';
    } else {
      const mh = menu.offsetHeight || 240;
      if (pos) {
        menu.style.left = `${Math.max(8, Math.min(pos.x, window.innerWidth - 230))}px`;
        menu.style.top = `${Math.max(8, Math.min(pos.y, window.innerHeight - mh - 8))}px`;
      } else if (anchor) {
        const r = anchor.getBoundingClientRect();
        menu.style.top = `${Math.max(8, Math.min(r.bottom + 6, window.innerHeight - mh - 8))}px`;
        menu.style.left = `${Math.max(8, Math.min(r.left, window.innerWidth - 230))}px`;
      }
    }
  }

  function bindGlobalClose() {
    if (backdropEl) {
      const dismissFromBackdrop = (e) => {
        if (!menuEl || menuEl.hidden) return;
        e.preventDefault();
        e.stopPropagation();
        if (performance.now() - openedAt > 200) hide();
      };
      backdropEl.addEventListener('click', dismissFromBackdrop, true);
      backdropEl.addEventListener('touchend', dismissFromBackdrop, { passive: false });
      backdropEl.addEventListener('contextmenu', dismissFromBackdrop, true);
    }
    document.addEventListener('click', (e) => {
      if (menuEl && !menuEl.hidden && !e.target.closest('#contextMenu') && !e.target.closest('.row-menu-btn')) {
        if (document.body.classList.contains('is-mobile')) {
          e.preventDefault();
          e.stopPropagation();
          if (performance.now() - openedAt > 200) hide();
        } else {
          hide();
        }
      }
    }, true);
  }

  return { open, hide, bindGlobalClose, playNext, enqueue };
}
