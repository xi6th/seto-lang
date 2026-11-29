import { readdir, readFile, writeFile } from 'node:fs/promises';
import { createRequire } from 'node:module';
import { join, relative, sep } from 'node:path';
import { fileURLToPath } from 'node:url';

const require = createRequire(import.meta.url);
const output = new URL('../out/', import.meta.url);
const outputPath = fileURLToPath(output);
const files = await readdir(output, { recursive: true, withFileTypes: true });
const assets = files
  .filter((entry) => entry.isFile())
  .map((entry) => relative(outputPath, join(entry.parentPath, entry.name)).split(sep).join('/'))
  .filter((file) => file.startsWith('_next/static/') || /\.(html|txt)$/.test(file) || file === 'search-index.json')
  .map((file) => file.replace(/(^|\/)index\.html$/, '$1'))
  .sort();

// Bundle Dexie's browser build with the worker so it never needs a CDN.
const dexie = await readFile(require.resolve('dexie'), 'utf8');
const worker = await readFile(new URL('offline-worker.js', import.meta.url), 'utf8');
await writeFile(new URL('offline-manifest.json', output), JSON.stringify(assets));
await writeFile(new URL('offline-worker.js', output), dexie + '\n;\n' + worker);
