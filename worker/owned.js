// Who owns which Siege profile in Padloom, and what is noted on the way there. claims.js says how a
// profile is claimed. This is a part of the accounts' store (accounts.js): an account and what it
// owns are in one database, so deleting the account deletes all of it.
//
// A claim is on a Ubisoft account and takes in every Siege profile that account has. The Ubisoft
// account is the table's key, so whatever happens at the same moment, it has one owner at most.
//
// Everything here is done for `who`, an account whose session accounts.js has just looked at.

const MINUTE = 60e3, HOUR = 60 * MINUTE;
/** How long what Discord said of someone's connections holds, and a claim under way. */
export const CHECK_LIVES = 10 * MINUTE;
/** How long ago someone may have signed in to give up a profile. */
const FRESH = 10 * MINUTE;
/** No match goes on for longer than this. */
const MATCH_LIVES = 3 * HOUR;
/** How long someone has to send a friend request. It is short, so that nobody waits for one that someone else might send. */
const ASK_LIVES = 15 * MINUTE;
/** How often one person may ask for the same Ubisoft account in a day, so that nobody can hold on to one that isn't theirs. */
const ASKS_EACH = 6, DAY = 24 * HOUR;
/** The most rows of the log, and the most disputes that wait to be read: from everyone, and from one account. */
const NOTED_MOST = 5000, DISPUTES_MOST = 500, DISPUTES_EACH = 5;
/** What shows for certain that a claim doesn't hold any more. With anything else, it couldn't be told. */
const CERTAIN = ["mismatch", "no_connection", "unverified", "revoked"];

export class Owned {
  constructor(storage) {
    this.storage = storage;
    this.sql = storage.sql;
    this.sql.exec(`CREATE TABLE IF NOT EXISTS claims (
      ubisoft TEXT PRIMARY KEY, account TEXT NOT NULL, profile TEXT NOT NULL, name TEXT NOT NULL, platform TEXT NOT NULL, method TEXT NOT NULL, status TEXT NOT NULL,
      claimed INTEGER NOT NULL, verified INTEGER NOT NULL, checked INTEGER NOT NULL, main INTEGER NOT NULL DEFAULT 0, accent TEXT, banner TEXT, hidden INTEGER NOT NULL DEFAULT 0) WITHOUT ROWID`);
    this.sql.exec("CREATE INDEX IF NOT EXISTS claims_by_account ON claims (account)");
    // The Siege profiles each claimed Ubisoft account has.
    this.sql.exec("CREATE TABLE IF NOT EXISTS claim_profiles (id TEXT PRIMARY KEY, ubisoft TEXT NOT NULL, platform TEXT NOT NULL, name TEXT NOT NULL) WITHOUT ROWID");
    this.sql.exec("CREATE INDEX IF NOT EXISTS claim_profiles_by_ubisoft ON claim_profiles (ubisoft)");
    // What Discord said of someone's PlayStation and Xbox accounts, for the session they signed in to.
    this.sql.exec("CREATE TABLE IF NOT EXISTS connections (session TEXT PRIMARY KEY, state TEXT NOT NULL, list TEXT NOT NULL, until INTEGER NOT NULL) WITHOUT ROWID");
    // Claims under way. `method` is how it was proven, once it was.
    this.sql.exec("CREATE TABLE IF NOT EXISTS verifications (hash TEXT PRIMARY KEY, account TEXT NOT NULL, session TEXT NOT NULL, ubisoft TEXT NOT NULL, profile TEXT NOT NULL, method TEXT, until INTEGER NOT NULL) WITHOUT ROWID");
    // Who has said that a friend request comes from which Ubisoft account, and the name it goes by there.
    // One person at a time can say so of an account. `friend` is the name of Padloom's own. `state` is
    // "old" while there is still a request from before, then "waiting", and "here" once it has come.
    // `host` is the id of Padloom's own: a request to another one says nothing. `contested` is set when
    // somebody else asked for the same meanwhile, since then a request could be from either.
    this.sql.exec("CREATE TABLE IF NOT EXISTS asks (ubisoft TEXT PRIMARY KEY, account TEXT NOT NULL, profile TEXT NOT NULL, name TEXT NOT NULL, friend TEXT NOT NULL, host TEXT NOT NULL, state TEXT NOT NULL, contested INTEGER NOT NULL DEFAULT 0, at INTEGER NOT NULL, until INTEGER NOT NULL) WITHOUT ROWID");
    // The match a session is shown in (presence.js), so it can be taken out of there when it ends.
    this.sql.exec("CREATE TABLE IF NOT EXISTS playing (session TEXT PRIMARY KEY, profile TEXT NOT NULL, game TEXT NOT NULL, at INTEGER NOT NULL) WITHOUT ROWID");
    this.sql.exec("CREATE TABLE IF NOT EXISTS disputes (id INTEGER PRIMARY KEY AUTOINCREMENT, at INTEGER NOT NULL, account TEXT NOT NULL, profile TEXT NOT NULL, note TEXT NOT NULL)");
    // The log: who did what to which Ubisoft account and what came of it. No names, and nothing Discord said.
    this.sql.exec("CREATE TABLE IF NOT EXISTS audit (n INTEGER PRIMARY KEY AUTOINCREMENT, at INTEGER NOT NULL, account TEXT NOT NULL, action TEXT NOT NULL, ubisoft TEXT NOT NULL, result TEXT NOT NULL)");
  }

