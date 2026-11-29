import Link from 'next/link';
import { notFound } from 'next/navigation';
import { getPages } from '@/lib/content';
import CodeCopy from '@/components/CodeCopy';
import TableOfContents from '@/components/TableOfContents';
import { chapterNumber, href } from '@/lib/paths';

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
  const number = chapterNumber(page.slug);

  return (
    <div className="page">
      <article className="card">
        <p className="eyebrow">
          {number ? `${page.depth ? 'Section' : 'Chapter'} ${number}` : page.slug ? 'Chapter' : 'The guide'}
          {section && <> <span aria-hidden="true">·</span> {section.title}</>}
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
        <CodeCopy pageKey={page.slug} />
      </article>
      {page.headings.length > 1 && <TableOfContents key={page.slug} headings={page.headings} />}
    </div>
  );
}
