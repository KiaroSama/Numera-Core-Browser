import assert from 'node:assert/strict';
import { execFile, spawn } from 'node:child_process';
import { createHash, randomBytes, randomUUID } from 'node:crypto';
import { constants, createReadStream } from 'node:fs';
import { access, mkdir, mkdtemp, readFile, realpath, rm, stat, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { delimiter, dirname, join, resolve } from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { promisify } from 'node:util';
import { chromium } from 'playwright-core';
import puppeteer from 'puppeteer-core';
import { Builder, By, until } from 'selenium-webdriver';
import chrome from 'selenium-webdriver/chrome.js';
import firefox from 'selenium-webdriver/firefox.js';
import { attachment, startFixtures } from './fixture-server.js';
import type { Fixtures } from './fixture-server.js';

const exec = promisify(execFile);
const timeout = 25_000;
const probeReady = '#probe-json:not(:empty)';

type Engine = 'chromium' | 'firefox';
type BinaryOrigin = 'runner_baseline' | 'source_compiled_numera' | 'provided_binary';
type OptionKey = 'chromium' | 'firefox' | 'output' | 'chromium-origin' | 'firefox-origin' | 'daemon-bin' | 'cli-bin';

const optionKeys = new Set<string>([
  'chromium',
  'firefox',
  'output',
  'chromium-origin',
  'firefox-origin',
  'daemon-bin',
  'cli-bin',
]);
const validOrigins = new Set<string>(['runner_baseline', 'source_compiled_numera', 'provided_binary']);

interface CliConfig {
  chromium?: string;
  firefox?: string;
  output?: string;
  'chromium-origin'?: BinaryOrigin;
  'firefox-origin'?: BinaryOrigin;
  'daemon-bin'?: string;
  'cli-bin'?: string;
}

interface BinaryInfo {
  readonly binary_path: string;
  readonly binary_sha256: string;
  readonly binary_bytes: number;
  readonly binary_origin: BinaryOrigin;
}

interface FingerprintProbe {
  readonly userAgent: string;
  readonly platform: string;
  readonly hardwareConcurrency: number;
  readonly maxTouchPoints: number;
  readonly screenWidth: number;
  readonly screenHeight: number;
  readonly webglVendor: string | null;
  readonly webglRenderer: string | null;
  readonly canvasHash: string;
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
  readonly workerHardwareConcurrency: number | null;
  readonly workerTimezone: string | null;
  readonly mediaDevicesCount: number | null;
  readonly speechVoicesCount: number | null;
}

interface PatchIdentity {
  readonly timezone: string;
  readonly screenWidth: number;
  readonly screenHeight: number;
  readonly screenAvailWidth: number;
  readonly screenAvailHeight: number;
  readonly screenColorDepth: number;
  readonly outerWidth: number;
  readonly outerHeight: number;
  readonly hardwareConcurrency: number;
  readonly maxTouchPoints: number;
  readonly webglVendor: string;
  readonly webglRenderer: string;
  readonly webglMaxTextureSize: number;
  readonly deviceMemory?: number;
  readonly locale?: string;
  readonly screenAvailLeft?: number;
  readonly screenAvailTop?: number;
}

interface ProbeOutcome {
  readonly status?: string;
  readonly reason?: string;
  readonly driver_path?: string;
  readonly driver_version?: string;
  readonly browser_version?: string;
  readonly fingerprint?: FingerprintProbe;
  readonly proxyHits?: number;
  readonly tunneledPageHits?: number;
  readonly directHits?: number;
  readonly launch_operation_id?: string;
  readonly stop_operation_id?: string;
  readonly startup_url_reached?: boolean;
}

interface TestResult extends ProbeOutcome {
  readonly test: string;
  readonly engine: string;
  readonly elapsed_ms: number;
  readonly status: string;
}

interface Report {
  readonly schema_version: number;
  readonly timestamp_utc: string;
  readonly binaries: Partial<Record<Engine, BinaryInfo>>;
  readonly results: Array<TestResult>;
}

function isOptionKey(key: string): key is OptionKey {
  return optionKeys.has(key);
}

function isBinaryOrigin(value: string): value is BinaryOrigin {
  return validOrigins.has(value);
}

function asJsonObject(value: unknown, label: string): object {
  assert(typeof value === 'object' && value !== null && !Array.isArray(value), `${label} must be a JSON object.`);
  return value;
}

function asStringField(record: object, key: string): string {
  const value: unknown = Object.getOwnPropertyDescriptor(record, key)?.value;
  assert(typeof value === 'string', `Expected string field: ${key}`);
  return value;
}

function options(argv: ReadonlyArray<string>): CliConfig {
  const raw = new Map<OptionKey, string>();
  for (let index = 0; index < argv.length; index += 2) {
    const flag = argv[index];
    const value = argv[index + 1];
    if (flag === undefined || !flag.startsWith('--')) {
      throw new Error(`Invalid option: ${flag ?? ''}`);
    }
    const key = flag.slice(2);
    if (!isOptionKey(key) || value === undefined || value.length === 0 || value.startsWith('--') || raw.has(key)) {
      throw new Error(`Invalid option: ${flag}`);
    }
    raw.set(key, value);
  }
  const chromiumPath = raw.get('chromium');
  const firefoxPath = raw.get('firefox');
  const daemonBin = raw.get('daemon-bin');
  const cliBin = raw.get('cli-bin');
  assert(chromiumPath || firefoxPath, 'Pass --chromium and/or --firefox.');
  assert(Boolean(daemonBin) === Boolean(cliBin), 'Pass both --daemon-bin and --cli-bin for NCB-2 smoke.');

  const config: CliConfig = {};
  if (chromiumPath !== undefined) {
    config.chromium = chromiumPath;
  }
  if (firefoxPath !== undefined) {
    config.firefox = firefoxPath;
  }
  const outputPath = raw.get('output');
  if (outputPath !== undefined) {
    config.output = outputPath;
  }
  if (daemonBin !== undefined) {
    config['daemon-bin'] = daemonBin;
  }
  if (cliBin !== undefined) {
    config['cli-bin'] = cliBin;
  }

  const chromiumOrigin = raw.get('chromium-origin');
  if (chromiumOrigin !== undefined) {
    assert(chromiumPath && isBinaryOrigin(chromiumOrigin), 'Invalid chromium binary origin.');
    config['chromium-origin'] = chromiumOrigin;
  }
  const firefoxOrigin = raw.get('firefox-origin');
  if (firefoxOrigin !== undefined) {
    assert(firefoxPath && isBinaryOrigin(firefoxOrigin), 'Invalid firefox binary origin.');
    config['firefox-origin'] = firefoxOrigin;
  }
  return config;
}

async function describeBinary(input: string, origin: BinaryOrigin): Promise<BinaryInfo> {
  const binary_path = await realpath(resolve(input));
  const info = await stat(binary_path);
  assert(info.isFile(), 'Browser path must be a regular file.');
  await access(binary_path, process.platform === 'win32' ? constants.F_OK : constants.X_OK);
  const hash = createHash('sha256');
  for await (const chunk of createReadStream(binary_path)) {
    const data: Buffer = Buffer.isBuffer(chunk) ? chunk : Buffer.from(String(chunk));
    hash.update(data);
  }
  return { binary_path, binary_sha256: hash.digest('hex'), binary_bytes: info.size, binary_origin: origin };
}

function readNullableString(data: object, key: string): string | null {
  const value: unknown = Object.getOwnPropertyDescriptor(data, key)?.value;
  assert(value === null || value === undefined || typeof value === 'string', `Invalid fingerprint field: ${key}`);
  return value ?? null;
}

function readNullableInteger(data: object, key: string): number | null {
  const value: unknown = Object.getOwnPropertyDescriptor(data, key)?.value;
  assert(
    value === null || value === undefined || (typeof value === 'number' && Number.isInteger(value)),
    `Invalid fingerprint field: ${key}`,
  );
  return value ?? null;
}

function readRequiredNonNegativeInteger(data: object, key: string): number {
  const value: unknown = Object.getOwnPropertyDescriptor(data, key)?.value;
  assert(typeof value === 'number' && Number.isInteger(value) && value >= 0, `Invalid fingerprint field: ${key}`);
  return value;
}

function fingerprint(text: string): FingerprintProbe {
  const data = asJsonObject(JSON.parse(text) as unknown, 'Fingerprint');
  const userAgent: unknown = Object.getOwnPropertyDescriptor(data, 'userAgent')?.value;
  assert(typeof userAgent === 'string' && userAgent.length > 0);
  const platform: unknown = Object.getOwnPropertyDescriptor(data, 'platform')?.value;
  assert(typeof platform === 'string');
  const canvasHash: unknown = Object.getOwnPropertyDescriptor(data, 'canvasHash')?.value;
  assert(typeof canvasHash === 'string');
  assert.match(canvasHash, /^[0-9a-f]{8}$/);

  const deviceMemory: unknown = Object.getOwnPropertyDescriptor(data, 'deviceMemory')?.value;
  assert(
    deviceMemory === null ||
      deviceMemory === undefined ||
      (typeof deviceMemory === 'number' && Number.isFinite(deviceMemory)),
    'Invalid fingerprint field: deviceMemory',
  );
  const languages: unknown = Object.getOwnPropertyDescriptor(data, 'languages')?.value;
  assert(
    languages === null ||
      languages === undefined ||
      (Array.isArray(languages) && languages.every((language): language is string => typeof language === 'string')),
    'Invalid fingerprint field: languages',
  );

  return {
    userAgent,
    platform,
    hardwareConcurrency: readRequiredNonNegativeInteger(data, 'hardwareConcurrency'),
    maxTouchPoints: readRequiredNonNegativeInteger(data, 'maxTouchPoints'),
    screenWidth: readRequiredNonNegativeInteger(data, 'screenWidth'),
    screenHeight: readRequiredNonNegativeInteger(data, 'screenHeight'),
    webglVendor: readNullableString(data, 'webglVendor'),
    webglRenderer: readNullableString(data, 'webglRenderer'),
    canvasHash,
    timezone: readNullableString(data, 'timezone'),
    locale: readNullableString(data, 'locale'),
    languages: languages ?? null,
    screenColorDepth: readNullableInteger(data, 'screenColorDepth'),
    screenAvailWidth: readNullableInteger(data, 'screenAvailWidth'),
    screenAvailHeight: readNullableInteger(data, 'screenAvailHeight'),
    screenAvailLeft: readNullableInteger(data, 'screenAvailLeft'),
    screenAvailTop: readNullableInteger(data, 'screenAvailTop'),
    outerWidth: readNullableInteger(data, 'outerWidth'),
    outerHeight: readNullableInteger(data, 'outerHeight'),
    screenX: readNullableInteger(data, 'screenX'),
    screenY: readNullableInteger(data, 'screenY'),
    deviceMemory: deviceMemory ?? null,
    webglMaxTextureSize: readNullableInteger(data, 'webglMaxTextureSize'),
    workerHardwareConcurrency: readNullableInteger(data, 'workerHardwareConcurrency'),
    workerTimezone: readNullableString(data, 'workerTimezone'),
    mediaDevicesCount: readNullableInteger(data, 'mediaDevicesCount'),
    speechVoicesCount: readNullableInteger(data, 'speechVoicesCount'),
  };
}

const patchIdentity: PatchIdentity = {
  timezone: 'Asia/Tokyo',
  screenWidth: 1600,
  screenHeight: 900,
  screenAvailWidth: 1500,
  screenAvailHeight: 860,
  screenColorDepth: 30,
  outerWidth: 1427,
  outerHeight: 807,
  hardwareConcurrency: 8,
  maxTouchPoints: 2,
  webglVendor: 'Numera Verified Vendor',
  webglRenderer: 'Numera Verified Renderer',
  webglMaxTextureSize: 2048,
};

function assertPatchValues(probe: FingerprintProbe, expected: PatchIdentity): void {
  const pairs: ReadonlyArray<[keyof PatchIdentity, string | number | undefined]> = [
    ['timezone', expected.timezone],
    ['screenWidth', expected.screenWidth],
    ['screenHeight', expected.screenHeight],
    ['screenAvailWidth', expected.screenAvailWidth],
    ['screenAvailHeight', expected.screenAvailHeight],
    ['screenColorDepth', expected.screenColorDepth],
    ['outerWidth', expected.outerWidth],
    ['outerHeight', expected.outerHeight],
    ['hardwareConcurrency', expected.hardwareConcurrency],
    ['maxTouchPoints', expected.maxTouchPoints],
    ['webglVendor', expected.webglVendor],
    ['webglRenderer', expected.webglRenderer],
    ['webglMaxTextureSize', expected.webglMaxTextureSize],
  ];
  for (const [key, value] of pairs) {
    if (value !== undefined) {
      assert.equal(probe[key], value, key);
    }
  }
  if (probe.workerHardwareConcurrency !== null && probe.workerHardwareConcurrency !== undefined) {
    assert.equal(probe.workerHardwareConcurrency, expected.hardwareConcurrency, 'workerHardwareConcurrency');
  }
  if (probe.workerTimezone !== null && probe.workerTimezone !== undefined) {
    assert.equal(probe.workerTimezone, expected.timezone, 'workerTimezone');
  }
}

async function blinkPatchProbe(executablePath: string, fixtures: Fixtures): Promise<ProbeOutcome> {
  const expected: PatchIdentity & { readonly deviceMemory: number } = { ...patchIdentity, deviceMemory: 2 };
  const languages = ['fr-CA', 'en-US'];
  const switches: ReadonlyArray<[string, string | number]> = [
    ['screen-width', expected.screenWidth],
    ['screen-height', expected.screenHeight],
    ['screen-avail-width', expected.screenAvailWidth],
    ['screen-avail-height', expected.screenAvailHeight],
    ['screen-color-depth', expected.screenColorDepth],
    ['webgl-vendor', expected.webglVendor],
    ['webgl-renderer', expected.webglRenderer],
    ['webgl-max-texture-size', expected.webglMaxTextureSize],
    ['timezone', expected.timezone],
    ['languages', languages.join(',')],
    ['hardware-concurrency', expected.hardwareConcurrency],
    ['device-memory', expected.deviceMemory],
    ['max-touch-points', expected.maxTouchPoints],
    ['window-outer-width', expected.outerWidth],
    ['window-outer-height', expected.outerHeight],
  ];
  const env: Record<string, string> = {};
  for (const [key, value] of Object.entries(process.env)) {
    if (value !== undefined) {
      env[key] = value;
    }
  }
  for (const [key, value] of switches) {
    env[`NUMERA_${key.replaceAll('-', '_').toUpperCase()}`] = String(value);
  }
  // The Windows renderer sandbox filters custom environment variables.
  const browser = await chromium.launch({
    executablePath,
    chromiumSandbox: true,
    timeout,
    args: switches.map(([key, value]) => `--numera-${key}=${value}`),
    env,
  });
  try {
    const page = await browser.newPage({ viewport: null });
    page.setDefaultTimeout(timeout);
    const response = await page.goto(`${fixtures.origin}/fingerprint`);
    assert(response !== null, 'Fingerprint page navigation returned null response.');
    assert.equal(response.status(), 200);
    const probe = fingerprint(await page.locator(probeReady).innerText());
    assertPatchValues(probe, expected);
    assert.deepEqual(probe.languages, languages, 'languages');
    return { fingerprint: probe };
  } finally {
    await browser.close();
  }
}

async function playwright(executablePath: string, fixtures: Fixtures): Promise<ProbeOutcome> {
  const browser = await chromium.launch({ executablePath, chromiumSandbox: true, timeout });
  try {
    const page = await browser.newPage({ acceptDownloads: true });
    page.setDefaultTimeout(timeout);
    const mainResponse = await page.goto(fixtures.origin);
    assert(mainResponse !== null, 'Fixture main navigation returned null response.');
    assert.equal(mainResponse.status(), 200);
    assert.equal(await page.locator('h1').innerText(), 'Numera E2E fixture');
    assert.equal(
      await page.frameLocator('iframe').frameLocator('iframe').locator('#inner').innerText(),
      'Nested fixture frame',
    );
    await page.getByLabel('Message').fill('submitted text');
    await page.getByRole('button', { name: 'Submit' }).click();
    assert.equal(await page.locator('#submitted').innerText(), 'submitted text');
    const [download] = await Promise.all([
      page.waitForEvent('download'),
      page.getByRole('link', { name: 'Download fixture' }).click(),
    ]);
    assert.equal(download.suggestedFilename(), 'numera-fixture.txt');
    const downloadPath = await download.path();
    assert(downloadPath !== null, 'Download path was null.');
    assert.equal(await readFile(downloadPath, 'utf8'), attachment);
    await page.goto(`${fixtures.origin}/fingerprint`);
    return { fingerprint: fingerprint(await page.locator(probeReady).innerText()) };
  } finally {
    await browser.close();
  }
}

async function puppeteerProbe(engine: Engine, executablePath: string, fixtures: Fixtures): Promise<ProbeOutcome> {
  const browser = await puppeteer.launch({
    browser: engine === 'chromium' ? 'chrome' : 'firefox',
    executablePath,
    headless: true,
    timeout,
    protocol: engine === 'chromium' ? 'cdp' : 'webDriverBiDi',
    protocolTimeout: timeout,
  });
  try {
    const page = await browser.newPage();
    page.setDefaultTimeout(timeout);
    page.setDefaultNavigationTimeout(timeout);
    const response = await page.goto(fixtures.origin);
    assert(response !== null, 'Puppeteer navigation returned null response.');
    assert.equal(response.status(), 200);
    assert.equal(await page.$eval('h1', (heading) => heading.textContent), 'Numera E2E fixture');
    await page.goto(`${fixtures.origin}/fingerprint`);
    await page.waitForSelector(probeReady);
    const text = await page.$eval(probeReady, (data) => data.textContent);
    assert(text !== null, 'Fingerprint probe element had no text.');
    return { fingerprint: fingerprint(text) };
  } finally {
    await browser.close();
  }
}

async function proxyProbe(executablePath: string, fixtures: Fixtures): Promise<ProbeOutcome> {
  const browser = await chromium.launch({
    executablePath,
    chromiumSandbox: true,
    timeout,
    proxy: { server: fixtures.proxy, bypass: '<-loopback>' },
  });
  try {
    const page = await browser.newPage();
    page.setDefaultTimeout(timeout);
    const response = await page.goto(`${fixtures.origin}/proxy`);
    assert(response !== null, 'Proxy probe navigation returned null response.');
    assert.equal(response.status(), 200);
    assert.equal(await page.locator('body').innerText(), 'Numera proxy fixture');
    const counts = fixtures.proxyCounts();
    assert(counts.proxyHits > 0 && counts.directHits === 0, 'Fixture was not reached exclusively through the proxy.');
    return counts;
  } finally {
    await browser.close();
  }
}

async function findDriver(name: 'chromedriver' | 'geckodriver'): Promise<string | undefined> {
  const exe = process.platform === 'win32' ? `${name}.exe` : name;
  const location = process.env[name === 'chromedriver' ? 'CHROMEWEBDRIVER' : 'GECKOWEBDRIVER'];
  const folders = [...(process.env['PATH'] ?? '').split(delimiter), location].filter((entry): entry is string =>
    Boolean(entry),
  );
  for (const folder of folders) {
    const candidate = join(folder, exe);
    try {
      await access(candidate, process.platform === 'win32' ? constants.F_OK : constants.X_OK);
      if ((await stat(candidate)).isFile()) {
        return await realpath(candidate);
      }
    } catch {
      // Keep looking for an installed executable.
    }
  }
  return undefined;
}

async function seleniumProbe(
  engine: Engine,
  executablePath: string,
  fixtures: Fixtures,
  firefoxPreferences?: Readonly<Record<string, string | number>>,
): Promise<ProbeOutcome> {
  const driverName = engine === 'chromium' ? 'chromedriver' : 'geckodriver';
  const driverPath = await findDriver(driverName);
  if (!driverPath) {
    return {
      status: 'SKIPPED_MISSING_DRIVER',
      reason: `${driverName} is not installed in the runner's driver locations or on PATH.`,
    };
  }
  const driverVersion = (await exec(driverPath, ['--version'], { timeout })).stdout.trim();
  const builder = new Builder().forBrowser(engine === 'chromium' ? 'chrome' : 'firefox');
  if (engine === 'chromium') {
    const browserVersion = (await exec(executablePath, ['--version'], { timeout })).stdout.trim();
    const driverMajor = driverVersion.match(/\b(\d+)\.\d+\./)?.[1];
    const browserMajor = browserVersion.match(/\b(\d+)\.\d+\./)?.[1];
    if (driverMajor && browserMajor && driverMajor !== browserMajor) {
      return {
        status: 'SKIPPED_INCOMPATIBLE_DRIVER',
        reason: 'ChromeDriver and Chromium major versions differ.',
        driver_path: driverPath,
        driver_version: driverVersion,
        browser_version: browserVersion,
      };
    }
    const chromeOptions = new chrome.Options();
    chromeOptions.setChromeBinaryPath(executablePath);
    chromeOptions.addArguments('--headless');
    builder.setChromeOptions(chromeOptions);
    builder.setChromeService(new chrome.ServiceBuilder(driverPath));
  } else {
    const browserOptions = new firefox.Options().setBinary(executablePath).addArguments('--headless');
    for (const [key, value] of Object.entries(firefoxPreferences ?? {})) {
      browserOptions.setPreference(key, value);
    }
    builder.setFirefoxOptions(browserOptions);
    builder.setFirefoxService(new firefox.ServiceBuilder(driverPath));
  }
  const driver = await builder.build();
  try {
    await driver.manage().setTimeouts({ pageLoad: timeout, script: timeout });
    await driver.get(fixtures.origin);
    assert.equal(await driver.findElement(By.css('h1')).getText(), 'Numera E2E fixture');
    await driver.get(`${fixtures.origin}/fingerprint`);
    const probe = await driver.wait(until.elementLocated(By.css(probeReady)), timeout);
    return { driver_path: driverPath, driver_version: driverVersion, fingerprint: fingerprint(await probe.getText()) };
  } finally {
    await driver.quit();
  }
}

async function geckoPatchProbe(executablePath: string, fixtures: Fixtures): Promise<ProbeOutcome> {
  const expected: PatchIdentity & {
    readonly locale: string;
    readonly screenAvailLeft: number;
    readonly screenAvailTop: number;
  } = { ...patchIdentity, locale: 'fr-CA', screenAvailLeft: 21, screenAvailTop: 32 };
  const result = await seleniumProbe('firefox', executablePath, fixtures, {
    'numera.identity.timezone': expected.timezone,
    'numera.identity.locale': expected.locale,
    'numera.identity.screen.width': expected.screenWidth,
    'numera.identity.screen.height': expected.screenHeight,
    'numera.identity.screen.availWidth': expected.screenAvailWidth,
    'numera.identity.screen.availHeight': expected.screenAvailHeight,
    'numera.identity.screen.colorDepth': expected.screenColorDepth,
    'numera.identity.screen.availLeft': expected.screenAvailLeft,
    'numera.identity.screen.availTop': expected.screenAvailTop,
    'numera.identity.window.outerWidth': expected.outerWidth,
    'numera.identity.window.outerHeight': expected.outerHeight,
    'numera.identity.hardwareConcurrency': expected.hardwareConcurrency,
    'numera.identity.maxTouchPoints': expected.maxTouchPoints,
    'numera.identity.webgl.vendor': expected.webglVendor,
    'numera.identity.webgl.renderer': expected.webglRenderer,
    'numera.identity.webgl.maxTextureSize': expected.webglMaxTextureSize,
  });
  assert(result.fingerprint, result.reason ?? 'Firefox patch probe did not produce a fingerprint.');
  assertPatchValues(result.fingerprint, expected);
  return result;
}

async function daemonProbe(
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
  const host = dirname(daemonBin);
  const suffix = process.platform === 'win32' ? '.exe' : '';
  const profiles = join(root, 'profiles');
  const args = [
    '--db',
    join(root, 'journal.sqlite'),
    '--endpoint',
    endpoint,
    '--profile-root',
    profiles,
    '--engine-host',
    join(host, `numera-core-engine-host${suffix}`),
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

async function main(): Promise<void> {
  const config = options(process.argv.slice(2));
  const output = resolve(config.output ?? 'e2e-report.json');
  const report: Report = {
    schema_version: 1,
    timestamp_utc: new Date().toISOString(),
    binaries: {},
    results: [],
  };
  async function run(test: string, engine: string, action: () => Promise<ProbeOutcome | void>): Promise<void> {
    const start = performance.now();
    let result: ProbeOutcome & { readonly status: string };
    try {
      const outcome = await action();
      result = { status: 'PASS', ...(outcome ?? {}) };
    } catch (error) {
      const message = error instanceof Error ? error.message : String(error);
      const reason = message.replaceAll(/\b[0-9a-f]{64}\b/gi, '[REDACTED]');
      result = { status: 'FAIL', reason: reason.slice(0, 2000) };
    }
    report.results.push({ test, engine, elapsed_ms: performance.now() - start, ...result });
  }
  try {
    for (const engine of ['chromium', 'firefox'] as const) {
      const binaryPath = config[engine];
      if (!binaryPath) {
        continue;
      }
      const origin: BinaryOrigin = config[`${engine}-origin`] ?? 'provided_binary';
      await run('binary_identity', engine, async () => {
        report.binaries[engine] = await describeBinary(binaryPath, origin);
      });
    }
    const fixtures = await startFixtures();
    try {
      const chromeBin = report.binaries.chromium?.binary_path;
      const firefoxBin = report.binaries.firefox?.binary_path;
      const chromiumOrigin = report.binaries.chromium?.binary_origin;
      const firefoxOrigin = report.binaries.firefox?.binary_origin;
      if (chromeBin) {
        await run('playwright_cdp', 'chromium', () => playwright(chromeBin, fixtures));
        await run('puppeteer_cdp', 'chromium', () => puppeteerProbe('chromium', chromeBin, fixtures));
        await run('http_proxy_routing', 'chromium', () => proxyProbe(chromeBin, fixtures));
        await run('selenium_webdriver', 'chromium', () => seleniumProbe('chromium', chromeBin, fixtures));
        if (chromiumOrigin === 'source_compiled_numera') {
          await run('blink_cpp_patches', 'chromium', () => blinkPatchProbe(chromeBin, fixtures));
        }
      }
      if (firefoxBin) {
        await run('puppeteer_bidi', 'firefox', () => puppeteerProbe('firefox', firefoxBin, fixtures));
        await run('selenium_webdriver', 'firefox', () => seleniumProbe('firefox', firefoxBin, fixtures));
        if (firefoxOrigin === 'source_compiled_numera') {
          await run('gecko_cpp_patches', 'firefox', () => geckoPatchProbe(firefoxBin, fixtures));
        }
      }
      if (config['daemon-bin']) {
        await run('ncb2_session_lifecycle', 'chromium', () => daemonProbe(config, report.binaries.chromium, fixtures));
      }
    } finally {
      await fixtures.close();
    }
  } catch (error) {
    await run('fixture_lifecycle', 'control_plane', () => {
      throw error;
    });
  } finally {
    await mkdir(dirname(output), { recursive: true });
    await writeFile(output, `${JSON.stringify(report, null, 2)}\n`, 'utf8');
  }
  if (report.results.some(({ status }) => status === 'FAIL')) {
    process.exitCode = 1;
  }
}

main().catch((error: unknown) => {
  console.error(error instanceof Error ? error.message : String(error));
  process.exitCode = 1;
});
