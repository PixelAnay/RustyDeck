# Appearance and public settings topics (agent side)

Contract for the panel. Both topics are published by the agent at startup from the saved files and again on every
save. They are not demand-gated: they exist before anyone subscribes, so the first `sub` gets a `snap` at once. Every
listener (local, USB, Wi-Fi paired device, Wi-Fi browser) serves them like any other topic.

## `appearance`

```json
{
  "appearance": {"schema": 1, "profile": {"font": "fira-sans", "scale": 110}, "pages": {}, "widgets": {}},
  "themes": [{"name": "night-owl", "tokens": {"accent": "#ff8800"}, "css": ".a { color: red }"}],
  "fonts": [{"id": "fira-sans", "family": "Fira Sans", "url": "/asset/font/fira-sans"}]
}
```

- `appearance` is the `appearance.toml` section as the editor saves it (`/api/config/appearance`).
- `themes` is the `themes` list of `themes.toml`. It is `[]` when there are none.
- `fonts` lists the uploaded fonts. `url` is a path relative to the origin the client is on, so the panel can use it
  in `@font-face` on every listener.
- The topic is republished (revision goes up) when `appearance.toml` or `themes.toml` is saved, and when a font is
  uploaded or deleted. A save that changes nothing in the payload does not bump the revision.
- Source: `config_api.rs` (`appearance_payload`, `ConfigApi::publish_appearance`), fonts hook in `fonts.rs`.

## `settings.public`

```json
{"units": "metric", "clock24h": true, "language": "en", "theme": "system"}
```

The four keys `units`, `clock24h`, `language` and `theme` of `settings.toml`, and nothing else (a key missing from the
file is missing here). It is published from the saved file at startup, replacing the built-in defaults that
`sources::publish_core` publishes first, and after every save of the `settings` section.

## Font route `GET /asset/font/<id>`

Read-only, `font/ttf`, `font/otf` or `font/woff2` chosen from the file's first bytes, `nosniff`, 404 for an unknown id.

| Listener | Served | Auth |
|---|---|---|
| Local (127.0.0.1) | yes | Host and Origin pinned, no token needed for the static GET |
| USB | yes | device key (as `/ws`) |
| Wi-Fi | yes, since this change | paired device: `Authorization: Bearer <device token>`, or the browser cookie. A same-origin font fetch carries no `Origin` header, so for this one read-only GET the cookie is accepted without it (`pairing::http::device_auth_read`); `origin_guard` still refuses cross-site fetches |

The writable routes (`/api/fonts`, upload and delete) stay on the local listener only. Artwork (`/asset/<id>`) is
still not served on the Wi-Fi listener. This route table belongs in `SECURITY.md`; that file was outside the scope of
this change, so add the Wi-Fi font row there.
