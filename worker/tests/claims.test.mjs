import assert from "node:assert/strict";
import test from "node:test";
import { BANNERS, FRIEND, LOGIN, MINUTE, SECOND, id, own, psn, siege, world, xbox } from "./fakes.mjs";

// Nordwind has a Ubisoft account with a profile on PC, PlayStation and Xbox. Birch has another.
const NORD = id(1), NORD_PS = id(11), NORD_XB = id(12), BIRCH = id(2), BIRCH_PS = id(21);
const PSN = "7000000001", XUID = "2533000000000001", PSN_B = "7000000002";

function town(how) {
  const w = world(how);
  const all = [{ id: NORD, user_id: NORD, platform: "pc", username: "Nordwind" }, { id: NORD_PS, user_id: NORD, platform: "playstation", username: "Nordwind_PS" }, { id: NORD_XB, user_id: NORD, platform: "xbox", username: "Nord wind" }];
  for (const p of all) w.profiles.set(p.id, siege(NORD.toUpperCase(), p.id, p.platform, p.username, all.filter((o) => o !== p)));
  w.profiles.set(BIRCH, siege(BIRCH, BIRCH, "pc", "Birch", [{ id: BIRCH_PS, user_id: BIRCH, platform: "playstation", username: "Birch" }]));
  w.profiles.set(BIRCH_PS, siege(BIRCH, BIRCH_PS, "playstation", "Birch", [{ id: BIRCH, user_id: BIRCH, platform: "pc", username: "Birch" }]));
  w.links.set(`playstation:${PSN}`, NORD).set(`xbox:${XUID}`, NORD).set(`playstation:${PSN_B}`, BIRCH);
  return w;
}
const code = (got) => [got.status, got.error];
/** Signs in and starts a claim. */
async function start(w, user, profile, how = { claim: true }) {
  const token = await w.signIn(user, how), begun = await w.api("claims/begin", { profile }, token);
  assert.equal(begun.status, 200, JSON.stringify(begun));
  return { token, begun, check: () => w.api("claims/check", { id: begun.id }, token), confirm: () => w.api("claims/confirm", { id: begun.id }, token) };
}
/** Tries to claim Nordwind's profile with these connections, and makes sure that nothing came of it. */
async function refused(connections, error, status, more = {}, set = () => {}) {
  const w = town(more), user = w.user("Nordwind", connections);
  set(w);
  const { token, check, confirm } = await start(w, user, NORD, { claim: true, ...more.how });
  assert.deepEqual(code(await check()), [status, error]);
  assert.deepEqual(code(await confirm()), [400, "bad"]);
  assert.equal(w.count("claims"), 0);
  return { w, token };
}

test("a verified PlayStation account linked to the profile's Ubisoft account claims it", async () => {
  const w = town(), user = w.user("Nordwind", [psn(PSN, "Nordwind_PS")]), now = Date.now();
  const { token, begun, check, confirm } = await start(w, user, NORD_PS.toUpperCase());
  assert.deepEqual(begun, { status: 200, ok: true, id: begun.id, until: now + 10 * MINUTE, target: { profile: NORD_PS, user: NORD, name: "Nordwind_PS", platform: "playstation" }, claimed: null,
    routes: [{ type: "ubisoft", state: "unavailable" }, { type: "playstation", state: "verified" }, { type: "xbox", state: "missing" }] });
  assert.deepEqual(await check(), { status: 200, ok: true, state: "match", method: "playstation" });
  assert.equal(w.count("claims"), 0);
  const { claim, ...rest } = await confirm();
  assert.deepEqual(rest, { status: 200, ok: true });
  assert.deepEqual(claim, { user: NORD, profile: NORD_PS, profiles: [{ id: NORD, platform: "pc", name: "Nordwind" }, { id: NORD_PS, platform: "playstation", name: "Nordwind_PS" }, { id: NORD_XB, platform: "xbox", name: "Nord wind" }],
    name: "Nordwind_PS", platform: "playstation", method: "playstation", status: "verified", claimed_at: now, verified_at: now, checked_at: now, main: true, look: { accent: null, banner: null, hidden: false } });
  const all = await w.api("claims", undefined, token);
  assert.deepEqual(all.routes, { ubisoft: false, playstation: true, xbox: true });
  assert.deepEqual(all.claims, [claim]);
});

test("a verified Xbox account does too, for the same person's profile on PC", async () => {
  const w = town(), { claim } = await own(w, w.user("Nordwind", [xbox(XUID, "Nord wind")]), NORD);
  assert.deepEqual([claim.method, claim.user, claim.platform], ["xbox", NORD, "pc"]);
});

test("one that fits is enough beside one that doesn't, and beside one that can't be told", async () => {
  const w = town(), user = w.user("Nordwind", [psn(PSN_B, "Other"), xbox(XUID, "Nord wind")]);
  assert.equal((await own(w, user, NORD)).claim.method, "xbox");
});

test("without a connection there is nothing to go by", async () => {
  await refused([], "no_connection", 409);
  await refused([{ id: "7000000009", name: "Nordwind", type: "twitch", verified: true }], "no_connection", 409);
});

test("an account that belongs to someone else doesn't fit", () => refused([psn(PSN_B, "Birch")], "mismatch", 409));

test("the very same name is worth nothing when the id is another", async () => {
  await refused([psn("7000000099", "Nordwind_PS"), xbox("2533000000000099", "Nord wind")], "mismatch", 409);
});

test("one that Discord has revoked or not verified doesn't count, whatever it is linked to", async () => {
  await refused([psn(PSN, "Nordwind_PS", { revoked: true })], "revoked", 409);
  await refused([psn(PSN, "Nordwind_PS", { verified: false })], "unverified", 409);
  await refused([psn(PSN, "Nordwind_PS", { verified: "true" })], "unverified", 409);
  const { w } = await refused([psn(PSN, "Nordwind_PS", { verified: false }), xbox(XUID, "Nord wind", { revoked: true })], "unverified", 409);
  assert.ok(!w.asked.some((a) => a.host === "links.test"));
});

test("without the permission there is no claim", async () => {
  const { w, token } = await refused([psn(PSN, "Nordwind_PS")], "permission", 403, { how: { grants: "identify" } });
  const { routes } = await w.api("claims/begin", { profile: NORD }, token);
  assert.deepEqual(routes.map((r) => r.state), ["unavailable", "denied", "denied"]);
});

test("someone who only signed in the normal way has to sign in to claim", async () => {
  const w = town(), { token, begun, check } = await start(w, w.user("Nordwind", [psn(PSN, "Nordwind_PS")]), NORD, {});
  assert.deepEqual(begun.routes.map((r) => r.state), ["unavailable", "unknown", "unknown"]);
  assert.deepEqual(code(await check()), [403, "reauth"]);
  assert.equal((await w.api("claims", undefined, token)).connections, null);
});

test("as padloom.app is set up today nobody can claim anything, and is told so", async () => {
  const { w, token } = await refused([psn(PSN, "Nordwind_PS"), xbox(XUID, "Nord wind")], "unsupported", 501, { linked: false });
  assert.deepEqual((await w.api("claims", undefined, token)).routes, { ubisoft: false, playstation: false, xbox: false });
  assert.deepEqual((await w.api("claims/begin", { profile: NORD }, token)).routes.map((r) => r.state), ["unavailable", "unavailable", "unavailable"]);
  assert.ok(!w.asked.some((a) => a.host === "links.test"));
  // Half of it set, or an address that isn't safe, is as good as none.
  for (const half of [{ PLATFORM_LINKS: "https://links.test/linked" }, { PLATFORM_LINKS_KEY: "links-key" }, { PLATFORM_LINKS: "http://links.test/linked", PLATFORM_LINKS_KEY: "links-key" }]) {
    const v = town({ linked: false });
    Object.assign(v.env, half);
    assert.equal((await v.api("claims", undefined, await v.signIn(v.user("Birch")))).routes.playstation, false);
  }
});

