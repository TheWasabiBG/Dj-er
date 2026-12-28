'use strict';
const $ = (id) => document.getElementById(id);
const root = document.documentElement;
let state = null;
let folder = localStorage.getItem('folder') || '';
/** Something that went wrong with a folder, until it is closed. */
let warning = '';

/** Makes an element. Text always goes in as text, because titles come from strangers. */
function el(tag, attributes = {}, ...children) {
  const node = document.createElement(tag);
  for (const [name, value] of Object.entries(attributes)) {
    if (name.startsWith('on')) node.addEventListener(name.slice(2), value);
    else if (typeof value === 'boolean') node.toggleAttribute(name, value);
    else node.setAttribute(name, value);
  }
  node.append(...children.filter((child) => child !== null));
  return node;
}
function icon(name) {
  const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
  const use = document.createElementNS('http://www.w3.org/2000/svg', 'use');
  svg.setAttribute('viewBox', '0 0 16 16');
  svg.setAttribute('aria-hidden', 'true');
  use.setAttribute('href', `#i-${name}`);
  svg.append(use);
  return svg;
}
document.querySelectorAll('button svg:has(use)').forEach((svg) => svg.setAttribute('viewBox', '0 0 16 16'));

/** Asks the server to do something, then shows the result. */
async function send(path, body = '') {
  const reply = await fetch(`api/${path}`, { method: 'POST', headers: { 'X-Djer': '1' }, body: String(body) });
  await refresh();
  return reply;
}

/** Only the newest answer counts, because they can arrive in another order. */
let asked = 0;
async function refresh() {
  const number = ++asked;
  let next = null;
  try {
    const reply = await fetch('api/state');
    if (reply.ok) next = await reply.json();
  } catch { /* Shown below. */ }
  if (number !== asked) return;
  if (next) {
    const first = !state;
    state = next;
    show();
    if (first && state.settings.welcomed !== 'true') welcome();
  } else {
    notice('error', 'Djer doesn’t answer. Check that it is running on your Umbrel.');
  }
}

function show() {
  const { settings, setup, folders, groups } = state;
  if (settings.look === 'system') delete root.dataset.theme;
  else root.dataset.theme = settings.look;
  root.dataset.accent = settings.accent;
  root.toggleAttribute('data-still', settings.animations === 'false');
  $('version').textContent = `Version ${state.version}`;

  if (setup?.error) notice('error', `Djer couldn’t finish setting up. ${setup.error}`, el('button', { class: 'btn btn-sm', onclick: () => send('prepare') }, 'Try again'));
  else if (warning) notice('error', warning, el('button', { class: 'btn btn-sm', onclick: () => { warning = ''; show(); } }, 'OK'));
  else if (setup) notice('', setup.step);
  else notice('', '');

  if (!folders.includes(folder)) folder = '';
  redraw($('folders'), [folders, folder], () => folders.map((name) => {
    const chosen = name === folder;
    const choose = () => { folder = name; localStorage.setItem('folder', name); show(); };
    const menu = (event) => {
      event.preventDefault();
      const box = event.currentTarget.getBoundingClientRect();
      // The keyboard and the dots have no place of their own.
      const mouse = event.type === 'contextmenu' && event.clientX > 0;
      folderMenu(name, mouse ? event.clientX : box.left, mouse ? event.clientY : box.bottom);
    };
    return el('div', { class: 'folder-line' },
      el('button', { class: 'folder', role: 'radio', 'aria-checked': String(chosen), 'data-key': `folder ${name}`, title: name || 'Djer', onclick: choose, oncontextmenu: menu },
        icon('folder'), el('span', { class: 'cut' }, name || 'Djer')),
      chosen && name ? el('button', { class: 'icon-btn', 'aria-label': `Menu of ${name}`, title: 'Menu', 'data-key': `menu ${name}`, onclick: menu }, icon('dots')) : null);
  }));

  const list = $('list');
  const known = new Map([...list.children].map((node) => [node.dataset.group, node]));
  groups.forEach((group, index) => {
    const node = known.get(String(group.id)) || el('section', { 'data-group': group.id });
    known.delete(String(group.id));
    if (list.children[index] !== node) list.insertBefore(node, list.children[index] || null);
    redraw(node, group, () => groupRows(group));
  });
  known.forEach((node) => node.remove());

  const count = groups.flatMap((group) => group.videos).filter((video) => video.selected).length;
  $('download').disabled = count === 0;
  $('chosen').textContent = count === 0 ? 'No videos selected' : `${count} ${count === 1 ? 'video' : 'videos'} to ${folder || 'Djer'}`;
}

