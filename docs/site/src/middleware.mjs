// Pages and components write a link of the site as /guides/search/, without the version. This adds the version
// to the finished page, and leads the links to the repository to the files of the same release.
import { defineMiddleware } from 'astro:middleware';
import { versioned } from '../scripts/versions.mjs';

export const onRequest = defineMiddleware(async (context, next) => {
  const response = await next();
  if (!response.headers.get('Content-Type')?.startsWith('text/html')) return response;
  const html = versioned(await response.text(), import.meta.env.BASE_URL);
  return new Response(html, { status: response.status, headers: response.headers });
});
