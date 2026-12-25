// The Siege players padloom.app knows by name, so a search in Padloom can be answered here
// instead of with one of its look-ups at stats.cc.
//
// Only who someone is gets kept: their id, platform, name and level. How they play is never kept
// here; that is asked of stats.cc once someone is chosen from the list.
//
// Players are learned from every answer stats.cc gives Padloom: searches, profiles, matches,
// encounters and leaderboards. Each is kept under their id, which stays the same when they change
// their name, so nobody is here twice and a new name takes the old one's place. An admin can also
// have pages of the ranked leaderboards read for players who aren't here yet (admin.js).
//
// A player stats.cc hasn't named again in NAMES_KEPT_HOURS (wrangler.jsonc) is forgotten. A part
// of a name that has been asked for is asked for again well before that, so new players and new
// names turn up: after a week, or after a day when nobody was found by it.

import { DurableObject } from "cloudflare:workers";
import { signed } from "./reports.js";

const HOUR = 3600e3, DAY = 24 * HOUR;
const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;
const SLUG = /^[a-z0-9-]{1,48}$/;

/** How little of a name is looked for. Ubisoft has no names shorter than this. */
export const LEAST = 3;
/** The most players in one answer. Padloom takes fewer than this to mean that there are no others. */
export const MOST = 10;
/** How many stats.cc is asked for at once. It is one look-up however many that is. */
export const AT_ONCE = 100;
/** With no more letters than this typed, ten names that fit are enough: there are more letters to come. */
const FEW_LETTERS = 4;
/** Cloudflare's free plan writes 100,000 rows a day, for the reports too. Past this many nobody new is learned until tomorrow. */
const WRITES_PER_DAY = 40_000;
/** What the ranked leaderboards are read by for new players, one after the other. Each names other players, 10,000 at most. */
const BOARDS = ["rp", "kills", "wins", "deaths", "losses", "abandons"];
/** Comes after anything a name can go on with. */
const LAST = "\u{10FFFF}";
/** How long an answer to a part of a name holds, and one that found nobody. */
const HOLDS = 7 * DAY, HOLDS_EMPTY = DAY;

const keyOf = (name) => name.toLowerCase();
const today = (now) => new Date(now).toISOString().slice(0, 10);

/** Everyone an answer of stats.cc's names, once each. Someone who is hidden is only a stand-in there, so they are left out. */
export function people(answer) {
  const found = new Map();
  const look = (o, deep) => {
    if (!o || typeof o !== "object" || deep > 12) return;
    if (!Array.isArray(o) && typeof o.username === "string" && UUID.test(o.id) && UUID.test(o.user_id) && SLUG.test(o.platform) && o.hidden !== true) {
      const name = o.username.trim();
      if (name && name.length <= 64) found.set(o.id.toLowerCase(), { id: o.id.toLowerCase(), user_id: o.user_id.toLowerCase(), platform: o.platform, name, level: Math.max(0, Math.trunc(Number(o.level)) || 0) });
    }
    for (const inside of Object.values(o)) look(inside, deep + 1);
  };
  look(answer, 0);
  return [...found.values()];
}

/** Whoever is called exactly what was typed first, and the rest as they came. */
export const closest = (all, part) => [...all.filter((p) => keyOf(p.name) === part), ...all.filter((p) => keyOf(p.name) !== part)].slice(0, MOST);

/** The players as Padloom reads them from stats.cc, with their names and levels and nothing about their play. */
export function listed(hits, everyone) {
  const list = hits.map((p) => ({ type: "username", profile: { id: p.id, user_id: p.user_id, platform: p.platform, username: p.name, level: p.level } }));
  // Where there may be others, empty places say so. Every Padloom passes over them, and asks again as more is typed.
  while (!everyone && list.length < MOST) list.push({});
  return list;
}

