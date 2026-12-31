// A player's page: who they are, their ranks, and a tab each for how they play.

import * as ask from "./asks.js";
import {
  PLATFORMS, QUEUES, TABS, ago, bestClutch, byDay, climb, clutches, crowd, currentSeason, feats, gained, held, highest, hours, isRanked, kdGrade, lived, n, nameOf, outcomeGrade, playerPath, playlistName, playlistsOf,
  progress, queueName, rankName, rates, ratio, say, scoreOf, seasonCode, seasonHigh, seasonName, seasonWhen, seasonsOf, sessionOf, share, signed, standing, streak, sum, together, top, totals, whole, wonGrade,
} from "./figures.js";
import { badge, bar, button, choose, climbChart, day, either, face, figures, graded, h, icon, ladder, lazily, lines, note, operator, panel, person, platformName, points, scatter, seasonsChart, strip, swing, table } from "./draw.js";

const SYSTEMS = ["", "Ranked 1.0", "Ranked 2.0", "Ranked 3.0"];
const time = (at) => new Date(at).toLocaleTimeString("en-GB", { hour: "2-digit", minute: "2-digit" });

export async function player(cx) {
  const { platform, name, tab } = cx.at;
  let config, p;
  try { [config, p] = await Promise.all([ask.config(), ask.profile({ platform, name })]); } catch (e) {
    if (e.status !== 404) throw e;
    return missing(cx);
  }
  if (!cx.live()) return;
  // The address has the name as the game writes it, whichever way it was typed.
  if (p.username && p.username !== name) history.replaceState(history.state, "", playerPath(p, tab) + location.search);
  if (p.hidden) return cx.paint(p.username || name, banner(cx, config, { platform, username: name, ...p }, null), note("This player has hidden their stats."));
  ask.seen(p);
  ask.renamed(p);

  const played = seasonsOf(config, p), now = currentSeason(config), usual = played.includes(now) ? now : played[0] || null, asked = cx.params.get("season");
  const season = asked === "all" ? null : played.includes(asked) ? asked : usual;
  const lists = playlistsOf(config, p), playlist = lists.includes(cx.params.get("playlist")) ? cx.params.get("playlist") : null;
  const map = Object.hasOwn(config.maps || {}, cx.params.get("map") || "") ? cx.params.get("map") : null;
  const on = { cx, config, p, played, now, usual, season, playlist, lists, map, every: asked === "all" };
  const body = !played.length ? note("stats.cc has no matches for this player yet.") : { "": overview, matches, operators, maps, seasons, "played-with": met }[tab](on);
  cx.paint(tab ? `${p.username}: ${TABS[tab].toLowerCase()}` : `${p.username}: Rainbow Six Siege stats`, banner(cx, config, p, tab), body);
}

/** Nobody of that name: who else could be meant, and the other platforms. */
async function missing(cx) {
  const { platform, name } = cx.at, others = Object.keys(PLATFORMS).filter((o) => o !== platform);
  let near = [];
  try { near = name.length >= 3 ? (await ask.search(platform, name.slice(0, Math.max(3, Math.min(name.length, 6))))).map((f) => f?.profile).filter((p) => p?.username).slice(0, 6) : []; } catch {}
  cx.paint("Not found", h("h1", {}, `Nobody called ${name} on ${PLATFORMS[platform]}`),
    note("Check how the name is written, or try another platform. A player stats.cc hasn't met before can take a few seconds to turn up.", button("Try again", () => cx.go(location.href, { stay: true }), { kind: "main" }), others.map((o) => h("a", { class: "btn", href: playerPath({ platform: o, name }) }, `Look on ${PLATFORMS[o]}`))),
    near.length ? h("section", { class: "known" }, h("h2", {}, "Names like it"), h("ul", {}, near.map((p) => h("li", {}, h("a", { href: playerPath(p) }, face(p, 38), h("span", {}, h("b", {}, p.username), h("small", {}, p.level ? `Level ${whole(p.level)}` : platformName(p.platform)))))))) : null);
}

// ---- the top of the page ----

function banner(cx, config, p, tab) {
  const now = currentSeason(config), rank = seasonHigh(config, p, now, null, true), high = highest(config, p), tint = rank?.tint || high?.tint || null;
  const starred = () => ask.isStarred(p), star = button(starred() ? "Starred" : "Star", () => { ask.star(p); star.setAttribute("aria-pressed", String(starred())); star.querySelector("span").textContent = starred() ? "Starred" : "Star"; }, { icon: "star", "aria-pressed": String(starred()), class: "btn star" });
  const link = button("Copy link", async () => { let said = "Copied"; try { await navigator.clipboard.writeText(location.origin + playerPath(p, tab || "")); } catch { said = "Couldn't copy"; } link.querySelector("span").textContent = said; setTimeout(() => (link.querySelector("span").textContent = "Copy link"), 2000); }, { icon: "link" });
  // The season and the playlist stay chosen from one tab to the next.
  const same = new URLSearchParams(["season", "playlist"].filter((k) => cx.params.get(k)).map((k) => [k, cx.params.get(k)])).toString(), kept = same ? `?${same}` : "";
  const bans = [...(p.bans || []), ...(p.external_bans || [])].length || (p.is_cheating_banned ? 1 : 0);
  const facts = [["Last played", p.last_played_at && ago(p.last_played_at)], ["Views", p.views ? whole(p.views) : null], ["Updated", p.updated_at && ago(p.updated_at)]].filter((f) => f[1]);
  return h("div", { class: "banner", style: tint ? { "--tint": tint } : {} },
    h("div", { class: "who" }, h("div", { class: "portrait" }, face(p, 112), p.level ? h("span", { class: "level", tip: "Level" }, whole(p.level)) : null),
      h("div", { class: "names" }, h("h1", {}, p.username), h("p", {}, h("span", {}, platformName(p.platform)), bans ? h("a", { class: "chip bad", href: `${playerPath(p)}#bans` }, "Ban on record") : null, facts.map(([k, v]) => h("span", {}, `${k} `, h("b", {}, v))))),
      h("div", { class: "row acts" }, tab === null ? null : [star, h("a", { class: "btn", href: `/r6/compare?a=${encodeURIComponent(`${p.platform}/${p.username}`)}` }, icon("versus"), h("span", {}, "Compare")), link,
        button("Refresh", () => { ask.forget(p.id, `/profile/${p.platform}/`); cx.go(location.href, { stay: true }); }, { icon: "again", tip: "stats.cc has a match a minute or two after it ends" })])),
    tab === null ? null : h("nav", { class: "tabs", "aria-label": `Stats of ${p.username}` }, Object.entries(TABS).map(([slug, name]) => h("a", { href: playerPath(p, slug) + kept, "aria-current": slug === tab ? "page" : null }, name))));
}

