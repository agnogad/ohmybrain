import { marked } from 'marked';
import { BrainScene } from './scene.js?v=20';

const I18N = {
  tr: {
    all: 'Tümü',
    raw: 'Ham',
    cortex: 'Korteks',
    orbit: 'Yörünge',
    strata: 'Katman',
    scan: 'Tarama',
    storm: 'Darbe',
    searchPlaceholder: 'Ara veya + ile ham not düş…',
    captureCue: 'Ham kaydet ↵',
    noMatch: (q) => `Eşleşme yok — "+ ${q}" yazarak ham not olarak kaydedebilirsin`,
    healthTab: 'Sağlık',
    compilerTab: 'Derleyici',
    domainTab: '+ Alan',
    close: 'Kapat',
    edit: 'Düzenle',
    save: 'Kaydet',
    cancel: 'Vazgeç',
    links: 'Bağlantılar',
    refresh: 'Yenile',
    decisionsHead: 'Karar Yaşam Döngüsü',
    issuesHead: 'Tanılama Bulguları',
    cleanBrain: 'Tüm bağlantılar, aktif durumlar ve ham kayıtlar sağlıklı.',
    compilerDesc: 'Ajanlara verilen token-bütçeli, kaynak etiketli izole bağlam paketini canlı test et.',
    domainLabel: 'Alan',
    queryLabel: 'Odak / Sorgu',
    queryPh: 'opsiyonel…',
    budgetLabel: 'Token Bütçesi',
    compileRun: 'Derle & Ateşle',
    copy: 'Kopyala',
    copied: 'Bağlam panoya kopyalandı',
    domainDesc: 'Yeni bir çalışma alanı oluştur: STATE, PLAYBOOK ve DECISIONS otomatik kurulur ve 3D kortekste yeni bir lob olarak doğar.',
    domName: 'Alan Adı',
    domShort: 'Kısa Etiket',
    domSummary: 'Odak Özeti',
    domCreate: 'Alanı Oluştur',
    globalScope: 'Genel Özet (Çekirdek + Durumlar)',
    saved: 'Kaydedildi',
    saveErr: 'Kaydetme hatası',
    captured: 'Ham kayıt eklendi',
    captureErr: 'Kayıt eklenemedi',
    domainCreated: (l) => `Yeni alan doğdu: ${l}`,
    healthWord: 'sağlık',
    nodesWord: 'düğüm',
    domainsWord: 'alan',
    rawWord: 'ham',
    freshness: 'Tazelik',
    words: 'kelime',
    linksShort: 'bağ',
    active: 'Aktif',
    hypothesis: 'Hipotez',
    superseded: 'Değişen',
    rejected: 'Reddedilen',
    viaGraph: '1-hop graf',
    roles: {
      raw: 'Ham Kayıt',
      playbook: 'Ajan Playbook',
      decisions: 'Kararlar',
      state: 'Durum',
      core: 'Çekirdek',
      compiled: 'Derlenmiş',
    },
  },
  en: {
    all: 'All',
    raw: 'Raw',
    cortex: 'Cortex',
    orbit: 'Orbit',
    strata: 'Strata',
    scan: 'Scan',
    storm: 'Pulse',
    searchPlaceholder: 'Search or type + to capture raw note…',
    captureCue: 'Capture ↵',
    noMatch: (q) => `No match — type "+ ${q}" to save an immutable raw capture`,
    healthTab: 'Health',
    compilerTab: 'Compiler',
    domainTab: '+ Domain',
    close: 'Close',
    edit: 'Edit',
    save: 'Save',
    cancel: 'Cancel',
    links: 'Connections',
    refresh: 'Refresh',
    decisionsHead: 'Decision Lifecycle',
    issuesHead: 'Diagnostic Findings',
    cleanBrain: 'All wikilinks, active domain states, and raw captures are healthy.',
    compilerDesc: 'Preview the exact token-budgeted, source-cited isolated context brief served to AI agents via MCP.',
    domainLabel: 'Domain',
    queryLabel: 'Focus / Query',
    queryPh: 'optional…',
    budgetLabel: 'Token Budget',
    compileRun: 'Compile & Fire',
    copy: 'Copy',
    copied: 'Compiled context copied',
    domainDesc: 'Create a new isolated domain: STATE, PLAYBOOK, and DECISIONS scaffold automatically and spawn a live cortical lobe.',
    domName: 'Domain Name',
    domShort: 'Short Label',
    domSummary: 'Focus Summary',
    domCreate: 'Create Domain',
    globalScope: 'Global Overview (Core + States)',
    saved: 'Saved',
    saveErr: 'Save failed',
    captured: 'Immutable capture added',
    captureErr: 'Capture failed',
    domainCreated: (l) => `New domain spawned: ${l}`,
    healthWord: 'health',
    nodesWord: 'nodes',
    domainsWord: 'domains',
    rawWord: 'raw',
    freshness: 'Freshness',
    words: 'words',
    linksShort: 'links',
    active: 'Active',
    hypothesis: 'Hypoth.',
    superseded: 'Supers.',
    rejected: 'Reject.',
    viaGraph: '1-hop graph',
    roles: {
      raw: 'Raw Capture',
      playbook: 'Agent Playbook',
      decisions: 'Decisions',
      state: 'State',
      core: 'Core',
      compiled: 'Compiled',
    },
  },
};

