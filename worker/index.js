// padloom.app: the website's files come from site/, and anything under /api/ is answered here.
//
// Reports sent from Padloom (/report, /api/report/ and /api/reports) are in reports.js. Signing in
// (/signin, /api/account and /api/accounts) is in accounts.js, and what an admin may do in admin.js.
// Claiming a Siege profile (/api/claims) is in claims.js, and who uses Padloom in a match
// (/api/presence) in presence.js. The player lookup's own addresses (/r6/) are in lookup.js.
//
// /api/r6/ is Padloom's way to the stats.cc API for Rainbow Six Siege. The stats.cc key is a
// secret kept in Cloudflare (STATS_CC_KEY): it is added to requests here and never sent to
// anyone. Only the look-ups Padloom makes are allowed, each answer is kept for a while so the
// same question isn't asked of stats.cc twice, and one address can only ask so often.
//
// Searching for a player by name is answered from the players kept in players.js when it can be,
// and by stats.cc when it can't. Either way it gives names and levels only.

import { Accounts, account, comes, owner, signIn } from "./accounts.js";
import { admin } from "./admin.js";
import { claims } from "./claims.js";
import { lookup } from "./lookup.js";
import { AT_ONCE, LEAST, Players, closest, hidden, listed, manage, people, players } from "./players.js";
import { Presence, presence } from "./presence.js";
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
  if (parts.length === 1 && parts[0] === "search") {
    if (pick({ username: NAME, platform: SLUG }, ["username", "platform"]) === null) return null;
    const platform = params.get("platform"), part = params.get("username").toLowerCase();
    return { ...made("/profiles/search", "?" + new URLSearchParams({ limit: AT_ONCE, platform, username: part }), 10 * MINUTE), search: { platform, part } };
  }
  if (parts[0] === "profile") {
    if (parts.length === 2 && UUID.test(parts[1])) return { ...made(`/profiles/${parts[1].toLowerCase()}`, "", 5 * MINUTE), who: { id: parts[1].toLowerCase() } };
    if (parts.length === 3 && UUID.test(parts[1]) && PROFILE_PARTS[parts[2]]) {
      const part = PROFILE_PARTS[parts[2]];
      const found = made(`/profiles/${parts[1].toLowerCase()}/${parts[2]}`, pick(part.query), part.keep);
      return found && { ...found, about: parts[1].toLowerCase() };
    }
    if (parts.length === 3 && SLUG.test(parts[1]) && !UUID.test(parts[1])) {
      const name = parts[2].replaceAll("%20", " ");
      if (NAME.test(name)) return { ...made(`/profiles/${parts[1]}/${encodeURIComponent(name)}`, "", 5 * MINUTE), who: { platform: parts[1], name } };
    }
  }
  // Everybody in a match at once, which stats.cc counts as one look-up.
  if (parts.length === 1 && parts[0] === "lobby") {
    const ids = [...new Set((params.get("ids") || "").toLowerCase().split(","))].sort(), season = params.get("season");
    if (ids.length > LOBBY || !ids.every((id) => UUID.test(id)) || (season !== null && !SLUG.test(season))) return null;
    return { to: "/profiles/batch", keep: 10 * MINUTE, kept: `/lobby?${ids}&${season || ""}`, ask: { profile_ids: ids }, trim: (all) => lobby(all, season) };
  }
  // A match that has ended never changes, but its players may hide their profiles, and then have
  // to be gone from here within a day.
  if (parts.length === 2 && parts[0] === "match" && UUID.test(parts[1])) return made(`/matches/${parts[1].toLowerCase()}`, "", DAY);
  if (parts.length === 2 && parts[0] === "leaderboard" && parts[1] === "ranked")
    return made("/leaderboards/ranked", pick({ stat: /^(rp|wins|losses|abandons|kills|deaths)$/, platform: PLATFORM, season: SLUG, page: NUMBER, per_page: NUMBER }, ["stat", "platform"]), 30 * MINUTE);
  if (parts.length === 3 && parts[0] === "leaderboard" && parts[1] === "playlists" && SLUG.test(parts[2]))
    return made(`/leaderboards/playlists/${parts[2]}`, pick({ stat: /^(rp|position|wr|wins|losses|abandons|kd|kills|deaths|hs)$/, platform: PLATFORM, region: SLUG, season: SLUG, page: NUMBER, per_page: NUMBER }, ["stat", "platform"]), 30 * MINUTE);
  // How many players stand in each rank, which stats.cc works out anew only now and then.
  if (parts.length === 2 && parts[0] === "distribution" && parts[1] === "ranks")
    return made("/distributions/ranks", pick({ platform: PLATFORM, playlist: SLUG, season: SLUG }, ["platform"]), 6 * HOUR);
  return null;
}

