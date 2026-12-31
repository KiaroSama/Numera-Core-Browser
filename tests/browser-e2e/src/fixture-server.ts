import { once } from 'node:events';
import { createServer, request } from 'node:http';
import type { IncomingMessage, Server } from 'node:http';
import { connect } from 'node:net';
import type { Duplex } from 'node:stream';

const host = '127.0.0.1';
export const attachment = 'Numera fixture download\n';

const main = `<!doctype html><meta charset="utf-8"><title>Numera E2E fixture</title>
<h1>Numera E2E fixture</h1>
<form><label>Message <input name="message"></label><button>Submit</button></form>
<output id="submitted"></output><iframe title="Outer fixture" src="/frame"></iframe>
<a href="/download">Download fixture</a>
<script>document.querySelector('form').onsubmit = (event) => {
  event.preventDefault();
  document.querySelector('#submitted').textContent = new FormData(event.target).get('message');
};</script>`;

const fingerprint = `<!doctype html><meta charset="utf-8"><title>Fixture fingerprint</title>
<pre id="probe-json"></pre><script type="module">
function fnv1a(bytes) {
  let hash = 2166136261;
  for (const byte of bytes) hash = Math.imul(hash ^ byte, 16777619);
  return (hash >>> 0).toString(16).padStart(8, '0');
}

async function optionalProbe(read) {
  let timer;
  try {
    return await Promise.race([
      read(),
      new Promise((resolve) => { timer = setTimeout(resolve, 1500, null); }),
    ]);
  } catch {
    return null;
  } finally {
    clearTimeout(timer);
  }
}

async function workerFingerprint() {
  let url;
  let worker;
  try {
    url = URL.createObjectURL(new Blob([
      'postMessage({ hardwareConcurrency: navigator.hardwareConcurrency,',
      'timezone: globalThis.Intl?.DateTimeFormat?.().resolvedOptions().timeZone });',
    ], { type: 'text/javascript' }));
    worker = new Worker(url);
    return await optionalProbe(() => new Promise((resolve) => {
      worker.onmessage = ({ data }) => resolve(data);
      worker.onerror = (event) => { event.preventDefault(); resolve(null); };
    }));
  } catch {
    return null;
  } finally {
    worker?.terminate();
    if (url) URL.revokeObjectURL(url);
  }
}

async function canvasBlobHash(target) {
  return await optionalProbe(async () => {
    const blob = await new Promise((resolve) => target.toBlob(resolve, 'image/png'));
    if (!blob) return null;
    return fnv1a(new Uint8Array(await blob.arrayBuffer()));
  });
}

async function offscreenBlobHash() {
  return await optionalProbe(async () => {
    if (typeof OffscreenCanvas !== 'function') return null;
    const offscreen = new OffscreenCanvas(48, 32);
    const ctx = offscreen.getContext('2d');
    if (!ctx) return null;
    ctx.fillStyle = '#13579b';
    ctx.fillRect(1, 2, 40, 30);
    ctx.fillText('Numera', 4, 12);
    const blob = await offscreen.convertToBlob({ type: 'image/png' });
    return fnv1a(new Uint8Array(await blob.arrayBuffer()));
  });
}

async function audioProfile() {
  return await optionalProbe(async () => {
    const Ctor = globalThis.AudioContext || globalThis.webkitAudioContext;
    if (typeof Ctor !== 'function') return null;
    const audio = new Ctor();
    try {
      const sampleRate = Number.isFinite(audio.sampleRate) ? audio.sampleRate : null;
      const baseLatency = Number.isFinite(audio.baseLatency) ? audio.baseLatency : null;
      return { sampleRate, baseLatency };
    } finally {
      await audio.close().catch(() => {});
    }
  });
}

const canvas = document.createElement('canvas');
const context = canvas.getContext('2d');
context.fillStyle = '#13579b';
context.fillRect(1, 2, 40, 30);
context.fillText('Numera', 4, 12);
const canvasHash = fnv1a(context.getImageData(0, 0, 48, 32).data);
const webgl = document.createElement('canvas').getContext('webgl');
const debug = webgl?.getExtension('WEBGL_debug_renderer_info');
const webgl2 = document.createElement('canvas').getContext('webgl2');
const aniso = webgl2?.getExtension('EXT_texture_filter_anisotropy');
const rawViewportDims = webgl2?.getParameter(webgl2.MAX_VIEWPORT_DIMS);
const webgl2MaxViewportDims = rawViewportDims && rawViewportDims.length >= 2
  ? [Number(rawViewportDims[0]), Number(rawViewportDims[1])]
  : null;
const intl = globalThis.Intl?.DateTimeFormat?.().resolvedOptions();
const video = document.createElement('video');
const audioEl = document.createElement('audio');
const conn = navigator.connection;
const [worker, mediaDevicesCount, speechVoicesCount, canvasToBlobHash, offscreenCanvasToBlobHash, audio, battery, blobNativeEol] =
  await Promise.all([
    workerFingerprint(),
    optionalProbe(async () => (await navigator.mediaDevices?.enumerateDevices?.())?.length ?? null),
    optionalProbe(() => window.speechSynthesis?.getVoices?.().length ?? null),
    canvasBlobHash(canvas),
    offscreenBlobHash(),
    audioProfile(),
    optionalProbe(async () => {
      if (typeof navigator.getBattery !== 'function') return null;
      const bat = await navigator.getBattery();
      return { charging: Boolean(bat.charging), level: Number.isFinite(bat.level) ? bat.level : null };
    }),
    optionalProbe(async () => ((await new Blob(['a\\nb'], { endings: 'native' }).text()).includes('\\r\\n') ? 'crlf' : 'lf')),
  ]);
document.querySelector('#probe-json').textContent = JSON.stringify({
  userAgent: navigator.userAgent, platform: navigator.platform,
  vendor: navigator.vendor ?? null,
  anyPointerFine: globalThis.matchMedia?.('(any-pointer: fine)')?.matches ?? null,
  anyHoverHover: globalThis.matchMedia?.('(any-hover: hover)')?.matches ?? null,
  hardwareConcurrency: navigator.hardwareConcurrency, maxTouchPoints: navigator.maxTouchPoints,
  screenWidth: screen.width, screenHeight: screen.height,
  webglVendor: webgl?.getParameter(debug?.UNMASKED_VENDOR_WEBGL ?? webgl.VENDOR) ?? null,
  webglRenderer: webgl?.getParameter(debug?.UNMASKED_RENDERER_WEBGL ?? webgl.RENDERER) ?? null,
  canvasHash,
  canvasToBlobHash,
  offscreenCanvasToBlobHash,
  timezone: intl?.timeZone ?? null, locale: intl?.locale ?? null,
  languages: Array.from(navigator.languages || []),
  screenColorDepth: screen.colorDepth,
  screenAvailWidth: screen.availWidth, screenAvailHeight: screen.availHeight,
  screenAvailLeft: screen.availLeft ?? 0, screenAvailTop: screen.availTop ?? 0,
  outerWidth: window.outerWidth, outerHeight: window.outerHeight,
  screenX: window.screenX, screenY: window.screenY,
  deviceMemory: typeof navigator.deviceMemory === 'number' ? navigator.deviceMemory : null,
  webglMaxTextureSize: webgl?.getParameter(webgl.MAX_TEXTURE_SIZE) ?? null,
  webgl2MaxViewportDims,
  webgl2MaxTextureAnisotropy: aniso ? (webgl2?.getParameter(aniso.MAX_TEXTURE_MAX_ANISOTROPY_EXT) ?? null) : null,
  webgl2ExtensionsCount: webgl2?.getSupportedExtensions?.()?.length ?? null,
  audioSampleRate: audio?.sampleRate ?? null,
  audioBaseLatency: audio?.baseLatency ?? null,
  mediaCodecs: {
    h264: video.canPlayType('video/mp4; codecs="avc1.42E01E"'),
    vp9: video.canPlayType('video/webm; codecs="vp9"'),
    aac: audioEl.canPlayType('audio/mp4; codecs="mp4a.40.2"'),
    opus: audioEl.canPlayType('audio/ogg; codecs="opus"'),
  },
  batteryCharging: battery?.charging ?? null,
  batteryLevel: battery?.level ?? null,
  connectionEffectiveType: typeof conn?.effectiveType === 'string' ? conn.effectiveType : null,
  connectionDownlink: typeof conn?.downlink === 'number' && Number.isFinite(conn.downlink) ? conn.downlink : null,
  connectionRtt: typeof conn?.rtt === 'number' && Number.isFinite(conn.rtt) ? conn.rtt : null,
  prefersColorSchemeDark: globalThis.matchMedia?.('(prefers-color-scheme: dark)')?.matches ?? null,
  prefersReducedMotion: globalThis.matchMedia?.('(prefers-reduced-motion: reduce)')?.matches ?? null,
  screenOrientationType: screen.orientation?.type ?? null,
  devicePixelRatio: Number.isFinite(window.devicePixelRatio) ? window.devicePixelRatio : null,
  workerHardwareConcurrency: worker?.hardwareConcurrency ?? null,
  workerTimezone: worker?.timezone ?? null,
  mediaDevicesCount, speechVoicesCount, blobNativeEol,
});</script>`;