/** Draws a part again only when what it shows has changed, and keeps the keyboard's place in it. */
function redraw(node, shown, draw) {
  const text = JSON.stringify(shown);
  if (node.shown === text) return;
  node.shown = text;
  const key = node.contains(document.activeElement) ? document.activeElement.dataset.key : null;
  node.replaceChildren(...draw());
  if (key) [...node.querySelectorAll('[data-key]')].find((child) => child.dataset.key === key)?.focus();
}

function notice(kind, text, ...more) {
  redraw($('notice'), [kind, text], () => (text ? [el('p', { class: `notice ${kind}` }, icon(kind ? 'alert' : 'clock'), el('span', { class: 'grow' }, text), ...more)] : []));
}

const canSelect = (video) => video.status === 'ready' || video.status === 'failed';

function groupRows(group) {
  const list = group.search || group.title || group.loading || group.error || group.videos.length !== 1;
  const rows = group.videos.map(videoRow);
  if (!list) return rows;
  const free = group.videos.filter(canSelect);
  const chosen = free.filter((video) => video.selected).length;
  const saved = group.videos.filter((video) => video.status === 'done').length;
  let tick = el('span');
  if (free.length) {
    tick = el('input', { type: 'checkbox', 'data-key': `group ${group.id}`, 'aria-label': group.search ? 'Select every result' : 'Select the whole playlist',
      onchange: () => send('select-group', `${group.id}\n${chosen < free.length}`) });
    tick.checked = chosen === free.length;
    tick.indeterminate = chosen > 0 && chosen < free.length;
  }
  const facts = group.error ? el('p', { class: 'state failed' }, icon('alert'), group.error)
    : el('p', { class: 'hint', role: 'status' }, group.videos.length ? `${chosen} of ${free.length} selected${saved ? `, ${saved} saved` : ''}` : 'Finding the videos');
  rows.unshift(el('div', { class: 'item head' }, tick,
    el('div', { class: 'grow' }, el('p', { class: 'name cut', title: group.title || group.link }, group.title || group.link), facts),
    removeButton(group.id, group.title || group.link)));
  return rows;
}

function videoRow(video) {
  let tick = el('span');
  if (canSelect(video)) {
    tick = el('input', { type: 'checkbox', 'data-key': `video ${video.id}`, 'aria-label': `Select ${video.title}`, onchange: () => send('select', `${video.id}\n${!video.selected}`) });
    tick.checked = video.selected;
  }
  const listen = el('button', { class: 'listen', 'data-key': `listen ${video.id}`, 'aria-label': `Listen to ${video.title}`, title: 'Listen', onclick: () => listenTo(video) }, icon('play'));
  const lines = {
    ready: () => (video.saved ? el('p', { class: 'state again' }, icon('alert'), el('span', { class: 'cut', title: video.saved }, video.saved)) : null),
    queued: () => el('p', { class: 'hint' }, `Waiting, ${video.format}`),
    running: () => el('progress', { max: 100, value: video.percent, 'aria-label': `Downloading ${video.title}` }),
    done: () => el('p', { class: 'state done' }, icon('tick'), el('span', { class: 'cut' }, `Saved as ${video.format} to ${video.folder}`)),
    failed: () => el('p', { class: 'state failed' }, icon('alert'), video.error),
  };
  const side = video.status === 'running' ? (video.percent >= 100 ? 'Finishing' : video.percent > 0 ? `${Math.floor(video.percent)}%` : 'Starting') : video.duration;
  return el('div', { class: 'item' }, tick,
    el('div', { class: 'picture' }, video.thumbnail ? el('img', { src: video.thumbnail, alt: '', loading: 'lazy' }) : null, listen),
    el('div', { class: 'grow' }, el('p', { class: 'name cut', title: video.title }, video.title), lines[video.status]()),
    el('div', { class: 'facts' }, el('span', {}, side), video.tempo ? el('b', {}, video.tempo) : null, video.key ? el('b', {}, video.key) : null),
    removeButton(video.id, video.title));
}

function removeButton(id, title) {
  return el('button', { class: 'icon-btn', 'aria-label': `Remove ${title}`, title: 'Remove', 'data-key': `remove ${id}`, onclick: () => send('remove', id) }, icon('cross'));
}

