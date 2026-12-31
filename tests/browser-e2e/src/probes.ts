import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { constants } from 'node:fs';
import { access, readFile, realpath, stat } from 'node:fs/promises';
import { delimiter, join } from 'node:path';
import { promisify } from 'node:util';
import { chromium } from 'playwright-core';
import puppeteer from 'puppeteer-core';
import { Builder, By, until } from 'selenium-webdriver';
import chrome from 'selenium-webdriver/chrome.js';
import firefox from 'selenium-webdriver/firefox.js';
import { asJsonObject, asStringField, timeout } from './daemon-client.js';
import type { FingerprintProbe, HttpHeadersProbe, MediaCodecsProbe, ProbeOutcome } from './daemon-client.js';
import { attachment } from './fixture-server.js';
import type { Fixtures } from './fixture-server.js';

const exec = promisify(execFile);
const probeReady = '#probe-json:not(:empty)';

export type Engine = 'chromium' | 'firefox';

export interface PatchIdentity {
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

function readNullableNumber(data: object, key: string): number | null {
  const value: unknown = Object.getOwnPropertyDescriptor(data, key)?.value;
  assert(
    value === null || value === undefined || (typeof value === 'number' && Number.isFinite(value)),
    `Invalid fingerprint field: ${key}`,
  );
  return value ?? null;
}

function readNullableBoolean(data: object, key: string): boolean | null {
  const value: unknown = Object.getOwnPropertyDescriptor(data, key)?.value;
  assert(value === null || value === undefined || typeof value === 'boolean', `Invalid fingerprint field: ${key}`);
  return value ?? null;
}

function readRequiredNonNegativeInteger(data: object, key: string): number {
  const value: unknown = Object.getOwnPropertyDescriptor(data, key)?.value;
  assert(typeof value === 'number' && Number.isInteger(value) && value >= 0, `Invalid fingerprint field: ${key}`);
  return value;
}

function readNullablePair(data: object, key: string): readonly [number, number] | null {
  const value: unknown = Object.getOwnPropertyDescriptor(data, key)?.value;
  if (value === null || value === undefined) {
    return null;
  }
  assert(
    Array.isArray(value) &&
      value.length === 2 &&
      typeof value[0] === 'number' &&
      Number.isFinite(value[0]) &&
      typeof value[1] === 'number' &&
      Number.isFinite(value[1]),
    `Invalid fingerprint field: ${key}`,
  );
  return [value[0], value[1]];
}

function readMediaCodecs(data: object): MediaCodecsProbe | null {
  const value: unknown = Object.getOwnPropertyDescriptor(data, 'mediaCodecs')?.value;
  if (value === null || value === undefined) {
    return null;
  }
  const obj = asJsonObject(value, 'mediaCodecs');
  return {
    h264: asStringField(obj, 'h264'),
    vp9: asStringField(obj, 'vp9'),
    aac: asStringField(obj, 'aac'),
    opus: asStringField(obj, 'opus'),
  };
}

export function fingerprint(text: string): FingerprintProbe {
  const data = asJsonObject(JSON.parse(text) as unknown, 'Fingerprint');
  const userAgent = asStringField(data, 'userAgent');
  assert(userAgent.length > 0, 'Expected non-empty userAgent.');
  const platform = asStringField(data, 'platform');
  const canvasHash = asStringField(data, 'canvasHash');
  assert.match(canvasHash, /^[0-9a-f]{8}$/);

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
    canvasToBlobHash: readNullableString(data, 'canvasToBlobHash'),
    offscreenCanvasToBlobHash: readNullableString(data, 'offscreenCanvasToBlobHash'),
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
    deviceMemory: readNullableNumber(data, 'deviceMemory'),
    webglMaxTextureSize: readNullableInteger(data, 'webglMaxTextureSize'),
    webgl2MaxViewportDims: readNullablePair(data, 'webgl2MaxViewportDims'),
    webgl2MaxTextureAnisotropy: readNullableNumber(data, 'webgl2MaxTextureAnisotropy'),
    webgl2ExtensionsCount: readNullableInteger(data, 'webgl2ExtensionsCount'),
    audioSampleRate: readNullableNumber(data, 'audioSampleRate'),
    audioBaseLatency: readNullableNumber(data, 'audioBaseLatency'),
    mediaCodecs: readMediaCodecs(data),
    batteryCharging: readNullableBoolean(data, 'batteryCharging'),
    batteryLevel: readNullableNumber(data, 'batteryLevel'),
    connectionEffectiveType: readNullableString(data, 'connectionEffectiveType'),
    connectionDownlink: readNullableNumber(data, 'connectionDownlink'),
    connectionRtt: readNullableNumber(data, 'connectionRtt'),
    prefersColorSchemeDark: readNullableBoolean(data, 'prefersColorSchemeDark'),
    prefersReducedMotion: readNullableBoolean(data, 'prefersReducedMotion'),
    screenOrientationType: readNullableString(data, 'screenOrientationType'),
    devicePixelRatio: readNullableNumber(data, 'devicePixelRatio'),
    workerHardwareConcurrency: readNullableInteger(data, 'workerHardwareConcurrency'),
    workerTimezone: readNullableString(data, 'workerTimezone'),
    mediaDevicesCount: readNullableInteger(data, 'mediaDevicesCount'),
    speechVoicesCount: readNullableInteger(data, 'speechVoicesCount'),
    blobNativeEol: readNullableString(data, 'blobNativeEol'),
    vendor: readNullableString(data, 'vendor'),
    anyPointerFine: readNullableBoolean(data, 'anyPointerFine'),
    anyHoverHover: readNullableBoolean(data, 'anyHoverHover'),
  };
}