// ---- what is chosen ----

const seasonOptions = (on) => [...on.played.map((s) => [s, seasonName(on.config, s)]), ["all", "Every season"]];
const PICKS = {
  season: (on) => choose("Season", seasonOptions(on), on.every ? "all" : on.season, (v) => on.cx.set({ season: v === on.usual ? null : v })),
  playlist: (on) => choose("Playlist", [["", "All playlists"], ...on.lists.map((l) => [l, playlistName(on.config, l)])], on.playlist || "", (v) => on.cx.set({ playlist: v || null })),
  map: (on) => choose("Map", [["", "Every map"], ...Object.values(on.config.maps || {}).filter((m) => m.is_filterable).map((m) => [m.slug, m.display]).sort((a, b) => a[1].localeCompare(b[1]))], on.map || "", (v) => on.cx.set({ map: v || null })),
};
const picks = (on, ...which) => h("div", { class: "picks" }, which.map((w) => (typeof w === "string" ? PICKS[w](on) : w)));
const asking = (on, more = {}) => ({ season: on.season, playlist: on.playlist, ...more });

// ---- overview ----

function overview(on) {
  const { cx, config, p, season, playlist, now } = on, t = totals(config, p, season, playlist), r = rates(t);
  // Against the season before it that has anything in the same playlist.
  const last = season ? on.played.slice(on.played.indexOf(season) + 1).find((s) => totals(config, p, s, playlist).matches) : null, was = last ? rates(totals(config, p, last, playlist)) : null;
  const than = (kind, key) => {
    const by = was && r[key] !== null && was[key] !== null ? r[key] - was[key] : null, said = by === null ? null : say(kind, Math.abs(by));
    return said === null || !+said.replace("%", "") ? null : h("span", { tip: `Compared with ${seasonName(config, last)}` }, graded(`${by > 0 ? "▲" : "▼"} ${said}`, by), " vs ", seasonCode(config, last) || "before");
  };
  const best = QUEUES.slice(0, 2).map((q) => held(config, now, p[q.records]?.[now], true)).map((x, i) => [QUEUES[i].slug, x]).filter((x) => x[1]).sort((a, b) => b[1].points - a[1].points)[0];
  const queue = ["ranked", "ranked-solo"].includes(cx.params.get("queue")) ? cx.params.get("queue") : best?.[0] || "ranked";
  return h("div", { class: "two" },
    h("div", { class: "side" }, ranks(on), best ? stands(on, best) : null),
    h("div", { class: "main" },
      picks(on, "season", "playlist"),
      t.matches ? figures([
        ["Matches", whole(t.matches), 0, `${whole(t.wins)} won, ${whole(t.losses)} lost`], ["Win rate", say("percent", r.won), wonGrade(r.won), than("percent", "won")], ["K/D", say("two", r.kd), kdGrade(r.kd), than("two", "kd")], ["Headshots", say("percent", r.heads), 0, than("percent", "heads")],
        ["Kills", whole(t.kills), 0, `${say("one", r.kills)} a match`], ["Deaths", whole(t.deaths), 0, `${say("one", r.deaths)} a match`], ["Assists", whole(t.assists), 0, `${say("one", r.assists)} a match`], ["KDA", say("two", r.kda), 0, t.abandons ? `${whole(t.abandons)} ${t.abandons === 1 ? "match" : "matches"} left early` : "No match left early"],
      ], "eight") : note("No matches that fit these choices."),
      season === now ? climbing(on, queue) : null,
      latest(on), tops(on), rounds(on)),
    h("div", { class: "side low" }, byPlaylist(on), accounts(on)));
}