export interface ProxyCounts {
  readonly proxyHits: number;
  readonly tunneledPageHits: number;
  readonly directHits: number;
}

export interface Fixtures {
  readonly origin: string;
  readonly proxy: string;
  mainVisits: () => number;
  proxyCounts: () => ProxyCounts;
  close: () => Promise<void>;
}

async function listen(server: Server): Promise<number> {
  server.listen(0, host);
  await once(server, 'listening');
  const address = server.address();
  if (address === null || typeof address === 'string') {
    throw new Error('Expected fixture server to bind to a TCP loopback port.');
  }
  return address.port;
}

function close(server: Server): Promise<void> {
  return new Promise<void>((resolve) => {
    server.close(() => {
      resolve();
    });
    server.closeAllConnections();
  });
}

function parseLoopbackPath(rawUrl: string | undefined): string | null {
  if (!rawUrl || !rawUrl.startsWith('/')) {
    return null;
  }
  try {
    const parsed = new URL(rawUrl, `http://${host}`);
    return `${parsed.pathname}${parsed.search}`;
  } catch {
    return null;
  }
}

export async function startFixtures(): Promise<Fixtures> {
  let visits = 0;
  let directHits = 0;
  let proxyHits = 0;
  let tunneledPageHits = 0;
  const tunnelPorts = new Set<number>();

  // Intentionally HTTP on loopback (127.0.0.1) only (Snyk javascript/HttpToHttps/test):
  // self-signed TLS requires driver-specific insecure-cert flags across Chromium, Firefox,
  // and Selenium, which would alter browser security posture and complicate HTTP proxy E2E.
  const server = createServer((req: IncomingMessage, res) => {
    res.setHeader('Cache-Control', 'no-store');
    res.setHeader('Content-Type', 'text/html; charset=utf-8');
    switch (parseLoopbackPath(req.url)) {
      case '/':
        visits += 1;
        res.end(main);
        break;
      case '/frame':
        res.end('<p>Fixture frame</p><iframe title="Inner fixture" src="/frame?inner"></iframe>');
        break;
      case '/frame?inner':
        res.end('<p id="inner">Nested fixture frame</p>');
        break;
      case '/download':
        res.setHeader('Content-Type', 'application/octet-stream');
        res.setHeader('Content-Disposition', 'attachment; filename="numera-fixture.txt"');
        res.end(attachment);
        break;
      case '/fingerprint':
        res.end(fingerprint);
        break;
      case '/headers': {
        const safeHeaders = new Map<string, string>();
        for (const [key, value] of Object.entries(req.headers)) {
          const text = Array.isArray(value) ? value.join(', ') : (value ?? '');
          safeHeaders.set(key, text);
        }
        res.setHeader('Content-Type', 'application/json; charset=utf-8');
        res.setHeader('X-Content-Type-Options', 'nosniff');
        const payload = JSON.stringify({ headers: Object.fromEntries(safeHeaders) });
        res.end(payload.replaceAll('<', String.raw`\u003c`));
        break;
      }
      case '/proxy': {
        const remotePort = req.socket.remotePort;
        if (remotePort !== undefined && tunnelPorts.has(remotePort)) {
          tunneledPageHits += 1;
        } else if (req.headers['x-numera-fixture-proxy'] !== 'yes') {
          directHits += 1;
        }
        res.end('Numera proxy fixture');
        break;
      }
      default:
        res.writeHead(404).end();
    }
  });

  const port = await listen(server);
  const authority = `${host}:${port}`;
  const proxyTargetUrl = `http://${authority}/proxy`;
  const tunnels = new Set<Duplex>();

  // Loopback-only HTTP forward proxy accepting solely the local /proxy fixture endpoint.
  const proxy = createServer((req: IncomingMessage, res) => {
    if (req.method !== 'GET' || req.url !== proxyTargetUrl) {
      res.writeHead(403).end();
      return;
    }
    proxyHits += 1;
    const upstream = request(
      proxyTargetUrl,
      {
        headers: { 'x-numera-fixture-proxy': 'yes' },
        timeout: 5000,
      },
      (answer) => {
        res.writeHead(answer.statusCode ?? 502, answer.headers);
        answer.pipe(res);
      },
    );
    upstream.on('timeout', () => {
      upstream.destroy();
    });
    upstream.on('error', () => {
      if (!res.headersSent) {
        res.writeHead(502);
      }
      res.end();
    });
    upstream.end();
  });

  proxy.on('connect', (req, downstream, head) => {
    downstream.on('error', () => {
      downstream.destroy();
    });
    if (req.url !== authority) {
      downstream.end('HTTP/1.1 403 Forbidden\r\nConnection: close\r\n\r\n');
      return;
    }
    const upstream = connect(port, host);
    tunnels.add(downstream);
    downstream.once('close', () => {
      tunnels.delete(downstream);
      upstream.destroy();
    });
    let tunnelPort: number | undefined;
    upstream.once('close', () => {
      if (tunnelPort !== undefined) {
        tunnelPorts.delete(tunnelPort);
      }
      downstream.destroy();
    });
    upstream.once('error', () => {
      downstream.destroy();
    });
    upstream.once('connect', () => {
      tunnelPort = upstream.localPort;
      if (tunnelPort !== undefined) {
        tunnelPorts.add(tunnelPort);
      }
      downstream.write('HTTP/1.1 200 Connection Established\r\n\r\n');
      if (head.length > 0) {
        upstream.write(head);
      }
      downstream.pipe(upstream).pipe(downstream);
    });
  });

  let proxyPort: number;
  try {
    proxyPort = await listen(proxy);
  } catch (error) {
    await close(server);
    throw error;
  }

  return {
    origin: `http://${authority}`,
    proxy: `http://${host}:${proxyPort}`,
    mainVisits: () => visits,
    proxyCounts: () => ({ proxyHits, tunneledPageHits, directHits }),
    close: async () => {
      for (const tunnel of tunnels) {
        tunnel.destroy();
      }
      await Promise.all([close(proxy), close(server)]);
    },
  };
}