/* The player. Closing it stops the sound. */
const sound = new Audio();
const line = $('line');
let heard = null;
let held = false;
async function listenTo(video) {
  const mine = heard = { id: video.id, ready: false };
  $('player-title').textContent = video.title;
  $('player-picture').hidden = !video.thumbnail;
  $('player-picture').src = video.thumbnail || 'icon.svg';
  $('player-end').textContent = video.duration;
  $('player-error').hidden = true;
  $('player-again').hidden = true;
  $('player-again').onclick = () => listenTo(video);
  line.value = 0;
  if (!$('player').open) $('player').showModal();
  drawPlayer();
  let error = 'Djer doesn’t answer. Check that it is running on your Umbrel.';
  try {
    error = (await (await fetch(`api/sound/${video.id}`)).json()).error;
  } catch { /* Shown below. */ }
  if (heard !== mine) return;
  if (error) return playerFailed(error);
  sound.src = `api/listen/${video.id}`;
  // Some phones only start a sound right after a touch, so Play then waits for one.
  sound.play().catch(() => drawPlayer());
}
function playerFailed(text) {
  $('player-error').textContent = text;
  $('player-error').hidden = false;
  $('player-again').hidden = false;
  drawPlayer();
}
function drawPlayer() {
  const ready = heard?.ready || false;
  const failed = !$('player-error').hidden;
  const shown = ready && (sound.paused ? 'Play' : 'Pause');
  for (const id of ['line', 'back', 'forward', 'play']) $(id).disabled = !ready;
  $('play').classList.toggle('loading', !ready && !failed);
  $('play').setAttribute('aria-label', shown || (failed ? 'Play' : 'Loading'));
  $('play').title = shown || '';
  $('play-icon').setAttribute('href', shown === 'Pause' ? '#i-pause' : '#i-play');
  if (!held) line.value = ready ? sound.currentTime : 0;
  line.style.setProperty('--done', `${ready ? (line.value / line.max) * 100 : 0}%`);
  line.setAttribute('aria-valuetext', clock(line.value));
  $('player-now').textContent = ready ? clock(line.value) : failed ? '' : 'Loading';
}
function clock(time) {
  const seconds = Math.floor(time);
  const [h, m, s] = [Math.floor(seconds / 3600), Math.floor(seconds / 60) % 60, String(seconds % 60).padStart(2, '0')];
  return h ? `${h}:${String(m).padStart(2, '0')}:${s}` : `${m}:${s}`;
}
function skip(seconds) {
  sound.currentTime = Math.min(Math.max(sound.currentTime + seconds, 0), sound.duration);
  drawPlayer();
}
sound.addEventListener('loadedmetadata', () => {
  if (!heard) return;
  heard.ready = true;
  line.max = sound.duration;
  $('player-end').textContent = clock(sound.duration);
  drawPlayer();
});
sound.addEventListener('error', () => { if (heard && sound.hasAttribute('src')) { heard.ready = false; playerFailed('This sound can’t be played. Try again, or choose another video.'); } });
for (const event of ['timeupdate', 'play', 'pause', 'ended', 'seeked']) sound.addEventListener(event, drawPlayer);
line.addEventListener('input', () => { held = true; drawPlayer(); });
line.addEventListener('change', () => { held = false; sound.currentTime = line.value; });
$('play').addEventListener('click', () => (sound.paused ? sound.play().catch(() => {}) : sound.pause()));
$('back').addEventListener('click', () => skip(-10));
$('forward').addEventListener('click', () => skip(10));
$('player').addEventListener('close', () => {
  heard = null;
  held = false;
  sound.pause();
  sound.removeAttribute('src');
  sound.load();
});

/* A folder's menu: with a right click, the menu key, or the dots on the chosen folder. */
function folderMenu(name, x, y) {
  const menu = $('folder-menu');
  const item = (text, kind, onclick) => el('button', { class: `btn btn-ghost btn-sm ${kind}`, role: 'menuitem', onclick: () => { menu.hidePopover(); onclick(); } }, text);
  menu.replaceChildren(item('New folder', '', () => askName('')),
    ...(name ? [item('Rename', '', () => askName(name)), item('Delete', 'btn-danger', () => deleteFolder(name))] : []));
  menu.showPopover();
  menu.style.left = `${Math.min(x, innerWidth - menu.offsetWidth - 8)}px`;
  menu.style.top = `${Math.min(y, innerHeight - menu.offsetHeight - 8)}px`;
  menu.firstChild.focus();
}
$('folder-menu').addEventListener('keydown', (event) => {
  const next = { ArrowDown: 'nextSibling', ArrowUp: 'previousSibling' }[event.key];
  if (!next) return;
  event.preventDefault();
  document.activeElement[next]?.focus();
});
async function deleteFolder(name) {
  const reply = await send('delete-folder', name);
  warning = reply.ok ? '' : `“${name}” isn’t empty, so it wasn’t deleted. Move its songs first, in Files on your Umbrel.`;
  show();
}

