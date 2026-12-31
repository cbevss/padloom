// Works out what the player lookup shows from what stats.cc says. Nothing here draws anything
// or asks for anything, so all of it can be tested by itself (worker/tests/lookup.test.mjs).
// The rules are the app's own, in src/tracker.rs, src/ranks.rs and src/ui/tracker_*.rs.

export const PLATFORMS = { pc: "PC", playstation: "PlayStation", xbox: "Xbox" };
/** The ranked queues, each with where a profile keeps its ranks and a match its rank points. */
export const QUEUES = [
  { slug: "ranked", records: "ranked_season_records", session: "ranked_session", one: "ranked_season_record", mode: "ranked_season_mode_record" },
  { slug: "ranked-solo", records: "ranked_solo_season_records", session: "ranked_solo_session", one: "ranked_solo_season_record", mode: "ranked_solo_season_mode_record" },
  { slug: "legend-division", records: "legend_season_records", session: "legend_session", one: "legend_season_record", mode: "legend_season_mode_record" },
];

export const n = (v) => (typeof v === "number" && Number.isFinite(v) ? v : 0);
/** One figure to another, such as kills to deaths. With nothing to divide by it is the first of them. */
export const ratio = (a, b) => (b > 0 ? a / b : a);
/** A share in percent, or null where there is nothing to share. */
export const share = (some, whole) => (whole > 0 ? (100 * some) / whole : null);

// ---- names ----

/** A slug as words: "nighthaven-labs" is "Nighthaven Labs". */
export const tidy = (slug) => String(slug ?? "").replace(/^v7-/, "").split(/[-_]/).filter(Boolean).map((w) => (/^(i{1,3}|iv|v)$/.test(w) ? w.toUpperCase() : w[0].toUpperCase() + w.slice(1))).join(" ");
/** What the game's lists call something. They write one operator's initials as a word. */
export const nameOf = (config, list, slug) => (slug === "iq" ? "IQ" : config?.[list]?.[slug]?.display || tidy(slug));
/** Since ranked was split in two, its first half goes by a name of its own. */
export const playlistName = (config, slug) => (slug === "ranked" && config?.playlists?.["ranked-solo"] ? "Ranked Flex" : nameOf(config, "playlists", slug));
/** What a ranked queue was called in a season. Before Y11S4 there was only the one. */
export const queueName = (config, slug, season) => (slug === "ranked" && before(seasonWhen(config, season), [11, 4]) ? "Ranked" : playlistName(config, slug));
export const rankName = (config, slug) => (/(^|-)unranked$/.test(slug || "unranked") ? "Unranked" : slug === "champion" ? "Champion" : slug === "legend-division" ? "Legend Division" : nameOf(config, "ranks", slug));

// ---- seasons ----

export const currentSeason = (config) => config?.playlists?.ranked?.leaderboard_season || Object.values(config?.seasons || {}).filter((s) => s.started_at && Date.parse(s.started_at) <= Date.now()).sort((a, b) => (a.started_at < b.started_at ? 1 : -1))[0]?.slug || "";
const started = (config, season) => config?.seasons?.[season]?.started_at || "";
/** Every season a player has anything in, the newest first. */
export const seasonsOf = (config, profile) => Object.keys(profile?.season_mode_records || {}).sort((a, b) => started(config, b).localeCompare(started(config, a)) || a.localeCompare(b));
export const seasonWhen = (config, season) => [n(config?.seasons?.[season]?.year), n(config?.seasons?.[season]?.season)];
export const seasonCode = (config, season) => { const [y, s] = seasonWhen(config, season); return y ? `Y${y}S${s}` : ""; };
export const seasonName = (config, season) => `${seasonCode(config, season)} ${nameOf(config, "seasons", season)}`.trim();

/** The playlists a player has anything in, in the order the game's lists give them. */
export function playlistsOf(config, profile, season = null) {
  const records = profile?.season_mode_records || {};
  const modes = (season ? [records[season]] : Object.values(records)).flatMap((of) => Object.keys(of || {}));
  const played = [...new Set(modes.map((m) => config?.modes?.[m]?.playlist).filter(Boolean))];
  const at = (p) => config?.playlists?.[p]?.priority ?? 99;
  return played.sort((a, b) => at(a) - at(b) || a.localeCompare(b));
}

// ---- totals ----

const NOTHING = { matches: 0, wins: 0, losses: 0, abandons: 0, draws: 0, kills: 0, deaths: 0, assists: 0, headshots: 0, aimed: 0 };

