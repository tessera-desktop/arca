# How to Inspect the UI with DevTools

Arca renders through the Optics stack, which ships an in-process runtime
DevTools drawer ([Optics ADR-0195](https://github.com/ming2k/optics/blob/v0.0.131/docs/adr/0195-runtime-devtools-architecture-and-gating.md)).
It is the supported way to find out why a frame looks or behaves the way it
does: no external inspector process, no rebuild with debug-only printf, and no
perturbation of the frame it measures.

---

## 1. Enable it

DevTools are **off by default** and opt-in through the upstream environment
variable that Arca requests at launch (`Config::devtools(DevtoolsMode::Env)`):

```bash
# Shortcut armed: Ctrl+Shift+I (Linux/Windows) or Cmd+Option+I (macOS)
OPTICS_DEVTOOLS=1 arca

# Drawer already open on the first frame
OPTICS_DEVTOOLS=open arca
```

The same switch works for the portal picker process:

```bash
OPTICS_DEVTOOLS=1 arca --chooser-prompt
```

The shortcut is owned by the Optics application shell, not by Arca, so it never
collides with an Arca binding. Arca deliberately does **not** bind its own
toggle key: `F12` stays free for your IDE, screenshots, and the rest of the
desktop.

---

## 2. Know when it is compiled in

Availability is a *compile-time* property of the Optics build
(Meson `-Ddevtools=auto|enabled|disabled`):

| Optics build | DevTools |
|--------------|----------|
| `-Ddevtools=auto` (default) in a debug build | Compiled in; `OPTICS_DEVTOOLS` and the shortcut work |
| `-Ddevtools=auto` in a release build | Compiled out — no UI code, no overlays, no key binding |
| `-Ddevtools=disabled` | Compiled out in every configuration |
| `-Ddevtools=enabled` | Compiled in even in a release build |

Arca's own policy never overrides that gate: the environment-gated mode cannot
expose a drawer that the C library did not compile. If `OPTICS_DEVTOOLS=1` has
no visible effect, check the Optics build first — the pinned release used by
distribution packages is compiled without DevTools on purpose.

---

## 3. Read the panels

The drawer docks to the **right** by default and reserves viewport space, so it
never covers the listing it is measuring. Switch it to **bottom** or **float**
from its title bar, and drag its edges to resize.

| Panel | Use it to |
|-------|-----------|
| **Elements** | Walk the widget tree with `Up`/`Down`/`Home`/`End` (and `Left`/`Right` to collapse or step into children), then read the selected node's id, band, phase, parent, child count, box model (`box`, `paint`, padding), resolved style, and accessibility role/name. |
| **Rendering** | Turn on the zero-damage overlays — selection box vs. paint rect, layout bounds, damage rects — and read draw/pass counters, the text atlas (`glyphs`, `pages`, `uploads`), and host damage regions. |
| **Frame** | Check frame cost and steady-state health: CPU/GPU frame time with a rolling peak, the per-frame heap-allocation watchdog, GPU resident bytes, and `optics_ui_stats` (`live_nodes`, `arena_used`, `overflow`, `duplicate_count`). |
| **Input & A11y** | See live `focused_id` / `active_id`, open overlays, cursor and modifier state, the recent key-press trace, and the accessibility tree an AT bridge would publish. |

### Pick a widget instead of hunting for it

Click **pick** in the title bar, then click the control that misbehaves. The
next press is consumed by DevTools, so the widget is selected but *not*
activated — no file is opened and no menu is dismissed. `Esc` cancels the
picker; hits inside the drawer never select the drawer itself.

### Measure damage without changing it

The overlay toggles paint outside the UI node tree, after damage has been
resolved, and add zero nodes. The damage readout therefore describes the frame
Arca actually produced, which is what makes the panel usable for the
quiescence work described in
[Troubleshoot Common Issues](troubleshoot-common-issues.md): a steady-state
frame must settle at zero damage unless something is still animating.

---

## 4. What Arca-specific things to look at

- **Arena pressure** — Arca budgetes 1 MiB of `optics-ui` frame arena per
  frame. `Frame → arena_used` and `overflow` are the first numbers to check
  if a listing ever renders partially.
- **Virtualized listings** — scrolling a large folder should move `live_nodes`
  with the *visible window*, not the folder size. A climbing `live_nodes` while
  the pointer is idle means a view stopped virtualizing.
- **Thumbnail churn** — `Rendering → text atlas uploads` and the Frame panel's
  allocation watchdog separate text and image work; a per-frame `frame_allocs`
  that never returns to zero on a still window is a regression, not a
  thumbnail still decoding.

---

## See Also

- [Inspect and Debug a UI](https://github.com/ming2k/optics/blob/v0.0.131/docs/how-to/inspect-ui.md) — the
  upstream instrument contract, including custom hosts that do not use the
  Optics application shell.
- [Keyboard Shortcuts](../reference/keyboard-shortcuts.md) — Arca's own
  bindings.
- [Troubleshoot Common Issues](troubleshoot-common-issues.md) — damage,
  quiescence, and stall diagnosis workflows.
