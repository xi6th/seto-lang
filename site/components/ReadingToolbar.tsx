'use client';

import { useEffect, useId, useRef, useState } from 'react';

type Prefs = { size: 'compact' | 'comfortable' | 'large'; theme: 'paper' | 'sepia' | 'night' };
const DEFAULT: Prefs = { size: 'comfortable', theme: 'paper' };
const SIZES = ['compact', 'comfortable', 'large'] as const;
const THEMES = ['paper', 'sepia', 'night'] as const;

function apply(p: Prefs) {
  const d = document.documentElement;
  d.dataset.size = p.size;
  d.dataset.theme = p.theme;
}

function PreferencePicker<T extends string>({ label, icon, value, options, onChange }: {
  label: string;
  icon: React.ReactNode;
  value: T;
  options: readonly T[];
  onChange: (value: T) => void;
}) {
  const [open, setOpen] = useState(false);
  const trigger = useRef<HTMLButtonElement>(null);
  const panelId = useId();

  function close() {
    setOpen(false);
    trigger.current?.focus();
  }

  return (
    <div
      className="reading-settings"
      onBlur={(event) => {
        if (!event.currentTarget.contains(event.relatedTarget)) setOpen(false);
      }}
      onKeyDown={(event) => {
        if (open && event.key === 'Escape') {
          event.stopPropagation();
          close();
        }
      }}
    >
      <button
        ref={trigger}
        type="button"
        className="icon-btn settings-trigger"
        aria-label={`${label}: ${value}`}
        title={label}
        aria-expanded={open}
        aria-controls={panelId}
        onClick={(event) => {
          event.currentTarget.focus();
          setOpen(!open);
        }}
      >
        {icon}
      </button>
      <div id={panelId} className="pick-panel" hidden={!open}>
        <fieldset className="pick-group">
          <legend>{label}</legend>
          {options.map((option) => (
            <button
              key={option}
              type="button"
              className="pick-option"
              aria-pressed={option === value}
              onMouseDown={(event) => event.preventDefault()}
              onClick={() => {
                onChange(option);
                close();
              }}
            >
              {option}
              {option === value && (
                <svg viewBox="0 0 16 16" width="14" height="14" aria-hidden="true">
                  <path d="m3.5 8 3 3 6-6" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" />
                </svg>
              )}
            </button>
          ))}
        </fieldset>
      </div>
    </div>
  );
}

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
    <div className="reading-controls" role="group" aria-label="Reading preferences">
      <PreferencePicker
        label="Text size"
        value={p.size}
        options={SIZES}
        onChange={(size) => update({ size })}
        icon={
          <svg viewBox="0 0 20 20" width="16" height="16" aria-hidden="true">
            <path d="M2.5 7h7m-3.5 0v7M10 4h8m-4 0v12" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" />
          </svg>
        }
      />
      <PreferencePicker
        label="Theme"
        value={p.theme}
        options={THEMES}
        onChange={(theme) => update({ theme })}
        icon={
          <svg viewBox="0 0 20 20" width="16" height="16" aria-hidden="true">
            <circle cx="10" cy="10" r="6.5" fill="none" stroke="currentColor" strokeWidth="1.5" />
            <path d="M10 3.5a6.5 6.5 0 0 1 0 13z" fill="currentColor" />
          </svg>
        }
      />
    </div>
  );
}