/** A rank in each ranked queue of the season chosen, and the highest there ever was. */
function ranks(on) {
  const { config, p, now } = on, season = on.season || now, when = seasonWhen(config, season), high = highest(config, p), places = { ranked: p.leaderboard_position, "ranked-solo": p.ranked_solo_leaderboard_position };
  const row = (q) => {
    const x = held(config, season, p[q.records]?.[season], true), t = totals(config, p, season, q.slug), r = rates(t);
    if (!x && !(season === now && q.slug !== "legend-division" && config.playlists?.[q.slug])) return null;
    const next = x && season === now ? progress(config, season, x.slug, x.points) : null, place = x && season === now ? n(places[q.slug]) || x.position : x?.position;
    return h("div", { class: "rank" }, badge(config, x?.slug || "unranked", when, 64),
      h("div", {}, h("small", {}, queueName(config, q.slug, season)), h("b", { style: x ? { "--tint": x.tint } : {} }, x ? x.name : "No rank yet"), x ? h("span", {}, h("strong", {}, `${whole(x.points)} RP`), place ? ` ${place <= 9999 ? `Number ${whole(place)}` : ""}` : null) : null),
      t.matches ? h("dl", {}, h("div", {}, h("dt", {}, "Won"), h("dd", {}, graded(say("percent", r.won), wonGrade(r.won)))), h("div", {}, h("dt", {}, "K/D"), h("dd", {}, graded(say("two", r.kd), kdGrade(r.kd)))), h("div", {}, h("dt", {}, "Matches"), h("dd", {}, whole(t.matches)))) : null,
      next ? h("div", { class: "next", style: { "--tint": x.tint } }, bar(next.share * 100, x.tint), h("small", {}, `${whole(next.left)} RP to ${next.next}`)) : null);
  };
  return panel(`Ranks in ${seasonCode(config, season) || nameOf(config, "seasons", season)}`, null, QUEUES.map(row),
    high ? h("div", { class: "rank peak" }, badge(config, high.slug, high.when, 64), h("div", {}, h("small", {}, "Highest rank ever"), h("b", { style: { "--tint": high.tint } }, high.name), h("span", {}, h("strong", {}, `${whole(high.points)} RP`), ` ${SYSTEMS[high.system] ? `${SYSTEMS[high.system]}, ` : ""}${seasonName(config, high.season)}`))) : null);
}

/** Where their rank is among everybody's. */
const stands = ({ config, p, now }, [queue, rank]) => panel("Among all players", null, lazily(2, async () => {
  const of = crowd(await ask.crowd(p.platform, queue, now), rank.slug);
  return of && of.at >= 0 ? [h("p", { class: "lead" }, h("b", {}, top(of.top)), ` of ${whole(of.all)} ranked players in ${playlistName(config, queue)} on ${p.platform === "pc" ? "PC" : "consoles"}`), ladder(config, of, { you: of.at, when: seasonWhen(config, now) })] : h("p", { class: "quiet" }, "stats.cc hasn't counted this season's ranks yet.");
}));

/** How each playlist of the season went. */
function byPlaylist(on) {
  const { config, p, season } = on, of = playlistsOf(config, p, season).map((l) => ({ l, t: totals(config, p, season, l) })).filter((x) => x.t.matches).sort((a, b) => b.t.matches - a.t.matches);
  return of.length ? panel("Playlists", null, h("table", { class: "small" }, h("thead", {}, h("tr", {}, h("th", { class: "left", scope: "col" }, "Playlist"), h("th", { scope: "col" }, "Matches"), h("th", { scope: "col" }, "K/D"), h("th", { scope: "col" }, "Won"))), h("tbody", {}, of.map(({ l, t }) => {
    const r = rates(t);
    return h("tr", {}, h("th", { class: "left", scope: "row" }, playlistName(config, l)), h("td", {}, whole(t.matches)), h("td", {}, graded(say("two", r.kd), kdGrade(r.kd))), h("td", {}, graded(say("percent", r.won), wonGrade(r.won))));
  })))) : null;
}

/** The same person on other platforms, the names they had before, and bans. */
function accounts({ config, p }) {
  const others = (p.platform_profiles || []).filter((o) => o.id !== p.id && o.username), past = (p.username_history || []).filter((u) => u.username && u.username !== p.username), bans = [...(p.bans || []), ...(p.external_bans || [])];
  return [
    others.length ? panel("Other platforms", null, h("ul", { class: "plain" }, others.map((o) => h("li", {}, person(o), h("small", {}, `${platformName(o.platform)}${o.level ? `, level ${whole(o.level)}` : ""}`))))) : null,
    past.length ? panel("Names before", null, h("ul", { class: "plain" }, past.map((u) => h("li", {}, h("span", {}, u.username), u.created_at ? h("small", {}, `since ${day(u.created_at, { year: "numeric" })}`) : null)))) : null,
    bans.length ? h("div", { id: "bans" }, panel("Bans on record", null, h("ul", { class: "plain" }, bans.map((b) => { const at = b.started_at || b.created_at, why = b.reason || b.ban_reason; return h("li", {}, h("span", {}, typeof why === "string" ? nameOf(config, "ban_reasons", why) : "Banned"), at ? h("small", {}, day(at, { year: "numeric" })) : null); })))) : null,
  ];
}

/** The rank points of the season being played, match by match. */
function climbing({ cx, config, p, now }, queue) {
  const both = config.playlists?.["ranked-solo"] ? either("Queue", [["ranked-solo", "Solo/Duo"], ["ranked", "Flex"]], queue, (v) => cx.set({ queue: v })) : null;
  return panel("Rank points", both, lazily(4, async () => {
    const list = climb(await ask.sessions(p.id, queue), config.seasons?.[now]?.started_at || "");
    if (list.length < 2) return h("p", { class: "quiet" }, `No rank points in ${playlistName(config, queue)} this season yet.`);
    const peak = list.reduce((a, b) => (b.points > a.points ? b : a)), change = list.at(-1).points - list[0].points;
    return [climbChart(config, now, list), h("p", { class: "legend" }, h("span", {}, "Now ", h("b", {}, `${whole(list.at(-1).points)} RP`)), h("span", {}, "Highest ", h("b", {}, `${whole(peak.points)} RP`), ` on ${day(peak.at)}`), h("span", {}, "Since the first rank ", graded(`${signed(change)} RP`, change)))];
  }));
}

const saysMatch = (config, m) => {
  const q = m.player_summary || {}, [us, them] = scoreOf(m), rp = gained(sessionOf(m));
  return lines(`${nameOf(config, "maps", m.map)}, ${us} – ${them}`, [playlistName(config, m.playlist), nameOf(config, "profile_match_outcomes", q.outcome)], ["Kills, deaths, assists", `${n(q.kills)} / ${n(q.deaths)} / ${n(q.assists)}`], rp !== null && ["Rank points", points(rp)], ago(m.started_at));
};

