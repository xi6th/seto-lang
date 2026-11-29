// A fully static site: `npm run build` writes ./out, which any static host (GitLab Pages, GitHub Pages) can serve.
// Set SITE_BASE_PATH=/seto-docs when the site lives under a sub-path.
const basePath = process.env.SITE_BASE_PATH || '';

/** @type {import('next').NextConfig} */
const nextConfig = {
  output: 'export',
  trailingSlash: true,
  basePath,
  images: { unoptimized: true },
  env: { NEXT_PUBLIC_BASE_PATH: basePath },
};

export default nextConfig;
