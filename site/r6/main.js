// The Rainbow Six Siege player lookup at padloom.app/r6. This part finds out from the address
// which page to show and goes from one to the next without loading the whole site again.

import { place, playerPath } from "./figures.js";
import { button, h, hideTip, note, waiting } from "./draw.js";
import { finder } from "./find.js";
import { home } from "./home.js";
import { player } from "./player.js";
import { match } from "./match.js";
import { leaderboards } from "./board.js";
import { compare } from "./versus.js";

const PAGES = { home, player, match, leaderboards, compare };
const view = document.getElementById("view"), find = document.getElementById("finder"), places = [...document.querySelectorAll("#places a")];
let turn = 0;

/** What the keyboard is on, so it can be there again after the page has been drawn anew. */
const holding = () => { const el = document.activeElement; return view.contains(el) ? el.dataset.key || el.getAttribute("href") : null; };
const again = (key) => key && [...view.querySelectorAll("[data-key], a[href]")].find((el) => (el.dataset.key || el.getAttribute("href")) === key)?.focus({ preventScroll: true });

/** The address of this page with something else chosen on it. */
function chosen(of) {
  const next = new URLSearchParams(location.search);
  for (const [key, value] of Object.entries(of)) value === null ? next.delete(key) : next.set(key, value);
  const text = next.toString();
  return location.pathname + (text ? `?${text}` : "");
}

/** Goes to a page of the lookup. With `stay` it is the same page with something else chosen on it. */
function go(to, { stay = false } = {}) {
  const url = new URL(to, location.origin);
  if (!/^\/r6(\/|$)/.test(url.pathname)) return void location.assign(url);
  if (stay) history.replaceState({}, "", url);
  else history.replaceState({ y: scrollY }, ""), history.pushState({}, "", url);
  return show({ y: stay ? null : 0 });
}

async function show({ y = null } = {}) {
  const mine = ++turn, at = place(location.pathname), params = new URLSearchParams(location.search), live = () => mine === turn;
  hideTip();
  find.hidden = at?.page === "home";
  const on = { home: "/r6", player: "/r6", match: "/r6", leaderboards: "/r6/leaderboards", compare: "/r6/compare" }[at?.page];
  places.forEach((a) => (a.getAttribute("href") === on ? a.setAttribute("aria-current", at.page === "home" || on !== "/r6" ? "page" : "true") : a.removeAttribute("aria-current")));
  view.setAttribute("aria-busy", "true");
  if (!view.querySelector(":scope > :not(noscript)")) view.replaceChildren(waiting(6));
  const cx = {
    at, params, go, live,
    /** Chooses something on this page: null takes it out of the address again. */
    set: (of) => go(chosen(of), { stay: true }),
    /** The same for a part that draws itself again: only the address is told. */
    keep: (of) => history.replaceState(history.state, "", chosen(of)),
    paint(title, ...kids) {
      if (!live()) return;
      const key = holding();
      view.replaceChildren(...kids.flat(9).filter(Boolean));
      document.title = title ? `${title} | Padloom` : "Rainbow Six Siege stats: look up any player";
      if (y !== null) scrollTo({ top: y, behavior: "instant" });
      // On a phone the tabs are wider than the page: the one that is open has to be in sight.
      const tab = view.querySelector(".tabs [aria-current]");
      if (tab) tab.parentElement.scrollLeft = tab.offsetLeft - 48;
      again(key);
    },
  };
  try {
    if (!at) cx.paint("Nothing here", h("h1", {}, "There is nothing at this address"), note("The link may be cut short, or the player's name has something in it that names can't have.", button("Search for a player", () => go("/r6"), { kind: "main" })));
    else await PAGES[at.page](cx);
  } catch (e) {
    if (e.status === undefined) console.error(e);
    cx.paint("Not looked up", h("h1", {}, e.status === undefined ? "Something went wrong" : "That couldn't be looked up"), note(e.status === undefined ? "This page couldn't be drawn. If it keeps happening, report it from the link at the bottom." : e.message, button("Try again", () => show(), { kind: "main" }), button("Search for a player", () => go("/r6"))));
  } finally {
    if (live()) view.removeAttribute("aria-busy");
  }
}

find.append(finder((p) => go(playerPath(p))));
document.addEventListener("click", (e) => {
  const a = e.target.closest?.("a[href]");
  if (!a || e.defaultPrevented || e.button || e.metaKey || e.ctrlKey || e.shiftKey || e.altKey || a.target || a.origin !== location.origin || !/^\/r6(\/|$)/.test(a.pathname) || (a.hash && a.pathname === location.pathname)) return;
  e.preventDefault();
  go(a.href);
});
history.scrollRestoration = "manual";
addEventListener("popstate", (e) => show({ y: e.state?.y ?? 0 }));
show();
