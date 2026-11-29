import Link from 'next/link';

export default function NotFound() {
  return (
    <div className="page">
      <article className="card">
        <p className="eyebrow">404</p>
        <h1 className="title">This page does not exist</h1>
        <div className="prose">
          <p>The chapter you asked for is not in the book. Start from the <Link href="/">beginning</Link> or search with <kbd>Ctrl K</kbd>.</p>
        </div>
      </article>
    </div>
  );
}
