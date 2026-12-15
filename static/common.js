// Shared by the table view and the player view.

const RES = ['wood', 'brick', 'wool', 'grain', 'ore'];
const RES_ICON = { wood: '🌲', brick: '🧱', wool: '🐑', grain: '🌾', ore: '🪨' };
const TERRAIN = {
  forest: { color: '#2f7a3a', icon: '🌲' },
  hills: { color: '#c0623a', icon: '🧱' },
  pasture: { color: '#8cc65a', icon: '🐑' },
  fields: { color: '#e3c04a', icon: '🌾' },
  mountains: { color: '#8b919c', icon: '🪨' },
  desert: { color: '#dccb9c', icon: '🏜️' },
};
// port colors match the terrain that produces the resource
const PORT_STYLE = {
  wood: { fill: TERRAIN.forest.color, text: '#fff' },
  brick: { fill: TERRAIN.hills.color, text: '#fff' },
  wool: { fill: TERRAIN.pasture.color, text: '#1a1a1a' },
  grain: { fill: TERRAIN.fields.color, text: '#1a1a1a' },
  ore: { fill: TERRAIN.mountains.color, text: '#1a1a1a' },
};
const PORT_GENERIC = { fill: '#e2c48a', text: '#3a2e1a' };
const DEV_NAMES = {
  knight: 'Knight',
  victory_point: 'Victory Point',
  road_building: 'Road Building',
  year_of_plenty: 'Year of Plenty',
  monopoly: 'Monopoly',
};
const DEV_HELP = {
  knight: 'Move the robber and steal a card.',
  victory_point: 'Worth 1 point. Kept secret until the end.',
  road_building: 'Build 2 roads for free.',
  year_of_plenty: 'Take any 2 resources from the bank.',
  monopoly: 'Every player gives you all of one resource.',
};

// Theme: dark by default, remembered per device. The <head> of each page applies it before paint.
function themeIcon() {
  return document.documentElement.dataset.theme === 'light' ? '🌙' : '☀️';
}
function toggleTheme() {
  const t = document.documentElement.dataset.theme === 'light' ? 'dark' : 'light';
  document.documentElement.dataset.theme = t;
  localStorage.setItem('couchhex-theme', t);
}

const S = 60; // board units -> SVG px

function connect(token, onState, onError) {
  const proto = location.protocol === 'https:' ? 'wss' : 'ws';
  const url = `${proto}://${location.host}/ws` + (token ? `?token=${encodeURIComponent(token)}` : '');
  let ws;
  const open = () => {
    ws = new WebSocket(url);
    ws.onmessage = (e) => {
      const m = JSON.parse(e.data);
      if (m.type === 'state') onState(m);
      else if (m.type === 'error') onError(m.message);
    };
    ws.onclose = () => setTimeout(open, 1000);
  };
  open();
  return {
    send(msg) {
      if (ws.readyState === WebSocket.OPEN) ws.send(JSON.stringify(msg));
      else onError('Reconnecting… try again in a second');
    },
  };
}

function esc(s) {
  return String(s).replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));
}

function pips(n) {
  return 6 - Math.abs(7 - n);
}

function statusText(st) {
  const ph = st.phase;
  const cur = st.players[st.current];
  const who = cur ? esc(cur.name) : '';
  switch (ph.kind) {
    case 'lobby': return 'Waiting for players…';
    case 'setup': return ph.need_road_from == null ? `${who}: place a settlement` : `${who}: place a road`;
    case 'turn': return st.rolled ? `${who}'s turn` : `${who}: roll the dice`;
    case 'discard': {
      const names = ph.pending.map((n, i) => (n ? `${esc(st.players[i].name)} (${n})` : null)).filter(Boolean);
      return `Rolled 7! Discarding: ${names.join(', ')}`;
    }
    case 'move_robber': return `${who}: move the robber`;
    case 'steal': return `${who}: pick someone to rob`;
    case 'road_building': return `${who}: place ${ph.left} free road${ph.left > 1 ? 's' : ''}`;
    case 'game_over': return `🏆 ${esc(st.players[ph.winner].name)} wins!`;
  }
  return '';
}

