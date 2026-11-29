/** The URL path of a page: the home page is `/`, every other page is `/<slug>/`. */
export function href(slug: string) {
  return slug ? `/${slug}/` : '/';
}

/** The number in a book filename, displayed without leading zeroes. */
export function chapterNumber(slug: string) {
  const match = /^ch(\d+)-(\d+)-/.exec(slug);
  if (!match) return undefined;
  const chapter = Number(match[1]);
  const section = Number(match[2]);
  return section ? `${chapter}.${section}` : String(chapter);
}
