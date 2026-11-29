'use client';

import { useEffect, useRef, useState } from 'react';
import type { Heading } from '@/lib/content';

export default function TableOfContents({ headings }: { headings: Heading[] }) {
  const listRef = useRef<HTMLUListElement>(null);
  const markerRef = useRef<HTMLSpanElement>(null);
  const [activeId, setActiveId] = useState<string>();

  useEffect(() => {
    const list = listRef.current;
    const marker = markerRef.current;
    if (!list || !marker) return;

    const sections = headings.map(({ id }, index) => ({
      id,
      heading: document.getElementById(id),
      row: list.children.item(index) as HTMLElement,
    }));
    let frame = 0;

    function scheduleUpdate() {
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(() => {
        const root = document.documentElement;
        const offset = (parseFloat(getComputedStyle(root).scrollPaddingTop) || 0) + 2;
        const atBottom = window.scrollY > 0 && window.scrollY + window.innerHeight >= root.scrollHeight - 2;
        const active = sections.findLast(({ heading }) =>
          heading && (atBottom || heading.getBoundingClientRect().top <= offset),
        ) ?? sections[0];

        setActiveId(active?.id);
        if (active && marker) {
          marker.style.transform = `translateY(${active.row.offsetTop}px)`;
          marker.style.height = `${active.row.offsetHeight}px`;
        }
      });
    }

    const observer = new ResizeObserver(scheduleUpdate);
    observer.observe(list);
    observer.observe(document.body);
    window.addEventListener('scroll', scheduleUpdate, { passive: true });
    window.addEventListener('resize', scheduleUpdate);
    scheduleUpdate();

    return () => {
      cancelAnimationFrame(frame);
      observer.disconnect();
      window.removeEventListener('scroll', scheduleUpdate);
      window.removeEventListener('resize', scheduleUpdate);
    };
  }, [headings]);

  return (
    <aside className="toc" aria-label="On this page">
      <p>On this page</p>
      <div className="toc-track">
        <span ref={markerRef} className="toc-marker" aria-hidden="true" />
        <ul ref={listRef}>
          {headings.map(({ id, text, level }) => (
            <li key={id} className={level === 3 ? 'h3' : undefined}>
              <a href={`#${id}`} aria-current={id === activeId ? 'location' : undefined}>{text}</a>
            </li>
          ))}
        </ul>
      </div>
    </aside>
  );
}