function diceSvg(n, size = 56) {
  const spots = {
    1: [[2, 2]], 2: [[1, 1], [3, 3]], 3: [[1, 1], [2, 2], [3, 3]],
    4: [[1, 1], [3, 1], [1, 3], [3, 3]], 5: [[1, 1], [3, 1], [2, 2], [1, 3], [3, 3]],
    6: [[1, 1], [3, 1], [1, 2], [3, 2], [1, 3], [3, 3]],
  }[n] || [];
  const dots = spots.map(([x, y]) => `<circle cx="${x * 10}" cy="${y * 10}" r="3.6"/>`).join('');
  return `<svg class="die" width="${size}" height="${size}" viewBox="0 0 40 40"><rect x="1" y="1" width="38" height="38" rx="7"/>${dots}</svg>`;
}

// Header cells for the players tables. Hover (mouse) or tap (touch) shows the hint.
function statHeaders(road = '🛤️') {
  const cols = [['🏆', 'Victory points'], ['🃏', 'Resource cards'], ['📜', 'Dev cards'], ['⚔️', 'Knights played'], [road, 'Longest road']];
  return `<th>Player</th>${cols.map(([icon, tip]) => `<th class="tip" data-tip="${tip}" tabindex="0">${icon}</th>`).join('')}`;
}

// Knights / road-length cell; the Largest Army / Longest Road holder gets a gold badge.
function awardTd(on, v, title) {
  return on ? `<td class="award-cell" title="${title} (+2 VP)"><span class="award">🏅 ${v}</span></td>` : `<td>${v}</td>`;
}

// What's left in the bank (19 of each resource and 25 dev cards to start), and how many are out of it.
function bankHtml(st, cls) {
  const left = (n) => `<td class="${n === 0 ? 'out' : n <= 3 ? 'low' : ''}">${n}</td>`;
  const out = (n) => `<td>${n}</td>`;
  return `<table class="${cls} bank"><thead><tr><th>Bank</th>
    ${RES.map((r) => `<th class="tip" data-tip="${r[0].toUpperCase() + r.slice(1)}" tabindex="0">${RES_ICON[r]}</th>`).join('')}
    <th class="tip" data-tip="Dev cards" tabindex="0">📜</th></tr></thead>
    <tbody><tr><td class="name">Left</td>${st.bank.map(left).join('')}${left(st.dev_left)}</tr>
    <tr><td class="name">In play</td>${st.bank.map((n) => out(19 - n)).join('')}${out(25 - st.dev_left)}</tr></tbody></table>`;
}

// Game history; Largest Army / Longest Road changes stand out.
function logHtml(lines) {
  return lines.map((l) => {
    const award = /Largest Army|Longest Road/.test(l);
    return `<div${award ? ' class="award-line"' : ''}>${award ? '🏅 ' : ''}${esc(l)}</div>`;
  }).join('');
}

document.addEventListener('click', (e) => {
  const th = e.target.closest('.tip');
  document.querySelectorAll('.tip.show').forEach((el) => el !== th && el.classList.remove('show'));
  if (!th) return;
  th.classList.toggle('show');
  clearTimeout(th._hide);
  th._hide = setTimeout(() => th.classList.remove('show'), 2000);
});

function houseShape(x, y, color, city) {
  const s = 0.2 * S;
  const pts = city
    ? [[-1.3, 0.8], [-1.3, -0.3], [-0.65, -1], [0, -0.3], [0, -0.15], [1.2, -0.15], [1.2, 0.8]]
    : [[-1, 0.75], [-1, -0.2], [0, -1], [1, -0.2], [1, 0.75]];
  const d = pts.map(([px, py]) => `${(x + px * s).toFixed(1)},${(y + py * s).toFixed(1)}`).join(' ');
  return `<polygon points="${d}" fill="${color}" stroke="#111" stroke-width="2.5" stroke-linejoin="round"/>`;
}

