# DESIGN.md

Visual and interaction direction for RustyDeck. This file is the source of truth for how RustyDeck looks, moves and
reads. Every major decision has a one-line reason next to it. If you change a decision, change the reason too.

UI work reads this file first, then applies the antislop rules (mode: during). See `AGENTS.md` section 7.

---

## 1. Design read

> Reading this as: an always-on desk instrument panel (phone) plus its layout editor (browser), for PC power users
> and developers, in a calm instrument-panel style. Dial: **ENERGY 1 / RHYTHM 2 / MOTION 1**.

| Dial | Value | Reason |
|---|---|---|
| ENERGY | 1 (calm) | The panel sits in peripheral vision all day. It should be read at a glance, not compete for attention. |
| RHYTHM | 2 (balanced) | Widgets differ in size and weight by their importance. Pages are not uniform grids of equal cards. |
| MOTION | 1 (state changes only) | Every frame costs battery on an always-on screen. Motion only confirms touch and explains a change. |

**Personality in three words:** quiet, exact, trustworthy.

**What it should feel like:** a well-made hardware instrument. Clear numerals, honest units, one warm accent like the
backlight of an analog meter, and nothing that moves unless something changed.

**What it must not feel like:** a gaming RGB dashboard, a crypto ticker, a generic admin template, or a glass-and-glow
concept shot.

## 2. Two surfaces, one system

| Surface | Where | Default theme | Main job |
|---|---|---|---|
| **Panel** | Phone WebView, browser panel | Dark | Show live values and take quick touches from 50 to 80 cm away |
| **Editor** | Browser at `127.0.0.1` | Follows the system (light or dark) | Build pages, set up connections and widgets |

Both use the same tokens, type and components (`web/packages/ui`). The panel is denser in meaning and larger in type.
The editor is denser in controls and smaller in type.

## 3. Color

### 3.1 Palette

Core palette: one neutral family (warm graphite) + one accent (rust). Status colors are semantic, used only to mark
a real state.

| Token | Dark (panel default) | Light (editor option) | Reason |
|---|---|---|---|
| `--bg` | `#111214` | `#F6F5F2` | Near-black saves power on OLED and avoids the harsh look of pure black next to lit pixels. Light is warm paper, not clinical white. |
| `--surface` | `#1A1B1E` | `#FFFFFF` | One step above the background. Widgets separate by tone, not by shadow. |
| `--surface-raised` | `#232428` | `#FFFFFF` + border | Popovers, sheets, the inspector. |
| `--border` | `#2E3034` | `#DDDAD3` | Hairline separation where tone is not enough. |
| `--text` | `#ECEAE6` | `#1C1B19` | Warm off-white and off-black, easier on the eyes over hours. |
| `--text-muted` | `#9C9A94` | `#5E5C57` | Labels and units. About 6.7:1 on the background in both themes (WCAG AA). |
| `--accent` | `#E0763A` | `#B4531F` | Rust: ties to the name, reads like an analog meter backlight, and stays out of the default blue and purple. About 6.1:1 (dark) and 5.0:1 (light). |
| `--accent-contrast` | `#111214` | `#FFFFFF` | Text on accent fills. |
| `--ok` | `#5BAF7A` | `#2F7A4C` | Healthy state only (connected, passing CI). |
| `--warn` | `#D8B24A` | `#8A6A12` | Needs attention soon (quota near limit, high temperature). Yellower than the accent so the two never get confused. |
| `--crit` | `#E05A4F` | `#B3342A` | Something is wrong or waiting on the user (approval, failure, offline). |

Contrast values above are computed for text on `--bg`. Any new pairing must be checked (antislop R-25) before use.

### 3.2 Where the accent goes

The accent is the one deliberate highlight. It appears in exactly these places:
- The current value marker on gauges and charts (the "needle").
- The single primary action in a view (for example **Save** in a dialog, **Pair this phone** in onboarding).
- The current page dot and the selected widget outline in the editor.
- Focus rings.

It never appears on borders, backgrounds, icons in general, or more than one button per view. Reason: an accent used
everywhere stops pointing at anything.

### 3.3 Status color rules
- Status color marks a real, current state. No decorative dots.
- Status is never color alone: it always comes with an icon shape or a word ("Offline", "Waiting", "92 %").
- A widget value turns `--warn` or `--crit` only past a threshold the user can see and change.

