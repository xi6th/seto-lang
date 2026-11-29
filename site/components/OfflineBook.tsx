'use client';

import { useEffect, useState } from 'react';

const base = process.env.NEXT_PUBLIC_BASE_PATH || '';

function askWorker(worker: ServiceWorker, action: 'status' | 'save') {
  return new Promise<boolean>((resolve, reject) => {
    const channel = new MessageChannel();
    const timer = window.setTimeout(() => {
      channel.port1.close();
      reject(new Error('The offline worker did not respond.'));
    }, 90_000);
    channel.port1.onmessage = ({ data }) => {
      window.clearTimeout(timer);
      channel.port1.close();
      if (data.error) reject(new Error('The offline book could not be saved.'));
      else resolve(data.saved);
    };
    worker.postMessage(action, [channel.port2]);
  });
}

export default function OfflineBook() {
  const [online, setOnline] = useState<boolean>();
  const [worker, setWorker] = useState<ServiceWorker>();
  const [saved, setSaved] = useState<boolean>();
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState('');

  useEffect(() => {
    let mounted = true;
    const update = () => setOnline(window.navigator.onLine);
    window.addEventListener('online', update);
    window.addEventListener('offline', update);
    update();

    async function prepare() {
      try {
        if (process.env.NODE_ENV === 'development' || !('serviceWorker' in navigator)) return;
        const url = `${base}/offline-worker.js`;
        const registration = await navigator.serviceWorker.getRegistration(`${base}/`);
        if (registration?.scope !== new URL(`${base}/`, location.origin).href) {
          await navigator.serviceWorker.register(url);
        }
        const ready = await navigator.serviceWorker.ready;
        if (!mounted || !ready.active) return;
        const available = await askWorker(ready.active, 'status');
        if (mounted) {
          setSaved(available);
          setWorker(ready.active);
        }
      } catch {
        if (mounted) setError('Offline storage is unavailable in this browser.');
      }
    }

    void prepare();
    return () => {
      mounted = false;
      window.removeEventListener('online', update);
      window.removeEventListener('offline', update);
    };
  }, []);

  useEffect(() => {
    if (!worker || !online || saved !== false) return;
    let mounted = true;
    setError('');
    setSaving(true);
    void askWorker(worker, 'save')
      .then((available) => { if (mounted) setSaved(available); })
      .catch(() => { if (mounted) setError('Could not save the book for offline reading.'); })
      .finally(() => { if (mounted) setSaving(false); });
    return () => { mounted = false; };
  }, [worker, online, saved]);

  const connection = online === undefined ? '' : online ? 'Online' : 'Offline';
  const label = error || (saved ? 'Book saved' : saving && online ? 'Saving book…' : '');

  return (
    <div className="offline-control" role="status" title={label || undefined}>
      <span className="connection-status" data-online={online}>{connection}</span>
      {label && <span className="offline-label">{label}</span>}
    </div>
  );
}
