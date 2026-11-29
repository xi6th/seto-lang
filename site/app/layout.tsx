import type { Metadata, Viewport } from 'next';
import { Newsreader, Inter, JetBrains_Mono } from 'next/font/google';
import { getNav } from '@/lib/content';
import Shell from '@/components/Shell';
import './globals.css';

const display = Newsreader({ subsets: ['latin'], variable: '--font-display', style: ['normal', 'italic'], axes: ['opsz'] });
const sans = Inter({ subsets: ['latin'], variable: '--font-sans' });
const mono = JetBrains_Mono({ subsets: ['latin'], variable: '--font-mono' });

export const metadata: Metadata = {
  title: { default: 'The Seto Programming Language', template: '%s · Seto' },
  description: 'The guide to Seto: a statically typed language that compiles straight to x86-64 machine code.',
};
export const viewport: Viewport = { themeColor: '#ecebe8' };

// Applies the saved reading preferences before first paint, so the page never flashes the wrong theme.
const prefs = `try{var p=JSON.parse(localStorage.getItem('seto-reading')||'{}');var d=document.documentElement;
if(p.theme)d.dataset.theme=p.theme;else if(matchMedia('(prefers-color-scheme: dark)').matches)d.dataset.theme='night';
if(p.size)d.dataset.size=p.size}catch(e){}
try{var s=localStorage.getItem('seto-sidebar');if(s)document.documentElement.dataset.sidebar=s}catch(e){}`;

export default function RootLayout({ children }: { children: React.ReactNode }) {
  const nav = getNav();
  return (
    <html lang="en" className={`${display.variable} ${sans.variable} ${mono.variable}`} suppressHydrationWarning>
      <head>
        <script dangerouslySetInnerHTML={{ __html: prefs }} />
      </head>
      <body>
        <Shell nav={nav}>{children}</Shell>
      </body>
    </html>
  );
}
