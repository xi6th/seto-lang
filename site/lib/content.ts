import fs from 'node:fs';
import path from 'node:path';
import { unified } from 'unified';
import remarkParse from 'remark-parse';
import remarkGfm from 'remark-gfm';
import remarkRehype from 'remark-rehype';
import rehypeSlug from 'rehype-slug';
import rehypeHighlight from 'rehype-highlight';
import rehypeStringify from 'rehype-stringify';
import { href } from './paths';

// The book's source: ../book/src (SUMMARY.md lists the pages in order, indented by chapter).
const SRC = process.env.BOOK_SRC || path.join(process.cwd(), '..', 'book', 'src');
const ROOT = path.join(process.cwd(), '..');

export type NavItem = { title: string; slug: string; file: string; depth: number };
export type Heading = { id: string; text: string; level: number };
export type Page = NavItem & { html: string; headings: Heading[]; text: string; index: number };

/** `intro.md` is the home page; `ch03-02-moves-and-clones.md` becomes `ch03-02-moves-and-clones`. */
export function slugOf(file: string): string {
  const base = file.replace(/\.md$/, '');
  return base === 'intro' ? '' : base;
}

export function getNav(): NavItem[] {
  const summary = fs.readFileSync(path.join(SRC, 'SUMMARY.md'), 'utf8');
  const items: NavItem[] = [];
  for (const line of summary.split('\n')) {
    const m = /^(\s*)(?:- )?\[(.+?)\]\((.+?\.md)\)/.exec(line);
    if (!m) continue;
    items.push({ title: m[2], file: m[3], slug: slugOf(m[3]), depth: m[1].length >= 2 ? 1 : 0 });
  }
  return items;
}

/** mdBook's {{#include path}} lines, resolved relative to the including file. */
function resolveIncludes(md: string, fromFile: string): string {
  return md.replace(/\{\{#include\s+([^}\s]+)\s*\}\}/g, (_, rel: string) => {
    const target = path.resolve(path.dirname(path.join(SRC, fromFile)), rel);
    return fs.existsSync(target) && target.startsWith(ROOT) ? fs.readFileSync(target, 'utf8') : '';
  });
}

const processor = unified()
  .use(remarkParse)
  .use(remarkGfm)
  .use(remarkRehype)
  .use(rehypeSlug)
  // seto source is highlighted with the same grammar shape as its indentation-based syntax
  .use(rehypeHighlight, { detect: false, aliases: { python: ['seto'], bash: ['sh'] }, plainText: ['text'] })
  .use(rehypeStringify);

/** h2/h3 headings of the rendered page, with the ids rehype-slug gave them. */
function extractHeadings(html: string): Heading[] {
  const out: Heading[] = [];
  const re = /<h([23]) id="([^"]+)">([\s\S]*?)<\/h\1>/g;
  let m: RegExpExecArray | null;
  while ((m = re.exec(html))) {
    out.push({ id: m[2], level: Number(m[1]), text: m[3].replace(/<[^>]+>/g, '').replace(/&#x3C;/g, '<').replace(/&#x26;/g, '&').replace(/&lt;/g, '<').replace(/&amp;/g, '&') });
  }
  return out;
}

let cache: Page[] | null = null;

export async function getPages(): Promise<Page[]> {
  if (cache) return cache;
  const nav = getNav();
  const pathsByFile = new Map(nav.map(({ file, slug }) => [file, href(slug)]));
  const basePath = process.env.NEXT_PUBLIC_BASE_PATH || '';
  const pages: Page[] = [];
  for (const [index, item] of nav.entries()) {
    const raw = resolveIncludes(fs.readFileSync(path.join(SRC, item.file), 'utf8'), item.file);
    // the page title is the file's first heading; the layout renders it separately
    const body = raw.replace(/^#\s+.+\n+/, '');
    const html = String(await processor.process(body)).replace(/(<a href=")([^"#]+\.md)(#[^"]*)?"/g,
      (anchor, prefix: string, file: string, fragment = '') => {
        const target = pathsByFile.get(file);
        return target ? `${prefix}${basePath}${target}${fragment}"` : anchor;
      });
    const text = body.replace(/```[\s\S]*?```/g, ' ').replace(/[`#*_>\[\]()|-]/g, ' ').replace(/\s+/g, ' ').trim();
    pages.push({ ...item, html, headings: extractHeadings(html), text, index });
  }
  cache = pages;
  return pages;
}
