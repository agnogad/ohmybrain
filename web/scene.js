import * as THREE from 'three';
import { OrbitControls } from 'three/addons/controls/OrbitControls.js';
import { EffectComposer } from 'three/addons/postprocessing/EffectComposer.js';
import { RenderPass } from 'three/addons/postprocessing/RenderPass.js';
import { UnrealBloomPass } from 'three/addons/postprocessing/UnrealBloomPass.js';
import { OutputPass } from 'three/addons/postprocessing/OutputPass.js';

// 12 anatomically balanced cortical lobe anchors (works dynamically for ANY user domains 01..12+)
const DYNAMIC_LOBE_SLOTS = [
  new THREE.Vector3(2.35, 1.35, 3.85),   // 01 Right Prefrontal
  new THREE.Vector3(-3.35, 0.25, 0.75),  // 02 Left Temporal
  new THREE.Vector3(3.15, 1.85, -1.35),  // 03 Right Parietal
  new THREE.Vector3(-2.35, 0.85, -4.15), // 04 Left Occipital
  new THREE.Vector3(2.05, 3.05, -2.55),  // 05 Right Dorsal
  new THREE.Vector3(-2.25, 1.75, 3.75),  // 06 Left Frontal
  new THREE.Vector3(3.25, 0.15, 1.15),   // 07 Right Temporal / Insular
  new THREE.Vector3(-2.75, 2.75, -1.15), // 08 Left Parietal
  new THREE.Vector3(2.15, 0.75, -4.05),  // 09 Right Occipital
  new THREE.Vector3(-1.85, 3.15, 1.55),  // 10 Left Motor
  new THREE.Vector3(1.75, 3.25, 1.45),   // 11 Right Motor
  new THREE.Vector3(-2.85, 0.35, -2.25), // 12 Left Association
];

const CORE_CORTEX_POS = new THREE.Vector3(0, 1.35, 0.1);
const RAW_CORTEX_POS = new THREE.Vector3(0, -5.4, -1.35);

// Keep any cortical node or internal axon control point strictly inside the anatomical brain envelope
function clampInsideCortex(v, maxScale = 0.82) {
  const rx = 4.65;
  const ry = 3.95;
  const rz = 6.75;
  const cy = 1.4;
  const dx = v.x / rx;
  const dy = (v.y - cy) / ry;
  const dz = v.z / rz;
  const norm = Math.sqrt(dx * dx + dy * dy + dz * dz);
  if (norm > maxScale) {
    const k = maxScale / norm;
    v.x = dx * k * rx;
    v.y = cy + dy * k * ry;
    v.z = dz * k * rz;
  }
  return v;
}

function brainstemCenterAtY(y) {
  const t = Math.max(0, Math.min(1, (-1.6 - y) / 10.0));
  return new THREE.Vector3(
    Math.sin(t * Math.PI * 2.0) * 0.18,
    y,
    -1.45 + Math.sin(t * Math.PI * 1.1) * 0.75 - t * 0.85
  );
}

const COLOR_ALABASTER = new THREE.Color('#f6f3ec');
const COLOR_PARCHMENT = new THREE.Color('#d8c7a8');
const COLOR_SILVER = new THREE.Color('#c2bdb4');
const COLOR_RAW = new THREE.Color('#aa9a82');
const COLOR_AMBER = new THREE.Color('#d8a664');
const COLOR_RUST = new THREE.Color('#cc775e');

function hash(str) {
  let h = 2166136261;
  for (let i = 0; i < str.length; i++) {
    h ^= str.charCodeAt(i);
    h = Math.imul(h, 16777619);
  }
  return (h >>> 0) / 4294967295;
}

function randSeed(i, salt) {
  const x = Math.sin(i * 127.1 + salt * 311.7) * 43758.5453123;
  return x - Math.floor(x);
}

// 3D folded cortical gyri/sulci ridge function — returns ridge intensity in [0, 1]
function corticalGyrus(x, y, z) {
  const w1 = Math.sin(x * 1.45 + Math.sin(z * 1.15) * 1.35) * Math.cos(y * 1.55 + Math.sin(x * 1.25));
  const w2 = Math.sin(z * 1.85 - Math.cos(y * 1.4) * 1.2) * Math.cos(x * 1.35 + y * 0.9);
  const w3 = Math.sin((x + y + z) * 2.15) * 0.35;
  const combined = w1 * 0.52 + w2 * 0.36 + w3 * 0.12;
  return Math.pow(Math.max(0, 1.0 - Math.abs(combined) * 1.15), 0.72);
}

function sampleCerebralHemisphere(i, hemi) {
  const u = randSeed(i, 1.13);
  const v = randSeed(i, 2.71);
  const theta = u * Math.PI * 2;
  const phi = Math.acos(2 * v - 1);

  const sx = Math.sin(phi) * Math.cos(theta);
  const sy = Math.cos(phi);
  const sz = Math.sin(phi) * Math.sin(theta);

  let x = Math.abs(sx) * 5.65;
  let y = sy * 4.95;
  let z = sz * 8.15;

  // Longitudinal medial fissure cleft
  const medial = Math.exp(-x * 1.1);
  y -= medial * 0.85 * Math.max(0, sy);
  x = 0.28 + x * 0.96;

  // Frontal taper (+z)
  if (z > 0) {
    const f = z / 8.15;
    x *= 1.0 - f * 0.24;
    y *= 1.0 - f * 0.18;
    y -= f * f * 0.65;
  }

  // Occipital taper & gentle upward arch (-z)
  if (z < 0) {
    const b = -z / 8.15;
    x *= 1.0 - b * 0.2;
    y += b * 0.55;
  }

  // Temporal lobe lateral bulge
  const tempMask = Math.exp(-Math.pow((z - 0.5) / 3.2, 2)) * Math.exp(-Math.pow((y + 1.6) / 2.2, 2));
  x += tempMask * 1.15;
  y -= tempMask * 0.75;

  // Inferior arch for brainstem & cerebellum
  if (y < -1.2) {
    const baseMask = Math.exp(-Math.pow((z + 1.4) / 3.8, 2));
    y += baseMask * 1.35 * Math.min(1, (-y - 1.2) / 3.5);
  }

  x *= hemi;
  y += 1.45;

  const gyrus = corticalGyrus(x, y, z);
  const normal = new THREE.Vector3(x * 0.85, (y - 1.2) * 1.0, z * 0.65).normalize();
  const disp = (gyrus - 0.45) * 0.54;
  const depthJitter = (randSeed(i, 5.9) - 0.5) * 0.24;

  const pos = new THREE.Vector3(
    x + normal.x * (disp + depthJitter),
    y + normal.y * (disp + depthJitter),
    z + normal.z * (disp + depthJitter)
  );

  return { pos, ridge: gyrus, kind: 0 };
}

function sampleCerebellum(i) {
  const hemi = i % 2 === 0 ? 1 : -1;
  const u = randSeed(i, 8.3);
  const v = randSeed(i, 9.7);
  const theta = u * Math.PI * 2;
  const phi = Math.acos(2 * v - 1);

  const sx = Math.abs(Math.sin(phi) * Math.cos(theta));
  const sy = Math.cos(phi);
  const sz = Math.sin(phi) * Math.sin(theta);

  const x = (0.35 + sx * 3.55) * hemi;
  const y = -2.85 + sy * 1.85;
  const z = -5.15 + sz * 2.55;

  const folia = 0.5 + 0.5 * Math.sin(y * 10.5 + Math.abs(x) * 0.65);
  const pos = new THREE.Vector3(x, y + (folia - 0.5) * 0.14, z + (folia - 0.5) * 0.16);
  return { pos, ridge: 0.25 + folia * 0.68, kind: 1 };
}

function sampleBrainstem(i) {
  const t = randSeed(i, 13.1);
  const y = -1.6 - t * 10.0;
  const angle = randSeed(i, 14.7) * Math.PI * 2;
  const ponsBulge = Math.exp(-Math.pow((t - 0.22) / 0.14, 2)) * 0.72;
  const baseR = 1.25 * (1.0 - t * 0.52) + ponsBulge;
  const shell = 0.78 + randSeed(i, 15.3) * 0.24;

  const zCenter = -1.45 + Math.sin(t * Math.PI * 1.1) * 0.75 - t * 0.85;
  const xCenter = Math.sin(t * Math.PI * 2.0) * 0.18;

  const x = xCenter + Math.cos(angle) * baseR * shell;
  const z = zCenter + Math.sin(angle) * baseR * shell * 0.92;
  const verticalRib = 0.45 + 0.55 * Math.pow(Math.abs(Math.cos(angle * 4.0 + t * 4.0)), 1.6);

  return { pos: new THREE.Vector3(x, y, z), ridge: (0.42 + verticalRib * 0.58) * (1.0 - t * 0.22), kind: 2 };
}

function sampleCallosum(i) {
  const t = (randSeed(i, 19.3) - 0.5) * 2.0;
  const s = (randSeed(i, 21.1) - 0.5) * 2.0;
  const z = t * 4.0;
  const y = 1.85 - t * t * 1.45 + (randSeed(i, 22.9) - 0.5) * 0.55;
  const x = s * (1.6 + (1 - Math.abs(t)) * 1.3);
  return { pos: new THREE.Vector3(x, y, z), ridge: 0.78, kind: 3 };
}

// Mode 2: Sweeping Celestial Orbital Astrolabe target
function computeAstrolabeTarget(i, total, kind) {
  if (kind === 2) {
    const t = randSeed(i, 31.1);
    const y = -11.5 + t * 23.0;
    const a = t * Math.PI * 10.0 + (i % 2) * Math.PI;
    const r = 0.35 + Math.sin(t * Math.PI) * 0.95;
    return new THREE.Vector3(Math.cos(a) * r, y, Math.sin(a) * r);
  }
  if (kind === 1) {
    const a = (i / 1250) * Math.PI * 2;
    const r = 7.6 + (randSeed(i, 33.4) - 0.5) * 0.55;
    const v = new THREE.Vector3(Math.cos(a) * r, Math.sin(a) * r, (randSeed(i, 34.2) - 0.5) * 0.35);
    v.applyEuler(new THREE.Euler(Math.PI * 0.38, 0.42, 0.15));
    return v;
  }
  const ringChoice = i % 5;
  const radii = [5.2, 9.6, 13.8, 17.5, 21.2];
  const baseR = radii[ringChoice];
  const spread = ringChoice === 4 ? 2.4 : 0.75;
  const r = baseR + (randSeed(i, 37.7) - 0.5) * spread;
  const angle = (i / total) * Math.PI * 2 * 7.0 + randSeed(i, 38.9) * 0.8;
  const thickness = (randSeed(i, 39.5) - 0.5) * (0.45 + ringChoice * 0.22);

  const v = new THREE.Vector3(Math.cos(angle) * r, thickness, Math.sin(angle) * r);
  v.applyEuler(new THREE.Euler(0.24, 0, -0.14));
  return v;
}