function parseHttpHeaders(text: string): HttpHeadersProbe {
  const root = asJsonObject(JSON.parse(text) as unknown, 'Headers response');
  const headersVal: unknown = Object.getOwnPropertyDescriptor(root, 'headers')?.value;
  const headers = asJsonObject(headersVal, 'headers');
  const clientHints: Record<string, string> = {};
  for (const [key, value] of Object.entries(headers)) {
    if (key.startsWith('sec-ch-ua') && typeof value === 'string') {
      clientHints[key] = value;
    }
  }
  return {
    userAgent: readNullableString(headers, 'user-agent'),
    acceptLanguage: readNullableString(headers, 'accept-language'),
    clientHints,
  };
}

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
  if (probe.workerHardwareConcurrency !== null) {
    assert.equal(probe.workerHardwareConcurrency, expected.hardwareConcurrency, 'workerHardwareConcurrency');
  }
  if (probe.workerTimezone !== null) {
    assert.equal(probe.workerTimezone, expected.timezone, 'workerTimezone');
  }
}

export async function blinkPatchProbe(executablePath: string, fixtures: Fixtures): Promise<ProbeOutcome> {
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
    ['line-break-crlf', 1],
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
    assert.equal(probe.blobNativeEol, 'crlf', 'blobNativeEol');
    assert.deepEqual(probe.languages, languages, 'languages');
    const headersResp = await page.goto(`${fixtures.origin}/headers`);
    assert(headersResp !== null && headersResp.status() === 200, 'Headers echo endpoint failed.');
    return { fingerprint: probe, http_headers: parseHttpHeaders(await page.locator('body').innerText()) };
  } finally {
    await browser.close();
  }
}

export async function playwrightProbe(executablePath: string, fixtures: Fixtures): Promise<ProbeOutcome> {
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
    const probe = fingerprint(await page.locator(probeReady).innerText());
    const headersResp = await page.goto(`${fixtures.origin}/headers`);
    assert(headersResp !== null && headersResp.status() === 200, 'Headers echo endpoint failed.');
    const httpHeaders = parseHttpHeaders(await page.locator('body').innerText());
    assert(httpHeaders.userAgent !== null && httpHeaders.userAgent.length > 0, 'Missing echoed User-Agent header.');
    return { fingerprint: probe, http_headers: httpHeaders };
  } finally {
    await browser.close();
  }
}

