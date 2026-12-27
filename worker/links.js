// Which Ubisoft account a PlayStation or Xbox account belongs to, asked of a service that can be
// trusted to know. Owning a Siege profile in Padloom (claims.js) rests on its answer.
//
// There is one more way, which needs nobody to be asked: a friend request from that account to
// Padloom's own (ubisoft.js).
//
// As for the consoles, nothing Padloom asks today can say whose an account is. Discord gives the stable id of someone's PlayStation or
// Xbox account, but knows no Ubisoft accounts. stats.cc knows those, but gives only the names of
// the console accounts that go with them, and a name proves nothing: it can be changed, and then
// taken by someone else. So until there is such a service nobody can claim a profile with a console
// account, and names are never gone by instead.
//
// To set one up, give its address (https) as PLATFORM_LINKS and its key as the secret
// PLATFORM_LINKS_KEY. It has to:
//
//   - Take POST to that address with "authorization: Bearer <the key>" and the JSON
//     {"type": "playstation" or "xbox", "id": "<the stable id>"}. The id is the one Discord gives for
//     a connection, as it is: a PlayStation account's id or an Xbox account's XUID, never a name.
//   - Answer 200 with {"type": ..., "id": ..., "ubisoft": "<uuid>" or null}: the type and id it was
//     asked about, and the id of the Ubisoft account that console account is linked to right now.
//     null says for certain that it is linked to none.
//   - Answer anything else, such as 503, whenever it can't be certain. That grants nothing and takes
//     nothing away.
//   - Know this from Ubisoft, Sony or Microsoft by id. If all it has to go by is names, or what
//     players say of themselves, it must not be used here.

import { accounts } from "./accounts.js";

const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;
const NOBODY = "00000000-0000-0000-0000-000000000000";

/** A uuid in the one form they are kept and compared in, or null for anything that isn't somebody's. */
export function uuid(text) {
  const id = typeof text === "string" ? text.toLowerCase() : "";
  return UUID.test(id) && id !== NOBODY ? id : null;
}

/** Whether there is a service to ask about console accounts. */
export const asks = (env) => /^https:\/\/./.test(env.PLATFORM_LINKS || "") && Boolean(env.PLATFORM_LINKS_KEY);

/** The ways there are to prove that a Ubisoft account is one's own: by a friend request from it, or by a console account Discord has verified. */
export async function routes(env) {
  const known = asks(env);
  return { ubisoft: (await accounts(env).ubisoft()).on, playstation: known, xbox: known };
}

/** The Ubisoft account a console account is linked to, or null when it certainly is linked to none. Throws when that can't be told. */
export async function linked(env, type, id) {
  if (!asks(env)) throw new Error("There is nobody to ask.");
  const got = await fetch(env.PLATFORM_LINKS, {
    method: "POST", redirect: "manual", signal: AbortSignal.timeout(10e3),
    headers: { authorization: `Bearer ${env.PLATFORM_LINKS_KEY}`, "content-type": "application/json", accept: "application/json" }, body: JSON.stringify({ type, id }),
  });
  if (got.status !== 200) throw new Error(`The links service answered ${got.status}.`);
  let said = null;
  try { said = await got.json(); } catch {}
  // An answer about anyone else, or one that says nothing clear, is no answer.
  if (said?.type !== type || said.id !== id) throw new Error("The links service answered about something else.");
  if (said.ubisoft === null) return null;
  const user = uuid(said.ubisoft);
  if (!user) throw new Error("The links service gave no Ubisoft account.");
  return user;
}