const canvasWrap = document.getElementById('canvas-wrap');
const labelsLayer = document.getElementById('labels-layer');
const hoverCard = document.getElementById('hover-card');
const brandMeta = document.getElementById('brand-meta');
const brandReset = document.getElementById('brand-reset');
const langToggle = document.getElementById('lang-toggle');
const btnInspector = document.getElementById('btn-inspector');
const healthScorePill = document.getElementById('health-score-pill');
const domainNavEl = document.getElementById('domain-nav');
const modeButtons = [...document.querySelectorAll('.mode-switch .mode-btn')];
const btnScan = document.getElementById('btn-scan');
const btnStorm = document.getElementById('btn-storm');
const commandForm = document.getElementById('command-form');
const commandInput = document.getElementById('command-input');
const commandCue = document.getElementById('command-cue');
const searchResultsEl = document.getElementById('search-results');
const synapseFeedEl = document.getElementById('synapse-feed');
const toastEl = document.getElementById('toast');

// Inspector Drawer elements
const inspectorEl = document.getElementById('inspector');
const btnInspectorClose = document.getElementById('btn-inspector-close');
const inspTabs = [...document.querySelectorAll('.insp-tab')];
const paneHealth = document.getElementById('pane-health');
const paneCompiler = document.getElementById('pane-compiler');
const panePeer = document.getElementById('pane-peer');
const paneDomain = document.getElementById('pane-domain');
const peerSummaryEl = document.getElementById('peer-summary');
const peerConclusionsEl = document.getElementById('peer-conclusions');
const reflectOutputEl = document.getElementById('reflect-output');
const btnRunReflect = document.getElementById('btn-run-reflect');
const healthBigScore = document.getElementById('health-big-score');
const healthGrade = document.getElementById('health-grade');
const healthSubmetrics = document.getElementById('health-submetrics');
const decisionsStrip = document.getElementById('decisions-strip');
const lintIssuesEl = document.getElementById('lint-issues');
const btnRefreshLint = document.getElementById('btn-refresh-lint');

const compilerForm = document.getElementById('compiler-form');
const compDomainSel = document.getElementById('comp-domain');
const compQueryInput = document.getElementById('comp-query');
const budgetButtons = [...document.querySelectorAll('.budget-btn')];
const btnCompileCopy = document.getElementById('btn-compile-copy');
const compilerStatsEl = document.getElementById('compiler-stats');
const compilerOutputEl = document.getElementById('compiler-output');

const domainForm = document.getElementById('domain-form');
const domNameInput = document.getElementById('dom-name');
const domShortInput = document.getElementById('dom-short');
const domSummaryInput = document.getElementById('dom-summary');

// Reader Drawer elements
const readerEl = document.getElementById('reader');
const readerPath = document.getElementById('reader-path');
const readerKind = document.getElementById('reader-kind');
const readerDate = document.getElementById('reader-date');
const readerFresh = document.getElementById('reader-fresh');
const readerBody = document.getElementById('reader-body');
const readerEditor = document.getElementById('reader-editor');
const readerLinks = document.getElementById('reader-links');
const readerLinksList = document.getElementById('reader-links-list');
const btnEdit = document.getElementById('btn-edit');
const btnSave = document.getElementById('btn-save');
const btnCancel = document.getElementById('btn-cancel');
const btnClose = document.getElementById('btn-close');

let lang = 'tr';
let userOverrodeLang = false;
let graphData = { config: {}, nodes: [], edges: [], domains: [], health: {}, stats: {} };
let lintData = null;
let currentFilter = 'all';
let currentMode = 'cortex';
let currentBudget = 1400;
let lastCompiledMarkdown = '';
let currentDoc = null;
let isEditing = false;
let searchDebounce = null;
let toastTimer = null;

marked.setOptions({ breaks: true, gfm: true });

function t() {
  return I18N[lang] || I18N.en;
}