export async function puppeteerProbe(
  engine: Engine,
  executablePath: string,
  fixtures: Fixtures,
): Promise<ProbeOutcome> {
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

export async function proxyProbe(executablePath: string, fixtures: Fixtures): Promise<ProbeOutcome> {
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

export async function seleniumProbe(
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

export async function geckoPatchProbe(executablePath: string, fixtures: Fixtures): Promise<ProbeOutcome> {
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
    'numera.identity.lineBreak.crlf': 1,
  });
  assert(result.fingerprint, result.reason ?? 'Firefox patch probe did not produce a fingerprint.');
  assertPatchValues(result.fingerprint, expected);
  assert.equal(result.fingerprint.blobNativeEol, 'crlf', 'blobNativeEol');
  return result;
}

export async function blinkApplePatchProbe(executablePath: string, fixtures: Fixtures): Promise<ProbeOutcome> {
  const switches: ReadonlyArray<[string, string | number]> = [
    ['navigator-platform', 'MacIntel'],
    ['navigator-vendor', 'Apple Computer, Inc.'],
    ['webgl-vendor', 'Google Inc. (Apple)'],
    ['webgl-renderer', 'ANGLE (Apple, ANGLE Metal Renderer: Apple M3, Unspecified Version)'],
    ['webgpu-vendor', 'apple'],
    ['webgpu-architecture', 'metal-3'],
    ['webgpu-description', 'Apple M3'],
    ['media-pointer', 'fine'],
    ['media-hover', 'hover'],
    ['line-break-crlf', 0],
  ];
  const browser = await chromium.launch({
    executablePath,
    chromiumSandbox: true,
    timeout,
    args: switches.map(([key, value]) => `--numera-${key}=${value}`),
  });
  try {
    const page = await browser.newPage({ viewport: null });
    page.setDefaultTimeout(timeout);
    const response = await page.goto(`${fixtures.origin}/fingerprint`);
    assert(response !== null && response.status() === 200, 'macOS probe navigation failed.');
    const probe = fingerprint(await page.locator(probeReady).innerText());
    assert.equal(probe.platform, 'MacIntel', 'macos platform');
    assert.equal(probe.vendor, 'Apple Computer, Inc.', 'macos navigator.vendor');
    assert.equal(probe.webglVendor, 'Google Inc. (Apple)', 'macos webglVendor');
    assert.equal(probe.blobNativeEol, 'lf', 'macos blobNativeEol');
    assert.equal(probe.anyPointerFine, true, 'macos any-pointer fine');
    assert.equal(probe.anyHoverHover, true, 'macos any-hover hover');
    return { fingerprint: probe };
  } finally {
    await browser.close();
  }
}

export async function geckoApplePatchProbe(executablePath: string, fixtures: Fixtures): Promise<ProbeOutcome> {
  const result = await seleniumProbe('firefox', executablePath, fixtures, {
    'general.platform.override': 'iPhone',
    'general.oscpu.override': 'iPhone OS 18_4',
    'numera.identity.maxTouchPoints': 5,
    'numera.identity.webgl.vendor': 'Apple Inc.',
    'numera.identity.webgl.renderer': 'Apple GPU',
    'numera.identity.lineBreak.crlf': 0,
  });
  assert(result.fingerprint, result.reason ?? 'Firefox Apple probe did not produce a fingerprint.');
  assert.equal(result.fingerprint.maxTouchPoints, 5, 'ios maxTouchPoints');
  assert.equal(result.fingerprint.webglVendor, 'Apple Inc.', 'ios webglVendor');
  assert.equal(result.fingerprint.webglRenderer, 'Apple GPU', 'ios webglRenderer');
  assert.equal(result.fingerprint.blobNativeEol, 'lf', 'ios blobNativeEol');
  return result;
}