test("nothing is granted while the links service can't say", async () => {
  for (const how of ["down", "late", "odd", "other"]) await refused([psn(PSN, "Nordwind_PS")], "provider", 502, {}, (w) => (w.linker = how));
});

test("nothing is granted while stats.cc can't say", async () => {
  for (const how of ["down", "late", "odd"]) {
    const w = town(), user = w.user("Nordwind", [psn(PSN, "Nordwind_PS")]);
    w.stats = how;
    const token = await w.signIn(user, { claim: true });
    assert.deepEqual(code(await w.api("claims/begin", { profile: NORD }, token)), [502, "provider"], how);
    w.stats = "ok";
    // An answer that made no sense is kept for five minutes like any other.
    await w.wait(5 * MINUTE);
    const { id: began } = await w.api("claims/begin", { profile: NORD }, token);
    assert.equal((await w.api("claims/check", { id: began }, token)).state, "match");
    // It fitted a moment ago, but it has to fit now.
    w.stats = how;
    assert.deepEqual(code(await w.api("claims/confirm", { id: began }, token)), [502, "provider"], how);
    assert.equal(w.count("claims"), 0);
    // Nothing is lost by it either: once stats.cc is back, the same one goes on.
    w.stats = "ok";
    assert.equal((await w.api("claims/confirm", { id: began }, token)).status, 200);
  }
});

test("a link that is gone, or can't be told, by the time it is confirmed grants nothing", async () => {
  const w = town(), { check, confirm } = await start(w, w.user("Nordwind", [psn(PSN, "Nordwind_PS")]), NORD);
  assert.equal((await check()).state, "match");
  w.linker = "late";
  assert.deepEqual(code(await confirm()), [502, "provider"]);
  w.linker = "ok";
  w.links.set(`playstation:${PSN}`, BIRCH);
  assert.deepEqual(code(await confirm()), [409, "mismatch"]);
  // Now it takes a new check, even with the link back.
  w.links.set(`playstation:${PSN}`, NORD);
  assert.deepEqual(code(await confirm()), [400, "bad"]);
  assert.equal(w.count("claims"), 0);
});

test("a profile stats.cc doesn't know, hides, or that asked to be left out can't be claimed", async () => {
  const w = town(), token = await w.signIn(w.user("Nordwind", [psn(PSN, "Nordwind_PS")]), { claim: true });
  assert.deepEqual(code(await w.api("claims/begin", { profile: id(99) }, token)), [404, "not_found"]);
  w.profiles.set(id(98), { ...siege(NORD, id(98), "pc", "Hidden"), hidden: true });
  assert.deepEqual(code(await w.api("claims/begin", { profile: id(98) }, token)), [404, "not_found"]);
  await w.env.PLAYERS.get("players").remove(BIRCH, true, true);
  await w.wait(MINUTE + SECOND);
  assert.deepEqual(code(await w.api("claims/begin", { profile: BIRCH }, token)), [404, "not_found"]);
  for (const bad of ["Nordwind", "", null, 7, [NORD], "00000000-0000-0000-0000-000000000000"]) assert.deepEqual(code(await w.api("claims/begin", { profile: bad }, token)), [400, "bad"]);
});

test("nothing the app says about a profile is believed", async () => {
  const w = town(), token = await w.signIn(w.user("Birch", [psn(PSN_B, "Birch")]), { claim: true });
  for (const more of [{ user: BIRCH }, { name: "Birch" }, { verified: true }, { platform: "pc" }]) assert.deepEqual(code(await w.api("claims/begin", { profile: NORD, ...more }, token)), [400, "bad"]);
  const { id: began } = await w.api("claims/begin", { profile: NORD }, token);
  for (const more of [{ profile: BIRCH }, { user: BIRCH }, { state: "match" }, { method: "playstation" }])
    for (const what of ["check", "confirm"]) assert.deepEqual(code(await w.api(`claims/${what}`, { id: began, ...more }, token)), [400, "bad"]);
  assert.deepEqual(code(await w.api("claims/check", { id: began }, token)), [409, "mismatch"]);
  for (const text of ["", "[]", "null", "7", "{", JSON.stringify({ id: began, x: "y".repeat(9000) })]) assert.deepEqual(code(await w.api("claims/check", text, token)), [400, "bad"]);
  assert.deepEqual(code(await w.api("claims/constructor", {}, token)), [404, "not_found"]);
});

test("a profile that is someone's can't be claimed by anyone else, not even with a connection that fits", async () => {
  const w = town(), first = await own(w, w.user("Nordwind", [psn(PSN, "Nordwind_PS")]), NORD);
  const { token, begun, check, confirm } = await start(w, w.user("Birch", [xbox(XUID, "Nord wind")]), NORD_XB);
  assert.equal(begun.claimed, "other");
  assert.deepEqual(code(await check()), [409, "claimed"]);
  assert.deepEqual(code(await confirm()), [400, "bad"]);
  assert.deepEqual((await w.api("claims", undefined, token)).claims, []);
  assert.deepEqual((await w.api("claims", undefined, first.token)).claims, [first.claim]);
});

test("claiming one's own again changes nothing about whose it is", async () => {
  const w = town(), user = w.user("Nordwind", [psn(PSN, "Nordwind_PS")]), first = await own(w, user, NORD);
  await w.api("claims/look", { user: NORD, accent: "#aabbcc" }, first.token);
  await w.wait(MINUTE);
  const { begun, check, confirm } = await start(w, user, NORD_XB);
  assert.equal(begun.claimed, "you");
  await check();
  const { claim } = await confirm();
  assert.deepEqual([claim.user, claim.profile, claim.claimed_at, claim.verified_at, claim.main, claim.look.accent], [NORD, NORD_XB, first.claim.claimed_at, first.claim.verified_at + MINUTE, true, "#AABBCC"]);
  assert.equal(w.count("claims"), 1);
});

test("of two who confirm at the same moment exactly one gets it", async () => {
  for (let round = 0; round < 5; round++) {
    const w = town(), a = await start(w, w.user("Nordwind", [psn(PSN, "Nordwind_PS")]), NORD), b = await start(w, w.user("Birch", [xbox(XUID, "Nord wind")]), NORD_XB);
    assert.equal((await a.check()).state, "match");
    assert.equal((await b.check()).state, "match");
    const both = await Promise.all(round % 2 ? [a.confirm(), b.confirm()] : [b.confirm(), a.confirm()]);
    assert.deepEqual(both.map(code).sort(), [[200, undefined], [409, "claimed"]]);
    assert.equal(w.count("claims"), 1);
    assert.equal(w.count("verifications"), 0);
  }
});

