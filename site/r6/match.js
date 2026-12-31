// A finished match: how it ended, both teams, and every round with who killed whom.

import * as ask from "./asks.js";
import { bestClutch, clutches, feats, gained, isRanked, kdGrade, n, nameOf, outcomeGrade, playerPath, playlistName, rankName, ratio, say, seasonWhen, share, signed, whole } from "./figures.js";
import { badge, bar, button, day, face, figures, graded, h, icon, note, operator, panel, points, table } from "./draw.js";

const time = (at) => new Date(at).toLocaleTimeString("en-GB", { hour: "2-digit", minute: "2-digit" });
/** The season that was being played at a time. */
const seasonAt = (config, at) => Object.entries(config.seasons || {}).filter(([, s]) => s.started_at && s.started_at <= at).sort((a, b) => (a[1].started_at < b[1].started_at ? 1 : -1))[0]?.[0] || "";

export async function match(cx) {
  const [config, m] = await Promise.all([ask.config(), ask.match(cx.at.id)]);
  if (!cx.live()) return;
  const people = new Map((m.profiles || []).map((p) => [p.id, p])), all = (m.player_summaries || []).map((s) => ({ ...s, p: people.get(s.profile_id) || { id: s.profile_id, username: s.username || "Hidden player", platform: "" } }));
  const me = all.find((s) => s.profile_id === cx.params.get("of")) || null, own = me ? n(me.team) : 0, teams = [own, 1 - own], when = seasonWhen(config, seasonAt(config, m.started_at));
  const rounds = m.rounds || [], played = new Map(all.map((s) => [s.profile_id, []]));
  rounds.forEach((r) => (r.player_summaries || []).forEach((s) => played.get(s.profile_id)?.push(s)));
  // Friends in a match are numbered, so that it can be seen who came together.
  const party = new Map((m.parties || []).filter((g) => g.length > 1).flatMap((g, i) => g.map((id) => [id, i + 1])));
  const score = teams.map((t) => n(m.scores?.[t])), won = score[0] === score[1] ? null : score[0] > score[1], called = me ? ["Own team", "Other team"] : ["Team 1", "Team 2"];
  const grade = me ? outcomeGrade(me.outcome) : 0, session = me?.p.ranked_session || me?.p.ranked_solo_session, rp = gained(session), minutes = m.ended_at ? Math.round((Date.parse(m.ended_at) - Date.parse(m.started_at)) / 60000) : 0, map = nameOf(config, "maps", m.map);
  const about = { config, m, me, when, party, played, people, all, rounds };

  const link = button("Copy link", async () => { let said = "Copied"; try { await navigator.clipboard.writeText(location.href); } catch { said = "Couldn't copy"; } link.querySelector("span").textContent = said; setTimeout(() => (link.querySelector("span").textContent = "Copy link"), 2000); }, { icon: "link" });
  cx.paint(`${map}, ${score.join(" to ")}`,
    me ? h("nav", { class: "trail", "aria-label": "Where this is" }, h("a", { href: playerPath(me.p) }, me.p.username), icon("chevron"), h("a", { href: playerPath(me.p, "matches") }, "Matches"), icon("chevron"), h("span", {}, map)) : null,
    h("div", { class: `ended ${grade > 0 ? "good" : grade < 0 ? "bad" : ""}` },
      h("div", {}, h("h1", {}, map), h("p", {}, playlistName(config, m.playlist), h("span", {}, nameOf(config, "modes", m.mode)))),
      h("div", { class: "result" }, h("b", {}, `${score[0]} – ${score[1]}`), h("span", {}, me ? graded(nameOf(config, "profile_match_outcomes", me.outcome), grade) : won === null ? "Draw" : `${called[won ? 0 : 1]} won`)),
      h("div", { class: "when" }, h("p", {}, `${day(m.started_at, { weekday: "long", year: "numeric" })}, ${time(m.started_at)}`), h("p", {}, minutes > 0 ? h("span", {}, `${minutes} minutes`) : null, m.datacenter ? h("span", {}, `Played on ${nameOf(config, "datacenters", m.datacenter)}`) : null),
        session && isRanked(session.rank) ? h("p", { class: "ranked" }, badge(config, session.rank, when, 34), h("span", {}, h("b", {}, rankName(config, session.rank)), ` ${whole(session.rank_points)} RP `, rp === null ? null : points(rp))) : null, link)),
    all.length ? teams.map((t, i) => team(about, all.filter((s) => n(s.team) === t), called[i], score[i], me ? (i ? -1 : 1) : won === null ? 0 : won === !i ? 1 : -1)) : note("stats.cc has no players for this match."),
    me ? report(me) : null,
    rounds.length ? panel("Rounds", h("small", { class: "quiet" }, "Press a round to see who killed whom"), h("div", { class: "rounds" }, rounds.map((r, i) => round(about, r, i, teams, called)))) : null);
}

