import { IS_DEMO } from '@/lib/bridge';

// The website demo is a folder of static files. Next.js asks for the data of a
// page (*.txt) with an `rsc` header, and Vercel looks up such a request as
// `<path>.rsc`, which a static export does not have. The 404 turns every click
// into a full page load. The files are the same without the header, so the demo
// does not send it.
if (IS_DEMO) {
  const realFetch = window.fetch;
  window.fetch = (input, init) => {
    if (!init?.headers) return realFetch(input, init);
    const headers = new Headers(init.headers);
    headers.delete('rsc');
    return realFetch(input, { ...init, headers });
  };
}
