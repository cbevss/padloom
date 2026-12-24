// padloom.app: the website's files come from site/, and anything under /api/ is answered here.
//
// Reports sent from Padloom (/report, /api/report/ and /api/reports) are in reports.js.
//
// /api/r6/ is Padloom's way to the stats.cc API for Rainbow Six Siege. The stats.cc key is a
// secret kept in Cloudflare (STATS_CC_KEY): it is added to requests here and never sent to
// anyone. Only the look-ups Padloom makes are allowed, each answer is kept for a while so the
// same question isn't asked of stats.cc twice, and one address can only ask so often.

import { Reports, page, reports } from "./reports.js";

const UPSTREAM = "https://api.stats.cc/siege/v2";
const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;
const SLUG = /^[a-z0-9-]{1,48}$/;
// Xbox names may have spaces in them.
const NAME = /^[\w.\-](?:[\w.\- ]{0,30}[\w.\-])?$/;
const DATE = /^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}Z$/;
const NUMBER = /^\d{1,3}$/;
const PLATFORM = /^(pc|console|all)$/;
const MINUTE = 60, HOUR = 3600, DAY = 86400;

// What each part of a profile may be asked with, and how long its answer is kept.
const PROFILE_PARTS = {
  operators: { query: { season: SLUG, playlist: SLUG, map: SLUG }, keep: 10 * MINUTE },
  maps: { query: { season: SLUG, playlist: SLUG }, keep: 10 * MINUTE },
  matches: { query: { season: SLUG, playlist: SLUG, map: SLUG, before: UUID, limit: NUMBER }, keep: 3 * MINUTE },
  sessions: { query: { playlist: SLUG }, keep: 5 * MINUTE },
  summary: { query: { playlist: SLUG, start_date: DATE, end_date: DATE }, keep: 10 * MINUTE },
  // Who a player has met over the last months hardly changes from one match to the next.
  encounters: { query: { season: SLUG, playlist: SLUG, type: /^(team|enemy)$/, limit: NUMBER }, keep: 30 * MINUTE },
};

/** The stats.cc path for a request, with how long to keep its answer, or null if it isn't one Padloom makes. */
function route(path, params) {
  const parts = path.split("/").filter(Boolean);
  const pick = (allowed, required = []) => {
    const out = new URLSearchParams();
    for (const [key, shape] of Object.entries(allowed)) {
      const value = params.get(key);
      if (value === null) continue;
      if (!shape.test(value)) return null;
      out.set(key, value);
    }
    if (required.some((key) => !out.has(key))) return null;
    out.sort();
    const text = out.toString();
    return text ? "?" + text : "";
  };
  const made = (to, query, keep) => (query === null ? null : { to: to + query, keep });

  if (parts.length === 1 && parts[0] === "config") return made("/config", "", DAY);
  if (parts.length === 1 && parts[0] === "search") return made("/profiles/search", pick({ username: NAME, platform: SLUG }, ["username", "platform"]), 10 * MINUTE);
  if (parts[0] === "profile") {
    if (parts.length === 2 && UUID.test(parts[1])) return made(`/profiles/${parts[1].toLowerCase()}`, "", 5 * MINUTE);
    if (parts.length === 3 && UUID.test(parts[1]) && PROFILE_PARTS[parts[2]]) {
      const part = PROFILE_PARTS[parts[2]];
      return made(`/profiles/${parts[1].toLowerCase()}/${parts[2]}`, pick(part.query), part.keep);
    }
    if (parts.length === 3 && SLUG.test(parts[1]) && !UUID.test(parts[1])) {
      const name = parts[2].replaceAll("%20", " ");
      if (NAME.test(name)) return made(`/profiles/${parts[1]}/${encodeURIComponent(name)}`, "", 5 * MINUTE);
    }
  }
  // A match that has ended never changes.
  if (parts.length === 2 && parts[0] === "match" && UUID.test(parts[1])) return made(`/matches/${parts[1].toLowerCase()}`, "", 7 * DAY);
  if (parts.length === 2 && parts[0] === "leaderboard" && parts[1] === "ranked")
    return made("/leaderboards/ranked", pick({ stat: /^(rp|wins|losses|abandons|kills|deaths)$/, platform: PLATFORM, season: SLUG, page: NUMBER, per_page: NUMBER }, ["stat", "platform"]), 30 * MINUTE);
  if (parts.length === 3 && parts[0] === "leaderboard" && parts[1] === "playlists" && SLUG.test(parts[2]))
    return made(`/leaderboards/playlists/${parts[2]}`, pick({ stat: /^(rp|position|wr|wins|losses|abandons|kd|kills|deaths|hs)$/, platform: PLATFORM, region: SLUG, season: SLUG, page: NUMBER, per_page: NUMBER }, ["stat", "platform"]), 30 * MINUTE);
  // How many players stand in each rank, which stats.cc works out anew only now and then.
  if (parts.length === 2 && parts[0] === "distribution" && parts[1] === "ranks")
    return made("/distributions/ranks", pick({ platform: PLATFORM, playlist: SLUG, season: SLUG }, ["platform"]), 6 * HOUR);
  return null;
}

