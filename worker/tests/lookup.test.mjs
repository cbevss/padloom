// The player lookup at padloom.app/r6: what it works out from stats.cc's answers (site/r6/figures.js),
// and the page the server gives for its addresses (worker/lookup.js). Every name here is made up.
import assert from "node:assert/strict";
import { existsSync, readFileSync, readdirSync } from "node:fs";
import test from "node:test";
import * as f from "../../site/r6/figures.js";
import { id, world } from "./fakes.mjs";

const PAGE = readFileSync(new URL("../../site/r6.html", import.meta.url), "utf8");
const ROMAN = ["v", "iv", "iii", "ii", "i"], TIERS = ["copper", "bronze", "silver", "gold", "platinum", "emerald", "diamond", "champion"];
const LADDER = TIERS.flatMap((t) => ROMAN.map((r) => `v7-${t}-${r}`));
const config = {
  playlists: { ranked: { slug: "ranked", display: "Ranked", priority: 1, leaderboard_season: "new" }, "ranked-solo": { slug: "ranked-solo", display: "Ranked Solo/Duo", priority: 2 }, quick: { slug: "quick", display: "Quick Match", priority: 3 } },
  modes: { flex: { display: "Bomb", playlist: "ranked" }, solo: { display: "Bomb", playlist: "ranked-solo" }, fast: { display: "Bomb", playlist: "quick" } },
  seasons: { old: { slug: "old", display: "Old Season", year: 5, season: 2, started_at: "2020-06-01T00:00:00Z", ranks: [] }, mid: { slug: "mid", display: "Mid Season", year: 9, season: 1, started_at: "2024-03-01T00:00:00Z", ranks: [] }, new: { slug: "new", display: "New Season", year: 11, season: 4, started_at: "2026-12-01T00:00:00Z", ranks: LADDER } },
  ranks: Object.fromEntries(LADDER.map((slug, i) => [slug, { display: f.tidy(slug), tier: slug.split("-")[1], min_points: 1000 + i * 100, max_points: 1099 + i * 100 }])),
  rank_tiers: { gold: { color: "#dcb43c" }, champion: { color: "#d2145f" } }, operators: { iq: { display: "Iq" }, ash: { display: "Ash" } },
};
const row = (matches, wins, kills, deaths, more = {}) => ({ matches, wins, losses: matches - wins, abandons: 0, kills, deaths, assists: 10, ...more });
const nordwind = {
  id: id(1), username: "Nordwind", platform: "pc",
  season_mode_records: { mid: { fast: row(10, 5, 40, 50) }, new: { flex: row(20, 12, 100, 80, { headshots: 50 }), solo: row(10, 4, 50, 40, { hs: 40 }), fast: row(5, 1, 10, 20) } },
  ranked_season_records: { old: { rank: "gold-i", max_rank: "champion", rank_points: 4100, max_rank_points: 5000 }, new: { rank: "v7-gold-ii", max_rank: "v7-gold-i", rank_points: 2850, max_rank_points: 2920 } },
  ranked_solo_season_records: { new: { rank: "v7-platinum-v", max_rank: "v7-platinum-v", rank_points: 3010, max_rank_points: 3010 } },
};

test("seasons and playlists come in order and go by their names", () => {
  assert.equal(f.currentSeason(config), "new");
  assert.deepEqual(f.seasonsOf(config, nordwind), ["new", "mid"]);
  assert.equal(f.seasonName(config, "new"), "Y11S4 New Season");
  assert.deepEqual(f.playlistsOf(config, nordwind), ["ranked", "ranked-solo", "quick"]);
  assert.equal(f.playlistName(config, "ranked"), "Ranked Flex");
  assert.equal(f.queueName(config, "ranked", "mid"), "Ranked");
  assert.equal(f.nameOf(config, "operators", "iq"), "IQ");
  assert.equal(f.nameOf(config, "maps", "nighthaven-labs"), "Nighthaven Labs");
});

test("totals add up over playlists and seasons, and headshots only count where they were counted", () => {
  const all = f.totals(config, nordwind), now = f.totals(config, nordwind, "new"), flex = f.totals(config, nordwind, "new", "ranked");
  assert.deepEqual([all.matches, now.matches, flex.matches], [45, 35, 20]);
  assert.deepEqual([now.kills, now.deaths, now.headshots, now.aimed], [160, 140, 70, 150]);
  assert.equal(f.rates(flex).kd, 1.25);
  assert.equal(f.rates(flex).won, 60);
  assert.equal(f.say("percent", f.rates(now).heads), "47%");
  assert.equal(f.rates(f.totals(config, nordwind, "old")).kd, null);
});

