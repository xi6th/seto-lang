import { getPages } from '@/lib/content';

export const dynamic = 'force-static';

export async function GET() {
  const pages = await getPages();
  return Response.json(pages.map((p) => ({ title: p.title, slug: p.slug, text: p.text.slice(0, 6000) })));
}
