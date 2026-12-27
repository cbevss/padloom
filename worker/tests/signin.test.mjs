import assert from "node:assert/strict";
import test from "node:test";
import { MINUTE, SECOND, id, psn, world, xbox } from "./fakes.mjs";

test("a normal sign-in asks for who someone is and nothing more", async () => {
  const w = world(), user = w.user("Nordwind", [psn("7000000001", "Nordwind")]);
  const { scope, code, kept } = await w.browse(user);
  assert.equal(scope, "identify");
  const got = await w.api("account/session", { code, secret: kept });
  assert.deepEqual(got.account, { id: user, name: "nordwind", shown: "Nordwind", avatar: "", admin: false });
  assert.ok(!w.asked.some((a) => a.path.endsWith("/connections")));
  assert.equal(w.revoked.length, 1);
  assert.equal(w.tokens.size, 0);
  assert.equal((await w.api("claims", undefined, got.token)).connections, null);
  assert.equal(w.count("connections"), 0);
  assert.equal(w.env.ACCOUNTS.of("accounts").storage.alarm, null);
  // The code worked once, and never with another secret.
  assert.equal((await w.api("account/session", { code, secret: kept })).kind, "bad_code");
  assert.deepEqual(Object.keys((await w.api("account", undefined, got.token)).account), ["id", "name", "shown", "avatar", "admin"]);
});

test("anything but for=claim is a normal sign-in", async () => {
  const w = world(), user = w.user("Birch");
  assert.equal((await w.browse(user, { ask: "&for=Claim" })).scope, "identify");
  assert.equal((await w.browse(user, { ask: "&for=" })).scope, "identify");
});

test("signing in to claim keeps the PlayStation and Xbox connections for ten minutes, and no key", async () => {
  const w = world(), user = w.user("Nordwind", [psn("7000000001", "Nordwind"), xbox("2533000000000001", "Nord wind", { verified: false }), xbox("2533000000000002", "Old", { revoked: true }), { id: "github-of-nordwind", name: "nordwind", type: "github", verified: true }]);
  const { scope, code, kept } = await w.browse(user, { claim: true });
  assert.equal(scope, "identify connections");
  assert.equal(w.revoked.length, 1);
  assert.equal(w.tokens.size, 0);
  const { token } = await w.api("account/session", { code, secret: kept });
  const { connections } = await w.api("claims", undefined, token);
  assert.deepEqual(connections, { state: "ready", until: Date.now() + 10 * MINUTE, list: [
    { type: "playstation", name: "Nordwind", state: "verified" }, { type: "xbox", name: "Nord wind", state: "connected" }, { type: "xbox", name: "Old", state: "revoked" }] });
  assert.ok(!w.everything().includes("github"));
  assert.ok(!w.revoked.some((t) => w.everything().includes(t)));
  assert.ok(!w.everything().includes(token));

  // They are another session's business only once they sign in there, and gone after ten minutes, not just passed over.
  const other = await w.signIn(user);
  assert.equal((await w.api("claims", undefined, other)).connections, null);
  await w.wait(10 * MINUTE + 2 * SECOND);
  assert.equal(w.count("connections"), 0);
  assert.equal((await w.api("claims", undefined, token)).connections, null);
  assert.equal((await w.api("account", undefined, token)).status, 200);
});

test("connections nobody picked up are cleared away with their code", async () => {
  const w = world(), user = w.user("Nordwind", [psn("7000000001", "Nordwind")]);
  await w.browse(user, { claim: true });
  assert.ok(w.everything().includes("7000000001"));
  await w.wait(2 * MINUTE + 2 * SECOND);
  assert.ok(!w.everything().includes("7000000001"));
});

test("what Discord granted counts, not what it was asked for", async () => {
  const w = world(), user = w.user("Nordwind", [psn("7000000001", "Nordwind")]);
  const token = await w.signIn(user, { claim: true, grants: "identify" });
  assert.deepEqual((await w.api("claims", undefined, token)).connections, { state: "denied", until: Date.now() + 10 * MINUTE, list: [] });
  assert.ok(!w.asked.some((a) => a.path.endsWith("/connections")));
  assert.equal((await w.api("account", undefined, token)).status, 200);
});

test("changing one's mind at Discord ends as it always did", async () => {
  const w = world(), user = w.user("Nordwind");
  for (const claim of [false, true]) {
    const { error, code } = await w.browse(user, { claim, denies: true });
    assert.equal(error, "denied");
    assert.equal(code, undefined);
  }
  assert.equal(w.count("sessions") + w.count("codes"), 0);
});

test("when Discord can't give the connections, signing in works and nothing is made up", async () => {
  for (const how of ["down", "late", "odd"]) {
    const w = world(), user = w.user("Nordwind", [psn("7000000001", "Nordwind")]);
    w.discord = how;
    const token = await w.signIn(user, { claim: true });
    assert.equal((await w.api("claims", undefined, token)).connections, null, how);
    assert.equal(w.revoked.length, 1);
  }
});

test("when Discord doesn't even say who it is, nobody is signed in and its key still goes back", async () => {
  for (const claim of [false, true]) {
    const w = world(), user = w.user("Nordwind", [psn("7000000001", "Nordwind")]);
    w.discord = "silent";
    assert.equal((await w.browse(user, { claim })).error, "failed");
    assert.equal(w.revoked.length, 1);
    assert.equal(w.count("accounts"), 0);
  }
});

test("an accounts store from before claims takes the new columns", async () => {
  const w = world(), { storage } = w.env.ACCOUNTS.of("accounts");
  for (const [table, column] of [["started", "claim"], ["codes", "links"]]) storage.sql.exec(`ALTER TABLE ${table} DROP COLUMN ${column}`);
  storage.sql.exec("DROP TABLE claims");
  w.env.ACCOUNTS.evict("accounts");
  const user = w.user("Birch", [xbox("2533000000000003", "Birch")]);
  assert.equal((await w.api("claims", undefined, await w.signIn(user, { claim: true }))).connections.list.length, 1);
});

test("nothing about claims is for someone who isn't signed in, but the marks", async () => {
  const w = world();
  for (const [path, body] of [["claims"], ["claims/begin", { profile: id(1) }], ["claims/check", {}], ["claims/confirm", {}], ["claims/main", {}], ["claims/look", {}], ["claims/recheck", {}], ["claims/remove", {}], ["claims/recover", {}], ["presence", {}], ["presence/leave", {}]])
    for (const token of [undefined, "A".repeat(43)]) {
      const got = await w.api(path, body, token);
      if (path.startsWith("presence") && token) continue;
      assert.deepEqual([got.status, got.error], [401, "signin"], path);
    }
  assert.equal((await w.api("claims/public?ids=" + id(1))).status, 200);
  assert.equal(w.asked.length, 0);
});
