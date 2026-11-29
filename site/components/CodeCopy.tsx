'use client';

import { useEffect } from 'react';

/** Adds a "Copy" button to every code block of the article once it is on the page. */
export default function CodeCopy({ pageKey }: { pageKey: string }) {
  useEffect(() => {
    const blocks = document.querySelectorAll<HTMLPreElement>('.prose pre');
    const cleanup: Array<() => void> = [];
    blocks.forEach((pre) => {
      if (pre.querySelector('.copy')) return;
      const btn = document.createElement('button');
      btn.type = 'button';
      btn.className = 'copy';
      btn.textContent = 'Copy';
      btn.setAttribute('aria-label', 'Copy this code');
      const onClick = async () => {
        try {
          await navigator.clipboard.writeText(pre.querySelector('code')?.textContent ?? '');
          btn.textContent = 'Copied';
        } catch {
          btn.textContent = 'Press Ctrl+C';
        }
        setTimeout(() => (btn.textContent = 'Copy'), 1600);
      };
      btn.addEventListener('click', onClick);
      pre.appendChild(btn);
      cleanup.push(() => { btn.removeEventListener('click', onClick); btn.remove(); });
    });
    return () => cleanup.forEach((f) => f());
  }, [pageKey]);
  return null;
}