// Mode 3: Volumetric Architectural Memory Strata (Core Top / Compiled Middle / Raw Vault Bottom)
function computeStrataTarget(i, total, kind) {
  const angle = randSeed(i, 71.3) * Math.PI * 2;
  const radialNoise = randSeed(i, 73.7);

  if (kind === 3 || (kind === 0 && i % 5 === 0)) {
    // Upper Stratum (Core Constitution & Spine) y = +6.4
    const ring = radialNoise < 0.45 ? 3.8 + (radialNoise / 0.45) * 1.4 : 6.2 + (radialNoise - 0.45) * 3.2;
    const y = 6.4 + (randSeed(i, 75.1) - 0.5) * 0.26;
    return new THREE.Vector3(Math.cos(angle) * ring, y, Math.sin(angle) * ring);
  }
  if (kind === 2 || kind === 1) {
    // Lower Stratum (Immutable MindCorpus Raw Vault) y = -6.4
    const ring = 4.2 + Math.sqrt(radialNoise) * 7.8;
    const y = -6.4 + (randSeed(i, 77.9) - 0.5) * 0.28;
    return new THREE.Vector3(Math.cos(angle) * ring, y, Math.sin(angle) * ring);
  }
  // Middle Stratum (Compiled Domain Constellations) y = 0.0
  const quantizedRing = i % 3 === 0 ? 8.8 : i % 3 === 1 ? 12.6 : 15.8;
  const r = quantizedRing + (radialNoise - 0.5) * 1.65;
  const y = (randSeed(i, 79.3) - 0.5) * 0.34;
  return new THREE.Vector3(Math.cos(angle) * r, y, Math.sin(angle) * r);
}

export class BrainScene {
  constructor(container, labelsContainer, callbacks) {
    this.container = container;
    this.labelsContainer = labelsContainer;
    this.callbacks = callbacks;

    this.nodes = [];
    this.edges = [];
    this.domainList = [];
    this.cortexCenters = new Map();
    this.orbitCenters = new Map();
    this.strataCenters = new Map();
    this.edgeLines = [];
    this.sparkPoints = null;
    this.sparkMeta = [];
    this.issueRings = [];
    this.nodePoints = null;
    this.nodeUniforms = null;
    this.nodeMap = new Map();
    this.neighbors = new Map();
    this.labelEls = new Map();

    // 3-way spatial morphology weights: x=cortex, y=orbit, z=strata
    this.mode = 'cortex';
    this.weights = new THREE.Vector3(1, 0, 0);
    this.targetWeights = new THREE.Vector3(1, 0, 0);

    this.activeFilter = 'all';
    this.searchMatchIds = null;
    this.hoveredId = null;
    this.selectedId = null;

    // 4-slot concurrent synaptic wave ring buffer
    this.waveOrigins = [
      new THREE.Vector3(0, -6.0, -1.5),
      new THREE.Vector3(0, 1.5, 0),
      new THREE.Vector3(0, 1.5, 0),
      new THREE.Vector3(0, 1.5, 0),
    ];
    this.waveStarts = [0.2, -20, -20, -20];
    this.waveCursor = 0;
    this.nextAmbientWave = 7.5;
    this.cascadeTimers = [];

    // Volumetric MRI Axial Scan beam state (runs 1 graceful intro sweep on startup!)
    this.scanContinuous = false;
    this.introScanDone = false;
    this.scanY = -11.5;
    this.scanDir = 1;
    this.scanActive = 0;

    this.pulseStart = -10;
    this.clock = new THREE.Clock();
    this.raycaster = new THREE.Raycaster();
    this.pointer = new THREE.Vector2(-9, -9);
    this.mouse3D = new THREE.Vector3(999, 999, 999);
    this.mouseActive = 0;
    this.mouseActiveTarget = 0;
    this.mousePlane = new THREE.Plane(new THREE.Vector3(0, 0, 1), 0);
    this.pointerDownPos = { x: 0, y: 0 };
    this.isPointerMoved = false;

    this.camAnim = null;
    this.cortexCamPos = new THREE.Vector3(16.8, 5.2, 22.4);
    this.cortexTarget = new THREE.Vector3(0, -0.55, -0.2);
    this.orbitCamPos = new THREE.Vector3(0, 13.8, 32.5);
    this.orbitTarget = new THREE.Vector3(0, 0, 0);
    this.strataCamPos = new THREE.Vector3(21.5, 9.8, 26.5);
    this.strataTarget = new THREE.Vector3(0, 0, 0);

    this.initRenderer();
    this.initCortexSculpture();
    this.initGraphGroups();
    this.bindEvents();
    this.animate();
  }

  initRenderer() {
    this.scene = new THREE.Scene();
    this.scene.background = new THREE.Color('#000000');
    this.scene.fog = new THREE.FogExp2(0x000000, 0.0085);

    const w = this.container.clientWidth || window.innerWidth;
    const h = this.container.clientHeight || window.innerHeight;

    this.camera = new THREE.PerspectiveCamera(42, w / h, 0.1, 280);
    this.camera.position.copy(this.cortexCamPos);

    this.renderer = new THREE.WebGLRenderer({
      antialias: true,
      alpha: false,
      powerPreference: 'high-performance',
    });
    this.renderer.setSize(w, h);
    this.renderer.setPixelRatio(Math.min(window.devicePixelRatio, 2));
    this.renderer.setClearColor(0x000000, 1);
    this.renderer.toneMapping = THREE.ACESFilmicToneMapping;
    this.renderer.toneMappingExposure = 1.06;
    this.container.appendChild(this.renderer.domElement);

    // Subtle museum-grade silverpoint bloom (pure black stays #000, hot waves/sparks halo delicately)
    this.composer = new EffectComposer(this.renderer);
    this.composer.addPass(new RenderPass(this.scene, this.camera));
    this.bloomPass = new UnrealBloomPass(new THREE.Vector2(w, h), 0.34, 0.55, 0.66);
    this.composer.addPass(this.bloomPass);
    this.composer.addPass(new OutputPass());

    this.controls = new OrbitControls(this.camera, this.renderer.domElement);
    this.controls.enableDamping = true;
    this.controls.dampingFactor = 0.05;
    this.controls.rotateSpeed = 0.52;
    this.controls.zoomSpeed = 0.72;
    this.controls.panSpeed = 0.45;
    this.controls.minDistance = 8.5;
    this.controls.maxDistance = 72;
    this.controls.target.copy(this.cortexTarget);
    this.controls.autoRotate = true;
    this.controls.autoRotateSpeed = 0.28;

    this.controls.addEventListener('start', () => {
      this.camAnim = null;
    });
  }