  note(who, action, ubisoft, result) {
    const { n } = this.sql.exec("INSERT INTO audit (at, account, action, ubisoft, result) VALUES (?, ?, ?, ?, ?) RETURNING n", Date.now(), who, action, ubisoft, result).one();
    this.sql.exec("DELETE FROM audit WHERE n <= ?", n - NOTED_MOST);
  }

  tidy(now) {
    this.sql.exec("DELETE FROM connections WHERE until <= ?", now);
    this.sql.exec("DELETE FROM verifications WHERE until <= ?", now);
    this.sql.exec("DELETE FROM asks WHERE until <= ?", now);
    this.sql.exec("DELETE FROM playing WHERE at <= ?", now - MATCH_LIVES);
  }

  /** When the first of what doesn't last runs out, or null. */
  due() {
    return this.sql.exec("SELECT MIN(until) AS due FROM (SELECT until FROM connections UNION ALL SELECT until FROM verifications UNION ALL SELECT until FROM asks UNION ALL SELECT at + ? FROM playing)", MATCH_LIVES).one().due;
  }

  /** Drops what went with sessions that have ended, and gives the places where someone is shown who may no longer be. */
  ended() {
    this.sql.exec("DELETE FROM connections WHERE session NOT IN (SELECT hash FROM sessions)");
    this.sql.exec("DELETE FROM verifications WHERE session NOT IN (SELECT hash FROM sessions)");
    return this.sql.exec(`DELETE FROM playing WHERE NOT EXISTS (
      SELECT 1 FROM sessions JOIN claims ON claims.account = sessions.account JOIN claim_profiles ON claim_profiles.ubisoft = claims.ubisoft
      WHERE sessions.hash = playing.session AND claim_profiles.id = playing.profile AND claims.status = 'verified') RETURNING session, game`).toArray();
  }

  /** Forgets an account. In the log, only that something happened is left. */
  erase(who) {
    this.storage.transactionSync(() => {
      this.sql.exec("UPDATE audit SET ubisoft = '' WHERE ubisoft IN (SELECT ubisoft FROM claims WHERE account = ?)", who);
      this.sql.exec("DELETE FROM claim_profiles WHERE ubisoft IN (SELECT ubisoft FROM claims WHERE account = ?)", who);
      this.sql.exec("DELETE FROM claims WHERE account = ?", who);
      this.sql.exec("DELETE FROM verifications WHERE account = ?", who);
      this.sql.exec("DELETE FROM asks WHERE account = ?", who);
      this.sql.exec("DELETE FROM disputes WHERE account = ?", who);
      this.sql.exec("UPDATE audit SET account = '', ubisoft = '' WHERE account = ?", who);
    });
  }

  /** Keeps what Discord said for the session it was said for. */
  connect(session, said) {
    this.sql.exec("INSERT INTO connections (session, state, list, until) VALUES (?, ?, ?, ?)", session, said.state, JSON.stringify(said.list), said.until);
  }

  /** What Discord said in this session, stable ids and all, or null when that was too long ago or never. */
  connections(session) {
    const [c] = this.sql.exec("SELECT state, list, until FROM connections WHERE session = ? AND until > ?", session, Date.now()).toArray();
    return c ? { state: c.state, until: c.until, list: JSON.parse(c.list) } : null;
  }