/** Where the players are kept. There is one of these. */
export class Players extends DurableObject {
  constructor(ctx, env) {
    super(ctx, env);
    this.sql = ctx.storage.sql;
    const kept = (Number(env.NAMES_KEPT_HOURS) || 24) * HOUR;
    // What has run out is cleared away this often. It stops counting twice that much sooner, since
    // Cloudflare and Padloom may still hold an answer it is in for a little while.
    this.sweep = kept / 24;
    this.lasts = kept - 2 * this.sweep;
    // How long someone goes without being written down as seen again.
    this.again = this.lasts / 8;
    this.holds = Math.min(this.lasts, HOLDS);
    this.sql.exec(`CREATE TABLE IF NOT EXISTS players (
      id TEXT PRIMARY KEY, user_id TEXT NOT NULL, platform TEXT NOT NULL, name TEXT NOT NULL, key TEXT NOT NULL, level INTEGER NOT NULL, seen INTEGER NOT NULL) WITHOUT ROWID`);
    this.sql.exec("CREATE INDEX IF NOT EXISTS players_by_name ON players (platform, key)");
    // The parts of names stats.cc was asked for, and whether it named everyone they fit.
    this.sql.exec("CREATE TABLE IF NOT EXISTS asked (platform TEXT NOT NULL, part TEXT NOT NULL, everyone INTEGER NOT NULL, at INTEGER NOT NULL, PRIMARY KEY (platform, part)) WITHOUT ROWID");
    // Players who asked not to be kept: only their ids, so they aren't learned again.
    this.sql.exec("CREATE TABLE IF NOT EXISTS removed (id TEXT PRIMARY KEY, at INTEGER NOT NULL) WITHOUT ROWID");
    // Some of those aren't to be shown by Padloom at all.
    if (!this.sql.exec("SELECT 1 FROM pragma_table_info('removed') WHERE name = 'hidden'").toArray().length) this.sql.exec("ALTER TABLE removed ADD COLUMN hidden INTEGER NOT NULL DEFAULT 0");
    // How far the leaderboards have been read for new players, for PC and for consoles.
    this.sql.exec("CREATE TABLE IF NOT EXISTS walks (family TEXT PRIMARY KEY, board INTEGER NOT NULL, page INTEGER NOT NULL) WITHOUT ROWID");
    // Each day's searches answered here and by stats.cc, and the rows written.
    this.sql.exec("CREATE TABLE IF NOT EXISTS days (day TEXT PRIMARY KEY, here INTEGER NOT NULL DEFAULT 0, asked INTEGER NOT NULL DEFAULT 0, writes INTEGER NOT NULL DEFAULT 0) WITHOUT ROWID");
  }

  tally(what, by = 1) {
    this.sql.exec(`INSERT INTO days (day, ${what}) VALUES (?, ?) ON CONFLICT (day) DO UPDATE SET ${what} = ${what} + excluded.${what}`, today(Date.now()), by);
  }

  /** The players whose names begin with `part`, whether that is all of them, and whether it is enough not to ask stats.cc. */
  find(platform, part) {
    const now = Date.now(), since = now - this.lasts;
    const hits = this.sql.exec("SELECT id, user_id, platform, name, key, level, seen FROM players WHERE platform = ? AND key >= ? AND key < ? AND seen >= ? ORDER BY key = ? DESC, level DESC, key LIMIT ?",
      platform, part, part + LAST, since, part, MOST).toArray();
    // Whoever fits this part also fits any shorter beginning of it.
    const parts = [];
    for (let n = LEAST; n <= part.length; n++) parts.push(part.slice(0, n));
    const asked = this.sql.exec("SELECT part, everyone FROM asked WHERE platform = ? AND at >= ? AND part IN (SELECT value FROM json_each(?))", platform, now - (hits.length ? this.holds : Math.min(this.holds, HOLDS_EMPTY)), JSON.stringify(parts)).toArray();
    const everyone = asked.some((a) => a.everyone);
    const enough = everyone || asked.some((a) => a.part === part) || hits[0]?.key === part || (hits.length >= MOST && part.length <= FEW_LETTERS);
    if (enough) this.tally("here");
    return { hits, everyone, enough };
  }

