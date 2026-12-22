# Shared profiles

`index.json` is the list Padloom shows under Profiles → Shared profiles, and that
[padloom.app/gallery.html](https://padloom.app/gallery.html) shows on the web.

People offer a profile from inside Padloom (Export → Offer to the gallery), which opens an issue
with the profile's share code. To list one, add an entry to `index.json`:

```json
{ "name": "…", "game": "…", "author": "…", "about": "…", "code": "padloom:…" }
```

Before adding one, paste its code into Padloom (Profiles → Paste code) and look through it.
Padloom says on import when a profile has actions that start a program; don't list those.
Entries whose code Padloom can't read are left out of the list by the app.