  claim(ubisoft) {
    return this.sql.exec("SELECT * FROM claims WHERE ubisoft = ?", ubisoft).toArray()[0] || null;
  }

  /** A claim as its owner sees it. */
  told(c) {
    return {
      user: c.ubisoft, profile: c.profile, profiles: this.sql.exec("SELECT id, platform, name FROM claim_profiles WHERE ubisoft = ? ORDER BY platform, id", c.ubisoft).toArray(),
      name: c.name, platform: c.platform, method: c.method, status: c.status, claimed_at: c.claimed, verified_at: c.verified, checked_at: c.checked,
      main: Boolean(c.main), look: { accent: c.accent, banner: c.banner, hidden: Boolean(c.hidden) },
    };
  }

  list(who, session) {
    return { connections: this.connections(session), claims: this.sql.exec("SELECT * FROM claims WHERE account = ? ORDER BY main DESC, claimed, ubisoft", who).toArray().map((c) => this.told(c)), asked: this.asks("account = ?", who).map(({ account, ...a }) => a) };
  }

  /** The friend requests said to be on their way, the oldest first. */
  asks(where, ...values) {
    return this.sql.exec(`SELECT ubisoft AS user, account, profile, name, friend, state, at, until FROM asks WHERE until > ? AND ${where} ORDER BY at, ubisoft LIMIT 200`, Date.now(), ...values).toArray();
  }

  /** Notes that a friend request comes from the account of a claim under way, which that uses up. Each account has one such at a time. */
  ask(who, session, hash, target, name, friend, host, was) {
    return this.storage.transactionSync(() => {
      const open = this.open(who, session, hash), now = Date.now();
      if (open.error) return open;
      this.tidy(now);
      const { n } = this.sql.exec("SELECT COUNT(*) AS n FROM audit WHERE account = ? AND ubisoft = ? AND action = 'ask' AND result IN ('ok', 'busy') AND at > ?", who, target.user, now - DAY).one();
      const error = this.claim(target.user) ? "claimed" : n >= ASKS_EACH ? "tomorrow" : this.asks("ubisoft = ? AND account <> ?", target.user, who).length ? "busy" : null;
      this.note(who, "ask", target.user, error || "ok");
      // One that has come already was sent before anybody else asked.
      if (error === "busy") this.sql.exec("UPDATE asks SET contested = 1 WHERE ubisoft = ? AND state <> 'here'", target.user);
      if (error) return { error };
      this.sql.exec("DELETE FROM verifications WHERE hash = ?", hash);
      this.sql.exec("DELETE FROM asks WHERE account = ? OR ubisoft = ?", who, target.user);
      this.sql.exec("INSERT INTO asks (ubisoft, account, profile, name, friend, host, state, at, until) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)", target.user, who, target.profile, name, friend, host, was ? "old" : "waiting", now, now + ASK_LIVES);
      return this.asking(who, session, target.user);
    });
  }

  unask(who, session, user) {
    const gone = this.sql.exec("DELETE FROM asks WHERE ubisoft = ? AND account = ? RETURNING ubisoft", user, who).toArray().length === 1;
    if (gone) this.note(who, "unask", user, "ok");
    return gone ? {} : { error: "not_found" };
  }

  /** What someone waits for a friend request for, or that it has run out. The claim it made, when they weren't told of it. */
  asking(who, session, user) {
    const [a] = this.asks("account = ? AND ubisoft = ?", who, user);
    const made = !a && this.own(who, user);
    if (made) return { claim: this.told(made) };
    if (!a) return { error: "expired" };
    const { account, ...asked } = a;
    return { asked };
  }