### 3.4 Themes and user themes
- Built-in: **Graphite** (dark, default for the panel), **Paper** (light), **Black** (pure `#000000` background for
  OLED night use), **System** (editor only: follows the OS).
- A theme is a token file (`themes/<name>.toml`). Users can copy one and change any token. Advanced users can add a
  CSS file per theme (see BLUEPRINT.md section 13.5).
- Album-art tint (from the original) is offered as an option on the Now playing widget only, never on the whole page.
  Reason: page-wide color shifts break the calm read.

## 4. Typography

### 4.1 Typeface
**IBM Plex Sans** for everything, **IBM Plex Mono** only for code, logs and command output.

Reason: Plex was drawn for engineering contexts, has true tabular figures for numbers that change every second, comes in
a condensed width for dense widgets, is open source (OFL), and is not the default AI pick. It is bundled as subset WOFF2
files so the phone never needs the internet to render text.

Rules:
- All live numbers use `font-variant-numeric: tabular-nums` so digits do not shift as values change.
- Units render smaller and in `--text-muted` next to the value: `47` `Â°C`. The value is the hero, the unit explains it.
- No all-caps labels with wide letter spacing. Labels are sentence case.
- Users can pick another font or upload their own (BLUEPRINT.md section 13.5). The scale below still applies.

### 4.2 Scale

Panel sizes are in container-relative units so a widget scales with its grid cell. The base below is for a 1x1 cell on
a 6-inch phone in landscape.

| Role | Panel | Editor | Weight | Use |
|---|---|---|---|---|
| Hero value | 2.6 to 4.5 rem (scales with widget) | n/a | 500 | Clock, the main number of a metric tile |
| Value | 1.5 rem | 1.25 rem | 500 | Secondary numbers |
| Title | 1.0 rem | 1.0 rem | 600 | Widget title, section headers |
| Body | 0.9 rem | 0.875 rem | 400 | Lists, descriptions |
| Label | 0.8 rem | 0.8 rem | 500 | Field labels, units, captions |
| Micro | 0.7 rem | 0.75 rem | 500 | Timestamps, axis ticks (never smaller) |

Reason for the panel scale: text must be readable from arm's length on a 5 to 6 inch screen. Nothing on the panel
goes below 0.7 rem.

## 5. Space, shape, elevation

### 5.1 Spacing scale
`2, 4, 8, 12, 16, 24, 32, 48` px. Tokens `--space-1` to `--space-8`.
- Panel widget gap: 8 px default (user setting 0 to 24).
- Widget inner padding: 12 px default (user setting 0 to 24).
- Editor sections separate with 24 or 32 px; related controls with 8 or 12 px.

Reason: whitespace groups things. Using different steps for "related" and "separate" is what makes a page readable
without boxes around everything.

### 5.2 Radius
| Element | Radius | Reason |
|---|---|---|
| Widget card | 10 px | Soft enough to feel like a device bezel, not a pill. |
| Buttons, inputs | 6 px | Clearly a control, distinct from a card. |
| Chips, small tags | 4 px | Small things with small corners. |
| Dialogs, sheets | 12 px | The largest surface gets the largest corner. |
Users can change the widget radius (0 to 32 px). These radii describe the panel only. The editor has no rounding at all (see 5.2.1).

#### 5.2.1 Editor lines and corners (D-025)
- **Square corners.** Every editor radius token is 0. No circles, no pills, no rounded toggles. Reason: the editor is a drafting surface for a grid of rectangles, and square corners match the canvas it edits.
- **Dotted lines.** Every border and divider is a 1 px dotted line: `--line` (strong, for controls and zones) or `--line-soft` (quiet, for list rows and section rules). Reason: dotted lines separate without adding weight, so whitespace carries the grouping. Strong dotted lines are 3:1 or better against the background in all three themes.
- **No card boxes.** Sections are grouped by spacing and a dotted rule. A box is used only for things that float or are separate (menus, the empty state, alerts).
- **Accent use.** The rust accent marks the primary button, the focus ring, and selection (current nav item, current page, selected widget). Nothing else.
- **Switches** are a square dotted track with a square thumb; on moves the thumb right and darkens it.
- **Layout screen** fills the viewport on windows 900 px and wider. The library, canvas and inspector scroll inside themselves, and the canvas is the largest grid-shaped rectangle that fits the middle zone. Below 900 px the page scrolls and the inspector is a bottom sheet.

### 5.3 Elevation
- Panel: **no shadows.** Widgets separate by surface tone. Reason: shadows on a dark, always-on screen add blur work
  for the GPU and read as visual noise.
