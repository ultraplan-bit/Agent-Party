import assert from 'node:assert/strict';
import { mkdtempSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { spawnSync } from 'node:child_process';
import { test } from 'node:test';
import { parse } from 'yaml';

test('release updater requires a project key and targets the current repository', () => {
  const action = parse(readFileSync(new URL('./action.yml', import.meta.url), 'utf8'));
  const script = action.runs.steps[0].run.split("<<'NODE'\n")[1].replace(/\nNODE\s*$/, '');
  const dir = mkdtempSync(join(tmpdir(), 'agent-party-updater-'));
  try {
    mkdirSync(join(dir, 'src-tauri'));
    const configPath = join(dir, 'src-tauri/tauri.conf.json');
    const original = JSON.stringify({ bundle: { createUpdaterArtifacts: false }, plugins: {} });
    writeFileSync(configPath, original);
    const run = (key) => spawnSync(process.execPath, ['--input-type=module', '-e', script], {
      cwd: dir,
      env: { ...process.env, UPDATER_PUBLIC_KEY: key, GITHUB_REPOSITORY: 'owner/project' },
      encoding: 'utf8',
    });
    assert.notEqual(run('').status, 0);
    assert.equal(readFileSync(configPath, 'utf8'), original);
    const configured = run(' project-public-key ');
    assert.equal(configured.status, 0, configured.stderr);
    const config = JSON.parse(readFileSync(configPath, 'utf8'));
    assert.equal(config.bundle.createUpdaterArtifacts, true);
    assert.deepEqual(config.plugins.updater, {
      pubkey: 'project-public-key',
      endpoints: ['https://github.com/owner/project/releases/latest/download/latest.json'],
    });
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
