// The accounts of people who signed in to Padloom (see worker/accounts.js). For Padloom's maker.
//
//   node tools/accounts.mjs                the accounts, the latest to be seen first
//   node tools/accounts.mjs find NAME      those with this in their name
//   node tools/accounts.mjs admin ID       gives an account the Admin tab
//   node tools/accounts.mjs unadmin ID     takes it away again
//
// This is the only way an account becomes an admin: it takes the key on this PC. An account is
// chosen by its Discord id and not by its name, since anyone can take a name.

import { ask, stop } from "./signed.mjs";

const [what = "list", who = ""] = process.argv.slice(2);
const clean = (text) => text.replace(/[\p{Cc}\p{Cf}]/gu, "");

if (what === "list" || (what === "find" && who)) {
  const { count, accounts } = await (await ask(`/api/accounts?find=${encodeURIComponent(who)}`)).json();
  console.log(`${count} account${count === 1 ? "" : "s"}.`);
  for (const a of accounts) console.log(`  ${a.id}  ${clean(a.name)} (${clean(a.shown)})  signed in on ${a.sessions}  first ${new Date(a.made).toISOString().slice(0, 10)}${a.admin ? "  ADMIN" : ""}${a.blocked ? "  blocked" : ""}`);
} else if ((what === "admin" || what === "unadmin") && /^\d{5,24}$/.test(who)) {
  const { ok } = await (await ask("/api/accounts/admin", { id: who, admin: what === "admin" })).json();
  console.log(ok ? `Done. Padloom shows it the next time it starts or its Settings are opened.` : "There is no account with that id. They have to sign in once first.");
} else {
  stop("Use: list, find NAME, admin ID, unadmin ID");
}