// The most profiles stats.cc gives at once: as many as a match has players.
const LOBBY = 10;

/** Of whole profiles, what Padloom's scoreboard shows: who they are, their ranks, and one season's figures. */
function lobby(answer, season) {
  const all = Array.isArray(answer) ? answer : Object.values(answer || {}).find(Array.isArray) || [];
  const ranks = (records) => Object.fromEntries(Object.entries(records || {}).map(([when, r]) => [when, { rank: r?.rank, rank_points: r?.rank_points, max_rank: r?.max_rank, max_rank_points: r?.max_rank_points }]));
  return all.filter((p) => p && UUID.test(p.id) && p.hidden !== true).map((p) => ({
    id: p.id.toLowerCase(), user_id: p.user_id, platform: p.platform, username: p.username, level: p.level,
    ranked_season_records: ranks(p.ranked_season_records),
    ranked_solo_season_records: ranks(p.ranked_solo_season_records),
    legend_season_records: ranks(p.legend_season_records),
    season_mode_records: season && p.season_mode_records?.[season] ? { [season]: p.season_mode_records[season] } : {},
    // Empty for most players; where stats.cc has them, the board shows who they play most.
    top_operators: tops(p.top_operators),
  }));
}

/** The few most played operators of each list, with nothing but what is shown of them. */
function tops(lists) {
  const some = (list) => (Array.isArray(list) ? list : []).filter((o) => o && SLUG.test(o.operator || ""))
    .sort((a, b) => (b.rounds_played || 0) - (a.rounds_played || 0)).slice(0, 24)
    .map(({ operator, rounds_played, wins, losses, kills, deaths }) => ({ operator, rounds_played, wins, losses, kills, deaths }));
  return Object.fromEntries(Object.entries(lists || {}).slice(0, 12).map(([key, list]) => [key, some(list)]).filter(([, list]) => list.length));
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
  if (found.search) return search(request, env, ctx, found);
  // Someone who asked not to be shown by Padloom is as good as unknown to it.
  const shut = found.who || found.about || found.ask ? await hidden(env) : new Set();
  const unknown = () => json({ kind: "unknown_profile" }, 404);
  if (shut.has(found.about || found.who?.id)) return unknown();
  const answer = await relay(request, env, ctx, found);
  if (shut.size && found.ask && answer.status === 200) {
    try { return json((await answer.clone().json()).filter((p) => !shut.has(p.id))); } catch { return unknown(); }
  }
  if (shut.size && found.who?.name && answer.status === 200) {
    try { if (shut.has((await answer.clone().json()).id)) return unknown(); } catch {}
  }
  return answer;
}

/** Players by a part of their name: their names and levels and nothing else. */
async function search(request, env, ctx, found) {
  const { platform, part } = found.search;
  if (env.SEARCHES) {
    const { success } = await env.SEARCHES.limit({ key: comes(request) });
    if (!success) return json({ kind: "rate_limited" }, 429, { "retry-after": "60" });
  }
  if (part.length < LEAST) return json([]);
  // Whatever goes wrong with the players kept here, stats.cc can still be asked.
  let here = null;
  try { here = await players(env).find(platform, part); } catch {}
  if (here?.enough) return json(listed(here.hits, here.everyone), 200, { "x-padloom-kept": "yes" });

  const answer = await relay(request, env, ctx, found);
  let all = null;
  if (answer.status === 200) try { all = await answer.clone().json(); } catch {}
  // With no answer to be had, the few that are known here are better than none.
  if (!Array.isArray(all)) return here?.hits.length ? json(listed(here.hits, false), 200, { "x-padloom-kept": "yes" }) : answer;
  const everyone = all.length < AT_ONCE;
  let hits = people(all);
  try { hits = await players(env).learn(hits, { platform, part, everyone }); } catch {}
  return json(listed(closest(hits, part), everyone), 200, { "x-padloom-kept": "no" });
}