function latest(on) {
  const { config, p } = on;
  return panel("Latest matches", h("a", { class: "btn quiet", href: playerPath(p, "matches") + keptQuery(on) }, "All matches"), lazily(8, async () => {
    const list = await ask.matches(p.id, asking(on));
    if (!list.length) return h("p", { class: "quiet" }, "No matches that fit these choices.");
    const s = sum(list), run = streak(list), bars = [...list].reverse().map((m) => ({ href: matchPath(m, p), kills: n(m.player_summary?.kills), deaths: n(m.player_summary?.deaths), grade: outcomeGrade(m.player_summary?.outcome), points: gained(sessionOf(m)), said: spoken(config, m), m }));
    return [h("p", { class: "legend" }, h("span", { class: "key good" }, `${s.wins} won`), h("span", { class: "key bad" }, `${s.losses} lost`), h("span", {}, "K/D ", graded(say("two", ratio(s.kills, s.deaths)), kdGrade(ratio(s.kills, s.deaths)))), s.points !== null ? points(s.points) : null, Math.abs(run) > 1 ? h("span", { class: `chip ${run > 0 ? "good" : "bad"}` }, `${Math.abs(run)} ${run > 0 ? "won" : "lost"} in a row`) : null),
      strip(bars, (b) => saysMatch(config, b.m)), h("div", { class: "matches" }, list.slice(0, 6).map((m) => matchRow(on, m)))];
  }));
}

/** The operators played most on each side. */
const tops = (on) => panel("Most played operators", h("a", { class: "btn quiet", href: playerPath(on.p, "operators") + keptQuery(on) }, "All operators"), lazily(5, async () => {
  const { config, p } = on, list = (await ask.operators(p.id, asking(on))).filter((o) => n(o.rounds_played) > 0).sort((a, b) => b.rounds_played - a.rounds_played);
  if (!list.length) return h("p", { class: "quiet" }, "No rounds that fit these choices.");
  return h("div", { class: "sides" }, [["attacker", "Attack"], ["defender", "Defence"]].map(([side, title]) => {
    const of = list.filter((o) => config.operators?.[o.operator]?.side === side), total = of.reduce((a, o) => a + o.rounds_played, 0);
    return h("div", {}, h("h3", {}, title, h("small", {}, `${whole(total)} rounds`)), of.slice(0, 5).map((o) => { const won = share(n(o.wins), n(o.wins) + n(o.losses)), kd = ratio(n(o.kills), n(o.deaths)); return h("div", { class: "pick" }, operator(config, o.operator, 38), h("span", { class: "said" }, h("b", {}, nameOf(config, "operators", o.operator)), h("small", {}, `${whole(o.rounds_played)} rounds, ${say("percent", share(o.rounds_played, total))}`)), h("span", { class: "pair" }, h("span", {}, graded(say("percent", won), wonGrade(won)), h("small", {}, "won")), h("span", {}, graded(say("two", kd), kdGrade(kd)), h("small", {}, "K/D")))); }));
  }));
}));

/** What the maps' answer adds up to: how the rounds go, and which maps go well. */
const rounds = (on) => h("div", {}, lazily(6, async () => {
  const { config, p } = on, list = (await ask.maps(p.id, asking(on))).filter((m) => n(m.rounds) > 0);
  if (!list.length) return null;
  const all = (k) => list.reduce((a, m) => a + n(m[k]), 0), c = clutches(Object.fromEntries(["1v1", "1v2", "1v3", "1v4", "1v5", "1vx"].flatMap((x) => [[`clutch_${x}_wins`, all(`clutch_${x}_wins`)], [`clutch_${x}_losses`, all(`clutch_${x}_losses`)]])));
  const won = share(all("round_wins"), all("round_wins") + all("round_losses")), first = share(all("opening_kills"), all("opening_kills") + all("opening_deaths")), maps = list.filter((m) => n(m.matches_played ?? m.wins + m.losses) > 0).sort((a, b) => mapMatches(b) - mapMatches(a));
  return [panel("Round by round", h("small", { class: "quiet" }, `${whole(all("rounds"))} rounds`), figures([
    ["Rounds won", say("percent", won), wonGrade(won)], ["Survived", say("percent", share(all("round_survivals"), all("rounds")))], ["Kills a round", say("two", all("kills") / all("rounds"))], ["First kills", whole(all("opening_kills")), 0, `${say("percent", first)} of first fights`],
    ["Clutches won", whole(c.won), 0, `of ${whole(c.all)}`], ["Aces", whole(all("kills_5k")), 0, `${whole(all("kills_4k"))} with 4 kills, ${whole(all("kills_3k"))} with 3`], ["Trades", whole(all("trades"))], ["Time played", hours(all("playtime"))],
  ], "eight bare")),
  panel("Most played maps", h("a", { class: "btn quiet", href: playerPath(p, "maps") + keptQuery(on) }, "All maps"), h("div", { class: "sides" }, [maps.slice(0, 4), maps.slice(4, 8)].filter((x) => x.length).map((some) => h("div", {}, some.map((m) => { const w = share(n(m.wins), mapMatches(m)), kd = ratio(n(m.kills), n(m.deaths)); return h("div", { class: "pick" }, h("span", { class: "said" }, h("b", {}, nameOf(config, "maps", m.map)), h("small", {}, `${whole(mapMatches(m))} matches`)), h("span", { class: "pair" }, h("span", {}, graded(say("percent", w), wonGrade(w)), h("small", {}, "won")), h("span", {}, graded(say("two", kd), kdGrade(kd)), h("small", {}, "K/D")))); })))))];
}));
const mapMatches = (m) => n(m.matches_played) || n(m.wins) + n(m.losses) + n(m.abandons) + n(m.draws);