test("a claim under way works once, for ten minutes, and only where it was started", async () => {
  const w = town(), user = w.user("Nordwind", [psn(PSN, "Nordwind_PS")]), mine = await start(w, user, NORD);
  // From another account, and from another session of the same one.
  const stranger = await w.signIn(w.user("Birch", [xbox(XUID, "Nord wind")]), { claim: true }), elsewhere = await w.signIn(user, { claim: true });
  for (const token of [stranger, elsewhere]) for (const what of ["check", "confirm"]) assert.deepEqual(code(await w.api(`claims/${what}`, { id: mine.begun.id }, token)), [410, "expired"]);
  assert.equal((await mine.check()).state, "match");
  for (const token of [stranger, elsewhere]) assert.deepEqual(code(await w.api("claims/confirm", { id: mine.begun.id }, token)), [410, "expired"]);
  // Changed by a letter, or made up.
  for (const [id, said] of [[(mine.begun.id[0] === "A" ? "B" : "A") + mine.begun.id.slice(1), "expired"], ["x", "bad"], [7, "bad"], [null, "bad"]]) assert.equal((await w.api("claims/confirm", { id }, mine.token)).error, said);
  assert.equal((await mine.confirm()).status, 200);
  assert.deepEqual(code(await mine.confirm()), [410, "expired"]);
  assert.deepEqual(code(await mine.check()), [410, "expired"]);

  const late = await start(w, w.user("Birch", [psn(PSN_B, "Birch")]), BIRCH);
  assert.equal((await late.check()).state, "match");
  await w.wait(10 * MINUTE);
  assert.deepEqual(code(await late.confirm()), [410, "expired"]);
  assert.equal(w.count("claims"), 1);
  await w.wait(2 * SECOND);
  assert.equal(w.count("verifications"), 0);
});

test("a profile that turns out to be another account's before it is confirmed isn't granted", async () => {
  const w = town(), { check, confirm } = await start(w, w.user("Nordwind", [psn(PSN, "Nordwind_PS")]), NORD_PS);
  assert.equal((await check()).state, "match");
  w.profiles.set(NORD_PS, siege(BIRCH, NORD_PS, "playstation", "Nordwind_PS"));
  assert.deepEqual(code(await confirm()), [409, "mismatch"]);
  assert.equal(w.count("claims"), 0);
});

test("starting on another profile drops the claim that was under way", async () => {
  const w = town(), first = await start(w, w.user("Nordwind", [psn(PSN, "Nordwind_PS")]), NORD);
  assert.equal((await first.check()).state, "match");
  const { id: second } = await w.api("claims/begin", { profile: BIRCH }, first.token);
  assert.deepEqual(code(await first.confirm()), [410, "expired"]);
  assert.deepEqual(code(await w.api("claims/confirm", { id: second }, first.token)), [400, "bad"]);
  assert.deepEqual(code(await w.api("claims/check", { id: second }, first.token)), [409, "mismatch"]);
});

test("signing out ends a claim under way and forgets the connections", async () => {
  const w = town(), { token, check, confirm } = await start(w, w.user("Nordwind", [psn(PSN, "Nordwind_PS")]), NORD);
  assert.equal((await check()).state, "match");
  await w.api("account/leave", {}, token);
  assert.deepEqual(code(await confirm()), [401, "signin"]);
  assert.equal(w.count("verifications") + w.count("connections") + w.count("claims"), 0);
});

test("signing out while it is being confirmed still ends it", async () => {
  const w = town(), { token, check, confirm } = await start(w, w.user("Nordwind", [psn(PSN, "Nordwind_PS")]), NORD);
  await check();
  const ask = globalThis.fetch;
  globalThis.fetch = async (to, options) => {
    if (String(to).startsWith("https://links.test")) await w.env.ACCOUNTS.get("accounts").leave(w.rows("sessions")[0].hash);
    return ask(to, options);
  };
  assert.deepEqual(code(await confirm()), [401, "signin"]);
  assert.equal(w.count("claims"), 0);
  assert.equal((await w.api("account", undefined, token)).status, 401);
});

test("one Ubisoft account is one claim, however many profiles it has", async () => {
  const w = town(), user = w.user("Nordwind", [psn(PSN, "Nordwind_PS"), xbox(XUID, "Nord wind")]);
  for (const profile of [NORD, NORD_PS, NORD_XB]) await own(w, user, profile);
  assert.equal(w.count("claims"), 1);
  assert.equal(w.count("claim_profiles"), 3);
  const { owned } = await w.api(`claims/public?ids=${NORD},${NORD_PS},${NORD_XB},${BIRCH}`);
  assert.deepEqual(Object.keys(owned).sort(), [NORD, NORD_PS, NORD_XB]);
});

test("a profile stats.cc lists under someone else's Ubisoft account isn't taken in", async () => {
  const w = town();
  w.profiles.get(NORD).platform_profiles.push({ id: BIRCH_PS, user_id: BIRCH, platform: "playstation", username: "Birch" }, { id: "odd", user_id: NORD, platform: "pc", username: "x" }, null);
  const { claim } = await own(w, w.user("Nordwind", [psn(PSN, "Nordwind_PS")]), NORD);
  assert.deepEqual(claim.profiles.map((p) => p.id), [NORD, NORD_PS, NORD_XB]);
});

test("the main profile is one at a time, and another takes over when it is given up", async () => {
  const w = town(), user = w.user("Nordwind", [psn(PSN, "Nordwind_PS"), psn(PSN_B, "Birch")]);
  await own(w, user, NORD);
  const { token, claim } = await own(w, user, BIRCH);
  assert.equal(claim.main, false);
  assert.equal((await w.api("claims/main", { user: BIRCH }, token)).claim.main, true);
  assert.deepEqual((await w.api("claims", undefined, token)).claims.map((c) => [c.user, c.main]), [[BIRCH, true], [NORD, false]]);
  assert.deepEqual(code(await w.api("claims/main", { user: id(99) }, token)), [404, "not_found"]);
  assert.equal((await w.api("claims/remove", { user: BIRCH }, token)).status, 200);
  assert.deepEqual((await w.api("claims", undefined, token)).claims.map((c) => [c.user, c.main]), [[NORD, true]]);
});

test("a look is colours and patterns and nothing else", async () => {
  const w = town(), { token } = await own(w, w.user("Nordwind", [psn(PSN, "Nordwind_PS")]), NORD), look = (more) => w.api("claims/look", { user: NORD, ...more }, token);
  assert.deepEqual((await look({ accent: "#a79cff", banner: "waves" })).claim.look, { accent: "#A79CFF", banner: "waves", hidden: false });
  assert.deepEqual((await look({ hidden: true })).claim.look, { accent: "#A79CFF", banner: "waves", hidden: true });
  assert.deepEqual((await look({ accent: null, banner: null, hidden: false })).claim.look, { accent: null, banner: null, hidden: false });
  for (const banner of BANNERS) assert.equal((await look({ banner })).claim.look.banner, banner);
  for (const bad of [{}, { accent: "red" }, { accent: "#fff" }, { accent: "#a79cff " }, { accent: ["#a79cff"] }, { accent: 1 }, { banner: "https://example.test/x.png" }, { banner: "Waves" }, { banner: ["waves"] }, { hidden: 1 }, { hidden: null },
    { accent: "#a79cff", rank: "champion" }, { accent: "#a79cff", kd: 9 }, { level: 500 }, { rank_points: 5000 }, { name: "Nordwind" }, { status: "verified" }, { main: true }]) assert.deepEqual(code(await look(bad)), [400, "bad"], JSON.stringify(bad));
  const other = await w.signIn(w.user("Birch"));
  assert.deepEqual(code(await w.api("claims/look", { user: NORD, accent: "#000000" }, other)), [404, "not_found"]);
});

