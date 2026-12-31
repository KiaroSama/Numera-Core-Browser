import assert from 'node:assert/strict';
import { execFile, spawn } from 'node:child_process';
import { randomBytes, randomUUID } from 'node:crypto';
import { mkdir, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { promisify } from 'node:util';
import type { Fixtures } from './fixture-server.js';

const exec = promisify(execFile);
export const timeout = 25_000;

export type BinaryOrigin = 'runner_baseline' | 'source_compiled_numera' | 'provided_binary';

export interface CliConfig {
  chromium?: string;
  firefox?: string;
  output?: string;
  'chromium-origin'?: BinaryOrigin;
  'firefox-origin'?: BinaryOrigin;
  'daemon-bin'?: string;
  'cli-bin'?: string;
}

export interface BinaryInfo {
  readonly binary_path: string;
  readonly binary_sha256: string;
  readonly binary_bytes: number;
  readonly binary_origin: BinaryOrigin;
}

export interface MediaCodecsProbe {
  readonly h264: string;
  readonly vp9: string;
  readonly aac: string;
  readonly opus: string;
}

export interface FingerprintProbe {
  readonly userAgent: string;
  readonly platform: string;
  readonly hardwareConcurrency: number;
  readonly maxTouchPoints: number;
  readonly screenWidth: number;
  readonly screenHeight: number;
  readonly webglVendor: string | null;
  readonly webglRenderer: string | null;
  readonly canvasHash: string;
  readonly canvasToBlobHash: string | null;
  readonly offscreenCanvasToBlobHash: string | null;
  readonly timezone: string | null;
  readonly locale: string | null;
  readonly languages: ReadonlyArray<string> | null;
  readonly screenColorDepth: number | null;
  readonly screenAvailWidth: number | null;
  readonly screenAvailHeight: number | null;
  readonly screenAvailLeft: number | null;
  readonly screenAvailTop: number | null;
  readonly outerWidth: number | null;
  readonly outerHeight: number | null;
  readonly screenX: number | null;
  readonly screenY: number | null;
  readonly deviceMemory: number | null;
  readonly webglMaxTextureSize: number | null;
  readonly webgl2MaxViewportDims: readonly [number, number] | null;
  readonly webgl2MaxTextureAnisotropy: number | null;
  readonly webgl2ExtensionsCount: number | null;
  readonly audioSampleRate: number | null;
  readonly audioBaseLatency: number | null;
  readonly mediaCodecs: MediaCodecsProbe | null;
  readonly batteryCharging: boolean | null;
  readonly batteryLevel: number | null;
  readonly connectionEffectiveType: string | null;
  readonly connectionDownlink: number | null;
  readonly connectionRtt: number | null;
  readonly prefersColorSchemeDark: boolean | null;
  readonly prefersReducedMotion: boolean | null;
  readonly screenOrientationType: string | null;
  readonly devicePixelRatio: number | null;
  readonly workerHardwareConcurrency: number | null;
  readonly workerTimezone: string | null;
  readonly mediaDevicesCount: number | null;
  readonly speechVoicesCount: number | null;
  readonly blobNativeEol: string | null;
  readonly vendor?: string | null;
  readonly anyPointerFine?: boolean | null;
  readonly anyHoverHover?: boolean | null;
}

export interface HttpHeadersProbe {
  readonly userAgent: string | null;
  readonly acceptLanguage: string | null;
  readonly clientHints: Readonly<Record<string, string>>;
}

export interface ProbeOutcome {
  readonly status?: string;
  readonly reason?: string;
  readonly driver_path?: string;
  readonly driver_version?: string;
  readonly browser_version?: string;
  readonly fingerprint?: FingerprintProbe;
  readonly http_headers?: HttpHeadersProbe;
  readonly proxyHits?: number;
  readonly tunneledPageHits?: number;
  readonly directHits?: number;
  readonly launch_operation_id?: string;
  readonly stop_operation_id?: string;
  readonly startup_url_reached?: boolean;
}

export function asJsonObject(value: unknown, label: string): object {
  assert(typeof value === 'object' && value !== null && !Array.isArray(value), `${label} must be a JSON object.`);
  return value;
}

export function asStringField(record: object, key: string): string {
  const value: unknown = Object.getOwnPropertyDescriptor(record, key)?.value;
  assert(typeof value === 'string', `Expected string field: ${key}`);
  return value;
}

export async function daemonProbe(
  config: CliConfig,
  binary: BinaryInfo | undefined,
  fixtures: Fixtures,
): Promise<ProbeOutcome> {
  assert(binary, 'The CLI registers a Chromium profile by default; this smoke requires --chromium.');
  assert(config['daemon-bin'] && config['cli-bin'], 'Missing daemon or CLI binary path.');
  const root = await mkdtemp(join(tmpdir(), 'ncb-e2e-'));
  const daemonBin = resolve(config['daemon-bin']);
  const cliBin = resolve(config['cli-bin']);
  const endpoint = process.platform === 'win32' ? `\\\\.\\pipe\\numera-e2e-${randomUUID()}` : join(root, 'c.sock');
  const env = { ...process.env, NUMERA_CORE_AUTH_TOKEN: randomBytes(32).toString('hex') };
  const profiles = join(root, 'profiles');
  const args = [
    '__daemon',
    '--db',
    join(root, 'journal.sqlite'),
    '--endpoint',
    endpoint,
    '--profile-root',
    profiles,
    '--engine-host',
    daemonBin,
    '--chromium-exe',
    binary.binary_path,
    '--chromium-digest',
    `sha256:${binary.binary_sha256}`,
  ];
  const cli = async (...command: Array<string>): Promise<object> => {
    const result = await exec(cliBin, ['--json', '--endpoint', endpoint, '--log-dir', join(root, 'logs'), ...command], {
      env,
      timeout,
    });
    return asJsonObject(JSON.parse(result.stdout) as unknown, 'CLI JSON stdout');
  };
  let startupError: Error | undefined;
  let sessionId: string | undefined;
  const initialVisits = fixtures.mainVisits();
  // nosemgrep: javascript.lang.security.detect-child-process.detect-child-process -- local test binary invoked directly with shell disabled
  const daemon = spawn(daemonBin, args, { env, shell: false, stdio: 'ignore' });
  const closed = new Promise<void>((done) => {
    daemon.once('close', () => {
      done();
    });
  });
  daemon.on('error', (error: Error) => {
    startupError = error;
  });
  try {
    const deadline = performance.now() + timeout;
    for (;;) {
      if (startupError) {
        throw startupError;
      }
      if (daemon.exitCode !== null) {
        throw new Error(`Daemon exited (${daemon.exitCode}).`);
      }
      try {
        await cli('daemon', 'status');
        break;
      } catch (error) {
        if (performance.now() >= deadline) {
          throw error;
        }
        await delay(150);
      }
    }
    const profile = randomUUID();
    await Promise.all(['data', 'cache'].map((name) => mkdir(join(profiles, profile, name), { recursive: true })));
    const registration = join(root, 'registration.json');
    await writeFile(registration, JSON.stringify({ profile_id: profile, resource_grant: profile }));
    await cli('profile', 'register', '--spec', registration);
    const snapshot = join(root, 'launch.json');
    await writeFile(
      snapshot,
      JSON.stringify({
        profile_id: profile,
        launch_id: randomUUID(),
        idempotency_key: randomUUID(),
        authority_ref: 'local',
        engine: 'chromium',
        build_policy: 'approved_stable',
        device_mode: 'desktop',
        required_capabilities: [],
        identity: { schema_revision: 1, seed: '12'.repeat(32), strict: false },
        startup_urls: [`${fixtures.origin}/`],
        extension_refs: [],
        chrome_theme: { token_revision: '1.0.0', mode: 'dark' },
        website_appearance: 'follow_profile_default',
        resource_grant: profile,
        network_policy: 'direct',
        lifetime_policy: 'retain_until_explicit_stop',
      }),
    );
    const plan = await cli('launch', 'plan', '--snapshot', snapshot);
    const launch = await cli(
      'session',
      'launch',
      '--snapshot',
      snapshot,
      '--plan-digest',
      asStringField(plan, 'plan_digest'),
    );
    const lock = asJsonObject(
      JSON.parse(await readFile(join(profiles, profile, 'data', '.numera-profile.lock.json'), 'utf8')) as unknown,
      'Profile lock file',
    );
    sessionId = asStringField(lock, 'session_id');
    const launchOpId = asStringField(launch, 'operation_id');
    assert.equal(asStringField(await cli('operation', 'get', launchOpId), 'state'), 'succeeded');
    assert.equal(asStringField(await cli('session', 'get', sessionId), 'lifecycle'), 'running');
    const browserDeadline = performance.now() + timeout;
    while (fixtures.mainVisits() <= initialVisits && performance.now() < browserDeadline) {
      await delay(100);
    }
    assert(fixtures.mainVisits() > initialVisits, 'The daemon browser did not reach its startup URL.');
    const stop = await cli('session', 'stop', sessionId);
    const stopOpId = asStringField(stop, 'operation_id');
    assert.equal(asStringField(await cli('operation', 'get', stopOpId), 'state'), 'succeeded');
    assert.equal(asStringField(await cli('session', 'get', sessionId), 'lifecycle'), 'stopped');
    sessionId = undefined;
    return { launch_operation_id: launchOpId, stop_operation_id: stopOpId, startup_url_reached: true };
  } finally {
    try {
      if (sessionId) {
        await cli('session', 'stop', sessionId);
      }
    } finally {
      if (daemon.pid && daemon.exitCode === null && daemon.signalCode === null) {
        daemon.kill('SIGKILL');
      }
      await closed;
      await rm(root, { recursive: true, force: true });
    }
  }
}