  initCortexSculpture() {
    this.sculptureGroup = new THREE.Group();
    this.scene.add(this.sculptureGroup);

    const HEMI_COUNT = 4200; // x2 = 8400 cerebral cortex particles
    const CEREBELLUM_COUNT = 1250;
    const STEM_COUNT = 1150;
    const CALLOSUM_COUNT = 400;
    const TOTAL = HEMI_COUNT * 2 + CEREBELLUM_COUNT + STEM_COUNT + CALLOSUM_COUNT;

    const cortexPos = new Float32Array(TOTAL * 3);
    const orbitPos = new Float32Array(TOTAL * 3);
    const strataPos = new Float32Array(TOTAL * 3);
    const ridges = new Float32Array(TOTAL);
    const sizes = new Float32Array(TOTAL);
    const phases = new Float32Array(TOTAL);

    const ridgeCrests = [];

    let idx = 0;
    const pushParticle = (sample) => {
      const orbitT = computeAstrolabeTarget(idx, TOTAL, sample.kind);
      const strataT = computeStrataTarget(idx, TOTAL, sample.kind);

      cortexPos[idx * 3] = sample.pos.x;
      cortexPos[idx * 3 + 1] = sample.pos.y;
      cortexPos[idx * 3 + 2] = sample.pos.z;

      orbitPos[idx * 3] = orbitT.x;
      orbitPos[idx * 3 + 1] = orbitT.y;
      orbitPos[idx * 3 + 2] = orbitT.z;

      strataPos[idx * 3] = strataT.x;
      strataPos[idx * 3 + 1] = strataT.y;
      strataPos[idx * 3 + 2] = strataT.z;

      ridges[idx] = sample.ridge;
      sizes[idx] = 1.55 + sample.ridge * 2.15 + randSeed(idx, 43.1) * 0.8;
      phases[idx] = randSeed(idx, 47.7) * Math.PI * 2;

      if (sample.kind === 0 && sample.ridge > 0.72 && ridgeCrests.length < 1300 && idx % 4 === 0) {
        ridgeCrests.push({ c: sample.pos, o: orbitT, s: strataT });
      }
      idx++;
    };

    for (let i = 0; i < HEMI_COUNT; i++) pushParticle(sampleCerebralHemisphere(i, -1));
    for (let i = 0; i < HEMI_COUNT; i++) pushParticle(sampleCerebralHemisphere(i + 5000, 1));
    for (let i = 0; i < CEREBELLUM_COUNT; i++) pushParticle(sampleCerebellum(i));
    for (let i = 0; i < STEM_COUNT; i++) pushParticle(sampleBrainstem(i));
    for (let i = 0; i < CALLOSUM_COUNT; i++) pushParticle(sampleCallosum(i));

    const geom = new THREE.BufferGeometry();
    geom.setAttribute('position', new THREE.BufferAttribute(cortexPos, 3));
    geom.setAttribute('aOrbitPos', new THREE.BufferAttribute(orbitPos, 3));
    geom.setAttribute('aStrataPos', new THREE.BufferAttribute(strataPos, 3));
    geom.setAttribute('aRidge', new THREE.BufferAttribute(ridges, 1));
    geom.setAttribute('aSize', new THREE.BufferAttribute(sizes, 1));
    geom.setAttribute('aPhase', new THREE.BufferAttribute(phases, 1));

    this.cortexUniforms = {
      uTime: { value: 0 },
      uWeights: { value: this.weights.clone() },
      uPixelRatio: { value: Math.min(window.devicePixelRatio, 2) },
      uMouse3D: { value: new THREE.Vector3(999, 999, 999) },
      uMouseActive: { value: 0 },
      uWaveOrigins: { value: this.waveOrigins.map((v) => v.clone()) },
      uWaveAges: { value: [10, 10, 10, 10] },
      uFocusPos: { value: new THREE.Vector3(0, 0, 0) },
      uFocusActive: { value: 0 },
      uScanY: { value: -11.5 },
      uScanActive: { value: 0 },
    };

    const mat = new THREE.ShaderMaterial({
      uniforms: this.cortexUniforms,
      transparent: true,
      depthWrite: false,
      blending: THREE.AdditiveBlending,
      vertexShader: `
        attribute vec3 aOrbitPos;
        attribute vec3 aStrataPos;
        attribute float aRidge;
        attribute float aSize;
        attribute float aPhase;

        uniform float uTime;
        uniform vec3 uWeights;
        uniform float uPixelRatio;
        uniform vec3 uMouse3D;
        uniform float uMouseActive;
        uniform vec3 uWaveOrigins[4];
        uniform float uWaveAges[4];
        uniform vec3 uFocusPos;
        uniform float uFocusActive;
        uniform float uScanY;
        uniform float uScanActive;

        varying float vRidge;
        varying float vWave;
        varying float vScan;
        varying float vMouseGlow;
        varying float vDepthFade;

        void main() {
          vec3 mixed = position * uWeights.x + aOrbitPos * uWeights.y + aStrataPos * uWeights.z;

          // Liquid rotational swirl strictly during mid-flight transitions between morphologies
          float settled = max(uWeights.x, max(uWeights.y, uWeights.z));
          float swirl = (1.0 - settled) * 1.9;
          if (swirl > 0.001) {
            float ang = swirl * (0.4 + aRidge * 0.55);
            float c = cos(ang);
            float s = sin(ang);
            mixed.xz = mat2(c, -s, s, c) * mixed.xz;
          }

          // Subtle biological breath
          float breath = sin(uTime * 0.55 + aPhase + mixed.y * 0.35);
          mixed += normalize(mixed + vec3(0.0001)) * (breath * 0.042);

          // Tactile 3D cursor gravity field
          vec3 toMouse = mixed - uMouse3D;
          float mDist = length(toMouse);
          float mInfluence = smoothstep(3.8, 0.0, mDist) * uMouseActive;
          mixed += normalize(toMouse + vec3(0.0001)) * mInfluence * 0.48;
          vMouseGlow = mInfluence;

          // 4 simultaneous spherical synaptic waves across the folded cortex
          float totalWave = 0.0;
          for (int i = 0; i < 4; i++) {
            float age = uWaveAges[i];
            if (age >= 0.0 && age < 3.4) {
              float wDist = distance(mixed, uWaveOrigins[i]);
              float waveRadius = age * 14.0;
              float shell = exp(-pow((wDist - waveRadius) / 1.4, 2.0));
              float fade = smoothstep(3.4, 0.0, age);
              totalWave += shell * fade;
            }
          }
          vWave = clamp(totalWave, 0.0, 1.35);
          mixed += normalize(mixed + vec3(0.0001)) * min(vWave, 1.0) * 0.16;

          // Volumetric MRI Axial Scan plane excitation
          float scanBand = exp(-pow((mixed.y - uScanY) / 0.62, 2.0)) * uScanActive;
          vScan = scanBand;
          mixed += normalize(mixed + vec3(0.0001)) * scanBand * 0.09;

          // Subtle focus glow around selected cortical lobe
          float focusBoost = smoothstep(5.6, 0.0, distance(mixed, uFocusPos)) * uFocusActive;

          vec4 mvPosition = modelViewMatrix * vec4(mixed, 1.0);
          gl_Position = projectionMatrix * mvPosition;

          float camDist = max(8.0, -mvPosition.z);
          gl_PointSize = (aSize + vWave * 2.5 + scanBand * 2.3 + mInfluence * 1.4 + focusBoost * 0.9) * uPixelRatio * (27.0 / camDist);

          vRidge = clamp(aRidge + focusBoost * 0.25, 0.0, 1.0);
          vDepthFade = smoothstep(56.0, 14.0, camDist);
        }
      `,
      fragmentShader: `
        varying float vRidge;
        varying float vWave;
        varying float vScan;
        varying float vMouseGlow;
        varying float vDepthFade;

        void main() {
          float d = length(gl_PointCoord - vec2(0.5));
          if (d > 0.5) discard;

          float soft = pow(smoothstep(0.5, 0.04, d), 2.05);

          // Museum silverpoint monochrome: sulci = smoked charcoal, gyri = warm alabaster, wave/scan = incandescent parchment
          vec3 sulcusCol = vec3(0.22, 0.21, 0.19);
          vec3 gyrusCol = vec3(0.88, 0.86, 0.81);
          vec3 waveCol = vec3(1.12, 1.02, 0.84);
          vec3 scanCol = vec3(1.16, 1.08, 0.92);

          vec3 col = mix(sulcusCol, gyrusCol, vRidge);
          col = mix(col, waveCol, clamp(vWave * 0.9 + vMouseGlow * 0.65, 0.0, 1.0));
          col = mix(col, scanCol, clamp(vScan * 0.95, 0.0, 1.0));

          float baseAlpha = (0.12 + pow(vRidge, 1.45) * 0.54) * vDepthFade;
          float alpha = clamp(baseAlpha + vWave * 0.68 + vScan * 0.72 + vMouseGlow * 0.36, 0.0, 0.96);

          gl_FragColor = vec4(col, soft * alpha);
        }
      `,
    });

    this.cortexPoints = new THREE.Points(geom, mat);
    this.sculptureGroup.add(this.cortexPoints);

    // Delicate Silverpoint Gyral Filigree Web (connects neighboring ridge crests)
    this.initGyralFiligree(ridgeCrests);

    // Deep-field subtle astronomical dust
    const dustCount = 480;
    const dustPos = new Float32Array(dustCount * 3);
    for (let i = 0; i < dustCount; i++) {
      const r = 28 + randSeed(i, 61.3) * 62;
      const theta = randSeed(i, 62.7) * Math.PI * 2;
      const phi = Math.acos(2 * randSeed(i, 63.1) - 1);
      dustPos[i * 3] = r * Math.sin(phi) * Math.cos(theta);
      dustPos[i * 3 + 1] = r * Math.cos(phi) * 0.75;
      dustPos[i * 3 + 2] = r * Math.sin(phi) * Math.sin(theta);
    }
    const dustGeom = new THREE.BufferGeometry();
    dustGeom.setAttribute('position', new THREE.BufferAttribute(dustPos, 3));
    const dustMat = new THREE.ShaderMaterial({
      uniforms: { uPixelRatio: { value: Math.min(window.devicePixelRatio, 2) } },
      transparent: true,
      depthWrite: false,
      vertexShader: `
        uniform float uPixelRatio;
        void main() {
          vec4 mvPosition = modelViewMatrix * vec4(position, 1.0);
          gl_Position = projectionMatrix * mvPosition;
          gl_PointSize = 1.7 * uPixelRatio * (35.0 / max(18.0, -mvPosition.z));
        }
      `,
      fragmentShader: `
        void main() {
          float d = length(gl_PointCoord - vec2(0.5));
          if (d > 0.5) discard;
          float a = smoothstep(0.5, 0.05, d) * 0.22;
          gl_FragColor = vec4(0.62, 0.60, 0.56, a);
        }
      `,
    });
    this.dustField = new THREE.Points(dustGeom, dustMat);
    this.scene.add(this.dustField);

    // Architectural Datum Rings (Orbital armillary rings + Strata tomographic rings)
    this.initDatumRings();

    // Volumetric MRI Axial Scan Halo Ring
    const scanPts = [];
    for (let i = 0; i < 96; i++) {
      const a = (i / 96) * Math.PI * 2;
      scanPts.push(new THREE.Vector3(Math.cos(a), 0, Math.sin(a)));
    }
    const scanGeom = new THREE.BufferGeometry().setFromPoints(scanPts);
    this.scanRingMat = new THREE.LineBasicMaterial({
      color: 0xe6dac2,
      transparent: true,
      opacity: 0,
      blending: THREE.AdditiveBlending,
    });
    this.scanRing = new THREE.LineLoop(scanGeom, this.scanRingMat);
    this.scene.add(this.scanRing);
  }

  initGyralFiligree(crests) {
    const segC = [];
    const segO = [];
    const segS = [];
    const maxLinks = 580;
    let count = 0;

    for (let i = 0; i < crests.length && count < maxLinks; i++) {
      const a = crests[i];
      let bestJ = -1;
      let bestD = 1.65;
      for (let j = i + 1; j < Math.min(crests.length, i + 75); j++) {
        const b = crests[j];
        if (Math.sign(a.c.x) !== Math.sign(b.c.x)) continue;
        const d = a.c.distanceTo(b.c);
        if (d > 0.42 && d < bestD) {
          bestD = d;
          bestJ = j;
        }
      }
      if (bestJ !== -1) {
        const b = crests[bestJ];
        segC.push(a.c.x, a.c.y, a.c.z, b.c.x, b.c.y, b.c.z);
        segO.push(a.o.x, a.o.y, a.o.z, b.o.x, b.o.y, b.o.z);
        segS.push(a.s.x, a.s.y, a.s.z, b.s.x, b.s.y, b.s.z);
        count++;
      }
    }

    const g = new THREE.BufferGeometry();
    g.setAttribute('position', new THREE.Float32BufferAttribute(segC, 3));
    g.setAttribute('aOrbitPos', new THREE.Float32BufferAttribute(segO, 3));
    g.setAttribute('aStrataPos', new THREE.Float32BufferAttribute(segS, 3));

    const m = new THREE.ShaderMaterial({
      uniforms: {
        uWeights: this.cortexUniforms.uWeights,
        uScanY: this.cortexUniforms.uScanY,
        uScanActive: this.cortexUniforms.uScanActive,
      },
      transparent: true,
      depthWrite: false,
      blending: THREE.AdditiveBlending,
      vertexShader: `
        attribute vec3 aOrbitPos;
        attribute vec3 aStrataPos;
        uniform vec3 uWeights;
        uniform float uScanY;
        uniform float uScanActive;
        varying float vBoost;
        void main() {
          vec3 p = position * uWeights.x + aOrbitPos * uWeights.y + aStrataPos * uWeights.z;
          vBoost = exp(-pow((p.y - uScanY) / 0.85, 2.0)) * uScanActive;
          gl_Position = projectionMatrix * modelViewMatrix * vec4(p, 1.0);
        }
      `,
      fragmentShader: `
        uniform vec3 uWeights;
        varying float vBoost;
        void main() {
          float cortexPresence = uWeights.x * 0.055 + uWeights.y * 0.015 + uWeights.z * 0.02;
          float a = cortexPresence + vBoost * 0.28;
          vec3 col = mix(vec3(0.68, 0.65, 0.60), vec3(1.05, 0.96, 0.80), clamp(vBoost, 0.0, 1.0));
          gl_FragColor = vec4(col, a);
        }
      `,
    });

    this.filigreeLines = new THREE.LineSegments(g, m);
    this.sculptureGroup.add(this.filigreeLines);
  }