test("checking again keeps a claim, marks it when the link is gone, and never gives it to anyone", async () => {
  const w = town(), user = w.user("Nordwind", [psn(PSN, "Nordwind_PS")]), { claim } = await own(w, user, NORD), again = async (how = { claim: true }) => {
    const token = await w.signIn(user, how);
    return { token, ...(await w.api("claims/recheck", { user: NORD }, token)) };
  };
  await w.wait(MINUTE);
  w.profiles.get(NORD).username = "Nordwind_II";
  let got = await again();
  assert.deepEqual([got.claim.status, got.claim.name, got.claim.claimed_at, got.claim.verified_at, got.claim.checked_at], ["verified", "Nordwind_II", claim.claimed_at, claim.verified_at + MINUTE, claim.checked_at + MINUTE]);
  const before = w.rows("claims");

  // Whatever can't be asked takes nothing away.
  await w.wait(MINUTE);
  for (const how of ["down", "late", "odd", "other"]) {
    w.linker = how;
    assert.deepEqual(code(await again()), [502, "provider"], how);
  }
  w.linker = "ok";
  w.stats = "late";
  assert.deepEqual(code(await again()), [502, "provider"]);
  w.stats = "ok";
  w.discord = "down";
  assert.deepEqual(code(await again()), [403, "reauth"]);
  w.discord = "ok";
  assert.deepEqual(code(await again({})), [403, "reauth"]);
  assert.deepEqual(code(await again({ claim: true, grants: "identify" })), [403, "permission"]);
  const { PLATFORM_LINKS } = w.env;
  delete w.env.PLATFORM_LINKS;
  assert.deepEqual(code(await again()), [501, "unsupported"]);
  w.env.PLATFORM_LINKS = PLATFORM_LINKS;
  assert.deepEqual(w.rows("claims"), before);

  // The link is gone for certain.
  w.links.delete(`playstation:${PSN}`);
  got = await again();
  assert.deepEqual([got.status, got.claim.status, got.claim.verified_at, got.claim.checked_at, got.why], [200, "stale", before[0].verified, before[0].checked + MINUTE, "mismatch"]);
  assert.deepEqual(code(await w.api("claims/look", { user: NORD, accent: "#000000" }, got.token)), [409, "unverified"]);
  assert.deepEqual((await w.api(`claims/public?ids=${NORD}`)).owned, {});
  w.links.set(`xbox:${XUID}`, NORD);
  const other = await start(w, w.user("Birch", [xbox(XUID, "Nord wind")]), NORD);
  assert.equal(other.begun.claimed, "other");
  assert.deepEqual(code(await other.check()), [409, "claimed"]);

  // And back.
  w.links.set(`playstation:${PSN}`, NORD);
  assert.equal((await again()).claim.status, "verified");
  for (const [connections, why] of [[[], "no_connection"], [[psn(PSN, "Nordwind_PS", { revoked: true })], "revoked"], [[psn(PSN, "Nordwind_PS", { verified: false })], "unverified"]]) {
    w.users.get(user).connections = connections;
    got = await again();
    assert.deepEqual([got.claim.status, got.why], ["stale", why]);
  }
  assert.deepEqual(code(await w.api("claims/recheck", { user: NORD }, other.token)), [404, "not_found"]);
});

test("giving a profile up takes a sign-in from the last ten minutes", async () => {
  const w = town(), user = w.user("Nordwind", [psn(PSN, "Nordwind_PS")]), { token } = await own(w, user, NORD);
  await w.wait(10 * MINUTE + SECOND);
  assert.deepEqual(code(await w.api("claims/remove", { user: NORD }, token)), [403, "reauth"]);
  assert.equal(w.count("claims"), 1);
  const other = await w.signIn(w.user("Birch"));
  assert.deepEqual(code(await w.api("claims/remove", { user: NORD }, other)), [404, "not_found"]);
  assert.deepEqual(await w.api("claims/remove", { user: NORD }, await w.signIn(user)), { status: 200, ok: true });
  assert.equal(w.count("claims") + w.count("claim_profiles"), 0);
  // It is free again.
  await own(w, w.user("Rook1", [xbox(XUID, "Nord wind")]), NORD);
});

test("disputing a profile says nothing about whose it is", async () => {
  const w = town(), nord = await own(w, w.user("Nordwind", [psn(PSN, "Nordwind_PS")]), NORD), user = w.user("Birch"), token = await w.signIn(user);
  const answers = [];
  for (const profile of [NORD, BIRCH, id(99)]) answers.push(JSON.stringify(await w.api("claims/recover", { profile, note: "That is mine.\u202e" }, token)));
  assert.deepEqual([...new Set(answers)], ['{"status":200,"ok":true}']);
  assert.equal((await w.api("claims/recover", { profile: NORD }, token)).status, 200);
  for (const bad of [{ profile: "Nordwind" }, { profile: NORD, note: "x".repeat(301) }, { profile: NORD, note: 7 }, { profile: NORD, email: "x" }]) assert.deepEqual(code(await w.api("claims/recover", bad, token)), [400, "bad"]);
  assert.equal((await w.api("claims/recover", { profile: NORD, note: "\u{1F600}".repeat(300) }, token)).status, 200);
  assert.equal(w.count("disputes"), 3);
  for (const n of [4, 5]) assert.equal((await w.api("claims/recover", { profile: id(n) }, token)).status, 200);
  assert.deepEqual(code(await w.api("claims/recover", { profile: id(6) }, token)), [429, "limited"]);
  assert.deepEqual((await w.api("claims", undefined, nord.token)).claims, [nord.claim]);
});

test("an admin reads disputes, closes them and releases a claim, and can't give one", async () => {
  const w = town(), nordwind = w.user("Nordwind", [psn(PSN, "Nordwind_PS")]), birch = w.user("Birch"), boss = w.user("Rook1"), nord = await own(w, nordwind, NORD);
  const token = await w.signIn(birch), admin = await w.signIn(boss);
  await w.api("claims/recover", { profile: NORD_PS, note: "Mine" }, token);
  for (const t of [undefined, token, admin]) {
    assert.equal((await w.api("admin/claims", undefined, t)).status, 404);
    assert.equal((await w.api("admin/claims", { do: "release", user: NORD }, t)).status, 404);
  }
  await w.env.ACCOUNTS.get("accounts").setAdmin(boss, true);
  const { disputes } = await w.api("admin/claims", undefined, admin);
  assert.deepEqual(disputes, [{ id: disputes[0].id, at: Date.now(), profile: NORD_PS, note: "Mine", account: { id: birch, name: "birch", shown: "Birch" },
    claim: { user: NORD, name: "Nordwind", platform: "pc", status: "verified", claimed_at: nord.claim.claimed_at, account: { id: nordwind, name: "nordwind", shown: "Nordwind" } } }]);
  for (const no of [{ do: "grant", user: NORD, id: birch }, { do: "release", user: "Nordwind" }, { do: "close", id: "1" }, { do: "close", id: 99 }, { do: "release", user: BIRCH }, {}]) assert.equal((await w.api("admin/claims", no, admin)).ok, false);
  assert.equal((await w.api("admin/claims", { do: "release", user: NORD }, admin)).ok, true);
  assert.equal((await w.api("admin/claims", { do: "close", id: disputes[0].id }, admin)).ok, true);
  assert.deepEqual((await w.api("admin/claims", undefined, admin)).disputes, []);
  assert.equal(w.count("claims"), 0);
  assert.deepEqual(w.rows("audit", `WHERE account = '${boss}'`).map((r) => [r.action, r.ubisoft, r.result]), [["disputes", "", "ok"], ["close", "", "not_found"], ["release", BIRCH, "not_found"], ["release", NORD, "ok"], ["close", "", "ok"], ["disputes", "", "ok"]]);
});