- Editor: one shadow level, used only for floating things (menus, popovers, dialogs, the dragged widget).
- No glass, blur or glow anywhere by default. Reason: `backdrop-filter` crashed GPU drivers on old phones in the
  original, and it costs battery. A user theme may add it at its own risk.

## 6. Identity motif: the scale line

RustyDeck's repeated mark is the **scale line**: a hairline with small tick marks, like the scale on an analog meter.
- Metric tiles show the value over a short scale line with the current position marked in the accent.
- Gauges use ticks around the arc instead of a thick filled ring.
- Charts use tick marks on the axis instead of grid lines across the plot.
- Progress (quotas, timers, downloads) uses the same line with a filled segment.
- The editor no longer draws tick marks under its navigation (D-025). The current item has a 2 px accent rule under its label; the dotted lines are the editor's own voice.

Reason: it gives every data widget the same "instrument" voice, it is specific to a monitoring product, and it is
cheap to draw (a few lines, no gradients).

## 7. Iconography

- **Phosphor Icons**, regular weight for actions, fill weight for "on" states (for example mic on vs mic off).
  Reason: it has paired outline and filled forms for toggle states, a slightly heavier stroke that reads on small
  screens, and an MIT license. Bundled as an SVG sprite with only the icons we use.
- Icons are 20 px in the editor and 24 px or larger on the panel.
- Every icon must be relevant to its action. If no icon fits, use a text label.
- Icon-only buttons have an accessible label. Status icons pair with text.
- No emoji in UI text. Users may choose emoji for their own shortcut buttons; that is their content.

## 8. Layout

### 8.1 Panel
- Grid: 12 columns x 6 rows in landscape, 6 x 12 in portrait. Tablets may add rows.
- One focal widget per page: the template puts the most important widget in the largest slot, top left.
- Page indicator: small dots at the bottom edge; the current one in the accent. Hidden by user choice.
- Edge padding 8 px default, so widgets do not touch the bezel.
- Overlays (notifications, approval cards) slide in from the top edge and take at most half the screen height.

### 8.2 Editor
Three zones, canvas first:

```
+---------------------------------------------------------------+
| RustyDeck  [Pages] [Connections] [Actions] [Rules] [Settings]  |  phone status  Undo Redo |
+--------------+----------------------------------+-------------+
| Pages        |                                  | Inspector   |
|  Home        |        Canvas (phone frame,      |  (selected  |
|  System      |        live preview, 12x6)       |   widget or |
| ------------ |                                  |   page)     |
| Add widget   |                                  |             |
|  [search /]  |                                  |             |
|  categories  |                                  |             |
+--------------+----------------------------------+-------------+
```

- The canvas and the widget search are visible without scrolling at 1280 x 720.
- The inspector shows the selected widget's options, generated from its manifest, with **Basic** fields first and an
  **Advanced** disclosure for the rest.
- Edits apply instantly to the live preview and to connected phones (BLUEPRINT.md section 14). Undo and Redo are
  always visible. There is no Save button for layout work, and no restart is ever needed.
- One search box (`/` to focus) finds widgets, settings and pages.
- At narrow widths (under 900 px) the inspector becomes a bottom sheet and the page list a drawer. The editor must
  work on a tablet and stay usable on a phone (R-03).

## 9. Components

Every component lives in `web/packages/ui`, has all states listed, and works by keyboard.

| Component | States | Notes |
|---|---|---|
| Button (primary, secondary, quiet, danger) | default, hover, active, focus, disabled, busy | One primary per view. Busy shows a short label ("Pairing") not a spinner alone. |
| Icon button | same | Always has `aria-label`. Minimum target 44 x 44 px on touch. |
| Toggle | off, on, focus, disabled | Label on the left, toggle on the right. |
| Text field, number field | default, focus, invalid, disabled | Visible label above, help or error text below. Units inside the field on the right. |
| Select, segmented control | same | Segmented for 2 to 4 options, select for more. |
| Slider | default, dragging, focus, disabled | Shows the value as text. Arrow keys step. |
| Widget card | normal, stale, needs setup, error, editing, selected | See section 10. |
| Toast | info, ok, warn, crit | Auto-hides after a set time unless it needs action. |
| Approval card | waiting, answering, answered, expired | High-risk variant needs a hold or a second tap. |
| Dialog, sheet | open, closing | Escape closes. Focus is trapped and returned. |
| Page dots | current, other, attention | Attention adds a small count, not a pulse. |

