'use client';

import Link from 'next/link';
import { usePathname } from 'next/navigation';
import { useEffect, useState } from 'react';
import type { NavItem } from '@/lib/content';
import { href } from '@/lib/paths';
import Search from './Search';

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
  const current = pathname.replace(/\/$/, '').replace(/^\//, '');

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
          <svg viewBox="0 0 20 20" width="20" height="20" aria-hidden="true"><path d="M3 6h14M3 10h14M3 14h14" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" /></svg>
        </button>
        <Link href="/" className="brand"><Mark /> Seto</Link>
        <Search />
      </header>
      {open && <button className="scrim" aria-label="Close the chapter list" onClick={() => setOpen(false)} />}
      <nav id="sidebar" className={`sidebar${open ? ' open' : ''}`} aria-label="Chapters">
        <Link href="/" className="brand side-brand"><Mark /> Seto</Link>
        <ol>
          {nav.map((item) => {
            const active = item.slug === current;
            return (
              <li key={item.file} className={item.depth ? 'sub' : 'chapter'}>
                <Link href={href(item.slug)} aria-current={active ? 'page' : undefined} className={active ? 'active' : undefined}>
                  {item.title}
                </Link>
              </li>
            );
          })}
        </ol>
      </nav>
      <main id="content" className="main">{children}</main>
    </div>
  );
}
