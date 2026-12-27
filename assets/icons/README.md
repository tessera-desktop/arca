# Arca Icon Assets

Arca uses a shared set of outline icons for navigation, places and files.
The application launcher artwork lives separately under `hicolor/`.

Optics has no SVG parser (Optics ADR-0174). Arca decodes each SVG here itself
(`crates/arca-ui/src/icons/vector.rs`, ADR-0025), lowers it to optics-ui vector
commands, and registers the set on the window's `optics_ui` context at start-up
(`IconSet::register` in `crates/arca-ui/src/icons.rs`). Glyphs draw through the
native optics-ui icon widgets — vector-crisp at any scale (from 12px list glyphs
to 60px grid artwork and 92px hero icons).

See the [UI design guide](../../docs/dev/internals/design.md) for visual hierarchy and review criteria.

## Authoring rules

The decoder accepts the subset icon artwork needs and rejects the rest, so a
non-conforming asset fails `cargo test` (`every_asset_decodes`) instead of
rendering wrongly:

- Elements: `<g>`, `<path>`, `<rect>` (with `rx`/`ry`), `<circle>`, `<ellipse>`,
  `<line>`, `<polyline>`, `<polygon>`; `transform` on any of them.
- Paint: solid colours or `currentColor` in `fill` / `stroke`, with `opacity`,
  `fill-opacity` and `stroke-opacity`. No gradients, patterns, `style`
  attributes, `<use>`, `<text>`, `<image>`, masks, clips or filters.
- Holes: the icon rasterizer fills with the non-zero rule and ignores
  `fill-rule`, so draw a hole with the opposite winding to its outline.
- Stroke width, caps and joins come from the widget, not the file.

## Visual conventions

- Draw in a 24 × 24 viewBox. Keep most paths between 3 and 21 on each axis.
  Shorten compact controls such as chevrons and close marks to give them more space.
- Use `stroke="currentColor"` and `fill="none"` so the widget controls the ink
  in both themes. Match the widget in standalone previews with a 2-unit stroke,
  round caps and round joins.
- Give related actions the same geometry. For example, the sidebar and columns
  controls share a frame and differ by a divider.
- Use silhouettes and a single identifying detail for file types. The folder
  has a subtle blue-grey wash (`#8099B4` at 18% opacity) to help scan mixed lists.
  At large sizes use the two filled planes in `folder-large.svg` to keep the
  tab legible without scaling up the small icon’s stroke. Files use the folded
  corner in `file-large.svg`. `IconSet::artwork` layers a smaller type mark on
  either base so directories and files stay distinguishable even when they
  share a symbol. Use `text-lines.svg` to avoid nesting a page inside a page.
- Use `currentColor` for the entire file or folder silhouette. Shade the tab and
  folded corner with translucent fills so both follow the selected base color.
  Keep the SVG preview color in sync with `IconSet::artwork` and check
  `GridHit` in `content/grid.rs` when changing the outer silhouette.
- Centre directory marks on the folder face (y = 7–20 in the 24-unit box).
  Limit the mark box to 55% of the face height, leaving at least 22.5% above
  and below. Use 50% for framed symbols such as pictures, video and displays.
  Compare new symbols with the settings and picture marks at grid size.
- Review new glyphs at 18 px alongside existing controls and at grid size on
  both light and dark surfaces.
