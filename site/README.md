# Seto documentation site

The book, *The Seto Programming Language*, as a Next.js application. The pages are the Markdown files in
`../book/src` (the order comes from `SUMMARY.md`; `{{#include ...}}` lines pull in `../docs/*.md`), rendered at build
time into a fully static site.

```sh
npm install
npm run dev        # http://localhost:3000, reloads when you change the app (restart to pick up book edits)
npm run build      # writes ./out: any static host can serve it
```

What it has: a chapter sidebar, a reading card with a serif title, an "On this page" list, previous/next links,
syntax-highlighted code with a copy button, search (`Ctrl K`), and a floating bar for text size and colour theme
(Paper, Sepia, Night) that is remembered between visits.

Environment: `SITE_BASE_PATH=/sub-path` for a site that is not at the root of its host; `BOOK_SRC=/dir` to render a
different copy of the book's `src` folder.

| Path | What |
|---|---|
| `lib/content.ts` | reads `SUMMARY.md` and the chapters, resolves includes, renders Markdown to HTML |
| `app/[[...slug]]/page.tsx` | one static page per chapter |
| `app/search-index.json/route.ts` | the search index, written at build time |
| `components/` | `Shell` (sidebar, top bar), `Search`, `ReadingToolbar`, `CodeCopy` |
| `app/globals.css` | the whole design: themes, article card, code colours |