  /**
   * Notes whether the friend request is there now, in the list of the account `host`. One from before
   * has to have gone before one counts. One that somebody else could have sent counts for nobody.
   */
  arrived(who, session, user, there, host) {
    if (this.sql.exec("DELETE FROM asks WHERE ubisoft = ? AND account = ? AND host <> ? RETURNING ubisoft", user, who, host).toArray().length) return { error: "expired" };
    const state = "CASE WHEN state = 'waiting' AND ? THEN 'here' WHEN state = 'old' AND NOT ? THEN 'waiting' ELSE state END";
    this.sql.exec(`UPDATE asks SET state = ${state} WHERE ubisoft = ? AND account = ?`, there ? 1 : 0, there ? 1 : 0, user, who);
    if (this.sql.exec("DELETE FROM asks WHERE ubisoft = ? AND account = ? AND state = 'here' AND contested = 1 RETURNING ubisoft", user, who).toArray().length) {
      this.note(who, "arrived", user, "contested");
      return { error: "contested" };
    }
    return this.asking(who, session, user);
  }

  /** Makes the claim that a friend request proved, for who waited for it and nobody else. */
  befriend(who, session, user, target) {
    return this.storage.transactionSync(() => {
      const { asked, claim } = this.asking(who, session, user);
      if (claim) return { claim };
      if (asked?.state !== "here" || target.user !== user) return { error: "expired" };
      this.sql.exec("DELETE FROM asks WHERE ubisoft = ?", user);
      const made = this.make(who, "ubisoft", target, Date.now());
      this.note(who, "confirm", user, made ? "ok" : "claimed");
      return made ? { claim: this.told(this.claim(user)) } : { error: "claimed" };
    });
  }

  /** Starts a claim on the Ubisoft account of `target`. There is one at a time for each session: an earlier one is dropped. */
  begin(who, session, hash, target) {
    const now = Date.now(), until = now + CHECK_LIVES, owner = this.claim(target.user)?.account;
    this.tidy(now);
    this.sql.exec("DELETE FROM verifications WHERE session = ?", session);
    this.sql.exec("INSERT INTO verifications (hash, account, session, ubisoft, profile, until) VALUES (?, ?, ?, ?, ?, ?)", hash, who, session, target.user, target.profile, until);
    this.note(who, "begin", target.user, "ok");
    return { until, claimed: !owner ? null : owner === who ? "you" : "other", connections: this.connections(session), asked: this.asking(who, session, target.user).asked || null };
  }

  /** A claim under way. One that has run out, was used, or is someone else's is all the same: there is none. */
  open(who, session, hash) {
    const [v] = this.sql.exec("SELECT ubisoft, profile, method FROM verifications WHERE hash = ? AND account = ? AND session = ? AND until > ?", hash, who, session, Date.now()).toArray();
    return v ? { user: v.ubisoft, profile: v.profile, method: v.method, connections: this.connections(session) } : { error: "expired" };
  }

  /** Notes what came of checking a claim under way: how it was proven, or why it wasn't. */
  judged(who, session, hash, action, found) {
    const open = this.open(who, session, hash);
    if (open.error) return open;
    const owner = this.claim(open.user)?.account;
    if (found.method && owner && owner !== who) found = { error: "claimed" };
    // What was proven before still is when nobody could be asked. It is asked again before it counts.
    if (found.method || CERTAIN.includes(found.error)) this.sql.exec("UPDATE verifications SET method = ? WHERE hash = ?", found.method || null, hash);
    this.note(who, action, open.user, found.error || "ok");
    return found;
  }

  /** Makes the claim, all of it or none. Whatever comes of it, the claim under way is used up. */
  commit(who, session, hash, method, target) {
    return this.storage.transactionSync(() => {
      const now = Date.now();
      const [v] = this.sql.exec("DELETE FROM verifications WHERE hash = ? AND account = ? AND session = ? AND method IS NOT NULL AND until > ? RETURNING ubisoft", hash, who, session, now).toArray();
      if (!v) return { error: "expired" };
      if (v.ubisoft !== target.user) {
        this.note(who, "confirm", v.ubisoft, "mismatch");
        return { error: "mismatch" };
      }
      const made = this.make(who, method, target, now);
      this.note(who, "confirm", target.user, made ? "ok" : "claimed");
      return made ? { claim: this.told(this.claim(target.user)) } : { error: "claimed" };
    });
  }