/* Adding and downloading. */
const hasLink = (text) => /(^|\s)(https?:\/\/|www\.|(m\.|music\.)?youtube\.com\/|youtu\.be\/)/.test(text);
function typed() {
  const text = $('input').value.trim();
  $('add-button').disabled = !text;
  $('add-button').textContent = text && !hasLink(text) ? 'Search' : 'Add';
}
async function add(text) {
  const reply = await send('add', text);
  const { rest } = await reply.json();
  $('input').value = rest;
  $('input').setAttribute('aria-invalid', String(Boolean(rest)));
  $('input-error').hidden = !rest;
  $('input-error').textContent = 'This part is not a link. Remove it, or search for it on its own.';
  typed();
}
$('input').addEventListener('input', () => { typed(); $('input-error').hidden = true; $('input').removeAttribute('aria-invalid'); });
$('add').addEventListener('submit', (event) => { event.preventDefault(); if ($('input').value.trim()) add($('input').value); });
document.addEventListener('dragover', (event) => event.preventDefault());
document.addEventListener('drop', (event) => {
  event.preventDefault();
  const text = event.dataTransfer.getData('text/uri-list') || event.dataTransfer.getData('text');
  if (!text) return;
  $('input').value = text.trim();
  $('input').dispatchEvent(new Event('input'));
  $('input').focus();
});
$('format').value = localStorage.getItem('format') || 'MP4';
$('format').addEventListener('change', () => localStorage.setItem('format', $('format').value));
$('download').addEventListener('click', () => send('start', `${$('format').value}\n${folder}`));

/* Dialogs. */
document.querySelectorAll('dialog .close').forEach((button) => button.addEventListener('click', () => button.closest('dialog').close()));
document.querySelectorAll('dialog:not(#welcome)').forEach((dialog) => dialog.addEventListener('click', (event) => event.target === dialog && outside(dialog, event) && dialog.close()));
function outside(dialog, event) {
  const box = dialog.getBoundingClientRect();
  return event.clientX < box.left || event.clientX > box.right || event.clientY < box.top || event.clientY > box.bottom;
}

const COLOURS = [['Orange', '#c2410c'], ['Pink', '#be185d'], ['Blue', '#2563eb'], ['Purple', '#7c3aed']];
$('accents').append(...COLOURS.map(([name, colour], index) => {
  const input = el('input', { type: 'radio', name: 'accent', value: index, 'aria-label': name, title: name, onchange: () => change('accent', index) });
  input.style.setProperty('--dot', colour);
  return input;
}));
function change(name, value) {
  state.settings[name] = String(value);
  return send('settings', Object.entries(state.settings).map((pair) => pair.join('=')).join('\n'));
}
const settings = document.querySelectorAll('[data-setting]');
settings.forEach((input) => input.addEventListener('change', () => change(input.dataset.setting, input.type === 'checkbox' ? input.checked : input.value)));
$('open-settings').addEventListener('click', () => {
  if (!state) return;
  settings.forEach((input) => {
    if (input.type === 'checkbox') input.checked = state.settings[input.dataset.setting] === 'true';
    else input.value = state.settings[input.dataset.setting];
  });
  $('accents').children[state.settings.accent].checked = true;
  $('settings').showModal();
});

async function showHistory() {
  const past = await (await fetch('api/history')).json();
  $('history-empty').hidden = past.length > 0;
  $('clear-history').hidden = past.length === 0;
  $('clear-history').textContent = 'Clear history';
  $('history-list').replaceChildren(...past.map((entry) => el('div', { class: 'past' },
    el('div', { class: 'grow' }, el('p', { class: 'name cut', title: entry.title }, entry.title),
      el('p', { class: 'hint cut' }, [entry.format, entry.day, entry.tempo, entry.key].filter(Boolean).join(', '))),
    entry.there ? el('a', { class: 'icon-btn', href: `api/file/${entry.index}`, download: '', 'aria-label': `Save ${entry.title} to this device`, title: 'Save to this device' }, icon('save')) : null)));
}
$('open-history').addEventListener('click', async () => { await showHistory(); $('history').showModal(); });
$('clear-history').addEventListener('click', async (event) => {
  const sure = 'Click again to clear it. The files stay.';
  if (event.target.textContent !== sure) { event.target.textContent = sure; return; }
  await send('clear-history');
  await showHistory();
});