function team({ config, me, when, party, played, all }, list, title, score, side) {
  const most = Math.max(1, ...all.map((s) => n(s.kills))), ranked = (s) => s.p.ranked_session || s.p.ranked_solo_session || s.p.legend_session, kd = (s) => ratio(n(s.kills), n(s.deaths));
  return h("section", { class: `panel team ${side > 0 ? "good" : side < 0 ? "bad" : ""}` }, h("header", {}, h("h2", {}, title), h("b", { class: "score" }, String(score))), table([
    { name: "Player", left: true, class: "wide", show: (s) => h("span", { class: "named" }, h("a", { class: "person", href: s.p.platform ? playerPath(s.p) : null }, face(s.p, 32), h("span", { class: "name" }, s.p.username)), s.p.level ? h("small", { tip: "Level" }, whole(s.p.level)) : null, party.has(s.profile_id) ? h("span", { class: "chip", tip: "Players with the same number came together" }, `Party ${party.get(s.profile_id)}`) : null, s.p.bans?.length || s.p.external_bans?.length ? h("span", { class: "chip bad" }, "Ban on record") : null) },
    { name: "Rank", left: true, of: (s) => ranked(s)?.rank_points ?? null, show: (s) => { const x = ranked(s); return x && isRanked(x.rank) ? h("span", { class: "named" }, badge(config, x.rank, when, 30), h("span", {}, h("b", {}, rankName(config, x.rank)), h("small", {}, `${whole(x.rank_points)} RP`, gained(x) === null ? null : [" ", graded(signed(gained(x)), gained(x))]))) : "–"; } },
    { name: "Kills", of: (s) => n(s.kills), show: (s) => h("span", { class: "barred" }, h("b", {}, whole(n(s.kills))), bar((100 * n(s.kills)) / most)) },
    { name: "Deaths", of: (s) => n(s.deaths), show: (s) => whole(n(s.deaths)) }, { name: "Assists", of: (s) => n(s.assists), show: (s) => whole(n(s.assists)) }, { name: "K/D", of: kd, show: (s) => graded(say("two", kd(s)), kdGrade(kd(s))) },
    { name: "Headshots", of: (s) => share(n(s.headshots), n(s.kills)), show: (s) => say("percent", share(n(s.headshots), n(s.kills))) }, { name: "First kills / deaths", of: (s) => n(s.opening_kills) - n(s.opening_deaths), show: (s) => `${n(s.opening_kills)} / ${n(s.opening_deaths)}` }, { name: "Trades", of: (s) => n(s.trades), show: (s) => whole(n(s.trades)) },
    { name: "Best", left: true, show: (s) => h("span", { class: "feats" }, feats(s).map((f) => h("span", { class: "chip gold" }, f))) },
    { name: "Operators", left: true, show: (s) => { const of = new Map(); (played.get(s.profile_id) || []).forEach((r) => r.operator && of.set(r.operator, n(of.get(r.operator)) + 1)); return h("span", { class: "ops" }, [...of].sort((a, b) => b[1] - a[1]).map(([o, times]) => operator(config, o, 26, { tip: `${nameOf(config, "operators", o)}, ${times} ${times === 1 ? "round" : "rounds"}` }))); } },
  ], [...list].sort((a, b) => n(b.kills) - n(a.kills) || n(a.deaths) - n(b.deaths)), { sort: 2, label: title, mark: (s) => s.profile_id === me?.profile_id }));
}