  /** Writes a claim that was proven, and says whether it is theirs now. */
  make(who, method, target, now) {
    // The key decides whose it is: nothing is written, and nothing comes back, when it is someone else's.
    const made = this.sql.exec(`INSERT INTO claims (ubisoft, account, profile, name, platform, method, status, claimed, verified, checked, main)
      VALUES (?, ?, ?, ?, ?, ?, 'verified', ?, ?, ?, NOT EXISTS (SELECT 1 FROM claims WHERE account = ? AND main = 1))
      ON CONFLICT (ubisoft) DO UPDATE SET profile = excluded.profile, name = excluded.name, platform = excluded.platform, method = excluded.method,
        status = excluded.status, verified = excluded.verified, checked = excluded.checked WHERE claims.account = excluded.account RETURNING ubisoft`,
      target.user, who, target.profile, target.name, target.platform, method, now, now, now, who).toArray();
    if (made.length) this.takeIn(target);
    return made.length === 1;
  }

  /** The profiles of a claimed account as stats.cc has them now. A profile is only ever one account's. */
  takeIn(target) {
    this.sql.exec("DELETE FROM claim_profiles WHERE ubisoft = ?", target.user);
    for (const p of target.profiles)
      this.sql.exec("INSERT INTO claim_profiles (id, ubisoft, platform, name) VALUES (?, ?, ?, ?) ON CONFLICT (id) DO UPDATE SET ubisoft = excluded.ubisoft, platform = excluded.platform, name = excluded.name", p.id, target.user, p.platform, p.name);
  }

  /** One of the account's own claims, or that it has no such claim. */
  own(who, user) {
    const c = this.claim(user);
    return c?.account === who ? c : null;
  }

  /** What is needed to check a claim again. */
  held(who, session, user) {
    const c = this.own(who, user);
    return c ? { profile: c.profile, method: c.method, connections: this.connections(session) } : { error: "not_found" };
  }

  /** Notes what came of checking a claim again. It is only ever marked as stale, never taken away, and not when it couldn't be told. */
  rechecked(who, session, user, found, target) {
    return this.storage.transactionSync(() => {
      if (!this.own(who, user)) return { error: "not_found" };
      this.note(who, "recheck", user, found.error || "ok");
      if (found.error && !CERTAIN.includes(found.error)) return found;
      const now = Date.now();
      if (found.error) this.sql.exec("UPDATE claims SET status = 'stale', checked = ? WHERE ubisoft = ?", now, user);
      else {
        this.sql.exec("UPDATE claims SET status = 'verified', method = ?, name = ?, platform = ?, verified = ?, checked = ? WHERE ubisoft = ?", found.method, target.name, target.platform, now, now, user);
        this.takeIn(target);
      }
      return { claim: this.told(this.claim(user)), ...(found.error ? { why: found.error } : {}) };
    });
  }

  main(who, session, user) {
    if (!this.own(who, user)) return { error: "not_found" };
    this.sql.exec("UPDATE claims SET main = (ubisoft = ?) WHERE account = ?", user, who);
    this.note(who, "main", user, "ok");
    return { claim: this.told(this.claim(user)) };
  }

  /** How a profile looks in Padloom. `set` has some of accent, banner and hidden. */
  look(who, session, user, set) {
    const c = this.own(who, user);
    if (!c) return { error: "not_found" };
    if (c.status !== "verified") return { error: "unverified" };
    const now = { accent: c.accent, banner: c.banner, hidden: c.hidden, ...set };
    this.sql.exec("UPDATE claims SET accent = ?, banner = ?, hidden = ? WHERE ubisoft = ?", now.accent, now.banner, now.hidden ? 1 : 0, user);
    this.note(who, "look", user, "ok");
    return { claim: this.told(this.claim(user)) };
  }

  /** Gives up a profile, for someone who has only just signed in. Each sign-in makes a session, so `made` is when. */
  drop(who, session, user) {
    if (!this.own(who, user)) return { error: "not_found" };
    const { made } = this.sql.exec("SELECT made FROM sessions WHERE hash = ?", session).one(), late = Date.now() - made > FRESH;
    this.note(who, "remove", user, late ? "reauth" : "ok");
    if (late) return { error: "reauth" };
    this.free(user);
    return {};
  }

  /** Takes a claim away, the one made at `claimed` where that is given. Another one of its owner's becomes the main one if this was it. */
  free(user, claimed = null) {
    return this.storage.transactionSync(() => {
      const [was] = this.sql.exec("DELETE FROM claims WHERE ubisoft = ? AND claimed = COALESCE(?, claimed) RETURNING account", user, claimed).toArray();
      if (!was) return false;
      this.sql.exec("DELETE FROM claim_profiles WHERE ubisoft = ?", user);
      this.sql.exec("UPDATE claims SET main = 1 WHERE ubisoft = (SELECT ubisoft FROM claims WHERE account = ? ORDER BY main DESC, claimed, ubisoft LIMIT 1)", was.account);
      return true;
    });
  }