  initDatumRings() {
    this.orbitRingsGroup = new THREE.Group();
    const orbitSpecs = [
      { r: 14.2, rx: Math.PI * 0.5 + 0.24, ry: -0.14, baseOp: 0.025, orbitOp: 0.14 },
      { r: 20.5, rx: Math.PI * 0.5 + 0.24, ry: -0.14, baseOp: 0.012, orbitOp: 0.09 },
      { r: 8.6, rx: Math.PI * 0.36, ry: 0.45, baseOp: 0.02, orbitOp: 0.1 },
    ];
    this.orbitRings = [];
    for (const s of orbitSpecs) {
      const pts = [];
      for (let i = 0; i < 128; i++) {
        const a = (i / 128) * Math.PI * 2;
        pts.push(new THREE.Vector3(Math.cos(a) * s.r, Math.sin(a) * s.r, 0));
      }
      const g = new THREE.BufferGeometry().setFromPoints(pts);
      const m = new THREE.LineBasicMaterial({ color: 0x8a847b, transparent: true, opacity: s.baseOp });
      const loop = new THREE.LineLoop(g, m);
      loop.rotation.set(s.rx, s.ry, 0);
      loop.userData = s;
      this.orbitRingsGroup.add(loop);
      this.orbitRings.push(loop);
    }
    this.scene.add(this.orbitRingsGroup);

    // 3 Horizontal Architectural Strata Rings (visible smoothly when morphing into 'strata' mode)
    this.strataRings = [];
    const strataSpecs = [
      { y: 6.4, r: 7.4, op: 0.16, color: 0xd4c4a8 },
      { y: 0.0, r: 14.8, op: 0.18, color: 0x9b958b },
      { y: 0.0, r: 9.2, op: 0.09, color: 0x706b63 },
      { y: -6.4, r: 10.6, op: 0.14, color: 0xa4947e },
    ];
    for (const st of strataSpecs) {
      const pts = [];
      for (let i = 0; i < 128; i++) {
        const a = (i / 128) * Math.PI * 2;
        pts.push(new THREE.Vector3(Math.cos(a) * st.r, st.y, Math.sin(a) * st.r));
      }
      const g = new THREE.BufferGeometry().setFromPoints(pts);
      const m = new THREE.LineBasicMaterial({ color: st.color, transparent: true, opacity: 0 });
      const loop = new THREE.LineLoop(g, m);
      loop.userData = st;
      this.scene.add(loop);
      this.strataRings.push(loop);
    }
  }

  initGraphGroups() {
    this.graphGroup = new THREE.Group();
    this.scene.add(this.graphGroup);

    const ringPts = [];
    for (let i = 0; i < 64; i++) {
      const a = (i / 64) * Math.PI * 2;
      ringPts.push(new THREE.Vector3(Math.cos(a), Math.sin(a), 0));
    }

    const pulseGeom = new THREE.BufferGeometry().setFromPoints(ringPts);
    this.pulseRingMat = new THREE.LineBasicMaterial({
      color: COLOR_PARCHMENT,
      transparent: true,
      opacity: 0,
    });
    this.pulseRing = new THREE.LineLoop(pulseGeom, this.pulseRingMat);
    this.pulseRing.visible = false;
    this.scene.add(this.pulseRing);

    const selGeom = new THREE.BufferGeometry().setFromPoints(ringPts);
    this.selectRingMat = new THREE.LineBasicMaterial({
      color: COLOR_PARCHMENT,
      transparent: true,
      opacity: 0.78,
    });
    this.selectRing = new THREE.LineLoop(selGeom, this.selectRingMat);
    this.selectRing.visible = false;
    this.scene.add(this.selectRing);
  }

  triggerSynapticWave(originVec) {
    const slot = this.waveCursor % 4;
    this.waveCursor++;
    this.waveOrigins[slot].copy(originVec);
    this.waveStarts[slot] = this.clock.getElapsedTime();
    if (this.cortexUniforms) {
      this.cortexUniforms.uWaveOrigins.value[slot].copy(originVec);
      this.cortexUniforms.uWaveAges.value[slot] = 0;
    }
  }

  // Fire a cascading multi-node storm (triggered by live MCP agent calls, Context Compiler, or Spacebar)
  triggerSynapticCascade(nodeIds = []) {
    for (const id of this.cascadeTimers) clearTimeout(id);
    this.cascadeTimers = [];

    const validNodes = nodeIds
      .map((id) => this.nodeMap.get(id))
      .filter(Boolean);

    if (validNodes.length === 0) {
      // Pick up to 4 anchor nodes for an organic showcase cascade
      const anchors = this.nodes.filter((n) => n.isAnchor);
      const pool = anchors.length ? anchors : this.nodes;
      for (let i = 0; i < Math.min(4, pool.length); i++) {
        validNodes.push(pool[Math.floor((i * pool.length) / Math.min(4, pool.length))]);
      }
    }

    const hitSet = new Set(validNodes.map((n) => n.id));
    validNodes.slice(0, 6).forEach((node, idx) => {
      const timer = setTimeout(() => {
        this.triggerSynapticWave(node.position);
        if (idx === 0) {
          this.pulseStart = this.clock.getElapsedTime();
          this.pulseRing.position.copy(node.position);
          this.pulseRing.visible = true;
        }
        // Energize incident axons
        for (const line of this.edgeLines) {
          const e = line.userData.edge;
          if (e.source === node.id || e.target === node.id || (hitSet.has(e.source) && hitSet.has(e.target))) {
            line.userData.burst = 1.0;
          }
        }
      }, idx * 145);
      this.cascadeTimers.push(timer);
    });
  }

  toggleScan(force) {
    this.scanContinuous = typeof force === 'boolean' ? force : !this.scanContinuous;
    if (this.scanContinuous) {
      this.scanY = -11.2;
      this.scanDir = 1;
    }
    return this.scanContinuous;
  }

  computeTripleLayouts(rawNodes, domains) {
    this.cortexCenters.clear();
    this.orbitCenters.clear();
    this.strataCenters.clear();

    const domList = domains || [];
    const domCount = Math.max(domList.length, 1);

    domList.forEach((d, idx) => {
      // Dynamic cortical lobe anchor (supports arbitrary number of domains cleanly!)
      let cPos;
      if (idx < DYNAMIC_LOBE_SLOTS.length) {
        cPos = DYNAMIC_LOBE_SLOTS[idx].clone();
      } else {
        const ang = (idx / domCount) * Math.PI * 2;
        const hemi = idx % 2 === 0 ? 1 : -1;
        cPos = clampInsideCortex(
          new THREE.Vector3(hemi * (1.8 + (idx % 3) * 0.55), 0.8 + ((idx % 4) - 1.5) * 0.7, Math.cos(ang) * 3.8),
          0.78
        );
      }
      this.cortexCenters.set(d.id, { pos: cPos, label: d.label });

      const angle = (idx / domCount) * Math.PI * 2 + Math.PI / 6;
      const rO = 13.4;
      const yO = (idx % 2 === 0 ? 1 : -1) * 1.4;
      this.orbitCenters.set(d.id, {
        pos: new THREE.Vector3(Math.cos(angle) * rO, yO, Math.sin(angle) * rO),
        label: d.label,
      });

      // Strata Middle Plane (y = 0.0) clean architectural compass ring
      const rS = 11.4;
      this.strataCenters.set(d.id, {
        pos: new THREE.Vector3(Math.cos(angle) * rS, 0.0, Math.sin(angle) * rS),
        label: d.label,
      });
    });

    this.cortexCenters.set('core', { pos: CORE_CORTEX_POS.clone(), label: 'Core' });
    this.cortexCenters.set('raw', { pos: RAW_CORTEX_POS.clone(), label: 'Raw' });

    this.orbitCenters.set('core', { pos: new THREE.Vector3(0, 1.8, 0), label: 'Core' });
    this.orbitCenters.set('raw', { pos: new THREE.Vector3(0, -7.2, 0), label: 'Raw' });

    this.strataCenters.set('core', { pos: new THREE.Vector3(0, 6.4, 0), label: 'Core' });
    this.strataCenters.set('raw', { pos: new THREE.Vector3(0, -6.4, 0), label: 'Raw' });

    const byCluster = new Map();
    for (const n of rawNodes) {
      if (!byCluster.has(n.cluster)) byCluster.set(n.cluster, []);
      byCluster.get(n.cluster).push(n);
    }

    const positioned = [];
    const golden = Math.PI * (3 - Math.sqrt(5));

    for (const [cluster, list] of byCluster.entries()) {
      list.sort((a, b) => a.id.localeCompare(b.id));
      const cSpec = this.cortexCenters.get(cluster) || { pos: new THREE.Vector3(0, 2.2, 0), label: cluster };
      const oSpec = this.orbitCenters.get(cluster) || { pos: new THREE.Vector3(0, 0, 0), label: cluster };
      const sSpec = this.strataCenters.get(cluster) || { pos: new THREE.Vector3(0, 0, 0), label: cluster };

      list.forEach((node, idx) => {
        const cortexPos = new THREE.Vector3();
        const orbitPos = new THREE.Vector3();
        const strataPos = new THREE.Vector3();

        if (cluster === 'core') {
          if (node.id === 'index') {
            cortexPos.set(0, 1.8, 0.4);
            orbitPos.set(0, 2.2, 0);
            strataPos.set(0, 6.4, 0);
          } else {
            const a = (idx / Math.max(list.length - 1, 1)) * Math.PI * 2 + 0.4;
            cortexPos.set(Math.cos(a) * 1.85, 1.3 + ((idx % 3) - 1) * 1.05, Math.sin(a) * 1.85);
            orbitPos.set(Math.cos(a) * 2.9, 1.4 + ((idx % 3) - 1) * 1.4, Math.sin(a) * 2.9);
            strataPos.set(Math.cos(a) * 4.5, 6.4, Math.sin(a) * 4.5);
          }
          clampInsideCortex(cortexPos, 0.68);
        } else if (cluster === 'raw') {
          const cnt = Math.max(list.length, 1);
          const a = (idx / cnt) * Math.PI * 2 + 0.55;
          const yStem = -3.4 - Math.min(idx, 9) * 0.78;
          const stemC = brainstemCenterAtY(yStem);
          const cr = 0.28 + (idx % 2) * 0.14;
          cortexPos.set(stemC.x + Math.cos(a) * cr, yStem, stemC.z + Math.sin(a) * cr);

          const or = 4.6 + (idx % 3) * 1.1;
          orbitPos.set(Math.cos(a) * or, -6.6 - (idx % 2) * 1.0, Math.sin(a) * or);

          const sr = 5.4 + (idx % 3) * 1.8;
          strataPos.set(Math.cos(a) * sr, -6.4, Math.sin(a) * sr);
        } else {
          const cc = cSpec.pos;
          const oc = oSpec.pos;
          const sc = sSpec.pos;
          const radialOut = sc.clone().normalize();
          const tangent = new THREE.Vector3(-radialOut.z, 0, radialOut.x);

          if (node.role === 'state') {
            cortexPos.copy(cc);
            orbitPos.copy(oc);
            strataPos.copy(sc);
          } else if (node.role === 'playbook') {
            cortexPos.copy(cc).add(new THREE.Vector3(-Math.sign(cc.x || 1) * 0.35, 0.72, 0.35));
            orbitPos.copy(oc).add(new THREE.Vector3(0, 2.35, 0.75));
            strataPos.copy(sc).addScaledVector(radialOut, 1.6).add(new THREE.Vector3(0, 1.25, 0));
          } else if (node.role === 'decisions') {
            cortexPos.copy(cc).add(new THREE.Vector3(-Math.sign(cc.x || 1) * 0.3, -0.78, -0.35));
            orbitPos.copy(oc).add(new THREE.Vector3(0, -2.1, -0.7));
            strataPos.copy(sc).addScaledVector(radialOut, -1.6).add(new THREE.Vector3(0, -1.15, 0));
          } else {
            const k = idx + 1;
            const th = k * golden + hash(node.id) * 0.5;
            const rC = 0.75 + Math.sqrt(k) * 0.28;
            const rO = 2.6 + Math.sqrt(k) * 0.8;
            cortexPos.copy(cc).add(new THREE.Vector3(Math.cos(th) * rC, ((k % 3) - 1) * 0.42, Math.sin(th) * rC));
            orbitPos.copy(oc).add(new THREE.Vector3(Math.cos(th) * rO, ((k % 5) - 2) * 0.85, Math.sin(th) * rO));
            strataPos.copy(sc).addScaledVector(tangent, ((k % 2 === 0 ? 1 : -1) * (1.8 + k * 0.35))).add(new THREE.Vector3(0, ((k % 3) - 1) * 0.55, 0));
          }
          clampInsideCortex(cortexPos, 0.78);
        }

        let baseSize = 11.2;
        let color = COLOR_SILVER.clone();
        let isAnchor = false;

        if (node.id === 'index') {
          baseSize = 20.0;
          color = COLOR_PARCHMENT.clone();
          isAnchor = true;
        } else if (node.role === 'state') {
          baseSize = 17.5;
          color = COLOR_ALABASTER.clone();
          isAnchor = true;
        } else if (node.role === 'playbook') {
          baseSize = 14.5;
          color = COLOR_PARCHMENT.clone();
        } else if (node.id === 'core/handoff' || node.id === 'core/profile') {
          baseSize = 13.8;
          color = COLOR_ALABASTER.clone();
        } else if (node.layer === 'raw') {
          baseSize = 11.4;
          color = COLOR_RAW.clone();
        }

        // Biological freshness modulation + lint alert tint
        const freshFactor = typeof node.freshness === 'number' ? 0.54 + 0.46 * node.freshness : 1.0;
        color.multiplyScalar(freshFactor);
        if (node.issueSeverity === 'error') {
          color.lerp(COLOR_RUST, 0.65);
        } else if (node.issueSeverity === 'warn') {
          color.lerp(COLOR_AMBER, 0.5);
        }

        const livePos = new THREE.Vector3()
          .addScaledVector(cortexPos, this.weights.x)
          .addScaledVector(orbitPos, this.weights.y)
          .addScaledVector(strataPos, this.weights.z);

        positioned.push({
          ...node,
          cortexPos,
          orbitPos,
          strataPos,
          position: livePos,
          baseSize,
          color,
          isAnchor,
          phase: hash(`ph-${node.id}`) * Math.PI * 2,
          currentAlpha: 1,
          targetAlpha: 1,
        });
      });
    }

    return positioned;
  }