test("the marks are for anyone, ten at a time, and say nothing about who the owner is", async () => {
  const w = town(), user = w.user("Nordwind", [psn(PSN, "Secretname")]), { token } = await own(w, user, NORD);
  await w.api("claims/look", { user: NORD, accent: "#a79cff", banner: "grid" }, token);
  const got = await w.go(`/api/claims/public?ids=${NORD.toUpperCase()},${BIRCH}`), text = await got.text();
  assert.deepEqual(JSON.parse(text), { ok: true, routes: { ubisoft: false, playstation: true, xbox: true }, owned: { [NORD]: { verified: true, look: { accent: "#A79CFF", banner: "grid", hidden: false } } } });
  for (const never of [user, "nordwind", "Nordwind", "Secretname", PSN]) assert.ok(!text.includes(never));
  for (const bad of ["", "Nordwind", `${NORD},`, Array.from({ length: 11 }, (_, n) => id(n + 1)).join(",")]) assert.deepEqual(code(await w.api(`claims/public?ids=${bad}`)), [400, "bad"]);
  assert.deepEqual(code(await w.api("claims/public", {}, token)), [404, "not_found"]);

  await w.api("claims/look", { user: NORD, hidden: true }, token);
  assert.deepEqual((await w.api(`claims/public?ids=${NORD}`)).owned, {});
  await w.api("claims/look", { user: NORD, hidden: false }, token);
  await w.env.ACCOUNTS.get("accounts").block(user, true);
  assert.deepEqual((await w.api(`claims/public?ids=${NORD}`)).owned, {});
  await w.env.ACCOUNTS.get("accounts").block(user, false);
  await w.env.PLAYERS.get("players").remove(NORD, true, true);
  await w.wait(MINUTE + SECOND);
  assert.deepEqual((await w.api(`claims/public?ids=${NORD}`)).owned, {});
});

test("deleting an account leaves nothing of it", async () => {
  const w = town(), user = w.user("Nordwind", [psn(PSN, "Nordwind_PS")]), { token } = await own(w, user, NORD), other = await own(w, w.user("Birch", [psn(PSN_B, "Birch")]), BIRCH);
  await w.api("claims/recover", { profile: BIRCH, note: "Mine too" }, token);
  await w.api("claims/begin", { profile: NORD_XB }, token);
  await w.browse(user, { claim: true });
  assert.equal((await w.api("presence", { match: id(900), profile: NORD, ids: [NORD], share: true }, token)).sharing, true);
  assert.deepEqual(await w.api("account/delete", {}, token), { status: 200, ok: true });
  const left = w.everything();
  for (const gone of [user, NORD, NORD_PS, NORD_XB, PSN, "Nordwind", "nordwind", "Mine too"]) assert.ok(!left.includes(gone), gone);
  assert.ok(w.rows("audit", "WHERE account = ''").length >= 4);
  assert.deepEqual((await w.api("presence", { match: id(900), ids: [NORD], share: false }, other.token)).here, []);
  // Nobody else's went with it, and the profile is free.
  assert.deepEqual((await w.api("claims", undefined, other.token)).claims, [other.claim]);
  await own(w, w.user("Rook1", [xbox(XUID, "Nord wind")]), NORD);
});

test("the log has ids and codes only, and doesn't grow for ever", async () => {
  const w = town(), user = w.user("Nordwind", [psn(PSN, "Nordwind_PS")]), { token } = await own(w, user, NORD);
  assert.deepEqual(w.rows("audit").map(({ n, ...r }) => r), ["begin", "check", "confirm"].map((action) => ({ at: Date.now(), account: user, action, ubisoft: NORD, result: "ok" })));
  const { sql } = w.env.ACCOUNTS.of("accounts").storage;
  sql.exec("INSERT INTO audit (n, at, account, action, ubisoft, result) VALUES (6000, 1, '', 'begin', '', 'ok')");
  await w.api("claims/main", { user: NORD }, token);
  assert.deepEqual(w.rows("audit").map((r) => r.n), [6000, 6001]);
});

test("asking too often is refused, by address and by account", async () => {
  const w = town({ limits: { CLAIMS: 5 } }), token = await w.signIn(w.user("Nordwind"));
  for (let n = 0; n < 5; n++) assert.equal((await w.api(`claims/public?ids=${NORD}`)).status, 200);
  assert.deepEqual(code(await w.api(`claims/public?ids=${NORD}`)), [429, "limited"]);
  assert.deepEqual(code(await w.api("claims", undefined, token)), [429, "limited"]);
  assert.equal((await w.api("claims", undefined, token, { address: "203.0.113.2" })).status, 200);

  const v = town({ limits: { SIGNINS: 10 } }), key = await v.signIn(v.user("Birch"), {});
  for (let n = 0; n < 10; n++) assert.equal((await v.api("claims/begin", { profile: NORD }, key, { address: `203.0.113.${n}` })).status, 200);
  assert.deepEqual(code(await v.api("claims/begin", { profile: NORD }, key, { address: "203.0.113.99" })), [429, "limited"]);
  assert.equal((await v.api("claims", undefined, key)).status, 200);

  // What costs nobody anything can be done more often, but not without end.
  const u = town({ limits: { CLAIMS: 8 } }), its = await u.signIn(u.user("Vesper")), stop = (n) => u.api("claims/unask", { user: NORD }, its, { address: `203.0.113.${n}` });
  for (let n = 0; n < 8; n++) assert.equal((await stop(n)).status, 404);
  assert.deepEqual(code(await stop(9)), [429, "limited"]);
  // Nothing was stopped, so there is nothing to log.
  assert.equal(u.count("audit"), 0);
});

test("everyone behind one half of an IPv6 address counts as one", async () => {
  const w = town({ limits: { CLAIMS: 4 } }), look = async (address) => (await w.api(`claims/public?ids=${NORD}`, undefined, undefined, { address })).status;
  const all = [];
  for (const address of ["2001:db8:1:2::1", "2001:DB8:1:2::2", "2001:0db8:0001:0002:ffff:ffff:ffff:ffff", "2001:db8:1:2:3:4:5:6", "2001:db8:1:2:a::", "2001:db8:1:3::1", "2001:db8::1", "::ffff:203.0.113.9"]) all.push(await look(address));
  assert.deepEqual(all, [200, 200, 200, 200, 429, 200, 200, 200]);
});

// ---- by a friend request ----