/** Takes in the players an answer names, or forgets the one stats.cc says it doesn't know. */
async function note(env, found, status, text) {
  try {
    if (status === 404 && found.who) return await players(env).gone(found.who);
    const all = status === 200 && text.includes('"user_id"') ? people(JSON.parse(text)) : [];
    if (all.length) await players(env).learn(all);
  } catch {}
}

/** Asks stats.cc, or gives the answer kept from the last time unless it has to be asked `again`. */
async function relay(request, env, ctx, found, again = false) {
  const cache = caches.default;
  const kept = new Request("https://relay.padloom.internal/r6" + (found.kept || found.to));
  const hit = again ? null : await cache.match(kept);
  if (hit) return json(await hit.text(), hit.status, { "x-padloom-kept": "yes" });

  // Only answers that have to be fetched count against an address's allowance.
  if (env.ASKS) {
    const { success } = await env.ASKS.limit({ key: comes(request) });
    if (!success) return json({ kind: "rate_limited", message: "Too many look-ups from this address. Try again in a minute." }, 429, { "retry-after": "60" });
  }
  // Once stats.cc says the day's or month's allowance is used up, it is not asked again until it resets.
  const spent = new Request("https://relay.padloom.internal/quota-spent");
  if (await cache.match(spent)) return json({ kind: "quota_exceeded", message: "Padloom has used up its look-ups for now." }, 429);

  let answer;
  try {
    const headers = { "x-api-key": env.STATS_CC_KEY, accept: "application/json" };
    const ask = found.ask && { method: "POST", body: JSON.stringify(found.ask) };
    answer = await fetch((env.STATS_CC_API || UPSTREAM) + found.to, ask ? { ...ask, headers: { ...headers, "content-type": "application/json" } } : { headers });
  } catch {
    return json({ kind: "unreachable" }, 502);
  }
  let text = await answer.text();
  if (found.trim && answer.status === 200) {
    try { text = JSON.stringify(found.trim(JSON.parse(text))); } catch { return json({ kind: "unreachable" }, 502); }
  }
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
  if (!found.search && !found.quiet) ctx.waitUntil(note(env, found, answer.status, text));
  // Only the answer's body and status are passed on: nothing of the key or stats.cc's own headers.
  return json(text, answer.status >= 500 ? 502 : answer.status, { "x-padloom-kept": "no" });
}

// Cloudflare finds the stores by these names.
export { Accounts, Players, Presence, Reports };

export default {
  async fetch(request, env, ctx) {
    const url = new URL(request.url);
    if (/^\/report(\.html|\/)?$/i.test(url.pathname)) return page(request, env, url);
    if (url.pathname === "/signin" || url.pathname === "/signin/done") return signIn(request, env, url);
    if (url.pathname.startsWith("/r6/") && (request.method === "GET" || request.method === "HEAD")) return lookup(request, env, url);
    if (!url.pathname.startsWith("/api/")) return env.ASSETS.fetch(request);
    // Says only whether the key has been set, never what it is.
    if (url.pathname === "/api/health") return json({ ok: true, key: Boolean(env.STATS_CC_KEY) });
    if (url.pathname.startsWith("/api/r6/")) return siege(request, env, ctx, url);
    if (url.pathname === "/api/account" || url.pathname.startsWith("/api/account/")) return account(request, env, url);
    const look = async (path, params, again, quiet = false) => {
      const found = env.STATS_CC_KEY ? route(path, params) : null;
      return found ? relay(request, env, ctx, { ...found, quiet }, again) : json({ kind: "not_found" }, 404);
    };
    if (url.pathname === "/api/admin" || url.pathname.startsWith("/api/admin/")) return admin(request, env, url, look);
    if (url.pathname === "/api/claims" || url.pathname.startsWith("/api/claims/")) return claims(request, env, url, look);
    if (url.pathname === "/api/presence" || url.pathname.startsWith("/api/presence/")) return presence(request, env, url);
    if (url.pathname.startsWith("/api/accounts")) {
      const said = await owner(request, env, url);
      return said ? json(said) : json({ kind: "not_found" }, 404);
    }
    if (url.pathname.startsWith("/api/players")) {
      const said = await manage(request, env, url);
      return said ? json(said) : json({ kind: "not_found" }, 404);
    }
    if (url.pathname.startsWith("/api/report")) return (await reports(request, env, url)) || json({ kind: "not_found" }, 404);
    return json({ kind: "not_found" }, 404);
  },
};