const json = (body, status = 200, more = {}) =>
  new Response(typeof body === "string" ? body : JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json; charset=utf-8", "cache-control": "no-store", ...more },
  });

async function siege(request, env, ctx, url) {
  if (request.method !== "GET") return json({ kind: "method_not_allowed" }, 405);
  if (!env.STATS_CC_KEY) return json({ kind: "not_set_up" }, 503);
  const found = route(url.pathname.slice("/api/r6".length), url.searchParams);
  if (!found) return json({ kind: "not_found" }, 404);

  const cache = caches.default;
  const kept = new Request("https://relay.padloom.internal/r6" + found.to);
  const hit = await cache.match(kept);
  if (hit) return json(await hit.text(), hit.status, { "x-padloom-kept": "yes" });

  // Only answers that have to be fetched count against an address's allowance.
  if (env.ASKS) {
    const { success } = await env.ASKS.limit({ key: request.headers.get("cf-connecting-ip") || "unknown" });
    if (!success) return json({ kind: "rate_limited", message: "Too many look-ups from this address. Try again in a minute." }, 429, { "retry-after": "60" });
  }
  // Once stats.cc says the day's or month's allowance is used up, it is not asked again until it resets.
  const spent = new Request("https://relay.padloom.internal/quota-spent");
  if (await cache.match(spent)) return json({ kind: "quota_exceeded", message: "Padloom has used up its look-ups for now." }, 429);

  let answer;
  try {
    answer = await fetch(UPSTREAM + found.to, { headers: { "x-api-key": env.STATS_CC_KEY, accept: "application/json" } });
  } catch {
    return json({ kind: "unreachable" }, 502);
  }
  const text = await answer.text();
  if (answer.status === 429) {
    let kind = "rate_limited";
    try { kind = JSON.parse(text).kind || kind; } catch {}
    if (kind === "quota_exceeded") {
      const wait = Math.min(Math.max(Number(answer.headers.get("retry-after")) || HOUR, MINUTE), DAY);
      ctx.waitUntil(cache.put(spent, new Response("spent", { headers: { "cache-control": `max-age=${wait}` } })));
    }
    return json({ kind }, 429, { "retry-after": answer.headers.get("retry-after") || "2" });
  }
  // Good answers are kept; "no such player" is kept briefly, since stats.cc may find them a moment later.
  const keep = answer.status === 200 ? found.keep : answer.status === 404 ? 30 : 0;
  if (keep) ctx.waitUntil(cache.put(kept, new Response(text, { status: answer.status, headers: { "cache-control": `max-age=${keep}` } })));
  // Only the answer's body and status are passed on: nothing of the key or stats.cc's own headers.
  return json(text, answer.status >= 500 ? 502 : answer.status, { "x-padloom-kept": "no" });
}

// Cloudflare finds the store for reports by this name.
export { Reports };

export default {
  async fetch(request, env, ctx) {
    const url = new URL(request.url);
    if (/^\/report(\.html|\/)?$/i.test(url.pathname)) return page(request, env, url);
    if (!url.pathname.startsWith("/api/")) return env.ASSETS.fetch(request);
    // Says only whether the key has been set, never what it is.
    if (url.pathname === "/api/health") return json({ ok: true, key: Boolean(env.STATS_CC_KEY) });
    if (url.pathname.startsWith("/api/r6/")) return siege(request, env, ctx, url);
    if (url.pathname.startsWith("/api/report")) return (await reports(request, env, url)) || json({ kind: "not_found" }, 404);
    return json({ kind: "not_found" }, 404);
  },
};