  /** Keeps a dispute for the admin to read. Whether the profile is claimed makes no difference to it, so nothing can be told from it. */
  dispute(who, session, profile, text) {
    const now = Date.now(), count = (where, ...values) => this.sql.exec(`SELECT COUNT(*) AS n FROM disputes ${where}`, ...values).one().n;
    if (count("WHERE account = ? AND profile = ?", who, profile)) this.sql.exec("UPDATE disputes SET at = ?, note = ? WHERE account = ? AND profile = ?", now, text, who, profile);
    else if (count("WHERE account = ?", who) >= DISPUTES_EACH || count("") >= DISPUTES_MOST) return { error: "limited" };
    else this.sql.exec("INSERT INTO disputes (at, account, profile, note) VALUES (?, ?, ?, ?)", now, who, profile, text);
    this.note(who, "recover", "", "ok");
    return {};
  }

  /** The disputes that wait to be read, the oldest first, each with who has the profile now. */
  disputes() {
    return this.sql.exec(`SELECT d.id, d.at, d.profile, d.note, d.account, a.name, a.shown, c.ubisoft, c.name AS called, c.platform, c.status, c.claimed, c.account AS owner, o.name AS owner_name, o.shown AS owner_shown
      FROM disputes d JOIN accounts a ON a.id = d.account LEFT JOIN claim_profiles p ON p.id = d.profile LEFT JOIN claims c ON c.ubisoft = p.ubisoft LEFT JOIN accounts o ON o.id = c.account ORDER BY d.at, d.id LIMIT 100`).toArray().map((d) => ({
      id: d.id, at: d.at, profile: d.profile, note: d.note, account: { id: d.account, name: d.name, shown: d.shown },
      claim: d.ubisoft ? { user: d.ubisoft, name: d.called, platform: d.platform, status: d.status, claimed_at: d.claimed, account: { id: d.owner, name: d.owner_name, shown: d.owner_shown } } : null,
    }));
  }

  close(id) {
    return this.sql.exec("DELETE FROM disputes WHERE id = ? RETURNING id", id).toArray().length === 1;
  }

  /** Of these profiles, those with an owner who lets it be seen, and how each is to look. Nothing about who that is. */
  seen(ids) {
    return Object.fromEntries(this.sql.exec(`SELECT claim_profiles.id, accent, banner FROM claim_profiles JOIN claims USING (ubisoft) JOIN accounts ON accounts.id = claims.account
      WHERE claim_profiles.id IN (SELECT value FROM json_each(?)) AND status = 'verified' AND hidden = 0 AND blocked = 0`, JSON.stringify(ids)).toArray()
      .map((c) => [c.id, { verified: true, look: { accent: c.accent, banner: c.banner, hidden: false } }]));
  }

  /** Whether anybody owns a profile. */
  claimed(profile) {
    return this.sql.exec("SELECT 1 FROM claim_profiles WHERE id = ?", profile).toArray().length > 0;
  }

  /** The profiles an account owns, each with how its claim stands. Notes the match when `profile`, one of them, is to be shown in it. One that somebody else owns is "taken". */
  holds(who, session, match, profile, share) {
    const all = Object.fromEntries(this.sql.exec("SELECT claim_profiles.id, status FROM claim_profiles JOIN claims USING (ubisoft) WHERE account = ?", who).toArray().map((p) => [p.id, p.status]));
    if (profile && !all[profile] && this.claimed(profile)) all[profile] = "taken";
    if (share && profile && all[profile] === "verified")
      this.sql.exec(`INSERT INTO playing (session, profile, game, at) VALUES (?, ?, ?, ?) ON CONFLICT (session) DO UPDATE SET profile = excluded.profile, game = excluded.game, at = excluded.at
        WHERE playing.game <> excluded.game OR playing.profile <> excluded.profile`, session, profile, match, Date.now());
    else this.sql.exec("DELETE FROM playing WHERE session = ? AND game = ?", session, match);
    return all;
  }
}
