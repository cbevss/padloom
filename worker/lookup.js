// The Rainbow Six Siege player lookup (site/r6.html) at addresses of its own, such as
// /r6/pc/Nordwind/matches. No file has such an address, so Cloudflare asks here, and gets the one
// page there is, with a title that says who or what it is about for wherever the link is shared.
//
// Nothing is looked up for that: only the page itself asks stats.cc, once somebody opens it. So
// that the look-ups aren't spent on search engines, they are told not to list single players.

import { PLATFORMS, TABS, place } from "../site/r6/figures.js";

const text = (t) => t.replace(/[&<>"]/g, (c) => `&#${c.charCodeAt(0)};`);

/** What a place is called, and what there is to see. */
function about(at) {
  if (at?.page === "player") return [`${at.name}: ${at.tab ? TABS[at.tab].toLowerCase() + ", " : ""}Rainbow Six Siege stats`, `${at.name} on ${PLATFORMS[at.platform]}: rank, K/D, win rate, matches, operators and maps in Rainbow Six Siege.`];
  if (at?.page === "match") return ["Rainbow Six Siege match", "Both teams, every round and who killed whom in a finished Rainbow Six Siege match."];
  if (at?.page === "leaderboards") return ["Rainbow Six Siege leaderboards", "The best Rainbow Six Siege players by rank points, wins, kills and more, season by season."];
  if (at?.page === "compare") return ["Compare Rainbow Six Siege players", "Two Rainbow Six Siege players side by side: ranks, K/D, win rate and headshots."];
  return null;
}

export async function lookup(request, env, url) {
  const got = await env.ASSETS.fetch(new URL("/r6", url.origin)), at = place(url.pathname), said = about(at);
  let html = await got.text();
  if (said) {
    const [title, words] = said.map(text);
    html = html.replace(/<title>[^<]*<\/title>/, () => `<title>${title}</title>`)
      .replace(/(<meta property="og:title" content=")[^"]*/, (_, start) => start + title)
      .replace(/(<meta (?:name="description"|property="og:description") content=")[^"]*/g, (_, start) => start + words)
      .replace(/(<meta property="og:url" content=")[^"]*/, (_, start) => start + text(url.origin + url.pathname));
  }
  return new Response(request.method === "HEAD" ? null : html, {
    status: got.ok && !at ? 404 : got.status,
    headers: { "content-type": "text/html; charset=utf-8", "cache-control": "no-cache", "x-content-type-options": "nosniff", ...(at?.page === "leaderboards" ? {} : { "x-robots-tag": "noindex" }) },
  });
}