/** What is chosen, for a link to another tab of the same player. */
const keptQuery = (on) => { const q = new URLSearchParams(Object.entries({ season: on.every ? "all" : on.season === on.usual ? "" : on.season || "", playlist: on.playlist || "" }).filter((x) => x[1])).toString(); return q ? `?${q}` : ""; };

// ---- matches ----

const matchPath = (m, p) => `/r6/match/${m.id}?of=${p.id}`;
const spoken = (config, m) => { const [us, them] = scoreOf(m), q = m.player_summary || {}; return `${nameOf(config, "profile_match_outcomes", q.outcome)} ${us} to ${them} on ${nameOf(config, "maps", m.map)}, ${n(q.kills)} kills and ${n(q.deaths)} deaths, ${ago(m.started_at)}`; };

function matchRow({ config, p }, m) {
  const q = m.player_summary || {}, g = outcomeGrade(q.outcome), [us, them] = scoreOf(m), at = sessionOf(m), rp = gained(at), kd = ratio(n(q.kills), n(q.deaths)), when = seasonWhen(config, currentSeason(config)), cell = (name, value) => h("span", { class: "cell" }, h("b", {}, value), h("small", {}, name));
  return h("a", { class: `match ${g > 0 ? "good" : g < 0 ? "bad" : ""}`, href: matchPath(m, p), "aria-label": spoken(config, m) },
    h("span", { class: "what" }, h("b", {}, nameOf(config, "maps", m.map)), h("small", {}, `${playlistName(config, m.playlist)}, ${Date.now() - Date.parse(m.started_at) < 864e5 ? ago(m.started_at) : time(m.started_at)}`)),
    h("span", { class: "cell score" }, h("b", {}, `${us} – ${them}`), h("small", {}, graded(nameOf(config, "profile_match_outcomes", q.outcome), g))),
    cell("K / D / A", `${n(q.kills)} / ${n(q.deaths)} / ${n(q.assists)}`), cell("K/D", graded(say("two", kd), kdGrade(kd))), cell("Headshots", say("percent", share(n(q.headshots), n(q.kills)))),
    h("span", { class: "cell rp" }, at ? [isRanked(at.rank) ? badge(config, at.rank, /^v7-/.test(at.rank) ? when : [9, 1], 34) : null, h("span", {}, h("b", {}, rp === null ? "Placed" : points(rp)), h("small", {}, isRanked(at.rank) ? whole(at.rank_points) : "No rank"))] : null),
    h("span", { class: "feats" }, feats(q).slice(0, 3).map((f) => h("span", { class: "chip gold" }, f))), icon("chevron"));
}

function matches(on) {
  const { cx, p } = on;
  let wants = ["won", "lost"].includes(cx.params.get("outcome")) ? cx.params.get("outcome") : "all", again = () => {};
  const outcome = h("div", { class: "choose" }, h("span", {}, "Outcome"), either("Outcome", [["all", "All"], ["won", "Won"], ["lost", "Lost"]], wants, (v) => { wants = v; cx.keep({ outcome: v === "all" ? null : v }); again(); }));
  return h("div", {}, picks(on, "season", "playlist", "map", outcome), lazily(8, async () => {
    const all = [...(await ask.matches(p.id, asking(on, { map: on.map })))], told = h("div"), under = h("div", { class: "row middle" });
    let ended = all.length < ask.MATCHES;
    const fits = (m) => wants === "all" || outcomeGrade(m.player_summary?.outcome) === (wants === "won" ? 1 : -1);
    const fill = () => {
      const list = all.filter(fits), s = sum(list), kd = ratio(s.kills, s.deaths), won = share(s.wins, s.matches);
      told.replaceChildren(...(list.length ? [figures([[wants === "all" ? "Listed" : `Listed, ${wants}`, whole(s.matches), 0, `${s.wins} won, ${s.losses} lost`], ["Win rate", say("percent", won), wonGrade(won)], ["K/D", say("two", kd), kdGrade(kd), `${s.kills} / ${s.deaths} / ${s.assists}`], ["Headshots", say("percent", share(s.headshots, s.kills))], s.points !== null && ["Rank points", signed(s.points), s.points]]),
        ...byDay(list).map((d) => { const t = sum(d.list); return h("section", { class: "day" }, h("header", {}, h("h2", {}, day(d.at, { weekday: "long", ...(d.at.getFullYear() !== new Date().getFullYear() ? { year: "numeric" } : {}) })), h("p", {}, h("span", {}, `${t.wins} won, ${t.losses} lost`), h("span", {}, `${say("two", ratio(t.kills, t.deaths))} K/D`), t.points !== null ? points(t.points) : null)), h("div", { class: "matches" }, d.list.map((m) => matchRow(on, m)))); })] : [note(all.length ? "None of the matches listed so far." : "No matches that fit these choices.")]));
      under.replaceChildren(ended ? h("p", { class: "quiet" }, all.length ? "That is every match stats.cc has for these choices." : "") : more);
    };
    const more = button("Load older matches", async () => {
      more.disabled = true;
      try { const next = await ask.matches(p.id, asking(on, { map: on.map, before: all.at(-1).id })); all.push(...next); ended = next.length < ask.MATCHES; fill(); } catch (e) { under.replaceChildren(h("p", { class: "quiet" }, e.message), more); }
      more.disabled = false;
    });
    fill();
    again = fill;
    return [told, under];
  }));
}