/** The town with the maker, who has signed in the Ubisoft account that friend requests go to, and no service that knows consoles. */
async function friendly({ lasting = true, out = false, login = null, ...more } = {}) {
  const w = town({ linked: false, ...more }), boss = w.user("Rook1");
  const admin = await w.signIn(boss);
  await w.env.ACCOUNTS.get("accounts").setAdmin(boss, true);
  w.lasting = lasting;
  const rule = (what) => w.api("admin/claims", what, admin), read = async () => (await w.api("admin/claims", undefined, admin)).ubisoft;
  // What Ubisoft gives the maker's PC for the email and password.
  const given = lasting ? { remember: "lasting-ticket-of-the-maker" } : { ticket: "short-ticket-of-the-maker", session: "a-session-of-the-maker" };
  const enter = () => (w.remembered.add(given.remember), w.tickets.add(given.ticket), rule({ do: "ubisoft", ...given, ...(login ? { login } : {}) }));
  if (!out) assert.deepEqual(await enter(), { status: 200, ok: true, on: true, name: FRIEND.name, problem: null, saved: Boolean(login), unsaved: null });
  return { w, rule, read, enter };
}
/** Signs in the plain way and says that a friend request will come from the account of a profile. */
async function asks(w, user, profile) {
  const { token, begun } = await start(w, user, profile, {}), said = await w.api("claims/ask", { id: begun.id }, token);
  return { token, begun, said, look: (at = NORD) => w.api("claims/arrived", { user: at }, token) };
}
const RECEIVED = "PendingReceivedInvite";
const reads = (w) => w.asked.filter((a) => a.host === "ubisoft.test" && a.path.endsWith("/friends")).length;

test("a friend request claims the profile by itself, without anything from Discord but who it is", async () => {
  const { w } = await friendly(), user = w.user("Birch"), now = Date.now(), { token, begun, said, look } = await asks(w, user, NORD_PS);
  assert.deepEqual([begun.routes[0], begun.friend], [{ type: "ubisoft", state: "friend" }, { from: "Nordwind", asked: null }]);
  const asked = { user: NORD, profile: NORD_PS, name: "Nordwind", friend: FRIEND.name, state: "waiting", at: now, until: now + 15 * MINUTE };
  assert.deepEqual([said.status, said.asked], [200, asked]);
  assert.deepEqual(await look(), { status: 200, ok: true, asked });
  assert.deepEqual((await w.api("claims", undefined, token)).asked, [asked]);
  assert.equal(w.count("claims"), 0);
  w.friends.set(NORD, RECEIVED);
  await w.wait(6 * SECOND);
  const { claim } = await look();
  assert.deepEqual([claim.user, claim.method, claim.status, claim.main, claim.profiles.length], [NORD, "ubisoft", "verified", true, 3]);
  assert.equal(w.rows("claims")[0].account, user);
  // It counts once, and is cleared away. Should that answer have been lost, the next look tells of it again.
  assert.equal(w.friends.has(NORD), false);
  assert.deepEqual((await look()).claim, claim);
  assert.equal(w.count("claims"), 1);
  assert.deepEqual((await w.api("claims", undefined, token)).asked, []);
});

test("only a request that came in counts, and only from that very account", async () => {
  const { w } = await friendly(), { look } = await asks(w, w.user("Birch"), NORD);
  // One from someone else, and one that Padloom's account sent.
  w.friends.set(BIRCH, RECEIVED).set(NORD, "PendingSentInvite");
  await w.wait(6 * SECOND);
  assert.equal((await look()).asked.state, "waiting");
  assert.equal((await look(BIRCH)).error, "expired");
  for (const user of [undefined, "", "Nordwind", 7]) assert.equal((await w.api("claims/arrived", { user }, (await asks(w, w.user("Vesper"), BIRCH)).token)).status, 400);
  assert.equal(w.count("claims"), 0);
});

test("a request from before doesn't count until it has gone and come again", async () => {
  for (const state of [RECEIVED, "Friends"]) {
    const { w } = await friendly();
    w.friends.set(NORD, state);
    const { said, look } = await asks(w, w.user("Birch"), NORD);
    assert.equal(said.asked.state, "old");
    await w.wait(6 * SECOND);
    assert.equal((await look()).asked.state, "old");
    w.friends.delete(NORD);
    await w.wait(6 * SECOND);
    assert.equal((await look()).asked.state, "waiting");
    assert.equal(w.count("claims"), 0);
    w.friends.set(NORD, RECEIVED);
    await w.wait(6 * SECOND);
    assert.equal((await look()).claim.status, "verified");
  }
});

test("one the maker has accepted meanwhile counts too, and stays a friend", async () => {
  const { w } = await friendly(), { look } = await asks(w, w.user("Birch"), NORD);
  w.friends.set(NORD, "Friends");
  await w.wait(6 * SECOND);
  assert.equal((await look()).claim.method, "ubisoft");
  assert.equal(w.friends.get(NORD), "Friends");
});

test("while one person's request is waited for nobody else can ask for the same account, by any of its profiles", async () => {
  const { w } = await friendly(), first = await asks(w, w.user("Birch"), NORD), nord = w.user("Nordwind"), other = await asks(w, nord, NORD_XB);
  assert.deepEqual(code(other.said), [409, "busy"]);
  assert.equal(other.begun.friend.asked, null);
  // It isn't theirs to look at or to stop either.
  assert.deepEqual(code(await other.look()), [410, "expired"]);
  assert.equal((await w.api("claims/unask", { user: NORD }, other.token)).status, 404);
  assert.equal((await w.api("claims/unask", { user: NORD }, first.token)).status, 200);
  const again = await asks(w, nord, NORD);
  assert.equal(again.said.asked.state, "waiting");
  w.friends.set(NORD, RECEIVED);
  await w.wait(6 * SECOND);
  assert.deepEqual(code(await first.look()), [410, "expired"]);
  assert.equal((await again.look()).claim.status, "verified");
  assert.equal(w.rows("claims")[0].account, nord);
  assert.deepEqual(code((await asks(w, w.user("Vesper"), NORD_PS)).said), [409, "claimed"]);
});

test("of two who ask at the same moment one is waited for, and two looks at once make one claim", async () => {
  const { w } = await friendly(), two = await Promise.all(["Birch", "Vesper"].map((n) => start(w, w.user(n), NORD, {})));
  const said = await Promise.all(two.map((t) => w.api("claims/ask", { id: t.begun.id }, t.token)));
  assert.deepEqual(said.map((s) => s.status).sort(), [200, 409]);
  assert.equal(w.count("asks"), 1);
  const { token } = await asks(w, w.user("Rowan"), BIRCH);
  w.friends.set(BIRCH, RECEIVED);
  await w.wait(6 * SECOND);
  const looks = await Promise.all([1, 2].map(() => w.api("claims/arrived", { user: BIRCH }, token)));
  assert.deepEqual(looks.map((l) => [l.status, l.claim.user]), [[200, BIRCH], [200, BIRCH]]);
  assert.equal(w.count("claims"), 1);
});

test("a request that two people could have sent counts for neither, unless it came before the second asked", async () => {
  const { w } = await friendly(), thief = await asks(w, w.user("Birch"), NORD), nord = w.user("Nordwind"), owner = await asks(w, nord, NORD);
  assert.deepEqual(code(owner.said), [409, "busy"]);
  // The owner sends it all the same.
  w.friends.set(NORD, RECEIVED);
  await w.wait(6 * SECOND);
  assert.deepEqual(code(await thief.look()), [409, "contested"]);
  assert.deepEqual([w.count("claims"), w.count("asks"), w.friends.has(NORD)], [0, 0, false]);
  // So the owner can start again at once, and has it.
  const again = await asks(w, nord, NORD);
  assert.equal(again.said.asked.state, "waiting");
  w.friends.set(NORD, RECEIVED);
  await w.wait(6 * SECOND);
  // It has been seen, but stats.cc can't say whose the profile is just then.
  w.stats = "down";
  assert.equal((await again.look()).asked.state, "here");
  w.stats = "ok";
  assert.deepEqual(code((await asks(w, w.user("Vesper"), NORD)).said), [409, "busy"]);
  assert.equal((await again.look()).claim.status, "verified");
  assert.equal(w.rows("claims")[0].account, nord);
});

