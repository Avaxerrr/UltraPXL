import test from 'node:test';
import assert from 'node:assert/strict';
import { downloads } from '../src/release.mjs';

const release = {tag_name: 'v0.2.0', assets: [
  {name: 'UltraPXL-0.2.0-Setup-x64.exe.sha256', size: 96},
  {name: 'UltraPXL-0.2.0-Portable-x64.zip', size: 104975795},
  {name: 'UltraPXL-0.2.0-Setup-x64.exe', size: 94072361},
]};
test('links to versioned binaries, ignoring checksums and external URLs', () => {
  const data = downloads(release);
  assert.equal(data.setup.href, 'https://github.com/Avaxerrr/UltraPXL/releases/download/v0.2.0/UltraPXL-0.2.0-Setup-x64.exe');
  assert.equal(data.portable.size, '100.1 MiB');
});
test('reject incomplete or non-stable releases', () => {
  for (const change of [{assets: []}, {draft: true}, {prerelease: true}, {tag_name:'v0.2.1'}, {tag_name:'../test'}]) {
    assert.throws(() => downloads({...release, ...change}));
  }
});