// ---- operators ----

function operators(on) {
  const { cx, config, p } = on, side = ["attacker", "defender"].includes(cx.params.get("side")) ? cx.params.get("side") : null, sideOf = (o) => config.operators?.[o.operator]?.side, name = (o) => nameOf(config, "operators", o.operator);
  const pick = h("div", { class: "choose" }, h("span", {}, "Side"), either("Side", [["both", "Both"], ["attacker", "Attack"], ["defender", "Defence"]], side || "both", (v) => cx.set({ side: v === "both" ? null : v })));
  return h("div", {}, picks(on, "season", "playlist", "map", pick), lazily(8, async () => {
    const all = (await ask.operators(p.id, asking(on, { map: on.map }))).filter((o) => n(o.rounds_played) > 0), won = (o) => share(n(o.wins), n(o.wins) + n(o.losses)), kd = (o) => (n(o.kills) + n(o.deaths) ? ratio(n(o.kills), n(o.deaths)) : null), tint = (o) => config.operators?.[o.operator]?.color;
    const list = all.filter((o) => !side || sideOf(o) === side).sort((a, b) => b.rounds_played - a.rounds_played);
    if (!list.length) return note("No rounds that fit these choices.");
    const per = { attacker: 0, defender: 0 };
    all.forEach((o) => (per[sideOf(o)] = n(per[sideOf(o)]) + o.rounds_played));
    const total = (of, k) => of.reduce((a, o) => a + n(o[k]), 0), most = Math.max(...list.map((o) => o.rounds_played)), chart = h("div");
    // One side at a time: both together would hide one another.
    const plot = (which) => {
      const of = all.filter((o) => sideOf(o) === which), top = Math.max(0, ...of.map((o) => o.rounds_played)), least = top >= 12 ? Math.max(3, Math.ceil(top * 0.04)) : 1, dots = of.filter((o) => o.rounds_played >= least).map((o) => ({ slug: o.operator, name: name(o), kd: kd(o) ?? 0, won: won(o) ?? 0, rounds: o.rounds_played }));
      chart.replaceChildren(panel("K/D and rounds won", side ? null : either("Side of the chart", [["attacker", "Attack"], ["defender", "Defence"]], which, plot),
        dots.length ? [scatter(config, dots, { kd: ratio(total(of, "kills"), total(of, "deaths")), won: share(total(of, "wins"), total(of, "wins") + total(of, "losses")) ?? 0 }), h("p", { class: "legend" }, h("span", { class: "key dash" }, "Their average"), least > 1 ? h("span", {}, `Operators with ${least} rounds or more`) : null)] : h("p", { class: "quiet" }, "No rounds on this side.")));
    };
    plot(side || (per.attacker ? "attacker" : "defender"));
    const half = (which, title) => { const of = all.filter((o) => sideOf(o) === which), w = share(total(of, "wins"), total(of, "wins") + total(of, "losses")), k = ratio(total(of, "kills"), total(of, "deaths")); return of.length ? h("div", {}, h("h3", {}, title, h("small", {}, `${whole(total(of, "rounds_played"))} rounds`)), figures([["Rounds won", say("percent", w), wonGrade(w)], ["K/D", say("two", k), kdGrade(k)], ["Headshots", say("percent", share(total(of, "headshots"), total(of, "kills")))], ["First kills", whole(total(of, "opening_kills"))]], "bare")) : null; };
    return [chart, side ? null : h("div", { class: "sides" }, half("attacker", "Attack"), half("defender", "Defence")), table([
      { name: "Operator", left: true, class: "wide", up: true, of: name, show: (o) => h("span", { class: "named" }, operator(config, o.operator, 38), h("span", {}, h("b", {}, name(o)), h("small", {}, nameOf(config, "operator_positions", config.operators?.[o.operator]?.position)))) },
      { name: "Rounds", of: (o) => o.rounds_played, show: (o) => h("span", { class: "barred" }, whole(o.rounds_played), bar((100 * o.rounds_played) / most, tint(o))) },
      { name: "Chosen", of: (o) => share(o.rounds_played, per[sideOf(o)]), show: (o) => say("percent", share(o.rounds_played, per[sideOf(o)])) },
      { name: "Rounds won", of: won, show: (o) => h("span", { class: "barred" }, graded(say("percent", won(o)), wonGrade(won(o))), swing(won(o))) },
      { name: "K/D", of: kd, show: (o) => graded(say("two", kd(o)), kdGrade(kd(o))) }, { name: "Kills", of: (o) => n(o.kills), show: (o) => whole(n(o.kills)) }, { name: "Deaths", of: (o) => n(o.deaths), show: (o) => whole(n(o.deaths)) },
      { name: "Headshots", of: (o) => share(n(o.headshots), n(o.kills)), show: (o) => say("percent", share(n(o.headshots), n(o.kills))) }, { name: "First kills / deaths", of: (o) => n(o.opening_kills) - n(o.opening_deaths), show: (o) => `${n(o.opening_kills)} / ${n(o.opening_deaths)}` },
      { name: "Survived", of: lived, show: (o) => say("percent", lived(o)) }, { name: "Clutches", of: (o) => clutches(o).won, show: (o) => `${clutches(o).won} / ${clutches(o).all}` },
    ], list, { sort: 1, label: "Operators", open: { name, show: (o) => detail(o, [["Role", (config.operators?.[o.operator]?.playstyles || []).map((s) => nameOf(config, "operator_playstyles", s)).join(", ") || "–"], ["Kills a round", say("two", n(o.kills) / o.rounds_played)]]) } })];
  }));
}