/** A player's figures for a season, or for all of them with none, in a playlist or in every one. */
export function totals(config, profile, season = null, playlist = null) {
  const t = { ...NOTHING }, records = profile?.season_mode_records || {};
  for (const modes of season ? [records[season]] : Object.values(records)) {
    for (const [mode, r] of Object.entries(modes || {})) {
      if (playlist && config?.modes?.[mode]?.playlist !== playlist) continue;
      for (const k of ["matches", "wins", "losses", "abandons", "draws", "kills", "deaths", "assists"]) t[k] += n(r[k]);
      // Headshots aren't counted for every season. Those kills are left out of the share.
      const heads = typeof r.headshots === "number" ? r.headshots : typeof r.hs === "number" ? (n(r.kills) * r.hs) / 100 : null;
      if (heads !== null) (t.headshots += heads), (t.aimed += n(r.kills));
    }
  }
  return t;
}

/** The rates of some totals. Null is one that can't be told. */
export const rates = (t) => ({
  won: share(t.wins, t.matches), kd: t.kills + t.deaths > 0 ? ratio(t.kills, t.deaths) : null, kda: t.kills + t.assists + t.deaths > 0 ? ratio(t.kills + t.assists, t.deaths) : null,
  heads: share(t.headshots, t.aimed), kills: t.matches ? t.kills / t.matches : null, deaths: t.matches ? t.deaths / t.matches : null, assists: t.matches ? t.assists / t.matches : null, left: share(t.abandons, t.matches),
});

/** How good a figure is: 1 is good, -1 is bad and 0 is neither. */
export const kdGrade = (kd) => (kd === null ? 0 : kd >= 1.2 ? 1 : kd < 0.8 ? -1 : 0);
export const wonGrade = (won) => (won === null ? 0 : won >= 55 ? 1 : won < 45 ? -1 : 0);

/** Clutches won, and clutches there were: the rounds somebody was the last of their team in. */
export function clutches(o) {
  let won = 0, lost = 0;
  for (const x of ["1v1", "1v2", "1v3", "1v4", "1v5", "1vx"]) (won += n(o[`clutch_${x}_wins`])), (lost += n(o[`clutch_${x}_losses`]));
  return { won, all: won + lost };
}
/** The most enemies somebody was left alone against and still won, or 0. */
export const bestClutch = (o) => [5, 4, 3, 2, 1].find((x) => n(o[`clutch_1v${x}_wins`]) > 0) || 0;

/** What stood out in a match, the best first. */
export function feats(p) {
  const out = [], times = (k) => (k > 1 ? ` ×${k}` : "");
  if (n(p.kills_5k)) out.push("Ace" + times(p.kills_5k));
  if (n(p.kills_4k)) out.push("4K" + times(p.kills_4k));
  if (n(p.kills_3k)) out.push("3K" + times(p.kills_3k));
  const alone = bestClutch(p);
  if (alone) out.push(`1v${alone}`);
  return out;
}

/** The rounds an operator was still alive at the end of, in percent. In modes where players come back it says nothing. */
export const lived = (o) => (n(o.deaths) <= n(o.rounds_played) ? share(n(o.rounds_played) - n(o.deaths), n(o.rounds_played)) : null);

// ---- ranks ----

const TIERS = ["unranked", "copper", "bronze", "silver", "gold", "platinum", "emerald", "diamond", "champion"], ROMAN = ["i", "ii", "iii", "iv", "v"];
const LEGEND = "legend-division";

/** A rank's tier and division, 1 the highest and 5 the lowest, or 0 for a tier that has none. Null for no rank. */
export function rankOf(slug) {
  if (typeof slug !== "string" || slug === LEGEND) return null;
  const plain = slug.replace(/^v7-/, ""), cut = plain.lastIndexOf("-"), roman = ROMAN.indexOf(plain.slice(cut + 1));
  const tier = roman >= 0 && cut > 0 ? plain.slice(0, cut) : plain;
  return TIERS.includes(tier) ? { tier, division: roman >= 0 && cut > 0 ? roman + 1 : 0 } : null;
}
export const isRanked = (slug) => slug === LEGEND || !["unranked", undefined].includes(rankOf(slug)?.tier);

const before = ([y, s], [year, season]) => y < year || (y === year && s < season);
/** Which of Siege's three ranking systems a season was played under. */
export const system = (when) => (!when[0] ? 0 : before(when, [7, 4]) ? 1 : before(when, [11, 2]) ? 2 : 3);

