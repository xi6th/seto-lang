'use client';

import Link from 'next/link';
import { usePathname } from 'next/navigation';
import { useEffect, useState } from 'react';
import type { NavItem } from '@/lib/content';
import { chapterNumber, href } from '@/lib/paths';
import Search from './Search';
import OfflineBook from './OfflineBook';
import ReadingToolbar from './ReadingToolbar';

const chapterIcons: Record<string, string> = {
  '01': 'm8 4 7 6-7 6z',
  '02': 'M4 4h5v5H4zm7 0h5v5h-5zm-7 7h5v5H4zm7 0h5v5h-5z',
  '03': 'm10 3 6 2.5v4c0 3.5-2.4 5.7-6 7.5-3.6-1.8-6-4-6-7.5v-4z',
  '04': 'm10 3 6 3.5v7L10 17l-6-3.5v-7zM4 6.5l6 3.5 6-3.5M10 10v7',
  '05': 'M5 4v12m0-10h5l4-3m-4 3 4 3M5 13h9',
  '06': 'm7 5-5 5 5 5m6-10 5 5-5 5m-2-12L9 17',
  '07': 'M5 3h10v14H5zM8 7h4m-4 3h4m-4 3h3',
  '08': 'm8 3-5 7h6l-1 7 9-10h-6l1-4z',
  '09': 'M3 4h4c1.5 0 2.5.8 3 2 .5-1.2 1.5-2 3-2h4v11h-4c-1.5 0-2.5.5-3 1.5-.5-1-1.5-1.5-3-1.5H3zM10 6v10.5',
  '10': 'M3 5h14v10H3zM6 8l2 2-2 2m4 0h4',
  '11': 'M6 6h8v8H6zM8 3v3m4-3v3M8 14v3m4-3v3M3 8h3m-3 4h3m8-4h3m-3 4h3',
};

function Mark() {
  // the brand mark: a ring with a cross, drawn in currentColor
  return (
    <svg className="mark" viewBox="0 0 20 20" width="20" height="20" aria-hidden="true">
      <circle cx="10" cy="10" r="8.25" fill="none" stroke="currentColor" strokeWidth="1.6" />
      <path d="M10 5.5v9M5.5 10h9" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" />
    </svg>
  );
}

