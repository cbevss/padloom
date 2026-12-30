// Who is using Padloom right now in one match, so players in it can see which of them do.
//
// Padloom says so every fifteen seconds while it is in a match, whether or not its user has an account.
// Without one it goes by a random text of its own, a new one each time it starts. Nothing proves then
// that a player is who they say. But one somebody has claimed (claims.js) is only shown when it is the
// owner who says so, and one who asked to be left out of Padloom (players.js) never is.
//
// Whoever asks says who is in their lobby, and is told about those players and nobody else. The match's
// id is no proof of being in it, since a scoreboard shows it. So they also say which of its players they
// are, which can't be one that somebody else has claimed, and are told only of those who have that very
// player in their own lobby.
//
// All that is kept is a profile and its lobby, the hash of the session or text it came from and when, and only in memory.
// That is enough: a record holds for 45 seconds, so if this object is ever restarted, the next beats
// put back everyone who is still there within fifteen. Nothing is left behind once a match is over.

import { DurableObject } from "cloudflare:workers";
import { accounts, allowed, hashed, inMatch, sessionOf } from "./accounts.js";
import { answer, fail, sent } from "./claims.js";
import { uuid } from "./links.js";
import { hidden } from "./players.js";

const SECOND = 1000;
/** How often Padloom is to say it is still there, and how long that holds. */
const EVERY = 15 * SECOND, LASTS = 45 * SECOND;
/** How old an answer about a session and its claims may be when a beat comes, and how old before nobody is shown by it any more. */
const ASK_AFTER = 45 * SECOND, TRUSTED = 60 * SECOND;
const LOBBY = 10;
/** The most without an account that are kept for one match, so that nobody can fill it up. */
const LOOSE = 40;

/** There is one of these for each match, named after it. */
export class Presence extends DurableObject {
  constructor(ctx, env) {
    super(ctx, env);
    // By session: the last beat, the lobby, the profile that is shown, and what the accounts said of its claims and when.
    this.sessions = new Map();
    this.timer = null;
  }

  /**
   * A sign of life. `own` is whose, or null, and `share` whether it is to be shown. `loose` is for one without
   * an account, whose `session` is only a name for it here. Gives back null once the session has ended.
   */
  async beat(session, match, own, share, ids, loose = false) {
    const now = Date.now(), profile = share ? own : null, mine = this.sessions.get(session) || { turn: 0, beat: 0, profile: null, wanted: null, held: {}, checked: 0, lobby: new Set(), loose };
    if (loose && !this.sessions.has(session)) this.room();
    this.sessions.set(session, mine);
    const turn = ++mine.turn;
    mine.beat = now;
    mine.lobby = new Set(ids);
    // Turning it off, or being someone else, counts at once.
    if (mine.profile !== profile) mine.profile = null;
    const wanted = `${own} ${share}`;
    if (now - mine.checked >= ASK_AFTER || mine.wanted !== wanted) {
      const held = loose ? (own && (await accounts(this.env).claimed(own)) ? { [own]: "taken" } : {}) : await accounts(this.env).holds(session, match, own, share);
      if (!held) {
        this.gone(session);
        return null;
      }
      Object.assign(mine, { held, checked: now, wanted });
    }
    const state = own && mine.held[own];
    // They may have left while that was asked, or have said something newer.
    const last = this.sessions.get(session) === mine && mine.turn === turn;
    if (last) mine.profile = state === "taken" ? null : profile;
    this.sweep();
    this.hold();
    const here = own && state !== "taken" ? this.here(own) : new Set();
    return { here: ids.filter((id) => here.has(id)), sharing: last && mine.profile !== null, why: share && state === "taken" ? "unclaimed" : null };
  }

  /** Makes room for one more without an account: the one not heard of for the longest goes. */
  room() {
    const all = [...this.sessions].filter(([, s]) => s.loose);
    if (all.length >= LOOSE) this.gone(all.reduce((a, b) => (b[1].beat < a[1].beat ? b : a))[0]);
  }

  /** Who is shown to the owner of a profile. */
  here(own) {
    const now = Date.now();
    return new Set([...this.sessions.values()].filter((s) => s.profile && s.lobby.has(own) && now - s.beat < LASTS && now - s.checked < TRUSTED).map((s) => s.profile));
  }

  /** Someone leaves the match but stays signed in. The accounts needn't know any more where they are shown. */
  async leave(session, match, loose = false) {
    this.gone(session);
    if (!loose) await accounts(this.env).holds(session, match, null);
  }

  /** The accounts say this when a session or its claim has ended. */
  gone(session) {
    this.sessions.delete(session);
  }

  sweep() {
    const now = Date.now();
    for (const [session, s] of this.sessions) if (now - s.beat >= LASTS) this.sessions.delete(session);
  }

  /**
   * Cloudflare clears an object out of memory after ten seconds with nothing to do, which is before
   * the next beat. It doesn't while a timer is running, so there is one for as long as there are two
   * who could see each other. Someone alone isn't waited for, since that time is counted and there is
   * only so much of it in a day: at worst, the next to join sees them one beat later.
   */
  hold() {
    if (this.timer !== null || this.sessions.size < 2) return;
    this.timer = setTimeout(() => {
      this.timer = null;
      this.sweep();
      this.hold();
    }, LASTS);
  }
}

/** What Padloom calls itself without an account. */
const RUN = /^[A-Za-z0-9_-]{43}$/;

/** Answers /api/presence, where Padloom says it is in a match, and /api/presence/leave. */
export async function presence(request, env, url) {
  if (!(await allowed(env.BEATS, request))) return fail("limited");
  const leaves = url.pathname === "/api/presence/leave";
  if (request.method !== "POST" || (!leaves && url.pathname !== "/api/presence")) return fail("not_found");
  const told = await sent(request, leaves ? ["match", "run"] : ["match", "profile", "ids", "share", "run"]), match = uuid(told?.match);
  // Somebody whose session isn't good any more is told so, and not taken for one without an account.
  const loose = !request.headers.has("authorization") && typeof told?.run === "string" && RUN.test(told.run);
  const session = loose ? `run:${await hashed(told.run)}` : await sessionOf(request);
  if (!session) return fail("signin");
  if (!match) return fail("bad");
  try {
    if (leaves) {
      await inMatch(env, match).leave(session, match, loose);
      return answer({});
    }
    const { profile = null, share } = told, ids = Array.isArray(told.ids) && told.ids.length <= LOBBY ? [...new Set(told.ids.map(uuid))] : [null], own = profile === null ? null : uuid(profile);
    // Whoever it is about has to be in the lobby too.
    if (typeof share !== "boolean" || ids.includes(null) || (profile !== null && !ids.includes(own))) return fail("bad");
    // Nor is it told to anyone of a player who asked Padloom not to show them.
    const shown = share && own !== null && !(await hidden(env)).has(own);
    const said = await inMatch(env, match).beat(session, match, own, shown, ids, loose);
    if (!said) return fail("signin");
    return answer({ here: said.here, every: EVERY / SECOND, lasts: LASTS / SECOND, sharing: said.sharing, ...(said.why ? { why: said.why } : {}) });
  } catch (e) {
    console.log("A match couldn't be told:", e?.message);
    return fail("provider");
  }
}
