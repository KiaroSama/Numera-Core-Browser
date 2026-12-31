import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { constants, createReadStream } from 'node:fs';
import { access, mkdir, realpath, stat, writeFile } from 'node:fs/promises';
import { dirname, resolve } from 'node:path';
import { daemonProbe } from './daemon-client.js';
import type { BinaryInfo, BinaryOrigin, CliConfig, ProbeOutcome } from './daemon-client.js';
import { startFixtures } from './fixture-server.js';
import {
  blinkApplePatchProbe,
  blinkPatchProbe,
  geckoApplePatchProbe,
  geckoPatchProbe,
  playwrightProbe,
  proxyProbe,
  puppeteerProbe,
  seleniumProbe,
} from './probes.js';
import type { Engine } from './probes.js';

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
        await run('playwright_cdp', 'chromium', () => playwrightProbe(chromeBin, fixtures));
        await run('puppeteer_cdp', 'chromium', () => puppeteerProbe('chromium', chromeBin, fixtures));
        await run('http_proxy_routing', 'chromium', () => proxyProbe(chromeBin, fixtures));
        await run('selenium_webdriver', 'chromium', () => seleniumProbe('chromium', chromeBin, fixtures));
        if (chromiumOrigin === 'source_compiled_numera') {
          await run('blink_cpp_patches', 'chromium', () => blinkPatchProbe(chromeBin, fixtures));
          await run('blink_apple_persona_patches', 'chromium', () => blinkApplePatchProbe(chromeBin, fixtures));
        }
      }
      if (firefoxBin) {
        await run('puppeteer_bidi', 'firefox', () => puppeteerProbe('firefox', firefoxBin, fixtures));
        await run('selenium_webdriver', 'firefox', () => seleniumProbe('firefox', firefoxBin, fixtures));
        if (firefoxOrigin === 'source_compiled_numera') {
          await run('gecko_cpp_patches', 'firefox', () => geckoPatchProbe(firefoxBin, fixtures));
          await run('gecko_apple_persona_patches', 'firefox', () => geckoApplePatchProbe(firefoxBin, fixtures));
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