function applyLanguage() {
  const L = t();
  document.documentElement.lang = lang;
  langToggle.textContent = lang.toUpperCase();
  document.getElementById('mode-cortex').textContent = L.cortex;
  document.getElementById('mode-orbit').textContent = L.orbit;
  document.getElementById('mode-strata').textContent = L.strata;
  btnScan.textContent = L.scan;
  btnStorm.textContent = L.storm;
  commandInput.placeholder = L.searchPlaceholder;
  document.getElementById('tab-health').textContent = L.healthTab;
  document.getElementById('tab-compiler').textContent = L.compilerTab;
  document.getElementById('tab-domain').textContent = L.domainTab;
  btnInspectorClose.textContent = L.close;
  btnClose.textContent = L.close;
  btnEdit.textContent = L.edit;
  btnSave.textContent = L.save;
  btnCancel.textContent = L.cancel;
  document.getElementById('lbl-links-head').textContent = L.links;
  btnRefreshLint.textContent = L.refresh;
  document.getElementById('lbl-decisions-head').textContent = L.decisionsHead;
  document.getElementById('lbl-issues-head').textContent = L.issuesHead;
  document.getElementById('lbl-compiler-desc').textContent = L.compilerDesc;
  document.getElementById('lbl-comp-domain').textContent = L.domainLabel;
  document.getElementById('lbl-comp-query').textContent = L.queryLabel;
  compQueryInput.placeholder = L.queryPh;
  document.getElementById('lbl-comp-budget').textContent = L.budgetLabel;
  document.getElementById('btn-compile-run').textContent = L.compileRun;
  btnCompileCopy.textContent = L.copy;
  document.getElementById('lbl-domain-desc').textContent = L.domainDesc;
  document.getElementById('lbl-dom-name').textContent = L.domName;
  document.getElementById('lbl-dom-short').textContent = L.domShort;
  document.getElementById('lbl-dom-summary').textContent = L.domSummary;
  document.getElementById('btn-domain-create').textContent = L.domCreate;
  renderHeaderStats();
  renderDomainNav(graphData.domains);
  populateCompilerDomains(graphData.domains);
  if (lintData) renderLintReport(lintData);
}

const scene = new BrainScene(canvasWrap, labelsLayer, {
  onNodeSelect: (node) => openNodeById(node.id),
  onBackgroundClick: () => closeReader(),
  onNodeHover: (node, cx, cy) => renderHoverCard(node, cx, cy),
});

function showToast(msg) {
  toastEl.textContent = msg;
  toastEl.classList.add('is-visible');
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => toastEl.classList.remove('is-visible'), 2400);
}

function layerLabel(node) {
  if (!node) return '';
  const R = t().roles;
  if (node.layer === 'raw') return R.raw;
  if (node.role === 'playbook') return R.playbook;
  if (node.role === 'decisions') return R.decisions;
  if (node.role === 'state') return R.state;
  if (node.layer === 'core' || node.layer === 'system') return R.core;
  return R.compiled;
}

function renderHoverCard(node, cx, cy) {
  if (!node) {
    hoverCard.hidden = true;
    return;
  }
  const L = t();
  const deg = (node.inDegree || 0) + (node.outDegree || 0);
  const dec = node.decisions || {};
  const decParts = [];
  if (dec.active) decParts.push(`${dec.active} ${L.active.toLowerCase()}`);
  if (dec.rejected) decParts.push(`${dec.rejected} ${L.rejected.toLowerCase()}`);
  if (dec.hypothesis) decParts.push(`${dec.hypothesis} ${L.hypothesis.toLowerCase()}`);

  hoverCard.innerHTML = `
    <div class="hover-card-head">
      <span class="hover-card-title"></span>
      <span class="hover-card-role"></span>
    </div>
    <div class="hover-card-path"></div>
    <div class="hover-fresh-row">
      <div class="hover-fresh-bar"><div class="hover-fresh-fill${node.isStale ? ' is-stale' : ''}" style="width:${node.freshnessPct ?? 100}%"></div></div>
      <span class="mono-xs">${node.freshnessPct ?? 100}%</span>
    </div>
    <div class="hover-card-metrics">
      <span>${node.words || 0} ${L.words}</span>
      <span>${deg} ${L.linksShort}</span>
      <span>${node.memoryType || 'world'} · ${Math.round((node.confidence ?? 0.85) * 100)}%</span>
      ${decParts.length ? `<span>${decParts.join(' · ')}</span>` : ''}
      ${node.issueCount ? `<span class="is-warn">${node.issueCount} !</span>` : ''}
    </div>
  `;
  hoverCard.querySelector('.hover-card-title').textContent = node.title;
  hoverCard.querySelector('.hover-card-role').textContent = layerLabel(node);
  hoverCard.querySelector('.hover-card-path').textContent = node.path;

  const pad = 18;
  const maxX = window.innerWidth - 295;
  const maxY = window.innerHeight - 135;
  const x = Math.min(Math.max(pad, cx + 18), maxX);
  const y = Math.min(Math.max(pad, cy + 16), maxY);
  hoverCard.style.transform = `translate3d(${x}px, ${y}px, 0)`;
  hoverCard.hidden = false;
}