test("nobody can keep asking for the same account, and others can still ask for it", async () => {
  const { w } = await friendly(), user = w.user("Birch"), ask = async () => {
    await w.wait(15 * MINUTE);
    return (await asks(w, user, NORD)).said;
  };
  for (let n = 0; n < 6; n++) assert.equal((await ask()).status, 200);
  assert.deepEqual(code(await ask()), [429, "tomorrow"]);
  assert.equal((await asks(w, user, BIRCH)).said.status, 200);
  assert.equal((await asks(w, w.user("Nordwind"), NORD)).said.status, 200);
  await w.wait(24 * 60 * MINUTE);
  assert.equal((await ask()).status, 200);
});

test("what is waited for ends when the maker signs in another Ubisoft account", async () => {
  const { w } = await friendly(), { look } = await asks(w, w.user("Birch"), NORD);
  // Nordwind has long been a friend of the new one.
  w.friends.set(NORD, "Friends");
  w.env.ACCOUNTS.of("accounts").storage.sql.exec("UPDATE asks SET host = 'the-one-before'");
  await w.wait(6 * SECOND);
  assert.deepEqual(code(await look()), [410, "expired"]);
  assert.deepEqual([w.count("claims"), w.count("asks")], [0, 0]);
});

test("a request that counted is cleared away even when the friends have to be read again for it", async () => {
  const { w } = await friendly(), { look } = await asks(w, w.user("Birch"), NORD);
  w.friends.set(NORD, RECEIVED);
  await w.wait(6 * SECOND);
  w.stats = "down";
  assert.equal((await look()).asked.state, "here");
  w.stats = "ok";
  w.env.ACCOUNTS.evict("accounts");
  assert.equal((await look()).claim.status, "verified");
  assert.equal(w.friends.has(NORD), false);
});

test("an answer about the friends that comes late doesn't replace a newer one", async () => {
  const { w } = await friendly(), { object } = w.env.ACCOUNTS.of("accounts"), { friends } = object, real = friends.friends;
  let free;
  const waits = new Promise((r) => (free = r));
  friends.friends = async function (...told) { const got = await real.apply(this, told); await waits; return got; };
  const slow = friends.read();
  await new Promise((r) => setImmediate(r));
  friends.friends = real;
  w.friends.set(NORD, RECEIVED);
  await friends.read();
  free();
  await slow;
  assert.equal(await friends.has(NORD), true);
});

test("nobody waits longer than a quarter of an hour, and what is waited for goes with its account", async () => {
  const { w } = await friendly(), user = w.user("Birch"), { look } = await asks(w, user, NORD);
  await w.wait(15 * MINUTE);
  w.friends.set(NORD, RECEIVED);
  await w.wait(6 * SECOND);
  assert.deepEqual(code(await look()), [410, "expired"]);
  assert.deepEqual([w.count("asks"), w.count("claims")], [0, 0]);
  w.friends.clear();
  await asks(w, user, NORD);
  await w.env.ACCOUNTS.get("accounts").remove(user);
  assert.equal(w.count("asks"), 0);
});

test("nothing is granted while Ubisoft or stats.cc can't say, and it goes on once they can", async () => {
  const { w } = await friendly(), user = w.user("Birch");
  for (const how of ["down", "late", "odd"]) {
    w.ubisoft = how;
    assert.deepEqual(code((await asks(w, user, NORD)).said), [502, "provider"]);
    assert.equal(w.count("asks"), 0);
  }
  w.ubisoft = "ok";
  const { look } = await asks(w, user, NORD);
  w.friends.set(NORD, RECEIVED);
  await w.wait(6 * SECOND);
  w.ubisoft = "down";
  assert.deepEqual([(await look()).late, (await look()).asked.state], [true, "waiting"]);
  Object.assign(w, { ubisoft: "ok", stats: "down" });
  await w.wait(6 * SECOND);
  assert.deepEqual([(await look()).late, (await look()).asked.state], [true, "here"]);
  assert.equal(w.count("claims"), 0);
  // It has been seen, so it isn't looked for again.
  Object.assign(w, { ubisoft: "down", stats: "ok" });
  assert.equal((await look()).claim.status, "verified");
});

test("however many are waiting, Ubisoft is asked once in five seconds", async () => {
  const { w } = await friendly(), birch = await asks(w, w.user("Birch"), NORD), vesper = await asks(w, w.user("Vesper"), BIRCH);
  await w.wait(6 * SECOND);
  const before = reads(w);
  await Promise.all([birch.look(), vesper.look(BIRCH), birch.look(), vesper.look(BIRCH)]);
  await birch.look();
  assert.equal(reads(w), before + 1);
});

test("an account without a profile on PC can't be claimed that way", async () => {
  const { w } = await friendly();
  w.profiles.set(BIRCH_PS, siege(BIRCH, BIRCH_PS, "playstation", "Birch"));
  const { begun, said } = await asks(w, w.user("Birch"), BIRCH_PS);
  assert.deepEqual([begun.routes[0].state, begun.friend, said.status, said.error], ["unavailable", undefined, 501, "unsupported"]);
});

test("until the maker has signed in at Ubisoft there is no such way", async () => {
  const { w, read, enter, rule } = await friendly({ out: true }), user = w.user("Birch");
  const shut = async () => {
    const { begun, said } = await asks(w, user, NORD);
    assert.deepEqual([begun.routes[0].state, begun.friend, said.status, (await w.api(`claims/public?ids=${NORD}`)).routes.ubisoft], ["unavailable", undefined, 501, false]);
  };
  assert.deepEqual(await read(), { on: false, name: null, problem: null, saved: false });
  await shut();
  await enter();
  assert.equal((await w.api(`claims/public?ids=${NORD}`)).routes.ubisoft, true);
  assert.equal((await rule({ do: "ubisoft", out: true })).ok, true);
  assert.deepEqual(await read(), { on: false, name: null, problem: null, saved: false });
  await shut();
  // Nobody but an admin can do any of that.
  assert.equal((await w.api("admin/claims", { do: "ubisoft", out: true }, await w.signIn(user))).status, 404);
});

test("a sign-in that Ubisoft doesn't take, or that can't read friends, changes nothing", async () => {
  const { w, rule, read } = await friendly();
  for (const what of [{}, { remember: 7 }, { remember: "short" }, { remember: "a ticket with spaces in it" }, { ticket: "a-ticket-without-a-session" }, { remember: "a-ticket-ubisoft-never-gave" }])
    assert.deepEqual([(await rule({ do: "ubisoft", ...what })).problem, (await read()).on], ["refused", true]);
  w.ubisoft = "down";
  assert.equal((await rule({ do: "ubisoft", remember: "lasting-ticket-of-the-maker" })).problem, "unreachable");
  w.ubisoft = "friendless";
  assert.equal((await rule({ do: "ubisoft", remember: "lasting-ticket-of-the-maker" })).problem, "friends");
  assert.deepEqual(await read(), { on: true, name: FRIEND.name, problem: null, saved: false });
});

