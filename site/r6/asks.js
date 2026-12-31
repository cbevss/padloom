// Asks padloom.app for what stats.cc knows. The server keeps every answer for a while, and so
// does this page, so going back and forth asks nothing twice.

const KEPT = new Map(), MOST = 80, MINUTE = 60000;

/** Something that couldn't be answered, in words for whoever is looking. */
export class Trouble extends Error {
  constructor(status, kind) {
    super(said(status, kind));
    Object.assign(this, { status, kind });
  }
}

function said(status, kind) {
  if (kind === "unknown_profile") return "stats.cc doesn't know that player on that platform.";
  if (kind === "profile_not_allowed") return "That player can't be looked up.";
  if (kind === "quota_exceeded") return "Padloom has used up its look-ups for now. They come back by themselves, so try again later.";
  if (status === 429) return "That was a lot of look-ups in a short time. Try again in a minute.";
  if (kind === "incomplete_leaderboard") return "stats.cc is still working this leaderboard out. Try again in a few minutes.";
  if (status === 404) return "stats.cc has nothing for that.";
  if (status === 0) return "Couldn't reach padloom.app. Check your internet connection.";
  return "stats.cc couldn't answer just now. Try again in a moment.";
}

async function fetched(path) {
  let got, body = null;
  try { got = await fetch("/api/r6" + path, { headers: { accept: "application/json" }, signal: AbortSignal.timeout(25000) }); } catch { throw new Trouble(0, ""); }
  try { body = await got.json(); } catch {}
  if (!got.ok || body === null) throw new Trouble(got.ok ? 502 : got.status, body?.kind || "");
  return body;
}

/** An answer, from this page's own memory while it is fresh. One that went wrong is asked for again. */
export function ask(path, minutes = 5) {
  const have = KEPT.get(path);
  if (have && Date.now() - have.at < minutes * MINUTE) return have.answer;
  const answer = fetched(path);
  KEPT.delete(path);
  KEPT.set(path, { at: Date.now(), answer });
  if (KEPT.size > MOST) KEPT.delete(KEPT.keys().next().value);
  answer.catch(() => KEPT.get(path)?.answer === answer && KEPT.delete(path));
  return answer;
}
/** Forgets what is kept about somebody, so that it is asked for anew. */
export const forget = (...words) => [...KEPT.keys()].filter((k) => words.some((w) => w && k.toLowerCase().includes(w.toLowerCase()))).forEach((k) => KEPT.delete(k));

const query = (of) => { const q = new URLSearchParams(Object.entries(of).filter(([, v]) => v !== null && v !== undefined && v !== "")).toString(); return q ? `?${q}` : ""; };

/** The game's own lists: seasons, ranks, operators, maps and so on. */
export const config = () => ask("/config", 24 * 60);
export const profile = ({ platform, name }) => ask(`/profile/${platform}/${encodeURIComponent(name)}`);
export const search = (platform, username) => ask(`/search${query({ username, platform })}`, 10);
export const operators = (id, of) => ask(`/profile/${id}/operators${query(of)}`, 10);
export const maps = (id, of) => ask(`/profile/${id}/maps${query(of)}`, 10);
export const MATCHES = 20;
export const matches = (id, of) => ask(`/profile/${id}/matches${query({ ...of, limit: MATCHES })}`, 3);
export const sessions = (id, playlist) => ask(`/profile/${id}/sessions${query({ playlist })}`);
export const encounters = (id, type, of) => ask(`/profile/${id}/encounters${query({ type, ...of, limit: 40 })}`, 30);
export const match = (id) => ask(`/match/${id}`, 60);
export const crowd = (platform, playlist, season) => ask(`/distribution/ranks${query({ platform: platform === "pc" ? "pc" : "console", playlist, season })}`, 60);
export const PER_PAGE = 100;
export const board = ({ mode, ...of }) => ask(`/leaderboard/${mode === "ranked" ? "ranked" : `playlists/${mode}`}${query({ ...of, per_page: PER_PAGE })}`, 30);

// ---- what this browser remembers: who was looked up, and who has a star ----

const read = (key) => { try { const list = JSON.parse(localStorage.getItem(key)); return Array.isArray(list) ? list.filter((p) => p && typeof p.username === "string" && typeof p.platform === "string") : []; } catch { return []; } };
const write = (key, list) => { try { localStorage.setItem(key, JSON.stringify(list)); } catch {} };
const brief = ({ id, user_id, platform, username }) => ({ id, user_id, platform, username });
const RECENT = "r6-recent", STARRED = "r6-starred", PLATFORM = "r6-platform";

export const recent = () => read(RECENT);
export const starred = () => read(STARRED);
export const isStarred = (p) => starred().some((s) => s.id === p.id);
export const seen = (p) => write(RECENT, [brief(p), ...recent().filter((r) => r.id !== p.id)].slice(0, 8));
export const unseen = (p) => write(RECENT, recent().filter((r) => r.id !== p.id));
/** Gives somebody a star or takes it away, and says which it was. */
export function star(p) {
  const had = isStarred(p), others = starred().filter((s) => s.id !== p.id);
  write(STARRED, had ? others : [brief(p), ...others].slice(0, 60));
  return !had;
}
/** Somebody with a star may have a new name since. */
export const renamed = (p) => { const list = starred(), at = list.findIndex((s) => s.id === p.id); if (at >= 0 && list[at].username !== p.username) write(STARRED, list.with(at, brief(p))); };
export const lastPlatform = () => { try { return localStorage.getItem(PLATFORM) || "pc"; } catch { return "pc"; } };
export const usePlatform = (p) => { try { localStorage.setItem(PLATFORM, p); } catch {} };