function pushSynapseWhisper(ev) {
  const row = document.createElement('div');
  row.className = 'synapse-item';
  const badge = document.createElement('span');
  badge.className = 'syn-badge';
  badge.textContent = ev.source || 'sync';
  row.appendChild(badge);
  row.appendChild(document.createTextNode(ev.summary || ev.action || 'synapse'));
  synapseFeedEl.prepend(row);
  while (synapseFeedEl.children.length > 4) {
    synapseFeedEl.lastChild.remove();
  }
}

function resolveWikilinkTarget(rawTarget) {
  const clean = rawTarget.trim().replace(/\\/g, '/').replace(/\.md$/i, '').toLowerCase();
  const exact = graphData.nodes.find((n) => n.id.toLowerCase() === clean);
  if (exact) return exact;
  return graphData.nodes.find((n) => n.id.split('/').pop().toLowerCase() === clean) || null;
}

function renderMarkdownWithWikilinks(mdBody) {
  const withLinks = mdBody.replace(
    /\[\[([^\]|#]+)(?:#[^\]|]+)?(?:\|([^\]]+))?\]\]/g,
    (_m, target, alias) => {
      const label = (alias || target.split('/').pop()).trim();
      const safeTarget = encodeURIComponent(target.trim());
      return `<a href="#wiki:${safeTarget}" class="wikilink" data-wiki="${safeTarget}">${label}</a>`;
    }
  );
  const withBadges = withLinks.replace(
    /\[(ACTIVE|SUPERSEDED|REJECTED|HYPOTHESIS)\]/gi,
    (_m, tag) => `<span class="dec-badge is-${tag.toLowerCase()}">${tag.toUpperCase()}</span>`
  );
  return marked.parse(withBadges);
}

function renderHeaderStats() {
  const L = t();
  const s = graphData.stats || {};
  const h = graphData.health || {};
  const name = graphData.config?.name || 'brain-os';
  brandReset.textContent = name;
  document.title = `${name} — Brain OS`;

  brandMeta.innerHTML = `<span class="live-dot"></span>${s.totalNodes || 0} ${L.nodesWord} · ${s.domains || 0} ${L.domainsWord} · ${s.rawCount || 0} ${L.rawWord}`;
  const score = h.score ?? 100;
  const warnCnt = (h.summary?.errors || 0) + (h.summary?.warnings || 0);
  healthScorePill.textContent = `${score}% ${L.healthWord}`;
  btnInspector.classList.toggle('has-warn', warnCnt > 0);
}

function renderDomainNav(domains) {
  const L = t();
  domainNavEl.innerHTML = '';
  const items = [
    { id: 'all', label: L.all, stale: false },
    ...(domains || []).map((d) => ({ id: d.id, label: d.short, stale: Boolean(d.stale) })),
    { id: 'raw', label: L.raw, stale: false },
  ];

  for (const item of items) {
    const btn = document.createElement('button');
    btn.className =
      'nav-item' +
      (item.id === currentFilter ? ' is-active' : '') +
      (item.stale ? ' is-stale' : '');
    btn.dataset.filter = item.id;
    btn.textContent = item.label;
    btn.addEventListener('click', () => setFilter(item.id));
    domainNavEl.appendChild(btn);
  }
}

function populateCompilerDomains(domains) {
  const prev = compDomainSel.value;
  compDomainSel.innerHTML = '';
  const optGlobal = document.createElement('option');
  optGlobal.value = '';
  optGlobal.textContent = t().globalScope;
  compDomainSel.appendChild(optGlobal);
  for (const d of domains || []) {
    const opt = document.createElement('option');
    opt.value = d.id;
    opt.textContent = d.label;
    compDomainSel.appendChild(opt);
  }
  if (prev && [...compDomainSel.options].some((o) => o.value === prev)) {
    compDomainSel.value = prev;
  } else if (domains && domains[0]) {
    compDomainSel.value = domains[0].id;
  }
}

async function loadGraph(changedId = null) {
  const res = await fetch('/api/graph', { cache: 'no-store' });
  graphData = await res.json();

  if (!userOverrodeLang && graphData.config?.lang) {
    lang = graphData.config.lang === 'tr' ? 'tr' : 'en';
  }
  applyLanguage();
  scene.setGraph(graphData, changedId);

  if (synapseFeedEl.children.length === 0 && Array.isArray(graphData.recentSynapses)) {
    [...graphData.recentSynapses].reverse().forEach((ev) => pushSynapseWhisper(ev));
  }

  if (currentDoc && !isEditing && (!changedId || changedId === currentDoc.id)) {
    const stillExists = graphData.nodes.find((n) => n.id === currentDoc.id);
    if (stillExists) {
      await openNodeById(currentDoc.id, false);
    }
  }
}

async function loadLintReport() {
  const res = await fetch('/api/lint', { cache: 'no-store' });
  lintData = await res.json();
  renderLintReport(lintData);
}

function renderLintReport(report) {
  const L = t();
  healthBigScore.textContent = String(report.score);
  healthGrade.textContent = report.grade;
  healthSubmetrics.innerHTML = `
    <div>${L.freshness}: ${report.freshnessAvg}%</div>
    <div>${report.summary.errors} err · ${report.summary.warnings} warn · ${report.summary.infos} info</div>
  `;

  const dec = report.decisions || { active: 0, hypothesis: 0, superseded: 0, rejected: 0 };
  decisionsStrip.innerHTML = `
    <div class="dec-cell"><span class="dec-num">${dec.active}</span><span class="dec-tag">${L.active}</span></div>
    <div class="dec-cell"><span class="dec-num">${dec.hypothesis}</span><span class="dec-tag">${L.hypothesis}</span></div>
    <div class="dec-cell"><span class="dec-num">${dec.superseded}</span><span class="dec-tag">${L.superseded}</span></div>
    <div class="dec-cell"><span class="dec-num">${dec.rejected}</span><span class="dec-tag">${L.rejected}</span></div>
  `;

  lintIssuesEl.innerHTML = '';
  if (!report.issues || report.issues.length === 0) {
    lintIssuesEl.innerHTML = `<div class="lint-clean">${L.cleanBrain}</div>`;
    return;
  }

  for (const issue of report.issues) {
    const btn = document.createElement('button');
    btn.type = 'button';
    btn.className = 'lint-row';
    btn.innerHTML = `
      <div class="lint-row-head">
        <span class="lint-sev is-${issue.severity}">${issue.severity}</span>
        <span class="lint-path"></span>
      </div>
      <div class="lint-msg"></div>
    `;
    btn.querySelector('.lint-path').textContent = issue.path;
    btn.querySelector('.lint-msg').textContent = issue.message;
    btn.addEventListener('click', () => {
      if (issue.nodeId) openNodeById(issue.nodeId, true);
    });
    lintIssuesEl.appendChild(btn);
  }
}

function openInspector(tab = 'health') {
  inspectorEl.classList.add('is-open');
  inspectorEl.setAttribute('aria-hidden', 'false');
  document.body.classList.add('inspector-open');
  switchInspectorTab(tab);
  if (tab === 'health') loadLintReport();
}

function closeInspector() {
  inspectorEl.classList.remove('is-open');
  inspectorEl.setAttribute('aria-hidden', 'true');
  document.body.classList.remove('inspector-open');
}

function switchInspectorTab(tab) {
  inspTabs.forEach((b) => b.classList.toggle('is-active', b.dataset.tab === tab));
  paneHealth.hidden = tab !== 'health';
  paneCompiler.hidden = tab !== 'compiler';
  panePeer.hidden = tab !== 'peer';
  paneDomain.hidden = tab !== 'domain';
  if (tab === 'health') loadLintReport();
  if (tab === 'peer') loadPeerPanel(false);
}

async function loadPeerPanel(applyReflect = false) {
  if (!peerSummaryEl || !peerConclusionsEl) return;
  try {
    const pRes = await fetch('/api/peer?peer=user', { cache: 'no-store' });
    if (pRes.ok) {
      const p = await pRes.json();
      peerSummaryEl.textContent = p.summary || '';
      peerConclusionsEl.innerHTML = '';
      if (!p.conclusions || p.conclusions.length === 0) {
        const empty = document.createElement('div');
        empty.className = 'insp-desc';
        empty.textContent = 'Henüz çıkarım yok.';
        peerConclusionsEl.appendChild(empty);
      } else {
        for (const c of p.conclusions) {
          const row = document.createElement('div');
          row.className = 'lint-issue';
          row.textContent = `[${c.category} · ${Math.round((c.confidence ?? 0.85) * 100)}%] ${c.statement}`;
          peerConclusionsEl.appendChild(row);
        }
      }
    }
    const rRes = await fetch(`/api/reflect?peer=user&apply=${applyReflect ? 'true' : 'false'}`, {
      method: applyReflect ? 'POST' : 'GET',
      cache: 'no-store',
    });
    if (rRes.ok && reflectOutputEl) {
      const r = await rRes.json();
      reflectOutputEl.innerHTML = '';
      const head = document.createElement('div');
      head.className = 'lint-issue';
      head.textContent = `Kümeler: ${r.clustersFound} · Taslak: ${r.draftsWritten} · Çıkarım: ${r.conclusionsSynthesized} · Çelişki: ${(r.contradictions || []).length}`;
      reflectOutputEl.appendChild(head);
      for (const al of r.contradictions || []) {
        const warn = document.createElement('div');
        warn.className = 'lint-issue is-warn';
        warn.textContent = `! [${al.domain}] ${al.nodeA} <-> ${al.nodeB}: ${al.reason}`;
        reflectOutputEl.appendChild(warn);
      }
    }
  } catch (_) {}
}

async function openNodeById(nodeId, fly = true) {
  const node = graphData.nodes.find((n) => n.id === nodeId);
  if (!node) return;

  const res = await fetch(`/api/file?path=${encodeURIComponent(node.path)}`, { cache: 'no-store' });
  if (!res.ok) return;
  const doc = await res.json();
  currentDoc = { ...doc, node };
  isEditing = false;

  readerPath.textContent = doc.path;
  readerKind.textContent = `${layerLabel(node)} · ${node.memoryType || 'world'} · ${Math.round((node.confidence ?? 0.85) * 100)}%`;
  readerDate.textContent = doc.updated || '';
  readerFresh.textContent = `${node.freshnessPct ?? 100}%`;
  readerFresh.classList.toggle('is-stale', Boolean(node.isStale));
  readerBody.innerHTML = renderMarkdownWithWikilinks(doc.body || '');
  readerEditor.value = doc.raw || '';

  setEditMode(false);
  renderConnectedLinks(node);

  readerEl.classList.add('is-open');
  readerEl.setAttribute('aria-hidden', 'false');
  document.body.classList.add('reader-open');
  scene.selectNode(node.id, fly);
}

function renderConnectedLinks(node) {
  const connected = [];
  const seen = new Set();
  for (const e of graphData.edges) {
    let otherId = null;
    if (e.source === node.id) otherId = e.target;
    else if (e.target === node.id) otherId = e.source;
    if (!otherId || seen.has(otherId)) continue;
    seen.add(otherId);
    connected.push({ id: otherId, relation: e.relation || null, kind: e.kind });
  }

  readerLinksList.innerHTML = '';
  if (connected.length === 0) {
    readerLinks.hidden = true;
    return;
  }

  readerLinks.hidden = false;
  for (const c of connected) {
    const target = graphData.nodes.find((n) => n.id === c.id);
    if (!target) continue;
    const btn = document.createElement('button');
    btn.className = 'link-chip' + (c.kind === 'typed' || c.kind === 'synergy' ? ' is-typed' : '');
    btn.textContent = c.relation ? `${c.relation} · ${target.title}` : target.title;
    btn.addEventListener('click', () => openNodeById(target.id));
    readerLinksList.appendChild(btn);
  }
}

function setEditMode(editing) {
  isEditing = editing;
  readerBody.hidden = editing;
  readerEditor.hidden = !editing;
  btnEdit.hidden = editing;
  btnSave.hidden = !editing;
  btnCancel.hidden = !editing;
  if (editing) readerEditor.focus();
}

async function saveCurrentDoc() {
  if (!currentDoc) return;
  const res = await fetch('/api/file', {
    method: 'PUT',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({
      path: currentDoc.path,
      raw: readerEditor.value,
      expectedSha256: currentDoc.sha256 || null,
    }),
  });
  if (res.ok) {
    setEditMode(false);
    await loadGraph(currentDoc.id);
    await openNodeById(currentDoc.id, false);
    showToast(t().saved);
  } else if (res.status === 409) {
    showToast('SHA-256 Conflict: file changed externally');
  } else {
    showToast(t().saveErr);
  }
}

async function sendFeedback(rating) {
  if (!currentDoc) return;
  const res = await fetch('/api/feedback', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ path: currentDoc.path, rating }),
  });
  if (res.ok) {
    const d = await res.json();
    showToast(`Feedback (${rating}) · ${d.feedbackScore}x`);
  }
}

