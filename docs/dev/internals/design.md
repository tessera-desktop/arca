# Arca UI design guide

Arca is a keyboard-first file manager in the Tessera desktop. Give files and
folder names the most space. Before adding a permanent control, identify the
browsing task it supports and check whether an existing menu or contextual
action already covers it.

## Navigation and feedback

- Use one 48 px toolbar for a single tab. Keep the path, navigation, filter
  and gear menu together. Leave the bottom edge free of a divider. Show the
  tab strip when a second tab opens.
- Keep view, appearance, refresh and visibility controls in the gear menu
  across window sizes. Preserve keyboard access as controls move.
- Start the sidebar at 176 logical px. Allow resizing from 144 to 360 px.
  Below 720 px, use a drawer and retain the user's chosen width.
- Show bookmark guidance during a drag and hide empty bookmark groups.
  Keep the folder summary and operation feedback under the listing. Avoid
  permanent shortcut reminders.

## Tessera appearance

Use the default normal-contrast roles resolved by Tessera's
`ThemePalette::resolve` and `SettingsColors`. Arca maps them locally in
[theme.rs](../../../crates/arca-ui/src/theme.rs) for standalone Wayland use.
The dark listing, toolbar and status bar share Quick Look's charcoal surround.
A deeper sidebar separates navigation from content. The dark overlay
uses a neutral `#0A0A0A` scrim at 46% opacity.

| Role | Dark | Light |
| --- | --- | --- |
| Sidebar | `#151519` | `#EAEAEC` |
| Listing, toolbar, tab bar and status bar | `#1E1E22` | `#F3F5F9` |
| Path editor and filter | `#28282C` | `#FFFFFF` |
| Hovered place, opaque `nav_hover` | `#30384A` | `#DCE4F1` |
| Current place, opaque `nav_selected` | `#2C3B5E` | `#D9DDF4` |

Keep the path on one continuous surface. Use muted ancestors and a semibold
current folder. Highlight only the hovered breadcrumb or sidebar row.
Preserve the keyboard focus ring and the full click target at the end of
the path. Reserve the stronger blue navigation fill for the current place.

## Grid selection

Keep the tile and name backgrounds clear during hover, press and selection.
Change the icon and filename together. Use a pale blue selected name on dark
surfaces and a deeper blue on light surfaces. Keep that colour during hover.
Underline each rendered line of the name for keyboard focus and drop targets.

Use the file or folder silhouette, fitted thumbnail bounds and each rendered
line of the name for pointer selection, dragging and marquee selection. Treat
the margins, the gap below the artwork and unused label space as blank.
List and Columns views retain row selection backgrounds.

## Folder artwork

The silhouette identifies a directory first. A smaller symbol identifies its
purpose. Keep the tab compact and the front panel level. Centre the symbol on
the front panel, excluding the tab. Size its square box by **panel height**.

| Symbol | Box height | Clearance above and below, each |
| --- | ---: | ---: |
| Open strokes such as settings, Git and music | 55% | 22.5% |
| Framed symbols such as pictures, video and displays | 50% | 25% |

These proportions are Arca design choices. A closed outline looks heavier at
the same size. Compare new symbols with both groups at the 60 px grid size.
See the [SVG authoring guide](../../../assets/icons/README.md) and
[folder_mark_layout](../../../crates/arca-ui/src/icons.rs) for geometry and
implementation. Plain folders carry no extra symbol.

## Review

Run `cargo test -p arca-ui` for layout, contrast, hover and mark geometry
checks. Use the [manual acceptance scenarios](../guides/acceptance.md) to review
spacing, pointer interaction and keyboard focus in both appearances.