/** The picture of a rank as it looked in a season. A Gold II of one ranking system is drawn differently from another's. */
export function rankArt(slug, when = [0, 0]) {
  if (slug === LEGEND) return "/r6/art/ranks/legend/legend.webp";
  const rank = rankOf(slug) || { tier: "unranked", division: 0 };
  // Without the season, the way a rank is written tells old from new.
  const of = system(when) || (String(slug).startsWith("v7-") ? 3 : 2), today = of === 3;
  // Old Diamond was one rank and wears Diamond I's badge. Today every tier is in five.
  const division = rank.division || (rank.tier === "diamond" ? 1 : rank.tier === "champion" && today ? 1 : 0);
  // The Champion of before had no divisions, whatever it is written as.
  const file = rank.tier === "unranked" || (rank.tier === "champion" && !today) ? rank.tier : `${rank.tier}-${division || 1}`;
  return `/r6/art/ranks/${today ? "ranked-3" : "legacy"}/${file}.webp`;
}

/** The colour of a rank's tier. */
export const rankTint = (config, slug) => (slug === LEGEND ? config?.rank_tiers?.champion?.color : config?.rank_tiers?.[config?.ranks?.[slug]?.tier || rankOf(slug)?.tier]?.color) || "#8a8e97";

/** Where a rank stands among all others of any season: tier, then division, then points. Legend Division is above them all. */
export function height(slug, points = 0, when = [0, 0]) {
  const at = (s) => { const r = rankOf(s); return r ? TIERS.indexOf(r.tier) * 5 + (r.division ? 5 - r.division : 0) : 0; };
  // The points of the first system were counted differently, so they say nothing here.
  const p = system(when) === 1 ? 0 : Math.min(Math.max(Math.floor(n(points)), 0), 9999);
  const place = slug === LEGEND ? 100 : slug === "champion" && p > 0 ? at("v7-champion-v") + Math.min(Math.max(Math.floor((p - 4500) / 100), 0), 4) : at(slug);
  return place * 10000 + p;
}

/** The rank a season's record says was the highest, or with `last` the one it ended on or stands at. Null for never ranked. */
export function held(config, season, record, last = false) {
  const slug = record?.[last ? "rank" : "max_rank"];
  if (!isRanked(slug)) return null;
  const when = seasonWhen(config, season), points = n(record[last ? "rank_points" : "max_rank_points"]);
  return { slug, name: rankName(config, slug), points, season, when, art: rankArt(slug, when), tint: rankTint(config, slug), height: height(slug, points, when), system: system(when), position: n(record[last ? "rank_position" : "max_rank_position"]) };
}
const best = (all) => all.filter(Boolean).reduce((a, b) => (!a || b.height > a.height || (b.height === a.height && before(a.when, b.when)) ? b : a), null);
/** The best rank there ever was, over every season and every ranked queue. */
export const highest = (config, profile) => best(QUEUES.flatMap((q) => Object.entries(profile?.[q.records] || {}).map(([season, r]) => held(config, season, r))));
/** The best rank of one season, in one queue or in all of them. */
export const seasonHigh = (config, profile, season, playlist = null, last = false) => best(QUEUES.filter((q) => !playlist || q.slug === playlist).map((q) => held(config, season, profile?.[q.records]?.[season], last)));

/** How far somebody is to the next rank: the share of the way, the points still to go, and its name. */
export function progress(config, season, slug, points) {
  const ladder = config?.seasons?.[season]?.ranks || [], at = ladder.indexOf(slug), next = at < 0 ? null : ladder[at + 1], r = config?.ranks?.[slug];
  if (!next || next === LEGEND || !(r?.max_points > r?.min_points) || points < r.min_points) return null;
  const whole = r.max_points + 1 - r.min_points;
  return { share: Math.min((points - r.min_points) / whole, 1), left: Math.max(r.max_points + 1 - points, 0), next: rankName(config, next) };
}
/** The rank that some rank points are, in a season. */
export const rankAt = (config, season, points) => (config?.seasons?.[season]?.ranks || []).filter((r) => points >= (config.ranks?.[r]?.min_points ?? Infinity)).pop() || null;