document.getElementById('btn-fb-ok')?.addEventListener('click', () => sendFeedback('ok'));
document.getElementById('btn-fb-stale')?.addEventListener('click', () => sendFeedback('stale'));
document.getElementById('btn-fb-wrong')?.addEventListener('click', () => sendFeedback('wrong'));

function closeReader() {
  if (isEditing) setEditMode(false);
  currentDoc = null;
  readerEl.classList.remove('is-open');
  readerEl.setAttribute('aria-hidden', 'true');
  document.body.classList.remove('reader-open');
  scene.selectNode(null, false);
}

function setFilter(filter) {
  currentFilter = filter;
  domainNavEl.querySelectorAll('.nav-item').forEach((btn) => {
    btn.classList.toggle('is-active', btn.dataset.filter === filter);
  });
  scene.setFilter(filter);
}

function setMode(mode) {
  currentMode = mode;
  modeButtons.forEach((b) => b.classList.toggle('is-active', b.dataset.mode === mode));
  scene.setMode(mode);
}

function cycleMode() {
  const order = ['cortex', 'orbit', 'strata'];
  const next = order[(order.indexOf(currentMode) + 1) % order.length];
  setMode(next);
}

modeButtons.forEach((btn) => {
  btn.addEventListener('click', () => setMode(btn.dataset.mode));
});

