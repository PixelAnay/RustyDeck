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

### Override keys

Each override table (`profile`, `pages.<pageId>`, `widgets."<pageId>/<widgetId>"`) takes these keys. A missing key
inherits (profile, then page, then widget wins). The agent refuses a save with a bad value (422 with a sentence such as
`` `widgets.home/cpu.opacity` must be a whole number from 20 to 100 ``). The panel clamps numbers and drops anything else
invalid.

| Key | Values | CSS variable (panel) | Effect |
|---|---|---|---|
| `font` | font id, 1 to 64 chars | `--font`, `font-family` | typeface |
| `scale` | 50 to 200 | `--scale`, `--fs-*` | text size, percent |
| `radius` | 0 to 32 | `--radius-widget` | corner radius, px |
| `gap` | 0 to 32 | `--grid-gap` (profile, page), `--inner-gap` (widget) | spacing, px |
| `padding` | 0 to 32 | `--card-padding`, `--pad` | widget padding, px |
| `border` | 0 to 4 | `--card-border` | border width, px |
| `surface` | `card`, `flat`, `borderless` | `data-surface` on the slot | fill and border |
| `accent` | `#rrggbb` only | `--accent`, `--accent-contrast`, `--focus` | needle, bars, fills. `--accent-contrast` is the readable text color on the accent, taken from the theme's own colors or plain black or white; `--focus` falls back to the text color when the accent is under 3:1 on the surface. A profile accent beats the owner's `settings.accent` |
| `background` | `#rrggbb` or `transparent` | `--card-bg` | widget surface color (the frame's fill layer) |
| `text` | `#rrggbb` only | `--text`, `--text-muted` | primary text. Muted text is the same color at alpha 0.72 (`rgba()`, no `color-mix`, so it works on Chromium 80). Set on the widget slot only, resolved profile < page < widget |
| `opacity` | whole number 20 to 100 | `--widget-opacity` (0.2 to 1) | opacity of the widget background layer only; text and content stay opaque |
| `align` | `start`, `center`, `end` | `--align`, `--justify` | `text-align` of the content and `justify-content` of the main value row |
| `titles` | `true`, `false` | `--title-display` (`block` or `none`) | shows or hides the widget's small title row (`.w-label` directly in the widget body) |
| `valueScale` | whole number 50 to 200 | `--value-scale` (0.5 to 2) | multiplies `--fs-value` and the hero value size (`.w-value`, `.w-hero`) |

All colors are lowercase or uppercase `#rrggbb`. Three-digit hex, named colors and `rgb()` are refused.

### Contrast warning

`contrastRatio(a, b)`, `contrastReport(text, background)` (`{ratio, warn}`, warn when under 4.5:1), `mixHex` and
`isHexColor` are exported from `@rustydeck/sdk` (`web/packages/sdk/src/contrast.ts`). The editor can import them from
there. The panel never rejects a low-contrast pair: it keeps the choice, and `appearance.contrast(pageId, widgetId)`
(`web/apps/panel/src/shell/appearance.ts`) returns the report for the resolved text and background (theme colors fill
what is not set, `opacity` blends the background over the page), or `null` when neither is customized. A widget with a
low pair also gets `data-contrast="low"` on its slot.

## `settings.public`

```json
{"units": "metric", "clock24h": true, "language": "en", "theme": "system", "accent": "#ff8800", "brightness": 60}
```

The keys `units`, `clock24h`, `language`, `theme`, `accent` and `brightness` of `settings.toml`, and nothing else (a
key missing from the file is missing here). `accent` is `#rrggbb` (hex digits, either case) and `brightness` is a whole
number from 0 to 100, a hint for the panel (the phone app may map it to the screen brightness or a dimming layer). The
config API refuses a save with another shape (422 with the reason), so the panel can trust both values. Source:
`public_settings.rs`. It is published from the saved file at startup, replacing the built-in defaults that
`sources::publish_core` publishes first, and after every save of the `settings` section.

## Font route `GET /asset/font/<id>`

Read-only, `font/ttf`, `font/otf` or `font/woff2` chosen from the file's first bytes, `nosniff`, 404 for an unknown id.

| Listener | Served | Auth |
|---|---|---|
| Local (127.0.0.1) | yes | Host and Origin pinned, no token needed for the static GET |
| USB | yes | device key (as `/ws`) |
| Wi-Fi | yes, since this change | paired device: `Authorization: Bearer <device token>`, or the browser cookie. A same-origin font fetch carries no `Origin` header, so for this one read-only GET the cookie is accepted without it (`pairing::http::device_auth_read`); `origin_guard` still refuses cross-site fetches |

The writable routes (`/api/fonts`, upload and delete) stay on the local listener only.

## Artwork route `GET /asset/<id>`

Album art and other agent-made images. Served on the Wi-Fi listener to paired devices (bearer token) and the paired
browser cookie, read only, from the same route layer as the fonts (`pairing::http::device_auth_read`). Ids exist only
in the agent's own asset store (`art-` plus hex); anything else is a 404, there is no path input. Same size cap
(2 MB per asset), type sniffing (images only, anything else is `application/octet-stream`) and `nosniff` as on the
local and USB routes. See SECURITY.md (route table) and BLUEPRINT D-026.