  setGraph(data, changedId = null) {
    while (this.graphGroup.children.length > 0) {
      const child = this.graphGroup.children[0];
      this.graphGroup.remove(child);
      if (child.geometry) child.geometry.dispose();
      if (child.material) child.material.dispose();
    }
    this.labelsContainer.innerHTML = '';
    this.labelEls.clear();
    this.issueRings = [];

    this.domainList = data.domains || [];
    this.nodes = this.computeTripleLayouts(data.nodes || [], this.domainList);
    this.nodeMap = new Map(this.nodes.map((n) => [n.id, n]));
    this.neighbors = new Map(this.nodes.map((n) => [n.id, new Set()]));
    this.edges = [];

    for (const e of data.edges || []) {
      const a = this.nodeMap.get(e.source);
      const b = this.nodeMap.get(e.target);
      if (!a || !b) continue;
      this.edges.push({ ...e, a, b });
      this.neighbors.get(a.id).add(b.id);
      this.neighbors.get(b.id).add(a.id);
    }

    this.buildAnimatedAxonEdges();
    this.buildAxonSparks();
    this.buildNodePoints();
    this.buildIssueRings();
    this.buildLabels();
    this.updateFocusState();

    if (changedId && this.nodeMap.has(changedId)) {
      this.triggerPulse(changedId);
    }
  }

  buildAnimatedAxonEdges() {
    this.edgeLines = [];
    this.sparkMeta = [];
    const SEGMENTS = 24;

    for (const edge of this.edges) {
      const buildCortexCurve = (aNode, bNode) => {
        const p0 = aNode.cortexPos;
        const p2 = bNode.cortexPos;
        const involvesRaw = aNode.layer === 'raw' || bNode.layer === 'raw';

        let mid;
        if (involvesRaw) {
          mid = new THREE.Vector3(
            (p0.x + p2.x) * 0.25,
            -1.35 + (hash(`ry-${edge.source}-${edge.target}`) - 0.5) * 0.5,
            -1.05 + (hash(`rz-${edge.source}-${edge.target}`) - 0.5) * 0.4
          );
        } else {
          const interiorHub = new THREE.Vector3(0, 1.05, -0.15);
          mid = p0.clone().add(p2).multiplyScalar(0.5);
          mid.lerp(interiorHub, 0.36);
          mid.add(
            new THREE.Vector3(
              (hash(`cx-${edge.source}-${edge.target}`) - 0.5) * 0.72,
              (hash(`cy-${edge.source}-${edge.target}`) - 0.5) * 0.62,
              (hash(`cz-${edge.source}-${edge.target}`) - 0.5) * 0.72
            )
          );
          clampInsideCortex(mid, 0.72);
        }

        const curve = new THREE.QuadraticBezierCurve3(p0.clone(), mid, p2.clone());
        const pts = curve.getPoints(SEGMENTS);
        if (!involvesRaw) pts.forEach((pt) => clampInsideCortex(pt, 0.8));
        return { curve, pts };
      };

      const buildOrbitCurve = (p0, p2) => {
        const mid = p0.clone().add(p2).multiplyScalar(0.5);
        const dir = p2.clone().sub(p0);
        const dist = dir.length();
        const arch = new THREE.Vector3(-dir.z, dist * 0.16, dir.x);
        if (arch.lengthSq() < 0.0001) arch.set(0, 1, 0);
        arch.normalize();
        const sign = hash(`${edge.source}->${edge.target}`) > 0.5 ? 1 : -1;
        mid.addScaledVector(arch, Math.min(dist * 0.18, 2.2) * sign);
        const curve = new THREE.QuadraticBezierCurve3(p0.clone(), mid, p2.clone());
        return { curve, pts: curve.getPoints(SEGMENTS) };
      };

      const buildStrataCurve = (aNode, bNode) => {
        const p0 = aNode.strataPos;
        const p2 = bNode.strataPos;
        const mid = p0.clone().add(p2).multiplyScalar(0.5);
        const crossLayer = Math.abs(p0.y - p2.y) > 2.5;
        if (crossLayer) {
          // Graceful architectural catenary shaft rising between strata layers
          mid.x *= 0.82;
          mid.z *= 0.82;
        } else {
          // Horizontal synergy arch across the middle domain plane
          mid.y += 1.65 + hash(`sy-${edge.source}-${edge.target}`) * 1.1;
        }
        const curve = new THREE.QuadraticBezierCurve3(p0.clone(), mid, p2.clone());
        return { curve, pts: curve.getPoints(SEGMENTS) };
      };

      const cRes = buildCortexCurve(edge.a, edge.b);
      const oRes = buildOrbitCurve(edge.a.orbitPos, edge.b.orbitPos);
      const sRes = buildStrataCurve(edge.a, edge.b);

      const posC = new Float32Array((SEGMENTS + 1) * 3);
      const posO = new Float32Array((SEGMENTS + 1) * 3);
      const posS = new Float32Array((SEGMENTS + 1) * 3);
      const progress = new Float32Array(SEGMENTS + 1);

      for (let i = 0; i <= SEGMENTS; i++) {
        posC[i * 3] = cRes.pts[i].x;
        posC[i * 3 + 1] = cRes.pts[i].y;
        posC[i * 3 + 2] = cRes.pts[i].z;

        posO[i * 3] = oRes.pts[i].x;
        posO[i * 3 + 1] = oRes.pts[i].y;
        posO[i * 3 + 2] = oRes.pts[i].z;

        posS[i * 3] = sRes.pts[i].x;
        posS[i * 3 + 1] = sRes.pts[i].y;
        posS[i * 3 + 2] = sRes.pts[i].z;

        progress[i] = i / SEGMENTS;
      }

      const geom = new THREE.BufferGeometry();
      geom.setAttribute('position', new THREE.BufferAttribute(posC, 3));
      geom.setAttribute('aOrbitPos', new THREE.BufferAttribute(posO, 3));
      geom.setAttribute('aStrataPos', new THREE.BufferAttribute(posS, 3));
      geom.setAttribute('aProgress', new THREE.BufferAttribute(progress, 1));

      const isTypedOrSynergy = edge.kind === 'typed' || edge.kind === 'synergy';
      const isProv = edge.kind === 'provenance';
      const baseOpacity = isTypedOrSynergy
        ? 0.34
        : edge.kind === 'wikilink'
        ? 0.22
        : isProv
        ? 0.24
        : 0.11;

      const phase = hash(`eph-${edge.source}-${edge.target}`);
      const speed = 0.16 + hash(`esp-${edge.source}-${edge.target}`) * 0.14;

      const uniforms = {
        uTime: { value: 0 },
        uWeights: { value: this.weights.clone() },
        uOpacity: { value: baseOpacity },
        uHot: { value: 0 },
        uPhase: { value: phase },
        uSpeed: { value: speed },
        uAccentKind: { value: isTypedOrSynergy ? 1.0 : isProv ? 0.65 : 0.0 },
      };

      const mat = new THREE.ShaderMaterial({
        uniforms,
        transparent: true,
        depthWrite: false,
        blending: THREE.AdditiveBlending,
        vertexShader: `
          attribute vec3 aOrbitPos;
          attribute vec3 aStrataPos;
          attribute float aProgress;
          uniform vec3 uWeights;
          varying float vProgress;
          void main() {
            vec3 p = position * uWeights.x + aOrbitPos * uWeights.y + aStrataPos * uWeights.z;
            gl_Position = projectionMatrix * modelViewMatrix * vec4(p, 1.0);
            vProgress = aProgress;
          }
        `,
        fragmentShader: `
          uniform float uTime;
          uniform float uOpacity;
          uniform float uHot;
          uniform float uPhase;
          uniform float uSpeed;
          uniform float uAccentKind;
          varying float vProgress;

          void main() {
            float speed = uSpeed * (1.0 + uHot * 1.55);
            float head = fract(uTime * speed + uPhase);
            float dist = abs(vProgress - head);
            dist = min(dist, 1.0 - dist);
            float impulse = exp(-pow(dist / (0.06 + uHot * 0.045), 2.0));

            vec3 baseCol = mix(vec3(0.42, 0.40, 0.37), vec3(0.76, 0.66, 0.50), uAccentKind);
            vec3 hotCol = vec3(1.12, 1.04, 0.88);
            vec3 col = mix(baseCol, hotCol, clamp(uHot * 0.78 + impulse * 0.82, 0.0, 1.0));

            float alpha = uOpacity + impulse * (0.28 + uHot * 0.65);
            gl_FragColor = vec4(col, clamp(alpha, 0.0, 0.96));
          }
        `,
      });

      const line = new THREE.Line(geom, mat);
      line.userData = {
        edge,
        baseOpacity,
        targetOpacity: baseOpacity,
        targetHot: 0,
        burst: 0,
      };

      this.graphGroup.add(line);
      this.edgeLines.push(line);

      // Register matching traveling spark particle for prominent semantic/provenance/synergy axons
      if (edge.kind !== 'structure' || this.sparkMeta.length < 48) {
        this.sparkMeta.push({
          line,
          cCurve: cRes.curve,
          oCurve: oRes.curve,
          sCurve: sRes.curve,
          phase,
          speed,
        });
      }
    }
  }

