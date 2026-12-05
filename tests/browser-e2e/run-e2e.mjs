import assert from 'node:assert/strict';
import { execFile, spawn } from 'node:child_process';
import { createHash, randomBytes, randomUUID } from 'node:crypto';
import { constants, createReadStream } from 'node:fs';
import { access, mkdir, mkdtemp, readFile, realpath, rm, stat, writeFile } from 'node:fs/promises';
import { dirname, join, resolve, delimiter } from 'node:path';
import { tmpdir } from 'node:os';
import { setTimeout as delay } from 'node:timers/promises';
import { promisify } from 'node:util';
import { chromium } from 'playwright-core';
import puppeteer from 'puppeteer-core';
import { Builder, By, until } from 'selenium-webdriver';
import chrome from 'selenium-webdriver/chrome.js';
import firefox from 'selenium-webdriver/firefox.js';
import { attachment, startFixtures } from './fixture-server.mjs';

const exec = promisify(execFile);
const timeout = 25_000;
const probeReady = '#probe-json:not(:empty)';
const keys = ['chromium', 'firefox', 'output', 'chromium-origin', 'firefox-origin', 'daemon-bin', 'cli-bin'];
const origins = new Set(['runner_baseline', 'source_compiled_numera', 'provided_binary']);

function options(argv) {
  const config = {};
  for (let index = 0; index < argv.length; index += 2) {
    const flag = argv[index];
    const key = flag.slice(2);
    const value = argv[index + 1];
    if (!flag.startsWith('--') || !keys.includes(key) || !value || value.startsWith('--') || key in config) {
      throw new Error(`Invalid option: ${flag}`);
    }
    config[key] = value;
  }
  assert(config.chromium || config.firefox, 'Pass --chromium and/or --firefox.');
  assert(Boolean(config['daemon-bin']) === Boolean(config['cli-bin']), 'Pass both --daemon-bin and --cli-bin for NCB-2 smoke.');
  for (const engine of ['chromium', 'firefox']) {
    const origin = config[`${engine}-origin`];
    assert(!origin || (config[engine] && origins.has(origin)), `Invalid ${engine} binary origin.`);
  }
  return config;
}

async function describeBinary(input, origin) {
  const binary_path = await realpath(resolve(input));
  const info = await stat(binary_path);
  assert(info.isFile(), 'Browser path must be a regular file.');
  await access(binary_path, process.platform === 'win32' ? constants.F_OK : constants.X_OK);
  const hash = createHash('sha256');
  for await (const chunk of createReadStream(binary_path)) hash.update(chunk);
  return { binary_path, binary_sha256: hash.digest('hex'), binary_bytes: info.size, binary_origin: origin };
}

function fingerprint(text) {
  const data = JSON.parse(text);
  assert(typeof data.userAgent === 'string' && data.userAgent.length > 0);
  assert(typeof data.platform === 'string');
  for (const key of ['hardwareConcurrency', 'maxTouchPoints', 'screenWidth', 'screenHeight']) {
    assert(Number.isInteger(data[key]) && data[key] >= 0, `Invalid fingerprint field: ${key}`);
  }
  for (const key of ['webglVendor', 'webglRenderer']) assert(data[key] === null || typeof data[key] === 'string');
  assert.match(data.canvasHash, /^[0-9a-f]{8}$/);
  for (const key of ['timezone', 'locale', 'workerTimezone']) {
    assert(data[key] == null || typeof data[key] === 'string', `Invalid fingerprint field: ${key}`);
  }
  for (const key of [
    'screenColorDepth', 'screenAvailWidth', 'screenAvailHeight', 'screenAvailLeft', 'screenAvailTop',
    'outerWidth', 'outerHeight', 'screenX', 'screenY', 'webglMaxTextureSize', 'workerHardwareConcurrency',
    'mediaDevicesCount', 'speechVoicesCount',
  ]) {
    assert(data[key] == null || Number.isInteger(data[key]), `Invalid fingerprint field: ${key}`);
  }
  assert(data.deviceMemory == null || Number.isFinite(data.deviceMemory), 'Invalid fingerprint field: deviceMemory');
  assert(data.languages == null || (Array.isArray(data.languages) && data.languages.every((language) => typeof language === 'string')),
    'Invalid fingerprint field: languages');
  return data;
}