btnScan.addEventListener('click', () => {
  const on = scene.toggleScan();
  btnScan.classList.toggle('is-active', on);
});

btnStorm.addEventListener('click', () => {
  scene.triggerSynapticCascade([]);
  pushSynapseWhisper({ source: 'pulse', summary: lang === 'tr' ? 'Kortikal sinaps dalgası ateşlendi' : 'Cortical synapse cascade fired' });
});

langToggle.addEventListener('click', () => {
  userOverrodeLang = true;
  lang = lang === 'tr' ? 'en' : 'tr';
  applyLanguage();
});

btnInspector.addEventListener('click', () => {
  if (inspectorEl.classList.contains('is-open')) closeInspector();
  else openInspector('health');
});

btnInspectorClose.addEventListener('click', closeInspector);
inspTabs.forEach((tabBtn) => {
  tabBtn.addEventListener('click', () => switchInspectorTab(tabBtn.dataset.tab));
});
btnRefreshLint.addEventListener('click', loadLintReport);
if (btnRunReflect) {
  btnRunReflect.addEventListener('click', () => loadPeerPanel(true));
}

budgetButtons.forEach((btn) => {
  btn.addEventListener('click', () => {
    currentBudget = Number(btn.dataset.budget);
    budgetButtons.forEach((b) => b.classList.toggle('is-active', b === btn));
  });
});