  buildAxonSparks() {
    const n = this.sparkMeta.length;
    if (n === 0) {
      this.sparkPoints = null;
      return;
    }
    const pos = new Float32Array(n * 3);
    const intensities = new Float32Array(n);
    const g = new THREE.BufferGeometry();
    g.setAttribute('position', new THREE.BufferAttribute(pos, 3));
    g.setAttribute('aHot', new THREE.BufferAttribute(intensities, 1));

    const m = new THREE.ShaderMaterial({
      uniforms: { uPixelRatio: { value: Math.min(window.devicePixelRatio, 2) } },
      transparent: true,
      depthWrite: false,
      blending: THREE.AdditiveBlending,
      vertexShader: `
        attribute float aHot;
        uniform float uPixelRatio;
        varying float vHot;
        void main() {
          vec4 mv = modelViewMatrix * vec4(position, 1.0);
          gl_Position = projectionMatrix * mv;
          gl_PointSize = (3.4 + aHot * 5.2) * uPixelRatio * (28.0 / max(8.0, -mv.z));
          vHot = aHot;
        }
      `,
      fragmentShader: `
        varying float vHot;
        void main() {
          float d = length(gl_PointCoord - vec2(0.5));
          if (d > 0.5) discard;
          float core = smoothstep(0.24, 0.0, d);
          float halo = pow(smoothstep(0.5, 0.05, d), 2.2) * 0.55;
          vec3 col = mix(vec3(0.84, 0.78, 0.66), vec3(1.22, 1.12, 0.92), clamp(vHot, 0.0, 1.0));
          gl_FragColor = vec4(col, (core + halo) * (0.42 + vHot * 0.55));
        }
      `,
    });

    this.sparkPoints = new THREE.Points(g, m);
    this.graphGroup.add(this.sparkPoints);
  }

  buildNodePoints() {
    const count = this.nodes.length;
    if (count === 0) return;

    const posC = new Float32Array(count * 3);
    const posO = new Float32Array(count * 3);
    const posS = new Float32Array(count * 3);
    const colors = new Float32Array(count * 3);
    const sizes = new Float32Array(count);
    const alphas = new Float32Array(count);
    const phases = new Float32Array(count);

    this.nodes.forEach((n, i) => {
      posC[i * 3] = n.cortexPos.x;
      posC[i * 3 + 1] = n.cortexPos.y;
      posC[i * 3 + 2] = n.cortexPos.z;

      posO[i * 3] = n.orbitPos.x;
      posO[i * 3 + 1] = n.orbitPos.y;
      posO[i * 3 + 2] = n.orbitPos.z;

      posS[i * 3] = n.strataPos.x;
      posS[i * 3 + 1] = n.strataPos.y;
      posS[i * 3 + 2] = n.strataPos.z;

      colors[i * 3] = n.color.r;
      colors[i * 3 + 1] = n.color.g;
      colors[i * 3 + 2] = n.color.b;

      sizes[i] = n.baseSize;
      alphas[i] = 1.0;
      phases[i] = n.phase;
    });

    const geom = new THREE.BufferGeometry();
    geom.setAttribute('position', new THREE.BufferAttribute(posC, 3));
    geom.setAttribute('aOrbitPos', new THREE.BufferAttribute(posO, 3));
    geom.setAttribute('aStrataPos', new THREE.BufferAttribute(posS, 3));
    geom.setAttribute('aColor', new THREE.BufferAttribute(colors, 3));
    geom.setAttribute('aSize', new THREE.BufferAttribute(sizes, 1));
    geom.setAttribute('aAlpha', new THREE.BufferAttribute(alphas, 1));
    geom.setAttribute('aPhase', new THREE.BufferAttribute(phases, 1));

    this.nodeUniforms = {
      uTime: { value: 0 },
      uWeights: { value: this.weights.clone() },
      uPixelRatio: { value: Math.min(window.devicePixelRatio, 2) },
    };

    const mat = new THREE.ShaderMaterial({
      uniforms: this.nodeUniforms,
      transparent: true,
      depthWrite: false,
      blending: THREE.AdditiveBlending,
      vertexShader: `
        attribute vec3 aOrbitPos;
        attribute vec3 aStrataPos;
        attribute vec3 aColor;
        attribute float aSize;
        attribute float aAlpha;
        attribute float aPhase;
        uniform float uTime;
        uniform vec3 uWeights;
        uniform float uPixelRatio;
        varying vec3 vColor;
        varying float vAlpha;
        void main() {
          vec3 p = position * uWeights.x + aOrbitPos * uWeights.y + aStrataPos * uWeights.z;
          vec4 mvPosition = modelViewMatrix * vec4(p, 1.0);
          gl_Position = projectionMatrix * mvPosition;
          float pulse = 1.0 + 0.06 * sin(uTime * 1.1 + aPhase);
          gl_PointSize = aSize * pulse * uPixelRatio * (34.0 / max(9.0, -mvPosition.z));
          vColor = aColor;
          vAlpha = aAlpha;
        }
      `,
      fragmentShader: `
        varying vec3 vColor;
        varying float vAlpha;
        void main() {
          float d = length(gl_PointCoord - vec2(0.5));
          if (d > 0.5) discard;
          float core = smoothstep(0.22, 0.0, d);
          float halo = pow(smoothstep(0.5, 0.04, d), 2.0) * 0.62;
          float lum = clamp(core + halo, 0.0, 1.0);
          gl_FragColor = vec4(vColor * (1.0 + core * 0.22), lum * vAlpha);
        }
      `,
    });

    this.nodePoints = new THREE.Points(geom, mat);
    this.graphGroup.add(this.nodePoints);
  }

  buildIssueRings() {
    const ringPts = [];
    for (let i = 0; i < 36; i++) {
      const a = (i / 36) * Math.PI * 2;
      ringPts.push(new THREE.Vector3(Math.cos(a), Math.sin(a), 0));
    }

    for (const node of this.nodes) {
      if (node.issueSeverity !== 'error' && node.issueSeverity !== 'warn') continue;
      const g = new THREE.BufferGeometry().setFromPoints(ringPts);
      const m = new THREE.LineBasicMaterial({
        color: node.issueSeverity === 'error' ? COLOR_RUST : COLOR_AMBER,
        transparent: true,
        opacity: 0.52,
      });
      const ring = new THREE.LineLoop(g, m);
      ring.userData = { node };
      this.graphGroup.add(ring);
      this.issueRings.push(ring);
    }
  }

  buildLabels() {
    for (const node of this.nodes) {
      const el = document.createElement('div');
      const issueCls = node.issueSeverity === 'error' || node.issueSeverity === 'warn' ? ' is-issue' : '';
      el.className = 'node-label' + (node.isAnchor ? ' is-anchor' : '') + issueCls;
      if (node.id === 'index') {
        el.textContent = 'index';
      } else if (node.role === 'state') {
        const meta = this.domainList.find((d) => d.id === node.cluster);
        el.textContent = meta ? meta.label : node.title;
      } else {
        el.textContent = node.title.length > 26 ? node.title.slice(0, 25) + '…' : node.title;
      }
      this.labelsContainer.appendChild(el);
      this.labelEls.set(node.id, el);
    }
  }

  setMode(mode) {
    if (mode !== 'cortex' && mode !== 'orbit' && mode !== 'strata') return;
    this.mode = mode;
    if (mode === 'cortex') this.targetWeights.set(1, 0, 0);
    else if (mode === 'orbit') this.targetWeights.set(0, 1, 0);
    else this.targetWeights.set(0, 0, 1);

    this.triggerSynapticWave(new THREE.Vector3(0, 0.5, 0));

    if (!this.selectedId && this.activeFilter === 'all') {
      if (mode === 'orbit') this.flyTo(this.orbitCamPos, this.orbitTarget);
      else if (mode === 'strata') this.flyTo(this.strataCamPos, this.strataTarget);
      else this.flyTo(this.cortexCamPos, this.cortexTarget);
    }
  }

