const scope = new URL(self.registration.scope);
const db = new self.Dexie(`seto-offline:${scope.pathname}`);
db.version(1).stores({ files: 'path', settings: 'key' });
const files = db.table('files');
const settings = db.table('settings');
let saving;

self.addEventListener('install', (event) => event.waitUntil(self.skipWaiting()));
self.addEventListener('activate', (event) => event.waitUntil(self.clients.claim()));

async function saveBook() {
  const manifest = await fetch(new URL('offline-manifest.json', scope), { cache: 'no-store' });
  if (!manifest.ok) throw new Error('The offline manifest could not be loaded.');
  const paths = await manifest.json();
  const records = [];
  // Limit requests in flight and keep the previous copy until the new one is complete.
  for (let index = 0; index < paths.length; index += 12) {
    const batch = await Promise.all(paths.slice(index, index + 12).map(async (path) => {
      const url = new URL(path, scope);
      const response = await fetch(url, { cache: 'no-store' });
      if (!response.ok) throw new Error(`Could not save ${path || 'the home page'}.`);
      return {
        path: url.pathname,
        body: await response.blob(),
        type: response.headers.get('content-type'),
      };
    }));
    records.push(...batch);
  }
  await db.transaction('rw', files, settings, async () => {
    await files.clear();
    await files.bulkPut(records);
    await settings.put({ key: 'saved' });
  });
}

self.addEventListener('message', (event) => {
  const port = event.ports[0];
  if (!port || !['status', 'save'].includes(event.data)) return;
  event.waitUntil((async () => {
    try {
      if (event.data === 'save') {
        saving ??= saveBook().finally(() => { saving = undefined; });
        await saving;
      }
      port.postMessage({ saved: Boolean(await settings.get('saved')) });
    } catch {
      port.postMessage({ error: true });
    }
  })());
});

async function serve(request, path) {
  let response;
  try {
    response = await fetch(request);
    if (response.ok || response.status < 500 && response.status !== 404) return response;
  } catch {
    // The request may have been made while disconnected.
  }

  try {
    const isFlight = request.headers.get('rsc') === '1' && !path.endsWith('.txt');
    const route = path.endsWith('/') ? path : path + '/';
    const stored = isFlight
      ? await files.get(route + 'index.txt')
      : await files.get(path) ?? (request.mode === 'navigate' ? await files.get(route) : undefined);
    if (stored) {
      const type = isFlight ? 'text/x-component' : stored.type;
      return new Response(stored.body, { headers: type ? { 'content-type': type } : {} });
    }
  } catch {
    // Storage can be disabled or cleared by the browser.
  }

  return response ?? new Response('This page is unavailable offline.', { status: 503 });
}

self.addEventListener('fetch', (event) => {
  const { request } = event;
  const url = new URL(request.url);
  if (request.method !== 'GET' || url.origin !== scope.origin || !url.pathname.startsWith(scope.pathname)) return;
  event.respondWith(serve(request, url.pathname));
});
