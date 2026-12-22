// Made by Nordan
import { createHash } from 'node:crypto';
import { readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { strict as assert } from 'node:assert';

const [app, scope] = process.argv.slice(2);
assert(['TaskCraft', 'WindowCraft'].includes(app));
assert(['windows', 'all'].includes(scope));
const [, version] = readFileSync('Cargo.toml', 'utf8').match(/^version = "(\d+\.\d+\.\d+)"/m);
const expected = new Set(['THIRD-PARTY-NOTICES.md']);
for (const arch of ['x64', 'arm64']) {
  for (const suffix of ['-portable.exe', '-setup.exe', '.msi']) {
    expected.add(`${app}-${version}-${arch}${suffix}`);
  }
}
const manifests = ['SHA256SUMS.txt'];
if (scope === 'all' && app === 'TaskCraft') {
  manifests.push('linux.sha256');
  for (const suffix of ['AppImage', 'tar.gz']) expected.add(`TaskCraft-${version}-linux-x86_64.${suffix}`);
}
assert.deepEqual(new Set(readdirSync('dist')), new Set([...expected, ...manifests]));
const hashes = new Map();
for (const manifest of manifests) {
  for (const line of readFileSync('dist/' + manifest, 'utf8').trimEnd().split(/\r?\n/)) {
    const [, hash, name] = line.match(/^([0-9a-f]{64})  (.+)$/) ?? [];
    assert(expected.has(name) && !hashes.has(name), 'Unexpected checksum entry: ' + line);
    hashes.set(name, hash);
  }
}
const sums = [];
for (const name of [...expected].sort()) {
  const bytes = readFileSync('dist/' + name);
  assert(bytes.length > 0, 'Empty ' + name);
  if (app === 'TaskCraft') assert(bytes.length <= 64 * 1024 * 1024, 'Updater limit exceeded: ' + name);
  const hash = createHash('sha256').update(bytes).digest('hex');
  if (app !== 'WindowCraft' || name !== 'THIRD-PARTY-NOTICES.md') {
    assert.equal(hashes.get(name), hash, 'SHA-256 mismatch: ' + name);
    sums.push(hash + '  ' + name);
  } else {
    assert.deepEqual(bytes, readFileSync(name));
  }
  if (name.endsWith('-portable.exe')) {
    const pe = bytes.readUInt32LE(60);
    assert.equal(bytes.readUInt32LE(pe), 0x4550);
    assert.equal(bytes.readUInt16LE(pe + 4), name.includes('-arm64-') ? 0xaa64 : 0x8664);
  }
}
if (scope === 'all') writeFileSync('dist/SHA256SUMS.txt', sums.join('\n') + '\n');
console.log('PASS ' + app + ' ' + version + ' (' + expected.size + ' files)');
