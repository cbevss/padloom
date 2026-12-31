// The leaderboards: the best players of a game mode by one figure, a hundred to a page.

import * as ask from "./asks.js";
import { QUEUES, currentSeason, isRanked, kdGrade, n, queueName, rankAt, rankName, ratio, say, seasonName, seasonWhen, whole, wonGrade } from "./figures.js";
import { badge, button, choose, graded, h, lazily, note, person, table } from "./draw.js";

const STATS = { rp: ["Rank points", "whole"], position: ["Position", "whole"], wins: ["Wins", "whole"], losses: ["Losses", "whole"], abandons: ["Left early", "whole"], kills: ["Kills", "whole"], deaths: ["Deaths", "whole"], wr: ["Win rate", "percent"], kd: ["K/D", "two"], hs: ["Headshots", "percent"] };
const FAMILIES = { all: "Everyone", pc: "PC", console: "Console" };

/** The game modes with a leaderboard, in the order the game's lists give them. */
const modes = (config) => Object.values(config.playlists || {}).map((p) => ({ slug: p.slug, order: n(p.priority), region: p.leaderboard?.by_region === true, stats: [...(p.leaderboard?.stats || []), ...(p.leaderboard_stats || [])].filter((s) => STATS[s]), off: p.is_filterable === false })).filter((m) => m.stats.length && !m.off).sort((a, b) => a.order - b.order);

export async function leaderboards(cx) {
  const config = await ask.config(), all = modes(config), get = (k) => cx.params.get(k), now = currentSeason(config);
  if (!cx.live()) return;
  const mode = all.find((m) => m.slug === get("mode")) || all[0], stat = mode.stats.includes(get("stat")) ? get("stat") : mode.stats[0], platform = Object.hasOwn(FAMILIES, get("platform") || "") ? get("platform") : "all";
  const seasons = Object.keys(config.seasons || {}).filter((s) => config.seasons[s].started_at && Date.parse(config.seasons[s].started_at) <= Date.now()).sort((a, b) => (config.seasons[a].started_at < config.seasons[b].started_at ? 1 : -1)), season = seasons.includes(get("season")) ? get("season") : now;
  const regions = Object.values(config.regions || {}), region = mode.region ? regions.find((r) => r.slug === get("region"))?.slug || regions[0]?.slug : null, page = Math.min(Math.max(Math.floor(+get("page")) || 1, 1), 999), when = seasonWhen(config, season), name = queueName(config, mode.slug, season);
  const set = (of) => cx.set({ page: null, ...of });

  cx.paint(`${name} leaderboard`, h("div", { class: "headed" }, h("h1", {}, "Leaderboards"), h("p", { class: "quiet" }, `${name} by ${STATS[stat][0].toLowerCase()}, ${seasonName(config, season)}`)),
    h("div", { class: "picks" }, choose("Mode", all.map((m) => [m.slug, queueName(config, m.slug, season)]), mode.slug, (v) => set({ mode: v, stat: null, region: null })), choose("By", mode.stats.map((s) => [s, STATS[s][0]]), stat, (v) => set({ stat: v })), choose("Platform", Object.entries(FAMILIES), platform, (v) => set({ platform: v === "all" ? null : v })),
      mode.region ? choose("Region", regions.map((r) => [r.slug, r.display]), region, (v) => set({ region: v })) : null, choose("Season", seasons.map((s) => [s, seasonName(config, s)]), season, (v) => set({ season: v === now ? null : v }))),
    lazily(12, async () => {
      const got = await ask.board({ mode: mode.slug, stat, platform, region, season, page }), entries = got.entries || [], players = Math.min(...[got.pagination?.total_items, got.max_entries].filter((v) => v > 0), 1e6), pages = Math.max(1, Math.ceil(players / ask.PER_PAGE));
      if (!entries.length) return note(page > 1 ? "The leaderboard ends before this page." : "There is nobody on this leaderboard yet.", page > 1 ? button("To the first page", () => set({}), { kind: "main" }) : null);
      const queue = QUEUES.find((q) => q.slug === mode.slug), rank = (e) => { const r = queue && e.profile[queue.one]; return r && (!r.season || r.season === season) && isRanked(r.rank) ? r.rank : queue && stat === "rp" && mode.slug !== "legend-division" ? rankAt(config, season, e.value) : null; };
      const kd = (e) => (e.record ? e.record.kd ?? ratio(n(e.record.kills), n(e.record.deaths)) : null), won = (e) => e.record?.wr ?? null, plain = { rp: 1, position: 1 };
      const turn = pages > 1 ? pager(page, pages, (v) => { cx.set({ page: v === 1 ? null : v }); scrollTo({ top: 0 }); }) : null;
      return [table([
        { name: "", left: true, class: "place", show: (e) => h("span", {}, h("b", {}, whole(e.position)), n(e.position_delta) ? graded(`${e.position_delta > 0 ? "▲" : "▼"}${Math.abs(e.position_delta)}`, e.position_delta, "moved") : null) },
        { name: "Player", left: true, class: "wide", show: (e) => person(e.profile) },
        // By position, the first column already says it: what it comes from is shown instead.
        stat === "position" ? { name: "Rank points", class: "lit", show: (e) => h("b", {}, say("whole", e.profile[queue?.one]?.rank_points ?? null)) } : { name: STATS[stat][0], class: "lit", show: (e) => h("b", {}, say(STATS[stat][1], e.value)) },
        queue && { name: "Rank", left: true, show: (e) => (rank(e) ? h("span", { class: "named" }, badge(config, rank(e), when, 32), rankName(config, rank(e))) : "–") },
        stat !== "wins" && { name: "Won / lost", show: (e) => (e.record ? `${whole(n(e.record.wins))} / ${whole(n(e.record.losses))}` : "–") }, { name: "Matches", show: (e) => say("whole", e.record?.matches ?? null) },
        stat !== "wr" && { name: "Win rate", show: (e) => graded(say("percent", won(e)), wonGrade(won(e))) }, stat !== "kd" && { name: "K/D", show: (e) => graded(say("two", kd(e)), kdGrade(kd(e))) }, plain[stat] && { name: "Kills", show: (e) => say("whole", e.record?.kills ?? null) },
        { name: "Level", show: (e) => say("whole", e.profile.level ?? null) },
      ].filter((c) => c?.show), entries, { label: `${name} leaderboard`, mark: (e) => ask.isStarred(e.profile) }), turn, h("p", { class: "quiet" }, `${whole(players)} players on this leaderboard. Players you gave a star are lit up.`)];
    }));
}

function pager(page, pages, go) {
  const field = h("input", { type: "number", min: 1, max: pages, value: page, "aria-label": "Page" });
  return h("form", { class: "pager", on: { submit: (e) => { e.preventDefault(); const to = Math.min(Math.max(Math.floor(+field.value) || 1, 1), pages); if (to !== page) go(to); } } }, button("Previous", () => go(page - 1), { disabled: page <= 1 }), h("label", {}, "Page ", field, ` of ${whole(pages)}`), button("Next", () => go(page + 1), { disabled: page >= pages }));
}