compilerForm.addEventListener('submit', async (e) => {
  e.preventDefault();
  const domain = compDomainSel.value;
  const q = compQueryInput.value.trim();
  const url = `/api/context?domain=${encodeURIComponent(domain)}&q=${encodeURIComponent(q)}&maxTokens=${currentBudget}`;
  const res = await fetch(url, { cache: 'no-store' });
  const data = await res.json();
  lastCompiledMarkdown = data.markdown || '';
  compilerStatsEl.textContent = `${data.usedTokens} / ${data.maxTokens} tok · ${data.includedNodes.length} ${t().nodesWord} · ${data.includedSections.length} sec · ${data.elapsedMs}ms`;
  compilerStatsEl.hidden = false;
  compilerOutputEl.textContent = lastCompiledMarkdown;
  compilerOutputEl.hidden = false;
  btnCompileCopy.hidden = false;
  if (data.includedNodes?.length) {
    scene.triggerSynapticCascade(data.includedNodes);
  }
});

btnCompileCopy.addEventListener('click', async () => {
  if (!lastCompiledMarkdown) return;
  try {
    await navigator.clipboard.writeText(lastCompiledMarkdown);
    showToast(t().copied);
  } catch {
    showToast('Copy unavailable');
  }
});

domainForm.addEventListener('submit', async (e) => {
  e.preventDefault();
  const name = domNameInput.value.trim();
  if (!name) return;
  const res = await fetch('/api/domain', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({
      name,
      short: domShortInput.value.trim(),
      summary: domSummaryInput.value.trim(),
    }),
  });
  const data = await res.json();
  if (res.ok) {
    domNameInput.value = '';
    domShortInput.value = '';
    domSummaryInput.value = '';
    closeInspector();
    await loadGraph(data.stateId);
    showToast(t().domainCreated(data.label));
    openNodeById(data.stateId, true);
  } else {
    showToast(data.error || 'Error');
  }
});

readerBody.addEventListener('click', (e) => {
  const link = e.target.closest('a.wikilink');
  if (!link) return;
  e.preventDefault();
  const targetStr = decodeURIComponent(link.dataset.wiki || '');
  const resolved = resolveWikilinkTarget(targetStr);
  if (resolved) openNodeById(resolved.id);
  else showToast(`Not found: ${targetStr}`);
});

btnEdit.addEventListener('click', () => setEditMode(true));
btnCancel.addEventListener('click', () => {
  if (currentDoc) readerEditor.value = currentDoc.raw || '';
  setEditMode(false);
});
btnSave.addEventListener('click', saveCurrentDoc);
btnClose.addEventListener('click', closeReader);

brandReset.addEventListener('click', () => {
  closeReader();
  closeInspector();
  clearSearch();
  setFilter('all');
});

function clearSearch() {
  commandInput.value = '';
  searchResultsEl.hidden = true;
  searchResultsEl.innerHTML = '';
  commandCue.textContent = '/';
  commandCue.classList.remove('is-capture');
  scene.setSearchMatches(null);
}