/** Everything else there is about an operator or a map. */
const detail = (o, more) => h("div", { class: "detail" }, figures([
  ...more, ["Assists", whole(n(o.assists))], ["Aces", whole(n(o.kills_5k))], ["Rounds with 4 kills", whole(n(o.kills_4k))], ["Rounds with 3 kills", whole(n(o.kills_3k))], ["Rounds with 2 kills", whole(n(o.kills_2k))], ["Trades", whole(n(o.trades))], ["Last kills", whole(n(o.closing_kills))], ["Team kills", whole(n(o.team_kills))],
], "bare tight"), h("div", { class: "clutches" }, h("h3", {}, "Alone against"), [1, 2, 3, 4, 5].map((x) => { const w = n(o[`clutch_1v${x}_wins`]), all = w + n(o[`clutch_1v${x}_losses`]); return h("span", { class: "clutch" }, h("small", {}, String(x)), h("b", {}, all ? `${w} of ${all}` : "–"), bar(share(w, all) ?? 0)); }), bestClutch(o) > 0 ? h("small", { class: "quiet" }, `Most enemies beaten alone: ${bestClutch(o)}`) : null));

// ---- maps ----

function maps(on) {
  const { config, p } = on, name = (m) => nameOf(config, "maps", m.map);
  return h("div", {}, picks(on, "season", "playlist"), lazily(8, async () => {
    const list = (await ask.maps(p.id, asking(on))).filter((m) => mapMatches(m) > 0).sort((a, b) => mapMatches(b) - mapMatches(a));
    if (!list.length) return note("No matches that fit these choices.");
    const won = (m) => share(n(m.wins), mapMatches(m)), kd = (m) => ratio(n(m.kills), n(m.deaths)), most = mapMatches(list[0]), all = (k) => list.reduce((a, m) => a + n(m[k]), 0), enough = list.filter((m) => mapMatches(m) >= Math.max(3, most * 0.1)), best = [...enough].sort((a, b) => won(b) - won(a)), rw = (m) => share(n(m.round_wins), n(m.round_wins) + n(m.round_losses));
    return [figures([["Time played", hours(all("playtime"))], ["Matches", whole(list.reduce((a, m) => a + mapMatches(m), 0)), 0, `on ${list.length} maps`], ["Rounds won", say("percent", share(all("round_wins"), all("round_wins") + all("round_losses"))), 0, `of ${whole(all("rounds"))}`], best.length > 1 && ["Best map", name(best[0]), 0, `${say("percent", won(best[0]))} of ${mapMatches(best[0])} won`], best.length > 1 && ["Hardest map", name(best.at(-1)), 0, `${say("percent", won(best.at(-1)))} of ${mapMatches(best.at(-1))} won`]], "words"), table([
      { name: "Map", left: true, class: "wide", up: true, of: name, show: (m) => h("b", {}, name(m)) },
      { name: "Matches", of: mapMatches, show: (m) => h("span", { class: "barred" }, whole(mapMatches(m)), bar((100 * mapMatches(m)) / most)) },
      { name: "Win rate", of: won, show: (m) => h("span", { class: "barred" }, graded(say("percent", won(m)), wonGrade(won(m))), swing(won(m))) },
      { name: "Won / lost", of: (m) => n(m.wins), show: (m) => `${n(m.wins)} / ${n(m.losses)}` },
      { name: "K/D", of: kd, show: (m) => graded(say("two", kd(m)), kdGrade(kd(m))) }, { name: "Kills", of: (m) => n(m.kills), show: (m) => whole(n(m.kills)) }, { name: "Deaths", of: (m) => n(m.deaths), show: (m) => whole(n(m.deaths)) },
      { name: "Headshots", of: (m) => share(n(m.headshots), n(m.kills)), show: (m) => say("percent", share(n(m.headshots), n(m.kills))) }, { name: "Rounds won", of: rw, show: (m) => say("percent", rw(m)) },
      { name: "Survived", of: (m) => share(n(m.round_survivals), n(m.rounds)), show: (m) => say("percent", share(n(m.round_survivals), n(m.rounds))) }, { name: "Clutches", of: (m) => clutches(m).won, show: (m) => `${clutches(m).won} / ${clutches(m).all}` },
      { name: "Time", of: (m) => n(m.playtime), show: (m) => hours(m.playtime) },
    ], list, { sort: 1, label: "Maps", open: { name, show: (m) => detail(m, [["First kills / deaths", `${n(m.opening_kills)} / ${n(m.opening_deaths)}`], ["Kills a round", say("two", n(m.rounds) ? n(m.kills) / m.rounds : null)]]) } })];
  }));
}

// ---- seasons ----

