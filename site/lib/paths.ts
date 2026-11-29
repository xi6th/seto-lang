/** The URL path of a page: the home page is `/`, every other page is `/<slug>/`. */
export function href(slug: string) {
  return slug ? `/${slug}/` : '/';
}