  /**
   * Takes in the players of an answer that has just come from stats.cc. `asked` is the search it
   * answers, if it was one: { platform, part, everyone }. Gives back those that may be shown.
   */
  async learn(all, asked = null) {
    const now = Date.now(), ids = JSON.stringify(all.map((p) => p.id));
    const removed = new Set(this.sql.exec("SELECT id FROM removed WHERE id IN (SELECT value FROM json_each(?))", ids).toArray().map((r) => r.id));
    all = all.filter((p) => !removed.has(p.id));
    if (asked) this.tally("asked");
    const [day] = this.sql.exec("SELECT writes FROM days WHERE day = ?", today(now)).toArray();
    if ((day?.writes || 0) < WRITES_PER_DAY) {
      this.ctx.storage.transactionSync(() => this.keep(all, asked, now));
      if ((await this.ctx.storage.getAlarm()) === null) await this.ctx.storage.setAlarm(now + this.sweep);
    }
    return all;
  }

  keep(all, asked, now) {
    let writes = 0;
    const write = (...what) => { writes += this.sql.exec(...what).rowsWritten; };
    const ids = JSON.stringify(all.map((p) => p.id));
    const here = new Map(this.sql.exec("SELECT id, user_id, platform, name, level, seen FROM players WHERE id IN (SELECT value FROM json_each(?))", ids).toArray().map((r) => [r.id, r]));
    let oldest = now;
    for (const p of all) {
      const was = here.get(p.id), same = was && was.name === p.name && was.platform === p.platform && was.user_id === p.user_id;
      if (same && was.level === p.level && now - was.seen < this.again) {
        oldest = Math.min(oldest, was.seen);
        continue;
      }
      if (same) {
        write("UPDATE players SET seen = ?, level = ? WHERE id = ?", now, p.level, p.id);
        continue;
      }
      write(`INSERT INTO players (id, user_id, platform, name, key, level, seen) VALUES (?, ?, ?, ?, ?, ?, ?)
        ON CONFLICT (id) DO UPDATE SET user_id = excluded.user_id, platform = excluded.platform, name = excluded.name, key = excluded.key, level = excluded.level, seen = excluded.seen`,
        p.id, p.user_id, p.platform, p.name, keyOf(p.name), p.level, now);
      // Two people can't have one name, so whoever had it before has another by now.
      write("DELETE FROM players WHERE platform = ? AND key = ? AND id NOT IN (SELECT value FROM json_each(?))", p.platform, keyOf(p.name), ids);
    }
    if (asked) {
      // Anyone here who fits but wasn't named has changed their name or is hidden now.
      if (asked.everyone) write("DELETE FROM players WHERE platform = ? AND key >= ? AND key < ? AND id NOT IN (SELECT value FROM json_each(?))", asked.platform, asked.part, asked.part + LAST, ids);
      // It holds for as long as every one of its players is here.
      write("INSERT INTO asked (platform, part, everyone, at) VALUES (?, ?, ?, ?) ON CONFLICT (platform, part) DO UPDATE SET everyone = excluded.everyone, at = excluded.at", asked.platform, asked.part, asked.everyone ? 1 : 0, Math.min(now, oldest + this.lasts - this.holds));
    }
    if (writes) this.tally("writes", writes);
  }

  /** The page of a leaderboard to read next for new players. */
  place(family) {
    const { board, page } = this.sql.exec("SELECT board, page FROM walks WHERE family = ?", family).toArray()[0] || { board: 0, page: 1 };
    return { family, board, stat: BOARDS[board], page };
  }

  /** Turns to the next page after `at`, or to the next leaderboard where that was the last of its `pages`. */
  turn(at, pages) {
    const now = this.place(at.family);
    // Someone else may have turned it already.
    if (now.board !== at.board || now.page !== at.page) return;
    const [board, page] = at.page < pages ? [at.board, at.page + 1] : [(at.board + 1) % BOARDS.length, 1];
    this.sql.exec("INSERT INTO walks (family, board, page) VALUES (?, ?, ?) ON CONFLICT (family) DO UPDATE SET board = excluded.board, page = excluded.page", at.family, board, page);
  }