/** How many ranked players stand in each division, the lowest first, and where one division is among them. */
export function crowd(distribution, slug = null) {
  const ranks = (distribution?.ranks || []).filter((r) => isRanked(r.rank)).map((r) => ({ slug: r.rank, count: n(r.total_profiles) }));
  const all = ranks.reduce((sum, r) => sum + r.count, 0), at = slug ? ranks.findIndex((r) => r.slug === slug) : -1;
  if (!all) return null;
  return { ranks, all, at, top: at < 0 ? null : share(ranks.slice(at).reduce((sum, r) => sum + r.count, 0), all) };
}

// ---- matches ----

/** The rank points a match gave or took. The match that ends the placements seems to give all of them, which is no gain. */
export function gained(session) {
  if (!session || typeof session.rank_points_delta !== "number") return null;
  const delta = session.rank_points_delta, points = n(session.rank_points);
  return delta !== points || points === 0 ? delta : null;
}
export const sessionOf = (m) => QUEUES.map((q) => m?.[q.session]).find((s) => s && typeof s === "object") || null;
/** A match's score with the player's own side first. */
export const scoreOf = (m) => { const t = Math.min(n(m.player_summary?.team), 1); return [n(m.scores?.[t]), n(m.scores?.[1 - t])]; };
export const outcomeGrade = (outcome) => (outcome === "win" ? 1 : ["loss", "abandon", "forfeit", "surrender"].includes(outcome) ? -1 : 0);

/** What some matches come to together. */
export function sum(list) {
  const s = { matches: list.length, wins: 0, losses: 0, kills: 0, deaths: 0, assists: 0, headshots: 0, points: null };
  for (const m of list) {
    const p = m.player_summary || {}, g = outcomeGrade(p.outcome), rp = gained(sessionOf(m));
    if (g > 0) s.wins++;
    if (g < 0) s.losses++;
    for (const k of ["kills", "deaths", "assists", "headshots"]) s[k] += n(p[k]);
    if (rp !== null) s.points = n(s.points) + rp;
  }
  return s;
}
/** How many of the latest matches in a row went the same way: above nought for won, below for lost. */
export function streak(list) {
  const grades = list.map((m) => outcomeGrade(m.player_summary?.outcome)), first = grades[0];
  if (!first) return 0;
  const end = grades.findIndex((g) => g !== first);
  return first * (end < 0 ? grades.length : end);
}

/** Matches under the day they were played, by the clock of whoever is looking. */
export function byDay(list) {
  const days = [];
  for (const m of list) {
    const at = new Date(m.started_at), key = `${at.getFullYear()}-${at.getMonth()}-${at.getDate()}`;
    if (days.at(-1)?.key !== key) days.push({ key, at, list: [] });
    days.at(-1).list.push(m);
  }
  return days;
}

/** A season's rank points after every match, the oldest first, without what came before there was a rank. */
export const climb = (sessions, since = "") => (sessions || []).filter((s) => isRanked(s.rank) && n(s.rank_points) > 0 && s.created_at >= since).map((s) => ({ at: Date.parse(s.created_at), points: s.rank_points, rank: s.rank, gained: gained(s), won: n(s.wins) > 0 })).sort((a, b) => a.at - b.at);

/** Both lists of who somebody met, on their team and against them, as one with each person in it once. */
export function together(team, enemy) {
  const all = new Map();
  for (const [list, side] of [[team, "with"], [enemy, "against"]]) {
    for (const e of list || []) {
      if (!e?.profile?.id) continue;
      const o = all.get(e.profile.id) || { profile: e.profile, with: null, against: null, last: "", points: null };
      o[side] = n(e.count);
      if (e.last_played_at > o.last) o.last = e.last_played_at;
      if (typeof e.rank_points_delta === "number") o.points = n(o.points) + e.rank_points_delta;
      all.set(e.profile.id, o);
    }
  }
  return [...all.values()].sort((a, b) => n(b.with) + n(b.against) - n(a.with) - n(a.against));
}
/** Somebody's own season, as a list of others gives it, in the ranked queue they have more points in. */
export const standing = (profile) => QUEUES.map((q) => ({ queue: q.slug, record: profile?.[q.one], mode: profile?.[q.mode] })).filter((s) => isRanked(s.record?.rank)).sort((a, b) => n(b.record.rank_points) - n(a.record.rank_points))[0] || null;

// ---- comparing ----