export default function Shell({ nav, children }: { nav: NavItem[]; children: React.ReactNode }) {
  const pathname = usePathname() || '/';
  const [open, setOpen] = useState(false); // the drawer on small screens
  const [collapsed, setCollapsed] = useState(false); // the sidebar on large screens
  const [chapterOverrides, setChapterOverrides] = useState<Record<string, boolean>>({});
  const current = pathname.replace(/\/$/, '').replace(/^\//, '');
  const chapters: { item: NavItem; pages: NavItem[] }[] = [];
  for (const item of nav) {
    const chapter = chapters.at(-1);
    if (item.depth && chapter && !chapter.item.depth) chapter.pages.push(item);
    else chapters.push({ item, pages: [] });
  }
  const firstChapter = chapters.find(({ pages }) => pages.length > 0)?.item;

  function chapterLink(item: NavItem) {
    const active = item.slug === current;
    const number = chapterNumber(item.slug);
    return (
      <Link href={href(item.slug)} aria-current={active ? 'page' : undefined} className={active ? 'chapter-link active' : 'chapter-link'}>
        {number && <span className="chapter-number">{number}</span>}
        <span>{item.title}</span>
      </Link>
    );
  }

  useEffect(() => setOpen(false), [pathname]);
  useEffect(() => setCollapsed(document.documentElement.dataset.sidebar === 'collapsed'), []);
  const [isWide, setIsWide] = useState(true);
  useEffect(() => {
    const mq = window.matchMedia('(min-width: 1024px)');
    const update = () => setIsWide(mq.matches);
    update();
    mq.addEventListener('change', update);
    return () => mq.removeEventListener('change', update);
  }, []);
  const expanded = isWide ? !collapsed : open;
  const wide = () => window.matchMedia('(min-width: 1024px)').matches;
  function toggleSidebar() {
    if (!wide()) return setOpen((o) => !o);
    const next = !collapsed;
    setCollapsed(next);
    document.documentElement.dataset.sidebar = next ? 'collapsed' : 'expanded';
    try {
      localStorage.setItem('seto-sidebar', next ? 'collapsed' : 'expanded');
    } catch {
      /* the choice still applies to this visit */
    }
  }
  useEffect(() => {
    document.body.style.overflow = open ? 'hidden' : '';
  }, [open]);
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') setOpen(false);
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'b') {
        e.preventDefault();
        document.getElementById('sidebar-toggle')?.click();
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, []);

  return (
    <div className="shell">
      <a className="skip" href="#content">Skip to content</a>
      <header className="topbar">
        <button id="sidebar-toggle" className="icon-btn menu-btn" aria-label={`${expanded ? 'Hide' : 'Show'} the chapter list`} title="Toggle the chapter list (Ctrl B)" aria-expanded={expanded} aria-controls="sidebar" onClick={toggleSidebar}>
          <svg viewBox="0 0 20 20" width="20" height="20" aria-hidden="true"><rect x="2.5" y="4" width="15" height="12" rx="2" fill="none" stroke="currentColor" strokeWidth="1.4" /><path d="M8 4v12" stroke="currentColor" strokeWidth="1.4" /></svg>
        </button>
        <Link href="/" className="brand"><Mark /> Seto</Link>
        <Search />
        <OfflineBook />
        <ReadingToolbar />
      </header>
      {open && <button className="scrim" aria-label="Close the chapter list" onClick={() => setOpen(false)} />}
      {isWide && collapsed && (
        <nav className="sidebar-rail" aria-label="Chapter shortcuts">
          <button type="button" aria-label="Expand chapters" aria-controls="sidebar" onClick={() => {
            toggleSidebar();
            document.getElementById('sidebar-toggle')?.focus();
          }}>
            <svg viewBox="0 0 20 20" width="18" height="18" aria-hidden="true">
              <path d="m8 5 5 5-5 5" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" />
            </svg>
          </button>
          <ol>
            {chapters.map(({ item, pages }) => {
              const number = /^ch(\d+)-00-/.exec(item.slug)?.[1];
              if (!number) return null;
              const active = item.slug === current || pages.some((page) => page.slug === current);
              const label = `Chapter ${Number(number)}. ${item.title}`;
              return (
                <li key={item.file}>
                  <Link href={href(item.slug)} title={label} aria-label={label} aria-current={active ? 'location' : undefined}>
                    {chapterIcons[number] ? (
                      <svg viewBox="0 0 20 20" width="18" height="18" aria-hidden="true">
                        <path d={chapterIcons[number]} fill="none" stroke="currentColor" strokeWidth="1.35" strokeLinecap="round" strokeLinejoin="round" />
                      </svg>
                    ) : number}
                  </Link>
                </li>
              );
            })}
          </ol>
        </nav>
      )}
      <nav id="sidebar" className={`sidebar${open ? ' open' : ''}`} aria-label="Chapters" inert={!expanded}>
        <Link href="/" className="brand side-brand"><Mark /> Seto</Link>
        <ol>
          {chapters.map(({ item, pages }, index) => {
            const containsCurrent = item.slug === current || pages.some((page) => page.slug === current);
            const chapterExpanded = chapterOverrides[item.file] ?? (containsCurrent || (!current && item === firstChapter));
            const listId = `chapter-pages-${index}`;
            return (
              <li key={item.file} className={item.depth ? 'sub' : containsCurrent ? 'chapter current-chapter' : 'chapter'}>
                <div className="chapter-row">
                  {pages.length > 0 && (
                    <button
                      type="button"
                      className="chapter-toggle"
                      aria-label={`${chapterExpanded ? 'Collapse' : 'Expand'} ${item.title}`}
                      aria-expanded={chapterExpanded}
                      aria-controls={listId}
                      onClick={() => setChapterOverrides((previous) => ({ ...previous, [item.file]: !chapterExpanded }))}
                    >
                      <svg viewBox="0 0 16 16" width="16" height="16" aria-hidden="true">
                        <path d="m5 6 3 3 3-3" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" />
                      </svg>
                    </button>
                  )}
                  {chapterLink(item)}
                </div>
                {pages.length > 0 && (
                  <ol id={listId} className="subs" hidden={!chapterExpanded}>
                    {pages.map((page) => <li key={page.file} className="sub">{chapterLink(page)}</li>)}
                  </ol>
                )}
              </li>
            );
          })}
        </ol>
      </nav>
      <main id="content" className="main">{children}</main>
    </div>
  );
}