// opts: { vertices, edges, hexes: arrays of highlighted ids; onPick(kind, id); glowDice; tight }
function renderBoard(svg, st, opts = {}) {
  const b = st.board;
  const V = b.vertices;
  const X = (v) => (v * S).toFixed(1);
  // tight: trim the ocean margin to just clear the outermost port badges (phones need every pixel).
  const [vw, vh] = opts.tight ? [11.2, 10] : [11.8, 10.3];
  svg.setAttribute('viewBox', `${-vw / 2 * S} ${-vh / 2 * S} ${vw * S} ${vh * S}`);
  let h = '';

  // ports (under the hexes so the dock lines tuck in)
  for (const p of b.ports) {
    const ps = PORT_STYLE[p.resource] || PORT_GENERIC;
    for (const vi of p.vertices) {
      h += `<line x1="${X(p.x)}" y1="${X(p.y)}" x2="${X(V[vi].x)}" y2="${X(V[vi].y)}" stroke="${ps.fill}" stroke-width="7" stroke-linecap="round"/>`;
    }
  }

  // hexes
  const sum = st.dice ? st.dice[0] + st.dice[1] : null;
  b.hexes.forEach((hex, i) => {
    const t = TERRAIN[hex.terrain];
    const pts = hex.vertices.map((vi) => {
      const v = V[vi];
      return `${X(hex.x + (v.x - hex.x) * 0.96)},${X(hex.y + (v.y - hex.y) * 0.96)}`;
    }).join(' ');
    const glow = opts.glowDice && sum && hex.number === sum && st.rolled;
    h += `<polygon points="${pts}" fill="${t.color}" ${glow ? 'class="hex-glow" stroke-width="6" stroke-linejoin="round"' : ''}/>`;
    h += `<text x="${X(hex.x)}" y="${X(hex.y - 0.52)}" font-size="${0.4 * S}" text-anchor="middle" dominant-baseline="central" opacity="0.85">${t.icon}</text>`;
    if (hex.number) { // number token; colors come from the theme (.token / .token-ink in style.css)
      const hot = hex.number === 6 || hex.number === 8;
      h += `<circle cx="${X(hex.x)}" cy="${X(hex.y + 0.1)}" r="${0.33 * S}" class="token"/>`;
      h += `<text x="${X(hex.x)}" y="${X(hex.y + 0.06)}" font-size="${0.3 * S}" font-weight="700" text-anchor="middle" dominant-baseline="central" class="token-ink${hot ? ' hot' : ''}">${hex.number}</text>`;
      const n = pips(hex.number);
      for (let k = 0; k < n; k++) {
        const px = hex.x + (k - (n - 1) / 2) * 0.075;
        h += `<circle cx="${X(px)}" cy="${X(hex.y + 0.3)}" r="2.2" class="token-ink${hot ? ' hot' : ''}"/>`;
      }
    }
  });

  // port badges
  for (const p of b.ports) {
    const ps = PORT_STYLE[p.resource] || PORT_GENERIC;
    h += `<circle cx="${X(p.x)}" cy="${X(p.y)}" r="${0.3 * S}" fill="${ps.fill}"/>`;
    if (p.resource) {
      h += `<text x="${X(p.x)}" y="${X(p.y - 0.09)}" font-size="${0.22 * S}" text-anchor="middle" dominant-baseline="central">${RES_ICON[p.resource]}</text>`;
      h += `<text x="${X(p.x)}" y="${X(p.y + 0.17)}" font-size="${0.15 * S}" font-weight="700" text-anchor="middle" dominant-baseline="central" fill="${ps.text}">2:1</text>`;
    } else {
      h += `<text x="${X(p.x)}" y="${X(p.y)}" font-size="${0.2 * S}" font-weight="700" text-anchor="middle" dominant-baseline="central" fill="${ps.text}">3:1</text>`;
    }
  }

  // roads: black outline under the colored line, 2.5px a side to match the houses
  b.edges.forEach((e, i) => {
    const owner = st.roads[i];
    if (owner == null) return;
    const a = V[e.a], c = V[e.b];
    const k = 0.14;
    const x1 = a.x + (c.x - a.x) * k, y1 = a.y + (c.y - a.y) * k;
    const x2 = c.x + (a.x - c.x) * k, y2 = c.y + (a.y - c.y) * k;
    h += `<line x1="${X(x1)}" y1="${X(y1)}" x2="${X(x2)}" y2="${X(y2)}" stroke="#111" stroke-width="${0.11 * S + 2 * 2.5}" stroke-linecap="round"/>`;
    h += `<line x1="${X(x1)}" y1="${X(y1)}" x2="${X(x2)}" y2="${X(y2)}" stroke="${st.players[owner].color}" stroke-width="${0.11 * S}" stroke-linecap="round"/>`;
  });

  // buildings
  st.buildings.forEach((bd, i) => {
    if (!bd) return;
    h += houseShape(V[i].x * S, V[i].y * S, st.players[bd.owner].color, bd.city);
  });

  // robber
  const rh = b.hexes[st.robber];
  const rx = rh.x * S + 0.42 * S, ry = rh.y * S + 0.05 * S;
  h += `<g transform="translate(${rx.toFixed(1)},${ry.toFixed(1)})" stroke="#000" stroke-width="2">
    <ellipse cx="0" cy="${0.22 * S}" rx="${0.17 * S}" ry="${0.07 * S}" fill="#333"/>
    <path d="M ${-0.13 * S} ${0.22 * S} Q ${-0.16 * S} ${-0.05 * S} 0 ${-0.1 * S} Q ${0.16 * S} ${-0.05 * S} ${0.13 * S} ${0.22 * S} Z" fill="#3b3b3b"/>
    <circle cx="0" cy="${-0.17 * S}" r="${0.1 * S}" fill="#3b3b3b"/></g>`;

  // highlights (clickable)
  for (const i of opts.hexes || []) {
    const hx = b.hexes[i];
    h += `<circle class="hl" data-hex="${i}" cx="${X(hx.x)}" cy="${X(hx.y)}" r="${0.62 * S}" fill="#ffffff22" stroke="#fff" stroke-width="4" stroke-dasharray="8 6"/>`;
  }
  for (const i of opts.edges || []) {
    const e = b.edges[i];
    const a = V[e.a], c = V[e.b];
    h += `<line class="hl" data-edge="${i}" x1="${X(a.x)}" y1="${X(a.y)}" x2="${X(c.x)}" y2="${X(c.y)}" stroke="#fff" stroke-width="${0.1 * S}" stroke-dasharray="6 6" stroke-linecap="round"/>`;
    h += `<line data-edge="${i}" x1="${X(a.x)}" y1="${X(a.y)}" x2="${X(c.x)}" y2="${X(c.y)}" stroke="transparent" stroke-width="${0.4 * S}"/>`;
  }
  for (const i of opts.vertices || []) {
    const v = V[i];
    h += `<circle class="hl" data-vertex="${i}" cx="${X(v.x)}" cy="${X(v.y)}" r="${0.15 * S}" fill="#ffffffaa" stroke="#fff" stroke-width="3"/>`;
    h += `<circle data-vertex="${i}" cx="${X(v.x)}" cy="${X(v.y)}" r="${0.3 * S}" fill="transparent"/>`;
  }

  svg.innerHTML = h;
  svg.onclick = (ev) => {
    if (!opts.onPick) return;
    const t = ev.target.closest('[data-vertex],[data-edge],[data-hex]');
    if (!t) return;
    if (t.dataset.vertex != null) opts.onPick('vertex', +t.dataset.vertex);
    else if (t.dataset.edge != null) opts.onPick('edge', +t.dataset.edge);
    else opts.onPick('hex', +t.dataset.hex);
  };
}

function toast(msg) {
  let el = document.getElementById('toast');
  if (!el) {
    el = document.createElement('div');
    el.id = 'toast';
    document.body.appendChild(el);
  }
  el.textContent = msg;
  el.classList.add('show');
  clearTimeout(el._t);
  el._t = setTimeout(() => el.classList.remove('show'), 2800);
}
