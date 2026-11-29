'use client';

import Link from 'next/link';
import { useEffect, useMemo, useRef, useState } from 'react';

type Entry = { title: string; slug: string; text: string };

const base = process.env.NEXT_PUBLIC_BASE_PATH || '';

export default function Search() {
  const [open, setOpen] = useState(false);
  const [q, setQ] = useState('');
  const [index, setIndex] = useState<Entry[] | null>(null);
  const [failed, setFailed] = useState(false);
  const input = useRef<HTMLInputElement>(null);
  const dialog = useRef<HTMLDialogElement>(null);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') {
        e.preventDefault();
        setOpen(true);
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, []);

  useEffect(() => {
    const d = dialog.current;
    if (!d) return;
    if (open && !d.open) {
      d.showModal();
      input.current?.focus();
      if (!index && !failed) {
        fetch(`${base}/search-index.json`).then((r) => r.json()).then(setIndex).catch(() => setFailed(true));
      }
    }
    if (!open && d.open) d.close();
  }, [open, index, failed]);

  const results = useMemo(() => {
    const terms = q.toLowerCase().split(/\s+/).filter(Boolean);
    if (!terms.length || !index) return [];
    return index
      .map((e) => {
        const title = e.title.toLowerCase();
        const text = e.text.toLowerCase();
        if (!terms.every((t) => title.includes(t) || text.includes(t))) return null;
        const score = terms.reduce((s, t) => s + (title.includes(t) ? 10 : 0) + Math.min(5, text.split(t).length - 1), 0);
        const at = text.indexOf(terms[0]);
        const snippet = at < 0 ? e.text.slice(0, 110) : (at > 40 ? '…' : '') + e.text.slice(Math.max(0, at - 40), at + 90) + '…';
        return { e, score, snippet };
      })
      .filter((r): r is { e: Entry; score: number; snippet: string } => r !== null)
      .sort((a, b) => b.score - a.score)
      .slice(0, 8);
  }, [q, index]);

  return (
    <>
      <button className="search-btn" onClick={() => setOpen(true)} aria-label="Search the book">
        <svg viewBox="0 0 20 20" width="16" height="16" aria-hidden="true"><circle cx="9" cy="9" r="5.5" fill="none" stroke="currentColor" strokeWidth="1.6" /><path d="m13.5 13.5 3.5 3.5" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" /></svg>
        <span className="search-label">Search documentation</span>
        <kbd>Ctrl K</kbd>
      </button>
      <dialog ref={dialog} className="search-dialog" onClose={() => { setOpen(false); setQ(''); }} onClick={(e) => e.target === dialog.current && setOpen(false)} aria-label="Search">
        <div className="search-box">
          <input ref={input} type="search" value={q} onChange={(e) => setQ(e.target.value)} placeholder="Search the book" aria-label="Search the book" />
          <div role="status" className="search-status">
            {failed ? 'The search index could not be loaded.' : !index ? 'Loading…' : q && !results.length ? 'Nothing found.' : ''}
          </div>
          <ul className="search-results">
            {results.map(({ e, snippet }) => (
              <li key={e.slug}>
                <Link href={e.slug ? `/${e.slug}/` : '/'} onClick={() => setOpen(false)}>
                  <strong>{e.title}</strong>
                  <span>{snippet}</span>
                </Link>
              </li>
            ))}
          </ul>
        </div>
      </dialog>
    </>
  );
}