async function runSearch(q) {
  const res = await fetch(`/api/search?q=${encodeURIComponent(q)}`, { cache: 'no-store' });
  const data = await res.json();
  const hits = data.hits || [];

  scene.setSearchMatches(hits.map((h) => h.id));
  searchResultsEl.innerHTML = '';

  if (hits.length === 0) {
    searchResultsEl.innerHTML = `<div class="search-empty">${t().noMatch(q)}</div>`;
    searchResultsEl.hidden = false;
    return;
  }

  for (const hit of hits) {
    const btn = document.createElement('button');
    btn.type = 'button';
    btn.className = 'search-hit';
    btn.innerHTML = `
      <div class="search-hit-head">
        <span class="search-hit-title"></span>
        <span class="search-hit-meta">
          <span class="search-hit-score"></span>
          <span class="search-hit-path"></span>
        </span>
      </div>
      <div class="search-hit-snippet"></div>
    `;
    btn.querySelector('.search-hit-title').textContent = hit.title;
    btn.querySelector('.search-hit-score').textContent = hit.viaGraph
      ? t().viaGraph
      : `${hit.score}`;
    btn.querySelector('.search-hit-path').textContent = hit.path;
    btn.querySelector('.search-hit-snippet').textContent = hit.snippet;
    btn.addEventListener('click', () => {
      clearSearch();
      openNodeById(hit.id);
    });
    searchResultsEl.appendChild(btn);
  }
  searchResultsEl.hidden = false;
}

async function submitCapture(rawText) {
  const res = await fetch('/api/capture', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ text: rawText, domain: currentFilter }),
  });
  if (res.ok) {
    const data = await res.json();
    clearSearch();
    await loadGraph(data.id);
    showToast(t().captured);
    openNodeById(data.id);
  } else {
    showToast(t().captureErr);
  }
}

commandInput.addEventListener('input', () => {
  const val = commandInput.value;
  clearTimeout(searchDebounce);

  if (!val.trim()) {
    searchResultsEl.hidden = true;
    commandCue.textContent = '/';
    commandCue.classList.remove('is-capture');
    scene.setSearchMatches(null);
    return;
  }

  if (val.trimStart().startsWith('+')) {
    searchResultsEl.hidden = true;
    scene.setSearchMatches(null);
    commandCue.textContent = t().captureCue;
    commandCue.classList.add('is-capture');
    return;
  }

  commandCue.textContent = 'Esc';
  commandCue.classList.remove('is-capture');
  searchDebounce = setTimeout(() => runSearch(val.trim()), 110);
});

commandCue.addEventListener('click', () => {
  if (commandCue.classList.contains('is-capture')) {
    commandForm.requestSubmit();
  }
});

commandForm.addEventListener('submit', async (e) => {
  e.preventDefault();
  const val = commandInput.value.trim();
  if (!val) return;

  if (val.startsWith('+')) {
    const note = val.slice(1).trim();
    if (note) await submitCapture(note);
    return;
  }

  const firstHit = searchResultsEl.querySelector('.search-hit');
  if (firstHit) firstHit.click();
});

window.addEventListener('keydown', (e) => {
  if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 's' && isEditing) {
    e.preventDefault();
    saveCurrentDoc();
    return;
  }

  const tag = document.activeElement?.tagName;
  const inInput = tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT';

  if (e.key === 'Escape') {
    if (document.activeElement === commandInput && commandInput.value) {
      clearSearch();
      commandInput.blur();
    } else if (isEditing) {
      setEditMode(false);
    } else if (currentDoc) {
      closeReader();
    } else if (inspectorEl.classList.contains('is-open')) {
      closeInspector();
    } else {
      clearSearch();
    }
    return;
  }

  if (inInput) return;

  if (e.key === '/') {
    e.preventDefault();
    commandInput.focus();
  } else if (e.key === ' ') {
    e.preventDefault();
    btnStorm.click();
  } else if (e.key.toLowerCase() === 'm') {
    cycleMode();
  } else if (e.key.toLowerCase() === 't') {
    btnScan.click();
  } else if (e.key.toLowerCase() === 'h') {
    btnInspector.click();
  } else if (e.key === '0') {
    setFilter('all');
  } else if (e.key >= '1' && e.key <= '9') {
    const idx = Number(e.key) - 1;
    if (graphData.domains && graphData.domains[idx]) {
      setFilter(graphData.domains[idx].id);
    } else if (idx === (graphData.domains?.length || 0)) {
      setFilter('raw');
    }
  }
});

function connectLiveSync() {
  const es = new EventSource('/api/events');
  es.addEventListener('brain-updated', (ev) => {
    try {
      const payload = JSON.parse(ev.data || '{}');
      loadGraph(payload.changedId || null);
    } catch {
      loadGraph();
    }
  });
  es.addEventListener('synapse-fire', (ev) => {
    try {
      const payload = JSON.parse(ev.data || '{}');
      pushSynapseWhisper(payload);
      if (Array.isArray(payload.nodeIds) && payload.nodeIds.length > 0) {
        scene.triggerSynapticCascade(payload.nodeIds);
      } else {
        scene.triggerSynapticCascade([]);
      }
    } catch {
      // ignore malformed event
    }
  });
}

await loadGraph();
connectLiveSync();