test("ranks of the three ranking systems are told apart, and compared with each other", () => {
  assert.equal(f.rankArt("v7-gold-ii", [11, 4]), "/r6/art/ranks/ranked-3/gold-2.webp");
  assert.equal(f.rankArt("gold-ii", [9, 1]), "/r6/art/ranks/legacy/gold-2.webp");
  assert.equal(f.rankArt("diamond", [5, 2]), "/r6/art/ranks/legacy/diamond-1.webp");
  assert.equal(f.rankArt("champion", [5, 2]), "/r6/art/ranks/legacy/champion.webp");
  assert.equal(f.rankArt("legend-division", [11, 4]), "/r6/art/ranks/legend/legend.webp");
  assert.equal(f.highest(config, nordwind).slug, "champion");
  assert.equal(f.highest(config, nordwind).system, 1);
  assert.equal(f.seasonHigh(config, nordwind, "new").name, "Platinum V");
  assert.equal(f.seasonHigh(config, nordwind, "new", "ranked", true).slug, "v7-gold-ii");
  assert.ok(f.height("legend-division", 0, [11, 4]) > f.height("v7-champion-i", 9000, [11, 4]));
  assert.equal(f.highest(config, {}), null);
});

test("every rank has its picture on the site, and every picture an operator can need is there", () => {
  for (const [ranks, when] of [[LADDER, [11, 4]], [[...["copper", "bronze", "silver", "gold", "platinum", "emerald", "diamond"].flatMap((t) => ROMAN.map((r) => `${t}-${r}`)), "champion", "unranked"], [9, 1]], [["legend-division", "unranked"], [11, 4]]]) {
    for (const r of ranks) assert.ok(existsSync(new URL("site" + f.rankArt(r, when), new URL("../../", import.meta.url))), f.rankArt(r, when));
  }
  const names = (dir, end) => readdirSync(new URL(dir, new URL("../../", import.meta.url))).filter((x) => x.endsWith(end)).map((x) => x.slice(0, -end.length)).sort();
  assert.deepEqual(names("site/r6/art/operators", ".webp"), names("assets/operators", ".png"));
});

test("the way to the next rank, and the rank some points are", () => {
  assert.deepEqual(f.progress(config, "new", "v7-copper-v", 1025), { share: 0.25, left: 75, next: "Copper IV" });
  assert.equal(f.progress(config, "new", "v7-champion-i", 6000), null);
  assert.equal(f.rankAt(config, "new", 1250), "v7-copper-iii");
  assert.equal(f.rankAt(config, "new", 10), null);
});

test("a place among everybody counts those above and those alongside", () => {
  const of = f.crowd({ ranks: [{ rank: "unranked", total_profiles: 500 }, { rank: "v7-copper-v", total_profiles: 60 }, { rank: "v7-copper-iv", total_profiles: 30 }, { rank: "v7-copper-iii", total_profiles: 10 }] }, "v7-copper-iv");
  assert.deepEqual([of.all, of.at, of.top], [100, 1, 40]);
  assert.equal(f.crowd({ ranks: [] }), null);
  assert.deepEqual([f.top(40), f.top(2.345), f.top(0.0001)], ["Top 40%", "Top 2.3%", "Top 0.01%"]);
});

const played = (outcome, delta, points, day, more = {}) => ({ started_at: `2026-12-${day}T12:00:00`, scores: [4, 2], ranked_session: { rank: "v7-gold-ii", rank_points: points, rank_points_delta: delta }, player_summary: { team: outcome === "win" ? 0 : 1, outcome, kills: 5, deaths: 4, assists: 1, headshots: 2, ...more } });

test("matches: the score has the player's side first, and the end of the placements is no gain", () => {
  const list = [played("win", 25, 2850, 30), played("win", 30, 2825, 30), played("loss", -20, 2795, 29), played("win", 2815, 2815, 29)];
  assert.deepEqual([f.scoreOf(list[0]), f.scoreOf(list[2])], [[4, 2], [2, 4]]);
  assert.deepEqual(list.map((m) => f.gained(f.sessionOf(m))), [25, 30, -20, null]);
  const s = f.sum(list);
  assert.deepEqual([s.matches, s.wins, s.losses, s.kills, s.points], [4, 3, 1, 20, 35]);
  assert.equal(f.streak(list), 2);
  assert.equal(f.streak(list.slice(2)), -1);
  assert.deepEqual(f.byDay(list).map((d) => d.list.length), [2, 2]);
  assert.equal(f.streak([]), 0);
});

test("what stood out: several kills and rounds won alone", () => {
  const p = { kills_5k: 1, kills_3k: 2, clutch_1v3_wins: 1, clutch_1v1_wins: 2, clutch_1v2_losses: 3 };
  assert.deepEqual(f.feats(p), ["Ace", "3K ×2", "1v3"]);
  assert.deepEqual(f.clutches(p), { won: 3, all: 6 });
});

