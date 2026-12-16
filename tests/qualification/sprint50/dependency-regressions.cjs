'use strict';
// Run from frontend/ after npm ci. Use the actual installed transitive packages.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { createRequire } = require('node:module');
const fromFrontend = createRequire(path.join(process.cwd(), 'package.json'));
const { globSync } = fromFrontend('glob');
const TestExclude = fromFrontend('test-exclude');
const version = fromFrontend('glob/package.json').version;
assert.match(version, /^14\.\d+\.\d+$/);
assert.ok(Number(version.split('.')[1]) > 0 || Number(version.split('.')[2]) >= 6);
const root = fs.mkdtempSync(path.join(os.tmpdir(), 'fp-s50-{7,8}-'));
try {
  for (const file of ['keep.txt', 'skip.log', 'keep.js', 'skip.js']) {
    fs.writeFileSync(path.join(root, file), 'fixture');
  }
  // An absolute ignore must remain anchored when the root contains braces.
  const matches = globSync('*', { cwd: root, root, ignore: ['/skip.log'], platform: 'posix' });
  assert.ok(matches.includes('keep.txt'));
  assert.ok(!matches.includes('skip.log'));
  // Ignore patterns must have the same expansion bound as normal patterns.
  const amplified = Array.from({ length: 14 }, (_, i) => `**/../x${i}/y${i}`).join('/');
  assert.throws(() => globSync('*', { cwd: root, root, ignore: [amplified], platform: 'posix' }));
  // The Jest/Istanbul consumer must still work with the overridden glob major.
  const exclude = new TestExclude({ cwd: root, include: ['**/*.js'],
    exclude: ['**/skip.js'], extension: ['.js'] });
  const instrumented = exclude.globSync();
  assert.ok(instrumented.some(file => path.basename(file) === 'keep.js'));
  assert.ok(!instrumented.some(file => path.basename(file) === 'skip.js'));
  console.log(`glob ${version}: anchored ignore, expansion bound and test-exclude passed`);
} finally {
  fs.rmSync(root, { recursive: true, force: true });
}