/** The whole match of the player it was opened from. */
function report(s) {
  const kd = ratio(n(s.kills), n(s.deaths)), c = clutches(s), several = [["5 kills", s.kills_5k], ["4 kills", s.kills_4k], ["3 kills", s.kills_3k], ["2 kills", s.kills_2k]].filter((x) => n(x[1]));
  return panel(`How ${s.p.username} did`, null, figures([
    ["Kills", whole(n(s.kills)), 0, `${n(s.deaths)} deaths, ${n(s.assists)} assists`], ["K/D", say("two", kd), kdGrade(kd)], ["Headshots", say("percent", share(n(s.headshots), n(s.kills)))], ["First kills", whole(n(s.opening_kills)), 0, `first to die in ${n(s.opening_deaths)}`],
    ["Rounds won", `${n(s.round_wins)} / ${n(s.rounds)}`], ["Rounds survived", `${n(s.round_survivals)} / ${n(s.rounds)}`], ["Trades", whole(n(s.trades))], ["Clutches won", c.all ? `${c.won} / ${c.all}` : "–", 0, bestClutch(s) ? `best was 1v${bestClutch(s)}` : null],
  ], "eight bare"), several.length ? h("p", { class: "legend" }, h("span", {}, "Rounds with several kills"), several.map(([what, times]) => h("span", { class: "chip gold" }, `${what} ×${times}`))) : null);
}

function round({ config, me, people, all }, r, i, teams, called) {
  const list = r.player_summaries || [], teamOf = new Map(all.map((s) => [s.profile_id, n(s.team)])), of = new Map(list.map((s) => [s.profile_id, s])), mine = me && of.get(me.profile_id), sideOf = (s) => config.operators?.[s?.operator]?.side, side = { attacker: "Attack", defender: "Defence" }[sideOf(mine || list.find((s) => teamOf.get(s.profile_id) === teams[0]))] || "";
  const first = r.winner_team === teams[0], score = teams.map((t) => n(r.scores?.[t])), who = (id) => people.get(id)?.username || "Someone";
  const icons = (t) => h("span", { class: "ops" }, list.filter((s) => teamOf.get(s.profile_id) === t).sort((a, b) => n(a.deaths) - n(b.deaths)).map((s) => operator(config, s.operator, 28, { class: n(s.deaths) ? "out" : "", tip: `${who(s.profile_id)}, ${nameOf(config, "operators", s.operator)}${n(s.deaths) ? ", died" : ", survived"}` })));
  const name = (id) => h("span", { class: `one ${teamOf.get(id) === teams[0] ? "us" : "them"} ${id === me?.profile_id ? "me" : ""}` }, of.get(id)?.operator ? operator(config, of.get(id).operator, 24) : null, who(id));
  const feed = (r.kill_feed || []).map((k, at) => h("li", {}, name(k.killer_profile_id), k.killer_profile_id === k.victim_profile_id ? h("span", { class: "quiet" }, "died") : [h("span", { class: "quiet" }, "killed"), name(k.victim_profile_id)], at === 0 ? h("span", { class: "chip" }, "First kill") : null));
  const line = (s) => h("li", {}, name(s.profile_id), h("span", { class: "tally" }, `${n(s.kills)} K`, h("span", {}, n(s.deaths) ? "died" : "survived"), n(s.assists) ? h("span", {}, `${n(s.assists)} A`) : null, n(s.clutch) && s.outcome === "win" ? h("span", { class: "chip gold" }, `1v${s.clutch}`) : null));
  return h("details", { class: `round ${me ? (first ? "good" : "bad") : ""}` },
    h("summary", {}, h("b", { class: "no" }, String(i + 1)), h("span", { class: "side" }, side), h("span", { class: "how" }, me ? graded(first ? "Won" : "Lost", first ? 1 : -1) : h("span", {}, `${called[first ? 0 : 1]} won`), h("small", {}, nameOf(config, "round_end_reasons", r.end_reason))), h("b", { class: "score" }, `${score[0]} – ${score[1]}`), icons(teams[0]), icons(teams[1]),
      mine ? h("span", { class: "mine" }, operator(config, mine.operator, 28), `${n(mine.kills)} K ${n(mine.deaths)} D`) : null, icon("down")),
    h("div", { class: "told" }, h("div", {}, h("h3", {}, "Kill feed"), feed.length ? h("ol", { class: "feed" }, feed) : h("p", { class: "quiet" }, "Nobody was killed.")), teams.map((t, k) => h("div", {}, h("h3", {}, called[k]), h("ul", { class: "feed" }, list.filter((s) => teamOf.get(s.profile_id) === t).sort((a, b) => n(b.kills) - n(a.kills)).map(line))))));
}