function seasons(on) {
  const { cx, config, p, playlist, played } = on, kinds = { kd: ["K/D", "two"], won: ["Win rate", "percent"], heads: ["Headshots", "percent"], kills: ["Kills a match", "one"] }, by = Object.hasOwn(kinds, cx.params.get("by") || "") ? cx.params.get("by") : "kd";
  const queue = QUEUES.some((q) => q.slug === playlist) ? playlist : null, list = played.map((s) => ({ s, t: totals(config, p, s, playlist), high: seasonHigh(config, p, s, queue), end: seasonHigh(config, p, s, queue, true) })).filter((x) => x.t.matches || (x.high && (!playlist || queue))), all = totals(config, p, null, playlist), r = rates(all);
  const chart = list.map((x) => ({ code: seasonCode(config, x.s), name: seasonName(config, x.s), label: kinds[by][0], value: rates(x.t)[by], matches: x.t.matches })).reverse(), ranked = (x, last) => (x ? h("span", { class: "named" }, badge(config, x.slug, x.when, 40), h("span", {}, h("b", {}, x.name), h("small", {}, `${last ? "now " : ""}${whole(x.points)} RP`))) : "–");
  return h("div", {}, picks(on, "playlist"),
    figures([["Every season together", whole(all.matches), 0, `${whole(all.wins)} won, ${whole(all.losses)} lost`], ["Win rate", say("percent", r.won), wonGrade(r.won)], ["K/D", say("two", r.kd), kdGrade(r.kd)], ["Headshots", say("percent", r.heads)], ["Kills", whole(all.kills), 0, `${say("one", r.kills)} a match`], ["Seasons played", whole(list.length)]]),
    chart.filter((x) => x.value !== null).length > 1 ? panel("From season to season", either("Figure", Object.entries(kinds).map(([k, v]) => [k, v[0]]), by, (v) => cx.set({ by: v === "kd" ? null : v })), seasonsChart(chart, kinds[by][1])) : null,
    list.length ? table([
      { name: "Season", left: true, class: "wide", show: (x) => h("span", { class: "season", style: { "--tint": config.seasons?.[x.s]?.primary_color || "#8a8e97" } }, h("b", {}, nameOf(config, "seasons", x.s)), h("small", {}, seasonCode(config, x.s))) },
      { name: "Highest rank", left: true, of: (x) => x.high?.height ?? null, show: (x) => ranked(x.high) }, { name: "Last rank", left: true, of: (x) => x.end?.height ?? null, show: (x) => ranked(x.end, x.s === on.now) },
      { name: "Matches", of: (x) => x.t.matches, show: (x) => whole(x.t.matches) }, { name: "Won / lost", of: (x) => x.t.wins, show: (x) => `${whole(x.t.wins)} / ${whole(x.t.losses)}` },
      { name: "Win rate", of: (x) => rates(x.t).won, show: (x) => { const w = rates(x.t).won; return graded(say("percent", w), wonGrade(w)); } }, { name: "K/D", of: (x) => rates(x.t).kd, show: (x) => { const k = rates(x.t).kd; return graded(say("two", k), kdGrade(k)); } },
      { name: "Kills", of: (x) => x.t.kills, show: (x) => whole(x.t.kills) }, { name: "Deaths", of: (x) => x.t.deaths, show: (x) => whole(x.t.deaths) }, { name: "Headshots", of: (x) => rates(x.t).heads, show: (x) => say("percent", rates(x.t).heads) },
    ], list, { label: "Seasons", open: { name: (x) => seasonName(config, x.s), show: (x) => h("div", { class: "detail" }, h("table", { class: "small" }, h("thead", {}, h("tr", {}, h("th", { class: "left", scope: "col" }, "Playlist"), ["Matches", "Won / lost", "Win rate", "K/D", "Kills", "Deaths", "Assists", "Left early"].map((c) => h("th", { scope: "col" }, c)))), h("tbody", {}, playlistsOf(config, p, x.s).map((l) => { const t = totals(config, p, x.s, l), q = rates(t); return h("tr", {}, h("th", { class: "left", scope: "row" }, queueName(config, l, x.s)), [whole(t.matches), `${t.wins} / ${t.losses}`, graded(say("percent", q.won), wonGrade(q.won)), graded(say("two", q.kd), kdGrade(q.kd)), whole(t.kills), whole(t.deaths), whole(t.assists), whole(t.abandons)].map((c) => h("td", {}, c))); })))) } }) : note("No seasons with this playlist in them."));
}

// ---- who they play with ----

function met(on) {
  const { cx, config, p } = on, wants = ["with", "against"].includes(cx.params.get("side")) ? cx.params.get("side") : "both", when = seasonWhen(config, currentSeason(config));
  return h("div", {}, h("div", { class: "picks" }, h("div", { class: "choose" }, h("span", {}, "Show"), either("Show", [["both", "Everyone"], ["with", "Teammates"], ["against", "Opponents"]], wants, (v) => cx.set({ side: v === "both" ? null : v })))), lazily(8, async () => {
    const [team, enemy] = await Promise.all([ask.encounters(p.id, "team"), ask.encounters(p.id, "enemy")]), list = together(team, enemy).filter((e) => wants === "both" || e[wants]), of = (e) => standing(e.profile);
    if (!list.length) return note("Nobody they shared three matches or more with lately.");
    const kd = (e) => of(e)?.mode?.kd ?? null, won = (e) => of(e)?.mode?.wr ?? null;
    return [table([
      { name: "Player", left: true, class: "wide", up: true, of: (e) => e.profile.username, show: (e) => person(e.profile) },
      { name: "Rank", left: true, of: (e) => of(e)?.record.rank_points ?? null, show: (e) => { const x = of(e); return x ? h("span", { class: "named" }, badge(config, x.record.rank, when, 34), h("span", {}, h("b", {}, rankName(config, x.record.rank)), h("small", {}, `${whole(x.record.rank_points)} RP`))) : "–"; } },
      { name: "With", of: (e) => e.with, show: (e) => say("whole", e.with) }, { name: "Against", of: (e) => e.against, show: (e) => say("whole", e.against) },
      { name: "Rank points", of: (e) => e.points, show: (e) => (e.points === null ? "–" : points(e.points, false)) },
      { name: "Their K/D", of: kd, show: (e) => graded(say("two", kd(e)), kdGrade(kd(e))) }, { name: "Their win rate", of: won, show: (e) => graded(say("percent", won(e)), wonGrade(won(e))) },
      { name: "Last met", of: (e) => e.last, show: (e) => ago(e.last) },
    ], list, { sort: wants === "against" ? 3 : 2, label: "Players met" }), h("p", { class: "quiet" }, `Everyone ${p.username} shared three matches or more with lately. Rank points are what ${p.username} won or lost in those matches.`)];
  }));
}