/** Two players' figures side by side. `best` is 1 where more is better, -1 where less is, and 0 where neither is. */
export function versus(config, both, season = null, playlist = null) {
  const t = both.map((p) => totals(config, p, season, playlist)), r = t.map(rates);
  const line = (name, kind, of, best = 1) => {
    const a = of(0), b = of(1), known = a !== null && b !== null;
    // A difference that doesn't show in the figures is none.
    const same = !known || say(kind, a) === say(kind, b);
    return { name, kind, of: [a, b], ahead: best && !same ? (a * best > b * best ? 0 : 1) : null };
  };
  const points = (i) => (season ? seasonHigh(config, both[i], season, ["ranked", "ranked-solo", LEGEND].includes(playlist) ? playlist : null, true)?.points ?? null : null);
  return [
    ...(season ? [line("Rank points", "whole", points)] : []),
    line("Win rate", "percent", (i) => r[i].won), line("K/D", "two", (i) => r[i].kd), line("KDA", "two", (i) => r[i].kda), line("Kills per match", "one", (i) => r[i].kills), line("Assists per match", "one", (i) => r[i].assists), line("Headshots", "percent", (i) => r[i].heads),
    line("Matches left early", "percent", (i) => r[i].left, -1), line("Matches played", "whole", (i) => t[i].matches, 0), line("Wins", "whole", (i) => t[i].wins, 0), line("Kills", "whole", (i) => t[i].kills, 0),
  ];
}

// ---- in words ----

export const whole = (v) => Math.round(v).toLocaleString("en-US");
/** A figure as it is shown. A dash stands for one that isn't known. */
export function say(kind, v) {
  if (v === null || v === undefined || Number.isNaN(v)) return "–";
  if (kind === "percent") return `${v.toFixed(v < 10 && v > 0 ? 1 : 0)}%`;
  if (kind === "one") return v.toFixed(1);
  if (kind === "two") return v.toFixed(2);
  return whole(v);
}
export const signed = (v) => (v > 0 ? `+${whole(v)}` : v < 0 ? `−${whole(-v)}` : "0");
/** A share of all players, with as many places as a small one takes. */
export const top = (v) => `Top ${v >= 10 ? Math.round(v) : v >= 1 ? v.toFixed(1) : v >= 0.01 ? v.toFixed(2) : "0.01"}%`;
export function ago(at, now = Date.now()) {
  const s = Math.max(0, (now - Date.parse(at)) / 1000);
  if (Number.isNaN(s)) return "";
  const of = (v, word) => `${Math.floor(v)} ${word}${Math.floor(v) === 1 ? "" : "s"} ago`;
  return s < 60 ? "just now" : s < 3600 ? `${Math.floor(s / 60)} min ago` : s < 86400 ? of(s / 3600, "hour") : s < 86400 * 30 ? of(s / 86400, "day") : s < 86400 * 365 ? of(s / 86400 / 30.4, "month") : of(s / 86400 / 365, "year");
}
/** A length of time, from seconds. Of hundreds of hours, nobody counts the minutes. */
export function hours(seconds) {
  const m = Math.round(n(seconds) / 60);
  return m >= 6000 ? `${whole(m / 60)} h` : m >= 60 ? `${Math.floor(m / 60)} h ${m % 60} min` : `${m} min`;
}

// ---- addresses ----

export const TABS = { "": "Overview", matches: "Matches", operators: "Operators", maps: "Maps", seasons: "Seasons", "played-with": "Played with" };
const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;
// Names on Xbox may have spaces in them.
const NAME = /^[\w.\-](?:[\w.\- ]{0,30}[\w.\-])?$/;
export const isName = (name) => NAME.test(name);

/** What an address under /r6 shows, or null for one that shows nothing. The server goes by this too (worker/lookup.js). */
export function place(path) {
  let parts;
  try { parts = path.replace(/^\/r6(?=\/|$)/, "").split("/").filter(Boolean).map(decodeURIComponent); } catch { return null; }
  if (!parts.length) return { page: "home" };
  if (parts.length === 1 && ["leaderboards", "compare"].includes(parts[0])) return { page: parts[0] };
  if (parts.length === 2 && parts[0] === "match" && UUID.test(parts[1])) return { page: "match", id: parts[1].toLowerCase() };
  const [platform, name, tab = ""] = parts;
  if (parts.length <= 3 && Object.hasOwn(PLATFORMS, platform) && NAME.test(name || "") && Object.hasOwn(TABS, tab)) return { page: "player", platform, name, tab };
  return null;
}
export const playerPath = (p, tab = "") => `/r6/${p.platform}/${encodeURIComponent(p.username ?? p.name)}${tab ? `/${tab}` : ""}`;
