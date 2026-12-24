/* Cross-platform Tauri build wrapper:
 * - Windows: build NSIS installer only (WiX MSI rejects -alpha semver suffixes).
 * - macOS / Linux: build default platform bundles (.app + .dmg on macOS). */
const { spawnSync } = require('child_process');

const extra = process.argv.slice(2);
const hasBundles = extra.some((a) => a === '--bundles' || a === '-b' || a.startsWith('--bundles='));
const args = ['tauri', 'build'];
if (process.platform === 'win32' && !hasBundles) {
  args.push('--bundles', 'nsis');
}
args.push(...extra);

const res = spawnSync(process.platform === 'win32' ? 'npx.cmd' : 'npx', args, {
  stdio: 'inherit',
  shell: process.platform === 'win32',
});
process.exit(res.status ?? 1);