let renamed = '';
/** Asks for a new folder's name, or for another name for this one. */
function askName(name) {
  renamed = name;
  $('folder-title').textContent = name ? 'Rename folder' : 'New folder';
  $('folder-save').textContent = name ? 'Rename' : 'Make folder';
  $('folder-hint').hidden = Boolean(name);
  $('folder-name').value = name;
  $('folder-error').hidden = true;
  $('folder').showModal();
  $('folder-name').select();
}
$('new-folder').addEventListener('click', () => askName(''));
$('folder-form').addEventListener('submit', async (event) => {
  event.preventDefault();
  const name = $('folder-name').value.trim();
  if (renamed && renamed === name) { $('folder').close(); return; }
  const reply = await (renamed ? send('rename-folder', `${renamed}\n${name}`) : send('folder', name));
  if (reply.ok) {
    folder = name;
    localStorage.setItem('folder', name);
    show();
    $('folder').close();
  } else {
    $('folder-error').textContent = {
      400: 'Choose another name, without / \\ : * ? " < > | and without a dot at its start or end.',
      409: 'There is already a folder with this name. Choose another name.',
      423: 'Djer is still saving to this folder. Wait until it is done, then try again.',
    }[reply.status] || 'That didn’t work. Check that your Umbrel has free space.';
    $('folder-error').hidden = false;
  }
});

/* The welcome. */
function welcome() {
  $('settings').close();
  $('scene').className = '';
  $('welcome-title').textContent = 'Djer';
  $('message').hidden = true;
  $('welcome-button').textContent = 'Welcome';
  $('welcome').showModal();
}
$('welcome-button').addEventListener('click', () => {
  if ($('scene').className) { $('welcome').close(); return; }
  $('scene').className = 'opened';
  $('welcome-title').textContent = 'Welcome to Djer';
  $('message').hidden = false;
  $('welcome-button').textContent = 'Start';
  if (!root.hasAttribute('data-still') && !matchMedia('(prefers-reduced-motion: reduce)').matches) confetti();
});
$('welcome').addEventListener('close', () => { if (state.settings.welcomed !== 'true') change('welcomed', true); });
$('logo').addEventListener('click', welcome);
$('replay').addEventListener('click', welcome);

function confetti() {
  const canvas = $('confetti');
  const width = canvas.width = canvas.clientWidth;
  const height = canvas.height = canvas.clientHeight;
  const pen = canvas.getContext('2d');
  const paper = ['#fb923c', '#fdd34d', '#e5484d', '#3fb97a', '#f5f0e8', '#5aa9f5'];
  const pieces = Array.from({ length: 260 }, (_, i) => {
    const side = i % 3;
    const angle = -Math.PI / 2 + [0, 0.5, -0.5][side] + (Math.random() - 0.5) * [2.2, 0.7, 0.7][side];
    const speed = (0.9 + Math.random() * 1.7) * height * (side ? 1 : 0.6);
    return { x: [width / 2, 0, width][side], y: side ? height : height / 2 - 60, vx: Math.cos(angle) * speed, vy: Math.sin(angle) * speed, sink: 70 + Math.random() * 80, turn: Math.random() * 6, spin: 3 + Math.random() * 6, colour: paper[i % 6] };
  });
  let before = performance.now();
  const draw = (now) => {
    const step = Math.min((now - before) / 1000, 0.05);
    before = now;
    pen.clearRect(0, 0, width, height);
    let flying = false;
    for (const piece of pieces) {
      const slow = 1 - Math.exp(-2.6 * step);
      piece.vx -= piece.vx * slow;
      piece.vy += (piece.sink - piece.vy) * slow;
      piece.x += piece.vx * step;
      piece.y += piece.vy * step;
      piece.turn += piece.spin * step;
      if (piece.y > height + 10) continue;
      flying = true;
      pen.setTransform(Math.cos(piece.turn / 2), Math.sin(piece.turn / 2), -Math.sin(piece.turn / 2), Math.cos(piece.turn / 2), piece.x, piece.y);
      pen.fillStyle = piece.colour;
      const wide = 6 * Math.cos(piece.turn);
      pen.fillRect(-5, -wide / 2, 10, wide);
    }
    pen.setTransform(1, 0, 0, 1, 0, 0);
    if (flying && $('welcome').open) requestAnimationFrame(draw);
    else pen.clearRect(0, 0, width, height);
  };
  requestAnimationFrame(draw);
}

/* Looks for changes, less often when nobody looks. */
async function watch() {
  if (!document.hidden) await refresh();
  setTimeout(watch, 1000);
}
watch();
