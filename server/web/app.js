'use strict';
const $ = (id) => document.getElementById(id);
const root = document.documentElement;
let state = null;
let folder = localStorage.getItem('folder') || '';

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
  else if (setup) notice('', setup.step);
  else notice('', '');

  if (!folders.includes(folder)) folder = '';
  redraw($('folders'), [folders, folder], () => folders.map((name) => {
    const chosen = name === folder;
    const choose = () => { folder = name; localStorage.setItem('folder', name); show(); };
    return el('button', { class: 'folder', role: 'radio', 'aria-checked': String(chosen), 'data-key': `folder ${name}`, title: name || 'Djer', onclick: choose },
      icon('folder'), el('span', { class: 'cut' }, name || 'Djer'));
  }));

  const list = $('list');
  const known = new Map([...list.children].map((node) => [node.dataset.group, node]));
  groups.forEach((group, index) => {
    const node = known.get(String(group.id)) || el('section', { 'data-group': group.id });
    known.delete(String(group.id));
    if (list.children[index] !== node) list.insertBefore(node, list.children[index] || null);
    redraw(node, [group, heard?.id, heard?.started], () => groupRows(group));
  });
  known.forEach((node) => node.remove());

  const count = groups.flatMap((group) => group.videos).filter((video) => video.selected).length;
  $('download').disabled = count === 0;
  $('chosen').textContent = count === 0 ? 'No videos selected' : `${count} ${count === 1 ? 'video' : 'videos'} to ${folder || 'Djer'}`;
  if (heard && !groups.some((group) => group.videos.some((video) => video.id === heard.id))) stop();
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
  const on = heard?.id === video.id;
  const listen = el('button', { class: `listen${on && !heard.started ? ' loading' : ''}`, 'aria-pressed': String(on), 'data-key': `listen ${video.id}`,
    'aria-label': on ? `Stop ${video.title}` : `Listen to ${video.title}`, title: on ? 'Stop' : 'Listen', onclick: () => (on ? stop() : listenTo(video.id)) }, icon(on ? 'stop' : 'play'));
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

/* Listening. Only one video plays at a time. */
let heard = null;
function listenTo(id) {
  stop();
  const sound = new Audio(`api/listen/${id}`);
  const mine = { id, sound, started: false };
  heard = mine;
  sound.onplaying = () => { mine.started = true; show(); };
  sound.onended = () => heard === mine && stop();
  const failed = () => {
    if (heard !== mine) return;
    stop();
    $('input-error').textContent = 'This video can’t be played now. Wait a while, then try again.';
    $('input-error').hidden = false;
  };
  sound.onerror = failed;
  sound.play().catch(failed);
  show();
}
function stop() {
  if (!heard) return;
  const { sound } = heard;
  heard = null;
  sound.pause();
  // Closes the connection, so that the server stops fetching.
  sound.removeAttribute('src');
  sound.load();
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
$('input').addEventListener('paste', () => setTimeout(() => hasLink($('input').value) && add($('input').value)));
$('add').addEventListener('submit', (event) => { event.preventDefault(); if ($('input').value.trim()) add($('input').value); });
document.addEventListener('dragover', (event) => event.preventDefault());
document.addEventListener('drop', (event) => {
  event.preventDefault();
  const text = event.dataTransfer.getData('text/uri-list') || event.dataTransfer.getData('text');
  if (text) add(text);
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

$('new-folder').addEventListener('click', () => { $('folder-name').value = ''; $('folder-error').hidden = true; $('folder').showModal(); });
$('folder-form').addEventListener('submit', async (event) => {
  event.preventDefault();
  const name = $('folder-name').value.trim();
  const reply = await send('folder', name);
  if (reply.ok) {
    folder = name;
    localStorage.setItem('folder', name);
    show();
    $('folder').close();
  } else {
    $('folder-error').textContent = reply.status === 400 ? 'Choose another name, without / \\ : * ? " < > | and without a dot at its start or end.' : 'The folder wasn’t made. Check that your Umbrel has free space.';
    $('folder-error').hidden = false;
  }
});

/* The welcome. */
function welcome() {
  stop();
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