  /** Takes in a page of a leaderboard. Says how many of its players weren't here before, and whether today's writes are used up. */
  async gather(all) {
    const ids = JSON.stringify(all.map((p) => p.id));
    const here = () => this.sql.exec("SELECT COUNT(*) AS n FROM players WHERE id IN (SELECT value FROM json_each(?))", ids).one().n;
    const before = here();
    await this.learn(all);
    const [day] = this.sql.exec("SELECT writes FROM days WHERE day = ?", today(Date.now())).toArray();
    return { added: here() - before, full: (day?.writes || 0) >= WRITES_PER_DAY };
  }

  /** stats.cc doesn't know this player any more, by their id or by their name. */
  gone(who) {
    if (who.id) this.sql.exec("DELETE FROM players WHERE id = ?", who.id);
    else this.sql.exec("DELETE FROM players WHERE platform = ? AND key = ?", who.platform, keyOf(who.name));
  }

  /** Clears away what has run out. */
  async alarm() {
    const now = Date.now();
    this.sql.exec("DELETE FROM players WHERE seen < ?", now - this.lasts);
    this.sql.exec("DELETE FROM asked WHERE at < ?", now - this.holds);
    this.sql.exec("DELETE FROM days WHERE day < ?", today(now - 60 * DAY));
    const { any } = this.sql.exec("SELECT EXISTS (SELECT 1 FROM players) OR EXISTS (SELECT 1 FROM asked) AS any").one();
    if (any) await this.ctx.storage.setAlarm(now + this.sweep);
  }

  count(what) {
    return this.sql.exec(`SELECT COUNT(*) AS n FROM ${what}`).one().n;
  }

  about() {
    return { players: this.count("players"), parts: this.count("asked"), removed: this.count("removed"), hours: (this.lasts + 2 * this.sweep) / HOUR, days: this.sql.exec("SELECT * FROM days ORDER BY day DESC LIMIT 14").toArray() };
  }

  /** Keeps a player out from now on, or lets them back in. Someone hidden isn't shown by Padloom at all. */
  remove(id, out, hidden = false) {
    if (out) {
      this.sql.exec("INSERT INTO removed (id, at, hidden) VALUES (?, ?, ?) ON CONFLICT (id) DO UPDATE SET hidden = excluded.hidden", id, Date.now(), hidden ? 1 : 0);
      this.gone({ id });
    } else {
      this.sql.exec("DELETE FROM removed WHERE id = ?", id);
      // Searches answered while they were out don't have them, so those are asked again.
      this.sql.exec("DELETE FROM asked");
    }
  }

  /** Which of these players are kept out, each with whether they are hidden too. */
  out(ids) {
    return Object.fromEntries(this.sql.exec("SELECT id, hidden FROM removed WHERE id IN (SELECT value FROM json_each(?))", JSON.stringify(ids)).toArray().map((r) => [r.id, Boolean(r.hidden)]));
  }

  hidden() {
    return this.sql.exec("SELECT id FROM removed WHERE hidden = 1").toArray().map((r) => r.id);
  }
}

let shut = { at: 0, ids: new Set() };

/** The ids of the players Padloom doesn't show. Asked for at most once a minute, since every profile goes by it. */
export async function hidden(env) {
  if (Date.now() - shut.at > 60e3) {
    // When they can't be had, the last ones known still count.
    try { shut = { at: Date.now(), ids: new Set(await players(env).hidden()) }; } catch { shut.at = Date.now(); }
  }
  return shut.ids;
}

/** After a change to who is hidden, so it counts at once here. */
export const recheck = () => { shut.at = 0; };

export const players = (env) => env.PLAYERS.get(env.PLAYERS.idFromName("players"));

/** Answers /api/players for Padloom's maker (tools/players.mjs), signed as reading the reports is. Null for anyone else. */
export async function manage(request, env, url) {
  const body = request.method === "POST" ? await request.text() : "";
  if (!(await signed(request, url, body, env.REPORTS_READER))) return null;
  if (request.method === "GET" && url.pathname === "/api/players") return players(env).about();
  if (request.method !== "POST" || url.pathname !== "/api/players/remove") return null;
  let ask = {};
  try { ask = JSON.parse(body); } catch {}
  if (!UUID.test(ask.id)) return { ok: false };
  await players(env).remove(ask.id.toLowerCase(), ask.out !== false);
  return { ok: true };
}