  triggerPulse(nodeId) {
    const node = this.nodeMap.get(nodeId);
    if (!node) return;
    this.pulseStart = this.clock.getElapsedTime();
    this.pulseRing.position.copy(node.position);
    this.pulseRing.visible = true;
    this.triggerSynapticWave(node.position);
  }

  getClusterCenter(filter) {
    if (this.mode === 'orbit') {
      return this.orbitCenters.get(filter)?.pos || new THREE.Vector3(0, 0, 0);
    }
    if (this.mode === 'strata') {
      return this.strataCenters.get(filter)?.pos || new THREE.Vector3(0, 0, 0);
    }
    return this.cortexCenters.get(filter)?.pos || new THREE.Vector3(0, 0, 0);
  }

  setFilter(filter) {
    this.activeFilter = filter;
    this.updateFocusState();

    if (filter === 'all') {
      const pos =
        this.mode === 'orbit'
          ? this.orbitCamPos
          : this.mode === 'strata'
          ? this.strataCamPos
          : this.cortexCamPos;
      const tgt =
        this.mode === 'orbit'
          ? this.orbitTarget
          : this.mode === 'strata'
          ? this.strataTarget
          : this.cortexTarget;
      this.flyTo(pos, tgt);
      this.triggerSynapticWave(new THREE.Vector3(0, 0.5, 0));
    } else {
      const c = this.getClusterCenter(filter);
      this.triggerSynapticWave(c);
      const dir = c.clone().normalize();
      if (dir.lengthSq() < 0.01) dir.set(0.3, 0.2, 1).normalize();
      const dist = this.mode === 'orbit' ? 12.5 : 13.5;
      const camPos = c.clone().add(
        new THREE.Vector3(dir.x * dist, 3.0, dir.z * dist + (filter === 'raw' ? 11 : 0))
      );
      this.flyTo(camPos, c);
    }
  }

  setSearchMatches(matchIds) {
    this.searchMatchIds = matchIds ? new Set(matchIds) : null;
    this.updateFocusState();
    if (matchIds && matchIds.length > 0) {
      const first = this.nodeMap.get(matchIds[0]);
      if (first) this.triggerSynapticWave(first.position);
    }
  }

  selectNode(nodeId, fly = true) {
    this.selectedId = nodeId;
    this.updateFocusState();

    const node = nodeId ? this.nodeMap.get(nodeId) : null;
    if (node) {
      this.controls.autoRotate = false;
      this.selectRing.position.copy(node.position);
      this.selectRing.visible = true;
      this.triggerSynapticWave(node.position);

      if (this.cortexUniforms) {
        this.cortexUniforms.uFocusPos.value.copy(node.position);
        this.cortexUniforms.uFocusActive.value = 1.0;
      }

      if (fly) {
        const viewDir = this.camera.position.clone().sub(node.position).normalize();
        if (viewDir.lengthSq() < 0.01) viewDir.set(0.3, 0.2, 1).normalize();
        const camPos = node.position.clone().addScaledVector(viewDir, 12.5);
        camPos.y += 1.0;

        const right = new THREE.Vector3()
          .crossVectors(new THREE.Vector3(0, 1, 0), viewDir)
          .normalize();
        const targetOffset = node.position.clone().addScaledVector(right, 1.9);
        this.flyTo(camPos, targetOffset);
      }
    } else {
      this.selectRing.visible = false;
      this.controls.autoRotate = true;
      if (this.cortexUniforms) {
        this.cortexUniforms.uFocusActive.value = 0.0;
      }
    }
  }

  flyTo(targetCamPos, targetLookAt) {
    this.camAnim = {
      startTime: this.clock.getElapsedTime(),
      duration: 0.9,
      fromPos: this.camera.position.clone(),
      toPos: targetCamPos.clone(),
      fromTarget: this.controls.target.clone(),
      toTarget: targetLookAt.clone(),
    };
  }

  updateFocusState() {
    const focusId = this.hoveredId || this.selectedId;
    const focusSet = focusId ? new Set([focusId, ...(this.neighbors.get(focusId) || [])]) : null;

    this.nodes.forEach((n) => {
      let alpha = 0.95;
      if (this.searchMatchIds) {
        alpha = this.searchMatchIds.has(n.id) ? 1.0 : 0.1;
      } else if (focusSet) {
        if (n.id === focusId) alpha = 1.0;
        else if (focusSet.has(n.id)) alpha = 0.92;
        else alpha = 0.14;
      } else if (this.activeFilter !== 'all') {
        const matches =
          this.activeFilter === 'raw'
            ? n.layer === 'raw'
            : n.cluster === this.activeFilter || n.id === 'index';
        alpha = matches ? 1.0 : 0.14;
      }
      n.targetAlpha = alpha;
    });

    for (const line of this.edgeLines) {
      const { edge, baseOpacity } = line.userData;
      let targetOpacity = baseOpacity;
      let targetHot = 0;

      if (this.searchMatchIds) {
        const match = this.searchMatchIds.has(edge.source) || this.searchMatchIds.has(edge.target);
        targetOpacity = match ? 0.56 : 0.03;
        targetHot = match ? 0.9 : 0;
      } else if (focusId) {
        const incident = edge.source === focusId || edge.target === focusId;
        targetOpacity = incident ? 0.76 : 0.04;
        targetHot = incident ? 1.0 : 0;
      } else if (this.activeFilter !== 'all') {
        const matches =
          this.activeFilter === 'raw'
            ? edge.a.layer === 'raw' || edge.b.layer === 'raw'
            : edge.a.cluster === this.activeFilter || edge.b.cluster === this.activeFilter;
        targetOpacity = matches ? 0.52 : 0.04;
        targetHot = matches ? 0.75 : 0;
      }

      line.userData.targetOpacity = targetOpacity;
      line.userData.targetHot = targetHot;
    }
  }

  pickNode(clientX, clientY) {
    if (!this.nodes.length) return null;
    const rect = this.renderer.domElement.getBoundingClientRect();
    this.pointer.x = ((clientX - rect.left) / rect.width) * 2 - 1;
    this.pointer.y = -((clientY - rect.top) / rect.height) * 2 + 1;

    this.raycaster.setFromCamera(this.pointer, this.camera);
    const ray = this.raycaster.ray;

    const camDir = new THREE.Vector3();
    this.camera.getWorldDirection(camDir);
    this.mousePlane.setFromNormalAndCoplanarPoint(camDir, this.controls.target);
    const hitPt = new THREE.Vector3();
    if (ray.intersectPlane(this.mousePlane, hitPt)) {
      this.mouse3D.lerp(hitPt, 0.35);
      this.mouseActiveTarget = 1.0;
    }

    let bestNode = null;
    let bestScore = Infinity;
    for (const n of this.nodes) {
      const distToCam = this.camera.position.distanceTo(n.position);
      const hitRadius = Math.max(0.58, distToCam * 0.027);
      const perpDist = ray.distanceToPoint(n.position);
      if (perpDist < hitRadius) {
        const score = perpDist + distToCam * 0.002;
        if (score < bestScore) {
          bestScore = score;
          bestNode = n;
        }
      }
    }
    return bestNode;
  }

  bindEvents() {
    const dom = this.renderer.domElement;

    dom.addEventListener('pointermove', (e) => {
      if (Math.hypot(e.clientX - this.pointerDownPos.x, e.clientY - this.pointerDownPos.y) > 5) {
        this.isPointerMoved = true;
      }
      const hit = this.pickNode(e.clientX, e.clientY);
      const nextId = hit ? hit.id : null;
      if (nextId !== this.hoveredId) {
        this.hoveredId = nextId;
        dom.style.cursor = nextId ? 'pointer' : 'grab';
        if (hit) this.triggerSynapticWave(hit.position);
        this.updateFocusState();
      }
      this.callbacks.onNodeHover?.(hit, e.clientX, e.clientY);
    });

    dom.addEventListener('pointerleave', () => {
      this.mouseActiveTarget = 0;
      this.hoveredId = null;
      this.callbacks.onNodeHover?.(null, 0, 0);
      this.updateFocusState();
    });

    dom.addEventListener('pointerdown', (e) => {
      this.pointerDownPos = { x: e.clientX, y: e.clientY };
      this.isPointerMoved = false;
    });

    dom.addEventListener('pointerup', (e) => {
      if (this.isPointerMoved) return;
      const hit = this.pickNode(e.clientX, e.clientY);
      if (hit) {
        this.callbacks.onNodeSelect?.(hit);
      } else if (this.selectedId) {
        this.callbacks.onBackgroundClick?.();
      }
    });

    window.addEventListener('resize', () => {
      const w = this.container.clientWidth || window.innerWidth;
      const h = this.container.clientHeight || window.innerHeight;
      this.camera.aspect = w / h;
      this.camera.updateProjectionMatrix();
      this.renderer.setSize(w, h);
      this.composer.setSize(w, h);
    });
  }

  updateLabels() {
    const w = this.container.clientWidth || window.innerWidth;
    const h = this.container.clientHeight || window.innerHeight;
    const readerOpen = document.body.classList.contains('reader-open');
    const inspectorOpen = document.body.classList.contains('inspector-open');
    const usableLeft = inspectorOpen ? Math.min(410, w * 0.45) : 16;
    const usableRight = readerOpen ? Math.max(120, w - Math.min(500, w * 0.95) - 18) : w - 18;
    const focusId = this.hoveredId || this.selectedId;
    const focusNeighbors = focusId ? this.neighbors.get(focusId) : null;
    const tmp = new THREE.Vector3();
    const placed = [];

    const ordered = [...this.nodes].sort((a, b) => {
      const rank = (n) =>
        n.id === this.selectedId ? 0 : n.id === this.hoveredId ? 1 : n.isAnchor ? 2 : 3;
      return rank(a) - rank(b);
    });

    for (const node of ordered) {
      const el = this.labelEls.get(node.id);
      if (!el) continue;

      const isHot = node.id === this.hoveredId || node.id === this.selectedId;
      const isNeighbor = focusNeighbors && focusNeighbors.has(node.id);
      const isSearchHit = this.searchMatchIds && this.searchMatchIds.has(node.id);
      const inFilteredCluster =
        this.activeFilter !== 'all' &&
        (this.activeFilter === 'raw' ? node.layer === 'raw' : node.cluster === this.activeFilter);

      const shouldShow = isHot || isNeighbor || isSearchHit || inFilteredCluster || node.isAnchor;
      if (!shouldShow) {
        el.style.opacity = '0';
        continue;
      }

      tmp.copy(node.position).project(this.camera);
      if (tmp.z > 1 || tmp.z < -1) {
        el.style.opacity = '0';
        continue;
      }

      const x = (tmp.x * 0.5 + 0.5) * w;
      const y = (-tmp.y * 0.5 + 0.5) * h;

      if (x < usableLeft || x > usableRight || y < 22 || y > h - 72 || (x < 250 && y < 95)) {
        el.style.opacity = '0';
        continue;
      }

      const flipLeft = x > usableRight - 170;
      const boxW = Math.min(185, (el.textContent.length || 10) * 6.6 + 18);
      const bx0 = flipLeft ? x - boxW : x + 8;
      const by0 = y - 9;

      if (!isHot) {
        const collides = placed.some(
          (b) => bx0 < b.x1 && bx0 + boxW > b.x0 && by0 < b.y1 && by0 + 19 > b.y0
        );
        if (collides) {
          el.style.opacity = '0';
          continue;
        }
      }
      placed.push({ x0: bx0, x1: bx0 + boxW, y0: by0, y1: by0 + 19 });

      el.classList.toggle('is-left', flipLeft);
      el.style.transform = flipLeft
        ? `translate3d(${x.toFixed(1)}px, ${(y - 6).toFixed(1)}px, 0) translateX(-100%)`
        : `translate3d(${x.toFixed(1)}px, ${(y - 6).toFixed(1)}px, 0)`;

      let opacity = 0.64;
      if (node.id === this.selectedId) opacity = 0.98;
      else if (node.id === this.hoveredId) opacity = 0.96;
      else if (isSearchHit) opacity = 0.94;
      else if (isNeighbor) opacity = 0.78;
      else if (inFilteredCluster) opacity = 0.84;
      else if (focusId) opacity = 0.14;

      el.style.opacity = String(opacity);
      el.classList.toggle('is-hot', node.id === this.hoveredId || isSearchHit);
      el.classList.toggle('is-selected', node.id === this.selectedId);
    }
  }