test("somebody met on both sides is one person", () => {
  const talon = { id: id(5), username: "Talon", platform: "pc" }, wren = { id: id(6), username: "Wren", platform: "pc" };
  const all = f.together([{ profile: talon, count: 9, rank_points_delta: 40, last_played_at: "2026-12-01" }], [{ profile: talon, count: 3, rank_points_delta: -15, last_played_at: "2026-12-09" }, { profile: wren, count: 4, last_played_at: "2026-11-01" }, { profile: null, count: 8 }]);
  assert.deepEqual(all.map((e) => [e.profile.username, e.with, e.against, e.points, e.last]), [["Talon", 9, 3, 25, "2026-12-09"], ["Wren", null, 4, null, "2026-11-01"]]);
});

test("comparing: nobody is ahead where the figures shown are the same", () => {
  const birch = structuredClone(nordwind);
  birch.season_mode_records.new.flex = row(20, 14, 90, 80, { headshots: 45, abandons: 4 });
  const line = (name) => f.versus(config, [nordwind, birch], "new", "ranked").find((l) => l.name === name);
  assert.equal(line("Win rate").ahead, 1);
  assert.equal(line("K/D").ahead, 0);
  assert.equal(line("Headshots").ahead, null);
  assert.equal(line("Matches left early").ahead, 0);
  assert.equal(line("Kills").ahead, null);
  assert.deepEqual(line("Rank points").of, [2850, 2850]);
});

test("addresses: what each one shows, and which show nothing", () => {
  assert.deepEqual(f.place("/r6"), { page: "home" });
  assert.deepEqual(f.place("/r6/pc/Nordwind"), { page: "player", platform: "pc", name: "Nordwind", tab: "" });
  assert.deepEqual(f.place("/r6/xbox/Rook%201/played-with"), { page: "player", platform: "xbox", name: "Rook 1", tab: "played-with" });
  assert.deepEqual(f.place(`/r6/match/${id(7)}`), { page: "match", id: id(7) });
  for (const bad of ["/r6/steam/Nordwind", "/r6/pc", "/r6/pc/Nordwind/secrets", "/r6/pc/%3Cb%3E", "/r6/pc/%E0%A4%A", "/r6/match/7", "/r6/constructor/x", "/r6/pc/Nordwind/constructor", "/r6/leaderboards/2"]) assert.equal(f.place(bad), null, bad);
  assert.equal(f.playerPath({ platform: "xbox", username: "Rook 1" }, "maps"), "/r6/xbox/Rook%201/maps");
});

async function opened(path, method = "GET") {
  const w = world(), asked = [];
  w.env.ASSETS.fetch = async (u) => (asked.push(new URL(u.url || u).pathname), new Response(PAGE, { headers: { "content-type": "text/html" } }));
  const { default: worker } = await import("../index.js"), got = await worker.fetch(new Request(`https://padloom.app${path}`, { method }), w.env, { waitUntil() {} });
  return { got, html: await got.text(), asked, w };
}

test("a player's address gives the page with their name on it, and looks nothing up", async () => {
  const { got, html, asked } = await opened("/r6/pc/Nordwind/operators?season=all");
  assert.equal(got.status, 200);
  assert.deepEqual(asked, ["/r6"]);
  assert.match(html, /<title>Nordwind: operators, Rainbow Six Siege stats<\/title>/);
  assert.match(html, /property="og:title" content="Nordwind: operators, Rainbow Six Siege stats"/);
  assert.match(html, /property="og:url" content="https:\/\/padloom\.app\/r6\/pc\/Nordwind\/operators"/);
  assert.equal(got.headers.get("x-robots-tag"), "noindex");
  assert.equal(got.headers.get("content-type"), "text/html; charset=utf-8");
});

test("the leaderboards may be found by search engines, and what isn't there is a 404", async () => {
  assert.equal((await opened("/r6/leaderboards")).got.headers.get("x-robots-tag"), null);
  const { got, html } = await opened("/r6/pc/%3Cscript%3Ealert(1)%3C%2Fscript%3E");
  assert.equal(got.status, 404);
  assert.ok(!html.includes("alert(1)"));
  const head = await opened("/r6/pc/Nordwind", "HEAD");
  assert.deepEqual([head.got.status, head.html], [200, ""]);
});

test("the page keeps to its own rules: no scripts or styles written into it, stats.cc named and linked", () => {
  assert.match(PAGE, /http-equiv="Content-Security-Policy"/);
  assert.ok(!/<script(?![^>]*\bsrc=)/.test(PAGE) && !/<style|\sstyle=|\son\w+=/.test(PAGE));
  assert.match(PAGE, /Powered by <a href="https:\/\/stats\.cc"/);
  for (const file of [...PAGE.matchAll(/(?:src|href)="(\/r6\/[^"]+\.(?:js|css))"/g)]) assert.ok(existsSync(new URL("site" + file[1], new URL("../../", import.meta.url))), file[1]);
});
