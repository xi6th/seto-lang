'use client';

import { useEffect, useState } from 'react';

type Prefs = { size: 'compact' | 'comfortable' | 'large'; theme: 'paper' | 'sepia' | 'night' };
const DEFAULT: Prefs = { size: 'comfortable', theme: 'paper' };

function apply(p: Prefs) {
  const d = document.documentElement;
  d.dataset.size = p.size;
  d.dataset.theme = p.theme;
}

/** The floating bar at the bottom of the article: reading size and colour theme, remembered between visits. */
export default function ReadingToolbar() {
  const [p, setP] = useState<Prefs>(DEFAULT);

  useEffect(() => {
    try {
      const saved = JSON.parse(localStorage.getItem('seto-reading') || '{}');
      const d = document.documentElement;
      const next = {
        size: saved.size || d.dataset.size || DEFAULT.size,
        theme: saved.theme || d.dataset.theme || DEFAULT.theme,
      } as Prefs;
      setP(next);
      apply(next);
    } catch {
      apply(DEFAULT);
    }
  }, []);

  function update(patch: Partial<Prefs>) {
    const next = { ...p, ...patch };
    setP(next);
    apply(next);
    try {
      localStorage.setItem('seto-reading', JSON.stringify(next));
    } catch {
      /* storage can be blocked; the choice still applies to this visit */
    }
  }

  return (
    <div className="toolbar" role="group" aria-label="Reading preferences">
      <span className="orb" aria-hidden="true" />
      <span className="toolbar-title">Reading</span>
      <label className="pick">
        <span className="pick-label">Size</span>
        <select value={p.size} onChange={(e) => update({ size: e.target.value as Prefs['size'] })} aria-label="Text size">
          <option value="compact">Compact</option>
          <option value="comfortable">Comfortable</option>
          <option value="large">Large</option>
        </select>
      </label>
      <label className="pick">
        <span className="pick-label">Theme</span>
        <select value={p.theme} onChange={(e) => update({ theme: e.target.value as Prefs['theme'] })} aria-label="Colour theme">
          <option value="paper">Paper</option>
          <option value="sepia">Sepia</option>
          <option value="night">Night</option>
        </select>
      </label>
    </div>
  );
}
