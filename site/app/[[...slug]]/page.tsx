import Link from 'next/link';
import { notFound } from 'next/navigation';
import { getPages } from '@/lib/content';
import ReadingToolbar from '@/components/ReadingToolbar';
import CodeCopy from '@/components/CodeCopy';
import { href } from '@/lib/paths';

type Params = { slug?: string[] };

export async function generateStaticParams() {
  const pages = await getPages();
  return pages.map((p) => ({ slug: p.slug ? [p.slug] : [] }));
}

async function find(params: Promise<Params>) {
  const { slug } = await params;
  const key = (slug ?? []).join('/');
  const pages = await getPages();
  const page = pages.find((p) => p.slug === key);
  return page ? { page, pages } : null;
}

export async function generateMetadata({ params }: { params: Promise<Params> }) {
  const found = await find(params);
  return found ? { title: found.page.slug ? found.page.title : undefined } : {};
}

export default async function Page({ params }: { params: Promise<Params> }) {
  const found = await find(params);
  if (!found) notFound();
  const { page, pages } = found;
  const prev = pages[page.index - 1];
  const next = pages[page.index + 1];
  const section = page.depth ? [...pages].slice(0, page.index).reverse().find((p) => p.depth === 0) : null;

  return (
    <div className="page">
      <article className="card">
        <p className="eyebrow">
          {section ? <>{section.title}</> : page.slug ? 'Chapter' : 'The guide'}
        </p>
        <h1 className="title">{page.slug ? page.title : 'The Seto Programming Language'}</h1>
        <div className="prose" dangerouslySetInnerHTML={{ __html: page.html }} />
        <nav className="pager" aria-label="Previous and next page">
          {prev ? (
            <Link href={href(prev.slug)} rel="prev" className="prev"><span>Previous</span>{prev.title}</Link>
          ) : <span />}
          {next ? (
            <Link href={href(next.slug)} rel="next" className="next"><span>Next</span>{next.title}</Link>
          ) : <span />}
        </nav>
        <ReadingToolbar />
        <CodeCopy pageKey={page.slug} />
      </article>
      {page.headings.length > 1 && (
        <aside className="toc" aria-label="On this page">
          <p>On this page</p>
          <ul>
            {page.headings.map((h) => (
              <li key={h.id} className={h.level === 3 ? 'h3' : undefined}>
                <a href={`#${h.id}`}>{h.text}</a>
              </li>
            ))}
          </ul>
        </aside>
      )}
    </div>
  );
}