test("it stays signed in by itself for as long as Ubisoft lets it, with or without a lasting ticket", async () => {
  for (const lasting of [true, false]) {
    const { w, read } = await friendly({ lasting });
    await w.wait(40 * 24 * 60 * MINUTE);
    assert.deepEqual(await read(), { on: true, name: FRIEND.name, problem: null, saved: false });
    // Cleared out of memory, and with a ticket that Ubisoft has dropped before its time.
    w.env.ACCOUNTS.evict("accounts");
    if (lasting) w.tickets.clear();
    const { look } = await asks(w, w.user("Birch"), NORD);
    w.friends.set(NORD, RECEIVED);
    await w.wait(6 * SECOND);
    assert.equal((await look()).claim.status, "verified");
  }
});

test("an outage at Ubisoft signs nobody out, and a refusal does, and is told to the maker", async () => {
  const { w, read, enter } = await friendly();
  w.ubisoft = "down";
  await w.wait(3 * 24 * 60 * MINUTE);
  assert.deepEqual(await read(), { on: true, name: FRIEND.name, problem: "unreachable", saved: false });
  w.ubisoft = "ok";
  await w.wait(60 * MINUTE);
  assert.deepEqual(await read(), { on: true, name: FRIEND.name, problem: null, saved: false });
  w.ubisoft = "refused";
  await w.wait(2 * 24 * 60 * MINUTE);
  assert.deepEqual(await read(), { on: false, name: FRIEND.name, problem: "refused", saved: false });
  const tries = w.asked.length;
  await w.wait(5 * 24 * 60 * MINUTE);
  assert.equal(w.asked.length, tries, "it isn't tried over and over");
  w.ubisoft = "ok";
  assert.equal((await enter()).ok, true);
});

test("a claim made by a friend request can't be looked at again by itself, and isn't lost by that", async () => {
  const { w } = await friendly(), { token, look } = await asks(w, w.user("Birch"), NORD);
  w.friends.set(NORD, RECEIVED);
  await w.wait(6 * SECOND);
  await look();
  assert.deepEqual(code(await w.api("claims/recheck", { user: NORD }, token)), [501, "unsupported"]);
  assert.equal(w.rows("claims")[0].status, "verified");
});

test("with the login saved it signs itself back in once Ubisoft has signed it out", async () => {
  for (const lasting of [true, false]) {
    const { w, read } = await friendly({ lasting, login: LOGIN }), all = { on: true, name: FRIEND.name, problem: null, saved: true };
    assert.deepEqual([await read(), w.logins], [all, 1]);
    // It isn't used for as long as the ticket is good.
    await w.wait(10 * 24 * 60 * MINUTE);
    assert.deepEqual([await read(), w.logins], [all, 1]);
    // Signed out everywhere, and with somebody waiting: they notice nothing.
    const { look } = await asks(w, w.user("Birch"), NORD);
    w.tickets.clear(), w.remembered.clear(), w.env.ACCOUNTS.evict("accounts");
    w.friends.set(NORD, RECEIVED);
    await w.wait(6 * SECOND);
    assert.equal((await look()).claim.status, "verified");
    assert.deepEqual([await read(), w.logins], [all, 2]);
    // The same with nobody there, by itself, however often.
    w.tickets.clear(), w.remembered.clear();
    await w.wait(2 * 24 * 60 * MINUTE);
    assert.deepEqual([await read(), w.logins], [all, 3]);
  }
});

test("without the Worker's key no login is saved", async () => {
  const { w, rule } = await friendly({ out: true });
  w.remembered.add("lasting-ticket-of-the-maker");
  w.env.STATS_CC_KEY = "";
  const said = await rule({ do: "ubisoft", remember: "lasting-ticket-of-the-maker", login: LOGIN });
  assert.deepEqual([said.on, said.saved, said.unsaved, w.rows("ubisoft")[0].login], [true, false, "unreachable", null]);
});

test("a saved login lies there locked, and goes when the maker signs out", async () => {
  const { w, rule, read } = await friendly({ login: LOGIN }), kept = w.rows("ubisoft")[0].login;
  assert.ok(kept.length > 40 && ![LOGIN.email, LOGIN.password, btoa(LOGIN.email)].some((t) => w.everything().includes(t)));
  // The same login never looks the same twice, and with another key of the Worker's it can't be opened.
  assert.notEqual((await friendly({ login: LOGIN })).w.rows("ubisoft")[0].login, kept);
  assert.equal((await rule({ do: "ubisoft", out: true })).ok, true);
  assert.deepEqual([w.count("ubisoft"), (await read()).saved], [0, false]);

  const other = await friendly({ login: LOGIN });
  other.w.env.STATS_CC_KEY = "another";
  other.w.tickets.clear(), other.w.remembered.clear();
  await other.w.wait(2 * 24 * 60 * MINUTE);
  assert.deepEqual([await other.read(), other.w.logins], [{ on: false, name: FRIEND.name, problem: "refused", saved: false }, 1]);
});

test("a password that isn't right any more, or a two-step code, is never tried twice", async () => {
  for (const [change, problem] of [[{ password: "changed" }, "refused"], [{ login: "code" }, "code"]]) {
    const { w, read } = await friendly({ login: LOGIN });
    Object.assign(w, change);
    w.tickets.clear(), w.remembered.clear();
    await w.wait(30 * 24 * 60 * MINUTE);
    assert.deepEqual([await read(), w.logins, w.rows("ubisoft")[0].login], [{ on: false, name: FRIEND.name, problem, saved: false }, 2, null]);
  }
});

test("when Ubisoft can't take the login just now it is tried again, not often, until it does", async () => {
  for (const [how, most] of [[{ login: "limited" }, 25], [{ login: "blocked" }, 2]]) {
    const { w, read } = await friendly({ login: LOGIN });
    Object.assign(w, how);
    w.tickets.clear(), w.remembered.clear();
    await w.wait(2 * 24 * 60 * MINUTE);
    assert.deepEqual(await read(), { on: false, name: FRIEND.name, problem: how.login, saved: true });
    assert.ok(w.logins > 1 && w.logins <= 1 + most, `${how.login}: ${w.logins}`);
    w.login = "ok";
    await w.wait(25 * 60 * MINUTE);
    assert.deepEqual(await read(), { on: true, name: FRIEND.name, problem: null, saved: true });
  }
});

test("a login that doesn't work from here isn't saved, and the maker is told so", async () => {
  const { w, rule, read } = await friendly({ out: true });
  w.remembered.add("lasting-ticket-of-the-maker");
  const save = (login) => rule({ do: "ubisoft", remember: "lasting-ticket-of-the-maker", login });
  for (const [how, login, why] of [["code", LOGIN, "code"], ["blocked", LOGIN, "blocked"], ["ok", { ...LOGIN, password: "wrong" }, "refused"], ["ok", { email: 7 }, "refused"], ["ok", {}, "refused"]]) {
    w.login = how;
    assert.deepEqual(await save(login), { status: 200, ok: true, on: true, name: FRIEND.name, problem: null, saved: false, unsaved: why });
    assert.deepEqual([w.rows("ubisoft")[0].login, (await read()).on], [null, true]);
  }
  w.login = "ok";
  assert.equal((await save(LOGIN)).saved, true);
  // Signing in again without it lets go of it.
  assert.equal((await rule({ do: "ubisoft", remember: "lasting-ticket-of-the-maker" })).saved, false);
});