  animate() {
    requestAnimationFrame(() => this.animate());

    const dt = Math.min(this.clock.getDelta(), 0.05);
    const t = this.clock.getElapsedTime();

    // Smooth 3-way GPU morphing weights
    const rate = Math.min(1, dt * 3.8);
    this.weights.lerp(this.targetWeights, rate);
    const sumW = this.weights.x + this.weights.y + this.weights.z;
    if (sumW > 0.0001) this.weights.divideScalar(sumW);

    // Update interpolated node positions
    for (const n of this.nodes) {
      n.position
        .set(0, 0, 0)
        .addScaledVector(n.cortexPos, this.weights.x)
        .addScaledVector(n.orbitPos, this.weights.y)
        .addScaledVector(n.strataPos, this.weights.z);
    }

    // Periodic gentle ambient wave rising from brainstem
    if (t > this.nextAmbientWave) {
      this.triggerSynapticWave(new THREE.Vector3(0, -6.5, -1.6));
      this.nextAmbientWave = t + 8.4;
    }

    // Intro MRI axial sweep (1.0s -> 4.6s) OR continuous toggleable scan
    if (!this.introScanDone && t > 0.9) {
      this.scanY += dt * 5.2;
      this.scanActive = Math.sin(Math.min(1, (this.scanY + 11.5) / 19.0) * Math.PI);
      if (this.scanY >= 7.5) {
        this.introScanDone = true;
        this.scanActive = 0;
      }
    } else if (this.scanContinuous) {
      this.scanY += dt * 4.4 * this.scanDir;
      if (this.scanY > 7.4) this.scanDir = -1;
      else if (this.scanY < -10.8) this.scanDir = 1;
      this.scanActive += (1.0 - this.scanActive) * Math.min(1, dt * 5);
    } else {
      this.scanActive += (0 - this.scanActive) * Math.min(1, dt * 5);
    }

    // Position & scale the hairline tomographic MRI scan ring to hug anatomical profile
    if (this.scanRing) {
      this.scanRing.position.y = this.scanY;
      const inCortex = this.scanY > -3.5;
      const normY = Math.max(-1, Math.min(1, (this.scanY - 1.4) / 5.4));
      const profile = Math.sqrt(Math.max(0.08, 1.0 - normY * normY));
      const rx = inCortex ? 5.9 * profile : 1.7;
      const rz = inCortex ? 8.4 * profile : 1.9;
      const orbitExpand = 1.0 + this.weights.y * 1.15 + this.weights.z * 0.9;
      this.scanRing.scale.set(rx * orbitExpand, 1, rz * orbitExpand);
      this.scanRingMat.opacity = this.scanActive * 0.28;
    }

    this.mouseActive += (this.mouseActiveTarget - this.mouseActive) * Math.min(1, dt * 6);

    if (this.cortexUniforms) {
      this.cortexUniforms.uTime.value = t;
      this.cortexUniforms.uWeights.value.copy(this.weights);
      this.cortexUniforms.uMouse3D.value.copy(this.mouse3D);
      this.cortexUniforms.uMouseActive.value = this.mouseActive;
      this.cortexUniforms.uScanY.value = this.scanY;
      this.cortexUniforms.uScanActive.value = this.scanActive;
      for (let i = 0; i < 4; i++) {
        this.cortexUniforms.uWaveAges.value[i] = t - this.waveStarts[i];
      }
    }

    if (this.nodeUniforms) {
      this.nodeUniforms.uTime.value = t;
      this.nodeUniforms.uWeights.value.copy(this.weights);
    }

    for (const ring of this.orbitRings) {
      const s = ring.userData;
      ring.material.opacity = s.baseOp + (s.orbitOp - s.baseOp) * this.weights.y;
      ring.rotation.z = t * 0.015;
    }

    for (const sRing of this.strataRings) {
      sRing.material.opacity = sRing.userData.op * this.weights.z;
      sRing.rotation.y = t * 0.02;
    }

    if (this.dustField) {
      this.dustField.rotation.y = t * 0.005;
    }

    if (this.camAnim) {
      const p = Math.min(1, (t - this.camAnim.startTime) / this.camAnim.duration);
      const ease = 1 - Math.pow(1 - p, 3);
      this.camera.position.lerpVectors(this.camAnim.fromPos, this.camAnim.toPos, ease);
      this.controls.target.lerpVectors(this.camAnim.fromTarget, this.camAnim.toTarget, ease);
      if (p >= 1) this.camAnim = null;
    }

    if (this.nodePoints) {
      const alphaAttr = this.nodePoints.geometry.getAttribute('aAlpha');
      const sizeAttr = this.nodePoints.geometry.getAttribute('aSize');
      let dirty = false;
      this.nodes.forEach((n, i) => {
        const next = n.currentAlpha + (n.targetAlpha - n.currentAlpha) * Math.min(1, dt * 8);
        if (Math.abs(next - n.currentAlpha) > 0.001) {
          n.currentAlpha = next;
          alphaAttr.setX(i, next);
          dirty = true;
        }
        const boost = n.id === this.selectedId ? 1.44 : n.id === this.hoveredId ? 1.28 : 1.0;
        const targetSize = n.baseSize * boost;
        const curSize = sizeAttr.getX(i);
        if (Math.abs(targetSize - curSize) > 0.01) {
          sizeAttr.setX(i, curSize + (targetSize - curSize) * Math.min(1, dt * 9));
          sizeAttr.needsUpdate = true;
        }
      });
      if (dirty) alphaAttr.needsUpdate = true;
    }

    // Update edge shader uniforms + decay live synapse bursts
    for (const line of this.edgeLines) {
      const u = line.userData;
      const uniforms = line.material.uniforms;
      u.burst = Math.max(0, u.burst - dt * 0.55);
      const effHot = Math.min(1.0, Math.max(u.targetHot, u.burst));
      const effOp = Math.min(0.85, Math.max(u.targetOpacity, u.baseOpacity + u.burst * 0.55));
      uniforms.uTime.value = t;
      uniforms.uWeights.value.copy(this.weights);
      uniforms.uOpacity.value += (effOp - uniforms.uOpacity.value) * Math.min(1, dt * 8);
      uniforms.uHot.value += (effHot - uniforms.uHot.value) * Math.min(1, dt * 8);
    }

    // Update traveling luminous spark particles along active Bezier white-matter tracts
    if (this.sparkPoints && this.sparkMeta.length > 0) {
      const posAttr = this.sparkPoints.geometry.getAttribute('position');
      const hotAttr = this.sparkPoints.geometry.getAttribute('aHot');
      const tmpC = new THREE.Vector3();
      const tmpO = new THREE.Vector3();
      const tmpS = new THREE.Vector3();
      const wx = this.weights.x;
      const wy = this.weights.y;
      const wz = this.weights.z;

      for (let i = 0; i < this.sparkMeta.length; i++) {
        const sm = this.sparkMeta[i];
        const hot = sm.line.material.uniforms.uHot.value;
        const spd = sm.speed * (1.0 + hot * 1.55);
        const u = (t * spd + sm.phase) % 1.0;

        sm.cCurve.getPoint(u, tmpC);
        sm.oCurve.getPoint(u, tmpO);
        sm.sCurve.getPoint(u, tmpS);

        posAttr.setXYZ(
          i,
          tmpC.x * wx + tmpO.x * wy + tmpS.x * wz,
          tmpC.y * wx + tmpO.y * wy + tmpS.y * wz,
          tmpC.z * wx + tmpO.z * wy + tmpS.z * wz
        );
        hotAttr.setX(i, hot);
      }
      posAttr.needsUpdate = true;
      hotAttr.needsUpdate = true;
    }

    // Subtle breathing lint warning rings around flagged nodes
    for (const r of this.issueRings) {
      const node = r.userData.node;
      r.position.copy(node.position);
      r.lookAt(this.camera.position);
      r.scale.setScalar(0.46 + Math.sin(t * 2.4 + node.phase) * 0.06);
      r.material.opacity = (0.34 + 0.24 * Math.sin(t * 2.4 + node.phase)) * node.currentAlpha;
    }

    if (this.selectRing.visible && this.selectedId) {
      const selNode = this.nodeMap.get(this.selectedId);
      if (selNode) this.selectRing.position.copy(selNode.position);
      this.selectRing.lookAt(this.camera.position);
      this.selectRing.scale.setScalar(0.56 + Math.sin(t * 2.0) * 0.04);
    }

    if (this.pulseRing.visible) {
      const elapsed = t - this.pulseStart;
      if (elapsed > 1.8) {
        this.pulseRing.visible = false;
      } else {
        const k = elapsed / 1.8;
        this.pulseRing.lookAt(this.camera.position);
        this.pulseRing.scale.setScalar(0.4 + k * 3.1);
        this.pulseRingMat.opacity = (1 - k) * 0.78;
      }
    }

    this.controls.update();
    this.composer.render();
    this.updateLabels();
  }
}