## 10. Widget states

Every widget renders all of these. No widget shows a blank box or a bare spinner.

| State | What it shows | Example |
|---|---|---|
| **Live** | The value | `47 Â°C` |
| **Loading** (first data only) | The widget title and a short "Waiting for data" line | Shown at most a few seconds after page load |
| **Stale** | Last value in `--text-muted` plus its age | `47 Â°C Â· 2 min ago` |
| **Needs setup** | What is missing and one action | "Connect Home Assistant to see your lights. Open setup" (opens the editor on the right card) |
| **Not available** | Why, in plain words | "GPU temperature is not reported by this computer." |
| **Error** | What failed and what to do | "Could not reach api.open-meteo.com. Retrying in 30 s." |
| **Offline** (agent unreachable) | Last values dimmed, one panel-level banner, not one per widget | "PC not connected. Showing values from 14:02." |

Unknown values are shown as an en-space and a muted "No data", never as `0`.

## 11. Motion

MOTION 1. Each motion below has a purpose. Nothing else moves.

| Motion | Duration | Purpose |
|---|---|---|
| Button and key press | 80 ms scale to 0.97 + color change | Confirms the touch registered |
| Page swipe | Follows the finger, settles in 180 ms | Direct manipulation; shows where the next page is |
| Toast and approval card in | 160 ms slide from top | Explains where the new item came from |
| Value changes | **None** (instant) | Tweening every second would keep the GPU busy all day |
| Gauge needle | Optional 150 ms, off by default | Only if the user enables smooth gauges |
| Editor drag and drop | Ghost follows the pointer; drop settles in 120 ms | Shows where the widget will land |

Rules:
- No looping animations on the panel. No pulsing dots, shimmer skeletons, spinners that run while idle.
- `prefers-reduced-motion: reduce` removes all slides; changes become instant.
- Easing: `cubic-bezier(0.2, 0, 0, 1)` for everything. One curve, so motion feels like one system.

## 12. Panel care (design side)

The panel is on for hours. Design choices that protect the screen and the battery:
- Dark default, no large bright areas. The Black theme for night.
- Burn-in protection: the whole layout shifts by 1 to 4 px every few minutes. Large static bright elements are avoided.
- Night mode: a dim clock with the essentials, at a user-set brightness, on a schedule or when the room is dark.
- Nothing animates when values do not change, so the WebView draws no frames.

## 13. Writing

- Plain, specific, sentence case. "Pair this phone", not "Get started".
- Say what happened and what to do next. "Phone not found. Check that USB debugging is on." not "Error 3".
- No em dashes in UI text. No marketing words (powerful, seamless, next generation). No exclamation marks.
- Numbers with units and a space: `12 %`, `47 Â°C`, `3.2 MB/s`. Follow the user's locale for decimals and time.
- Placeholders say what goes there: "Folder path", "https://example.com/feed.xml". Never fake names or fake data.

## 14. Accessibility

- WCAG AA contrast for all text in every built-in theme. A contrast test runs in CI over the token pairs.
- Every control reachable by keyboard in the editor, with a visible focus ring (2 px accent, 2 px offset).
- The editor canvas is keyboard-operable: arrows move the selected widget, Shift+arrows resize, Delete removes,
  Ctrl+D duplicates, Ctrl+Z and Ctrl+Shift+Z undo and redo.
- Touch targets on the panel at least 44 x 44 px, even when a widget looks small.
- `cursor: pointer` on every enabled control, `not-allowed` on disabled ones.
- RTL languages use logical CSS properties (`margin-inline-start`), so layouts mirror correctly.
- Text scales with the user's font-size setting without clipping; widgets truncate with an ellipsis and show the full
  text on long press.

## 15. Assets

- No logo exists yet. Until the owner provides or approves one, the product name is set in Plex Sans 600 as text.
- No illustrations. Empty states use a short sentence and one action.
- Screenshots in docs use the demo mode and are labeled "Demo data".

## 16. Design checklist for every UI change

1. Tokens only. No raw hex values in component code.
2. All states from section 9 and section 10 exist.
3. Accent used only where section 3.2 allows.
4. Works in Graphite, Paper and Black themes.
5. Works at panel sizes from 4.5 to 10 inches, both orientations, and in the editor from 360 px to 1920 px wide.
6. Keyboard and screen reader pass in the editor.
7. No new animation without a purpose written in section 11.
8. antislop Delivery Gate run and reported.


