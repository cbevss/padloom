// The search field: a platform, a name, and the players that fit as it is typed. With nothing
// typed yet it offers whoever was looked up last or has a star.

import * as ask from "./asks.js";
import { PLATFORMS, isName, playerPath, whole } from "./figures.js";
import { face, h, icon, platformName } from "./draw.js";

const LEAST = 3, WAIT = 220;
let made = 0;

/** `pick` is told who was chosen: their platform and their name. */
export function finder(pick, { big = false, label = "Search for a player", value = "" } = {}) {
  const id = `found-${++made}`;
  let hits = [], at = -1, timer = 0, asked = 0;
  const platform = h("select", { "aria-label": "Platform", on: { change: () => { ask.usePlatform(platform.value); input.focus(); look(); } } }, Object.entries(PLATFORMS).map(([v, name]) => h("option", { value: v }, name)));
  platform.value = Object.hasOwn(PLATFORMS, ask.lastPlatform()) ? ask.lastPlatform() : "pc";
  const list = h("ul", { id, role: "listbox", "aria-label": "Players", hidden: true, on: { mousedown: (e) => e.preventDefault() } });
  const input = h("input", { type: "text", name: "player", placeholder: label, "aria-label": label, role: "combobox", "aria-expanded": "false", "aria-controls": id, "aria-autocomplete": "list", autocomplete: "off", autocapitalize: "off", spellcheck: "false", maxlength: 32, value, "data-key": big ? "find-big" : "find",
    on: { input: () => look(), focus: () => look(), keydown: keys } });
  const said = h("p", { class: "said", role: "status" });
  const form = h("form", { role: "search", class: `finder ${big ? "big" : ""}`, action: "/r6", on: { submit: (e) => { e.preventDefault(); send(); }, focusout: (e) => !form.contains(e.relatedTarget) && close() } },
    h("div", { class: "field" }, h("span", { class: "box" }, platform, icon("down")), input, h("button", { type: "submit", class: "btn main", "aria-label": "Search" }, icon("search"), big ? h("span", {}, "Search") : null)), list, said);

  function close() {
    clearTimeout(timer);
    asked++;
    (list.hidden = true), (at = -1);
    input.setAttribute("aria-expanded", "false");
    input.removeAttribute("aria-activedescendant");
  }
  function choose(p) {
    close();
    input.value = "";
    input.blur();
    pick(p);
  }
  function send() {
    const name = input.value.trim(), exact = hits.find((p) => p.platform === platform.value && p.username.toLowerCase() === name.toLowerCase());
    if (at >= 0 && hits[at]) return choose(hits[at]);
    if (exact) return choose(exact);
    if (isName(name) && name.length >= 2) return choose({ platform: platform.value, username: name });
    said.textContent = name ? "Names have letters, numbers, dots, dashes and underscores in them." : "Type a player's name first.";
    input.focus();
  }
  function keys(e) {
    if (e.key === "Escape") return close();
    if (!["ArrowDown", "ArrowUp"].includes(e.key) || list.hidden || !hits.length) return;
    e.preventDefault();
    at = e.key === "ArrowDown" ? (at + 1) % hits.length : at <= 0 ? hits.length - 1 : at - 1;
    [...list.querySelectorAll("[role=option]")].forEach((o, i) => { o.setAttribute("aria-selected", String(i === at)); if (i === at) input.setAttribute("aria-activedescendant", o.id), o.scrollIntoView({ block: "nearest" }); });
  }
  function show(found, title, none) {
    (hits = found), (at = -1);
    input.removeAttribute("aria-activedescendant");
    const typed = input.value.trim().toLowerCase();
    list.replaceChildren(...[title && h("li", { class: "title", role: "presentation" }, title), ...found.map((p, i) => {
      const from = typed ? p.username.toLowerCase().indexOf(typed) : -1;
      const name = from < 0 ? p.username : [p.username.slice(0, from), h("mark", {}, p.username.slice(from, from + typed.length)), p.username.slice(from + typed.length)];
      return h("li", { role: "option", id: `${id}-${i}`, "aria-selected": "false", on: { click: () => choose(p) } }, face(p, 32), h("span", { class: "name" }, name), h("small", {}, p.level ? `Level ${whole(p.level)}` : platformName(p.platform)));
    }), !found.length && none && h("li", { class: "title", role: "presentation" }, none)].filter(Boolean));
    list.hidden = !list.firstChild;
    input.setAttribute("aria-expanded", String(!list.hidden));
  }
  function look() {
    clearTimeout(timer);
    said.textContent = "";
    const name = input.value.trim(), mine = ++asked;
    if (name.length < LEAST) {
      const known = [...ask.starred(), ...ask.recent()].filter((p, i, all) => all.findIndex((o) => o.id === p.id) === i && p.username.toLowerCase().startsWith(name.toLowerCase())).slice(0, 8);
      return show(known, known.length ? "Players you looked up" : null, name ? "Three letters or more find a player." : null);
    }
    timer = setTimeout(async () => {
      try {
        const found = (await ask.search(platform.value, name)).map((f) => f?.profile).filter((p) => p?.username);
        if (mine === asked) show(found.slice(0, 10), null, `Nobody found yet. Press Enter to look “${name}” up on ${platformName(platform.value)}.`);
      } catch (e) {
        if (mine === asked) show([], null, e.message);
      }
    }, WAIT);
  }
  return form;
}

/** Players this browser remembers, each a link to their page with a way to take them out. */
export function remembered(title, list, remove, says) {
  return list.length ? h("section", { class: "known" }, h("h2", {}, title), h("ul", {}, list.map((p) => {
    const row = h("li", {}, h("a", { href: playerPath(p) }, face(p, 38), h("span", {}, h("b", {}, p.username), h("small", {}, platformName(p.platform)))),
      h("button", { type: "button", class: "btn bare", "aria-label": `${says} ${p.username}`, on: { click: () => { remove(p); row.remove(); } } }, icon("close")));
    return row;
  }))) : null;
}