const patchIdentity = {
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

function assertPatchValues(probe, expected) {
  for (const [key, value] of Object.entries(expected)) assert.equal(probe[key], value, key);
  if (probe.workerHardwareConcurrency != null) {
    assert.equal(probe.workerHardwareConcurrency, expected.hardwareConcurrency, 'workerHardwareConcurrency');
  }
  if (probe.workerTimezone != null) assert.equal(probe.workerTimezone, expected.timezone, 'workerTimezone');
}

async function blinkPatchProbe(executablePath, fixtures) {
  const expected = { ...patchIdentity, deviceMemory: 2 };
  const languages = ['fr-CA', 'en-US'];
  const switches = Object.entries({
    'screen-width': expected.screenWidth,
    'screen-height': expected.screenHeight,
    'screen-avail-width': expected.screenAvailWidth,
    'screen-avail-height': expected.screenAvailHeight,
    'screen-color-depth': expected.screenColorDepth,
    'webgl-vendor': expected.webglVendor,
    'webgl-renderer': expected.webglRenderer,
    'webgl-max-texture-size': expected.webglMaxTextureSize,
    timezone: expected.timezone,
    languages: languages.join(','),
    'hardware-concurrency': expected.hardwareConcurrency,
    'device-memory': expected.deviceMemory,
    'max-touch-points': expected.maxTouchPoints,
    'window-outer-width': expected.outerWidth,
    'window-outer-height': expected.outerHeight,
  });
  // The Windows renderer sandbox filters custom environment variables.
  const browser = await chromium.launch({
    executablePath, chromiumSandbox: true, timeout,
    args: switches.map(([key, value]) => `--numera-${key}=${value}`),
    env: {
      ...process.env,
      ...Object.fromEntries(switches.map(([key, value]) => [`NUMERA_${key.replaceAll('-', '_').toUpperCase()}`, String(value)])),
    },
  });
  try {
    const page = await browser.newPage({ viewport: null });
    page.setDefaultTimeout(timeout);
    assert.equal((await page.goto(`${fixtures.origin}/fingerprint`)).status(), 200);
    const probe = fingerprint(await page.locator(probeReady).innerText());
    assertPatchValues(probe, expected);
    assert.deepEqual(probe.languages, languages, 'languages');
    return { fingerprint: probe };
  } finally {
    await browser.close();
  }
}

async function playwright(executablePath, fixtures) {
  const browser = await chromium.launch({ executablePath, chromiumSandbox: true, timeout });
  try {
    const page = await browser.newPage({ acceptDownloads: true });
    page.setDefaultTimeout(timeout);
    assert.equal((await page.goto(fixtures.origin)).status(), 200);
    assert.equal(await page.locator('h1').innerText(), 'Numera E2E fixture');
    assert.equal(await page.frameLocator('iframe').frameLocator('iframe').locator('#inner').innerText(), 'Nested fixture frame');
    await page.getByLabel('Message').fill('submitted text');
    await page.getByRole('button', { name: 'Submit' }).click();
    assert.equal(await page.locator('#submitted').innerText(), 'submitted text');
    const [download] = await Promise.all([
      page.waitForEvent('download'), page.getByRole('link', { name: 'Download fixture' }).click(),
    ]);
    assert.equal(download.suggestedFilename(), 'numera-fixture.txt');
    assert.equal(await readFile(await download.path(), 'utf8'), attachment);
    await page.goto(`${fixtures.origin}/fingerprint`);
    return { fingerprint: fingerprint(await page.locator(probeReady).innerText()) };
  } finally {
    await browser.close();
  }
}

async function puppeteerProbe(engine, executablePath, fixtures) {
  const browser = await puppeteer.launch({
    browser: engine === 'chromium' ? 'chrome' : 'firefox', executablePath, headless: true, timeout,
    protocol: engine === 'chromium' ? 'cdp' : 'webDriverBiDi', protocolTimeout: timeout,
  });
  try {
    const page = await browser.newPage();
    page.setDefaultTimeout(timeout);
    page.setDefaultNavigationTimeout(timeout);
    assert.equal((await page.goto(fixtures.origin)).status(), 200);
    assert.equal(await page.$eval('h1', (heading) => heading.textContent), 'Numera E2E fixture');
    await page.goto(`${fixtures.origin}/fingerprint`);
    await page.waitForSelector(probeReady);
    return { fingerprint: fingerprint(await page.$eval(probeReady, (data) => data.textContent)) };
  } finally {
    await browser.close();
  }
}

async function proxyProbe(executablePath, fixtures) {
  const browser = await chromium.launch({
    executablePath, chromiumSandbox: true, timeout, proxy: { server: fixtures.proxy, bypass: '<-loopback>' },
  });
  try {
    const page = await browser.newPage();
    page.setDefaultTimeout(timeout);
    assert.equal((await page.goto(`${fixtures.origin}/proxy`)).status(), 200);
    assert.equal(await page.locator('body').innerText(), 'Numera proxy fixture');
    const counts = fixtures.proxyCounts();
    assert(counts.proxyHits > 0 && counts.directHits === 0, 'Fixture was not reached exclusively through the proxy.');
    return counts;
  } finally {
    await browser.close();
  }
}

async function findDriver(name) {
  const exe = process.platform === 'win32' ? `${name}.exe` : name;
  const location = process.env[name === 'chromedriver' ? 'CHROMEWEBDRIVER' : 'GECKOWEBDRIVER'];
  const folders = [...(process.env.PATH ?? '').split(delimiter), location].filter(Boolean);
  for (const folder of folders) {
    const candidate = join(folder, exe);
    try {
      await access(candidate, process.platform === 'win32' ? constants.F_OK : constants.X_OK);
      if ((await stat(candidate)).isFile()) return realpath(candidate);
    } catch {
      // Keep looking for an installed executable.
    }
  }
  return undefined;
}

async function seleniumProbe(engine, executablePath, fixtures, firefoxPreferences) {
  const driverName = engine === 'chromium' ? 'chromedriver' : 'geckodriver';
  const path = await findDriver(driverName);
  if (!path) return { status: 'SKIPPED_MISSING_DRIVER', reason: `${driverName} is not installed in the runner's driver locations or on PATH.` };
  const driverVersion = (await exec(path, ['--version'], { timeout })).stdout.trim();
  const builder = new Builder().forBrowser(engine === 'chromium' ? 'chrome' : 'firefox');
  if (engine === 'chromium') {
    const browserVersion = (await exec(executablePath, ['--version'], { timeout })).stdout.trim();
    const driverMajor = driverVersion.match(/\b(\d+)\.\d+\./)?.[1];
    const browserMajor = browserVersion.match(/\b(\d+)\.\d+\./)?.[1];
    if (driverMajor && browserMajor && driverMajor !== browserMajor) {
      return { status: 'SKIPPED_INCOMPATIBLE_DRIVER', reason: 'ChromeDriver and Chromium major versions differ.',
        driver_path: path, driver_version: driverVersion, browser_version: browserVersion };
    }
    builder.setChromeOptions(new chrome.Options().setChromeBinaryPath(executablePath).addArguments('--headless'));
    builder.setChromeService(new chrome.ServiceBuilder(path));
  } else {
    const browserOptions = new firefox.Options().setBinary(executablePath).addArguments('--headless');
    for (const [key, value] of Object.entries(firefoxPreferences ?? {})) {
      browserOptions.setPreference(key, value);
    }
    builder.setFirefoxOptions(browserOptions);
    builder.setFirefoxService(new firefox.ServiceBuilder(path));
  }
  const driver = await builder.build();
  try {
    await driver.manage().setTimeouts({ pageLoad: timeout, script: timeout });
    await driver.get(fixtures.origin);
    assert.equal(await driver.findElement(By.css('h1')).getText(), 'Numera E2E fixture');
    await driver.get(`${fixtures.origin}/fingerprint`);
    const probe = await driver.wait(until.elementLocated(By.css(probeReady)), timeout);
    return { driver_path: path, driver_version: driverVersion, fingerprint: fingerprint(await probe.getText()) };
  } finally {
    await driver.quit();
  }
}

async function geckoPatchProbe(executablePath, fixtures) {
  const expected = { ...patchIdentity, locale: 'fr-CA', screenAvailLeft: 21, screenAvailTop: 32 };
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

async function daemonProbe(config, binary, fixtures) {
  assert(binary, 'The CLI registers a Chromium profile by default; this smoke requires --chromium.');
  const root = await mkdtemp(join(tmpdir(), 'ncb-e2e-'));
  const daemonBin = resolve(config['daemon-bin']);
  const cliBin = resolve(config['cli-bin']);
  const endpoint = process.platform === 'win32' ? `\\\\.\\pipe\\numera-e2e-${randomUUID()}` : join(root, 'c.sock');
  const env = { ...process.env, NUMERA_CORE_AUTH_TOKEN: randomBytes(32).toString('hex') };
  const host = dirname(daemonBin);
  const suffix = process.platform === 'win32' ? '.exe' : '';
  const profiles = join(root, 'profiles');
  const args = [
    '--db', join(root, 'journal.sqlite'), '--endpoint', endpoint, '--profile-root', profiles,
    '--engine-host', join(host, `numera-core-engine-host${suffix}`), '--chromium-exe', binary.binary_path,
    '--chromium-digest', `sha256:${binary.binary_sha256}`,
  ];
  const cli = async (...command) => {
    const result = await exec(cliBin, ['--json', '--endpoint', endpoint, '--log-dir', join(root, 'logs'), ...command], { env, timeout });
    return JSON.parse(result.stdout);
  };
  let startupError;
  let sessionId;
  const initialVisits = fixtures.mainVisits();
  // nosemgrep: javascript.lang.security.detect-child-process.detect-child-process -- local test binary invoked directly with shell disabled
  const daemon = spawn(daemonBin, args, { env, shell: false, stdio: 'ignore' });
  const closed = new Promise((done) => daemon.once('close', done));
  daemon.on('error', (error) => { startupError = error; });
  try {
    const deadline = performance.now() + timeout;
    for (;;) {
      if (startupError) throw startupError;
      if (daemon.exitCode !== null) throw new Error(`Daemon exited (${daemon.exitCode}).`);
      try { await cli('daemon', 'status'); break; } catch (error) {
        if (performance.now() >= deadline) throw error;
        await delay(150);
      }
    }
    const profile = randomUUID();
    await Promise.all(['data', 'cache'].map((name) => mkdir(join(profiles, profile, name), { recursive: true })));
    const registration = join(root, 'registration.json');
    await writeFile(registration, JSON.stringify({ profile_id: profile, resource_grant: profile }));
    await cli('profile', 'register', '--spec', registration);
    const snapshot = join(root, 'launch.json');
    await writeFile(snapshot, JSON.stringify({
      profile_id: profile, launch_id: randomUUID(), idempotency_key: randomUUID(), authority_ref: 'local',
      engine: 'chromium', build_policy: 'approved_stable', device_mode: 'desktop', required_capabilities: [],
      identity: { schema_revision: 1, seed: '12'.repeat(32), strict: false }, startup_urls: [`${fixtures.origin}/`],
      extension_refs: [], chrome_theme: { token_revision: '1.0.0', mode: 'dark' },
      website_appearance: 'follow_profile_default', resource_grant: profile,
      network_policy: 'direct', lifetime_policy: 'retain_until_explicit_stop',
    }));
    const plan = await cli('launch', 'plan', '--snapshot', snapshot);
    const launch = await cli('session', 'launch', '--snapshot', snapshot, '--plan-digest', plan.plan_digest);
    const lock = JSON.parse(await readFile(join(profiles, profile, 'data', '.numera-profile.lock.json'), 'utf8'));
    sessionId = lock.session_id;
    assert.equal((await cli('operation', 'get', launch.operation_id)).state, 'succeeded');
    assert.equal((await cli('session', 'get', sessionId)).lifecycle, 'running');
    const browserDeadline = performance.now() + timeout;
    while (fixtures.mainVisits() <= initialVisits && performance.now() < browserDeadline) await delay(100);
    assert(fixtures.mainVisits() > initialVisits, 'The daemon browser did not reach its startup URL.');
    const stop = await cli('session', 'stop', sessionId);
    assert.equal((await cli('operation', 'get', stop.operation_id)).state, 'succeeded');
    assert.equal((await cli('session', 'get', sessionId)).lifecycle, 'stopped');
    sessionId = undefined;
    return { launch_operation_id: launch.operation_id, stop_operation_id: stop.operation_id, startup_url_reached: true };
  } finally {
    try {
      if (sessionId) await cli('session', 'stop', sessionId);
    } finally {
      if (daemon.pid && daemon.exitCode === null && daemon.signalCode === null) daemon.kill('SIGKILL');
      await closed;
      await rm(root, { recursive: true, force: true });
    }
  }
}

async function main() {
  const config = options(process.argv.slice(2));
  const output = resolve(config.output ?? 'e2e-report.json');
  const report = { schema_version: 1, timestamp_utc: new Date().toISOString(), binaries: {}, results: [] };
  async function run(test, engine, action) {
    const start = performance.now();
    let result;
    try {
      result = { status: 'PASS', ...await action() };
    } catch (error) {
      const reason = String(error.message ?? error).replace(/\b[0-9a-f]{64}\b/gi, '[REDACTED]');
      result = { status: 'FAIL', reason: reason.slice(0, 2000) };
    }
    report.results.push({ test, engine, elapsed_ms: performance.now() - start, ...result });
  }
  try {
    for (const engine of ['chromium', 'firefox']) {
      if (!config[engine]) continue;
      await run('binary_identity', engine, async () => {
        report.binaries[engine] = await describeBinary(config[engine], config[`${engine}-origin`] ?? 'provided_binary');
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
      if (config['daemon-bin']) await run('ncb2_session_lifecycle', 'chromium', () => daemonProbe(config, report.binaries.chromium, fixtures));
    } finally {
      await fixtures.close();
    }
  } catch (error) {
    await run('fixture_lifecycle', 'control_plane', () => { throw error; });
  } finally {
    await mkdir(dirname(output), { recursive: true });
    await writeFile(output, `${JSON.stringify(report, null, 2)}\n`, 'utf8');
  }
  if (report.results.some(({ status }) => status === 'FAIL')) process.exitCode = 1;
}

main().catch((error) => {
  console.error(error.message ?? error);
  process.exitCode = 1;
});
