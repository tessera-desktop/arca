//! SVG → optics-ui vector icon lowering.
//!
//! Optics carries no format parsers (Optics ADR-0174): an application describes
//! its glyphs in a 24×24 logical box via the safe [`optics_ui::IconPath`] /
//! [`optics_ui::VectorIcon`] builder (Optics ADR-0203). This module decodes
//! Arca's SVG artwork with `roxmltree` and `svgtypes` and lowers it into that
//! form (ADR-0025).
//!
//! The supported subset is what icon artwork needs: `<g>`, `<path>`, `<rect>`
//! (with `rx`/`ry`), `<circle>`, `<ellipse>`, `<line>`, `<polyline>` and
//! `<polygon>`; `transform`; solid or `currentColor` `fill` / `stroke`;
//! `opacity` and `fill-opacity` / `stroke-opacity`. Anything that would change
//! the rendered result but cannot be represented (gradients, patterns,
//! `<use>`, `<image>`, `<text>`, masks, clips, filters) is rejected with a
//! [`DecodeError`] rather than silently dropped, so a new asset that strays
//! outside the subset fails the `every_asset_decodes` test instead of
//! shipping a wrong glyph.
//!
//! Each painted element becomes its own colour run, so overlapping shapes
//! composite exactly as SVG paints them. Paint semantics follow the icon
//! runtime: `currentColor` becomes an uncoloured run tinted with the live theme
//! foreground; a solid colour becomes a straight sRGB [`optics_ui::Color`] with
//! every applicable opacity folded into alpha. Stroke width, caps and joins are
//! chosen by the widget, not the artwork. The icon rasterizer fills with the
//! non-zero rule, so `fill-rule` is not carried; holes must be drawn with
//! opposite winding (all current assets are).

use std::fmt;
use std::str::FromStr;

use optics_ui::{Color, IconPath, VectorIcon};

/// The icon runtime's logical box edge, in icon units.
const ICON_BOX: f64 = 24.0;

/// Cubic Bézier circle-quadrant control distance (4/3·(√2−1)).
const KAPPA: f64 = 0.552_284_749_830_793_4;

/// Why an SVG could not be lowered to a vector icon.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum DecodeError {
    Xml(String),
    NotSvg,
    Attribute {
        element: String,
        name: &'static str,
        value: String,
    },
    Unsupported {
        element: String,
        what: String,
    },
    Empty,
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DecodeError::Xml(e) => write!(f, "malformed XML: {e}"),
            DecodeError::NotSvg => write!(f, "root element is not <svg>"),
            DecodeError::Attribute {
                element,
                name,
                value,
            } => {
                write!(f, "<{element}> has an invalid {name}=\"{value}\"")
            }
            DecodeError::Unsupported { element, what } => {
                write!(f, "<{element}> uses unsupported {what}")
            }
            DecodeError::Empty => write!(f, "no painted geometry"),
        }
    }
}

impl std::error::Error for DecodeError {}

/// Decode `svg` and lower it into a 24×24 [`VectorIcon`]. A non-square viewBox
/// is scaled uniformly and centred, matching `preserveAspectRatio="xMidYMid"`.
pub(crate) fn decode(svg: &str) -> Result<VectorIcon, DecodeError> {
    let doc = roxmltree::Document::parse(svg).map_err(|e| DecodeError::Xml(e.to_string()))?;
    let root = doc.root_element();
    if root.tag_name().name() != "svg" {
        return Err(DecodeError::NotSvg);
    }

    let view_box = match root.attribute("viewBox") {
        Some(v) => svgtypes::ViewBox::from_str(v).map_err(|_| attr_err(root, "viewBox", v))?,
        None => svgtypes::ViewBox::new(
            0.0,
            0.0,
            length(root, "width")?.unwrap_or(ICON_BOX),
            length(root, "height")?.unwrap_or(ICON_BOX),
        ),
    };
    let max_dim = view_box.w.max(view_box.h);
    if max_dim <= 0.0 {
        return Err(attr_err(
            root,
            "viewBox",
            root.attribute("viewBox").unwrap_or(""),
        ));
    }
    let scale = ICON_BOX / max_dim;
    let to_box = Affine([
        scale,
        0.0,
        0.0,
        scale,
        -view_box.x * scale + (ICON_BOX - view_box.w * scale) * 0.5,
        -view_box.y * scale + (ICON_BOX - view_box.h * scale) * 0.5,
    ]);

    let mut out = Lowering::default();
    let style = Style::initial().inherit(root)?;
    for child in root.children().filter(roxmltree::Node::is_element) {
        out.node(child, &style, to_box)?;
    }
    if out.icon.is_empty() {
        return Err(DecodeError::Empty);
    }
    Ok(out.icon)
}

// ── Painting state ──────────────────────────────────────────────────────────

/// A resolved paint, before opacity.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Paint {
    None,
    CurrentColor,
    Solid(svgtypes::Color),
}

/// The resolved colour of a single painted run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RunColor {
    /// Theme foreground (`currentColor`).
    ThemeForeground,
    /// Fixed premultiplied colour.
    Fixed(Color),
}

/// The inherited presentation attributes that affect icon output.
#[derive(Debug, Clone, Copy)]
struct Style {
    fill: Paint,
    fill_opacity: f64,
    stroke: Paint,
    stroke_opacity: f64,
    /// Product of every ancestor's `opacity` (not inherited per spec, but
    /// group opacity multiplies down; icons have no overlapping translucent
    /// group contents for which the difference would show).
    opacity: f64,
}

impl Style {
    /// SVG initial values: black fill, no stroke, fully opaque.
    fn initial() -> Self {
        Style {
            fill: Paint::Solid(svgtypes::Color::black()),
            fill_opacity: 1.0,
            stroke: Paint::None,
            stroke_opacity: 1.0,
            opacity: 1.0,
        }
    }

    /// Apply `node`'s own presentation attributes on top of the inherited ones.
    fn inherit(mut self, node: roxmltree::Node<'_, '_>) -> Result<Self, DecodeError> {
        if node.has_attribute("style") {
            return Err(unsupported(node, "the style attribute"));
        }
        if let Some(v) = node.attribute("fill") {
            self.fill = paint(node, "fill", v, self.fill)?;
        }
        if let Some(v) = node.attribute("stroke") {
            self.stroke = paint(node, "stroke", v, self.stroke)?;
        }
        if let Some(o) = number(node, "fill-opacity")? {
            self.fill_opacity = o.clamp(0.0, 1.0);
        }
        if let Some(o) = number(node, "stroke-opacity")? {
            self.stroke_opacity = o.clamp(0.0, 1.0);
        }
        if let Some(o) = number(node, "opacity")? {
            self.opacity *= o.clamp(0.0, 1.0);
        }
        for name in ["clip-path", "mask", "filter"] {
            if node.attribute(name).is_some_and(|v| v != "none") {
                return Err(unsupported(node, name));
            }
        }
        Ok(self)
    }
}

/// Resolve a `fill` / `stroke` value. `inherited` answers `inherit`.
fn paint(
    node: roxmltree::Node<'_, '_>,
    name: &'static str,
    value: &str,
    inherited: Paint,
) -> Result<Paint, DecodeError> {
    match svgtypes::Paint::from_str(value).map_err(|_| attr_err(node, name, value))? {
        svgtypes::Paint::None => Ok(Paint::None),
        svgtypes::Paint::Inherit => Ok(inherited),
        svgtypes::Paint::CurrentColor => Ok(Paint::CurrentColor),
        svgtypes::Paint::Color(c) => Ok(Paint::Solid(c)),
        _ => Err(unsupported(
            node,
            &format!("{name}=\"{value}\" (only solid colours)"),
        )),
    }
}

/// The run colour for `paint` at `opacity`, or `None` when nothing would be
/// visible. `Color::TRANSPARENT` is reserved by the runtime for "theme
/// foreground", so a solid colour with zero alpha is dropped rather than
/// collapsing to it.
fn run_color(paint: Paint, opacity: f64) -> Option<RunColor> {
    match paint {
        Paint::None => None,
        Paint::CurrentColor => Some(RunColor::ThemeForeground),
        Paint::Solid(c) => {
            let a = (f64::from(c.alpha) * opacity).round().clamp(0.0, 255.0) as u8;
            if a == 0 {
                return None;
            }
            Some(RunColor::Fixed(Color::rgba(c.red, c.green, c.blue, a)))
        }
    }
}

// ── Geometry ────────────────────────────────────────────────────────────────

/// A 2D affine transform `[a b c d e f]` in SVG matrix order.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Affine([f64; 6]);

impl Affine {
    /// `self ∘ other`: apply `other` first, then `self`.
    fn then_inner(self, other: Affine) -> Affine {
        let [a, b, c, d, e, f] = self.0;
        let [a2, b2, c2, d2, e2, f2] = other.0;
        Affine([
            a * a2 + c * b2,
            b * a2 + d * b2,
            a * c2 + c * d2,
            b * c2 + d * d2,
            a * e2 + c * f2 + e,
            b * e2 + d * f2 + f,
        ])
    }

    fn apply(self, x: f64, y: f64) -> (f32, f32) {
        let [a, b, c, d, e, f] = self.0;
        ((a * x + c * y + e) as f32, (b * x + d * y + f) as f32)
    }

    /// Uniform scale + rotation (+ translation): circles stay circles.
    fn is_similarity(self) -> bool {
        let [a, b, c, d, ..] = self.0;
        (a - d).abs() < 1e-9 && (b + c).abs() < 1e-9
    }

    /// Positive axis-aligned scale (+ translation): rects stay rects.
    fn is_axis_aligned(self) -> bool {
        let [a, b, c, d, ..] = self.0;
        b.abs() < 1e-9 && c.abs() < 1e-9 && a > 0.0 && d > 0.0
    }

    fn uniform_scale(self) -> f64 {
        let [a, b, ..] = self.0;
        a.hypot(b)
    }
}

/// Accumulates paths and paint runs into one [`VectorIcon`].
#[derive(Default)]
struct Lowering {
    icon: VectorIcon,
}

impl Lowering {
    fn node(
        &mut self,
        node: roxmltree::Node<'_, '_>,
        parent: &Style,
        parent_ts: Affine,
    ) -> Result<(), DecodeError> {
        let name = node.tag_name().name();
        match name {
            // Non-rendering metadata.
            "title" | "desc" | "metadata" => return Ok(()),
            "g" | "path" | "rect" | "circle" | "ellipse" | "line" | "polyline" | "polygon" => {}
            _ => return Err(unsupported(node, "element")),
        }
        if node.attribute("display") == Some("none") {
            return Ok(());
        }

        let style = parent.inherit(node)?;
        let ts = match node.attribute("transform") {
            Some(v) => {
                let t =
                    svgtypes::Transform::from_str(v).map_err(|_| attr_err(node, "transform", v))?;
                parent_ts.then_inner(Affine([t.a, t.b, t.c, t.d, t.e, t.f]))
            }
            None => parent_ts,
        };

        if name == "g" {
            for child in node.children().filter(roxmltree::Node::is_element) {
                self.node(child, &style, ts)?;
            }
            return Ok(());
        }

        let geom = shape(node, ts)?;
        if geom.is_empty() {
            return Ok(());
        }
        // A shape with both fill and stroke paints the fill first, then the
        // stroke on top, as SVG's default paint-order does. Each shape stays its
        // own run: merging adjacent shapes of the same colour would cancel
        // counter-wound overlaps under the non-zero fill rule.
        let fill = run_color(style.fill, style.fill_opacity * style.opacity);
        let stroke = run_color(style.stroke, style.stroke_opacity * style.opacity);
        match (fill, stroke) {
            (Some(fill_color), Some(stroke_color)) => {
                let icon = std::mem::take(&mut self.icon);
                let icon = match fill_color {
                    RunColor::ThemeForeground => icon.fill(geom.clone()),
                    RunColor::Fixed(c) => icon.fill_colored(geom.clone(), c),
                };
                self.icon = match stroke_color {
                    RunColor::ThemeForeground => icon.stroke(geom),
                    RunColor::Fixed(c) => icon.stroke_colored(geom, c),
                };
            }
            (Some(fill_color), None) => {
                let icon = std::mem::take(&mut self.icon);
                self.icon = match fill_color {
                    RunColor::ThemeForeground => icon.fill(geom),
                    RunColor::Fixed(c) => icon.fill_colored(geom, c),
                };
            }
            (None, Some(stroke_color)) => {
                let icon = std::mem::take(&mut self.icon);
                self.icon = match stroke_color {
                    RunColor::ThemeForeground => icon.stroke(geom),
                    RunColor::Fixed(c) => icon.stroke_colored(geom, c),
                };
            }
            (None, None) => {}
        }
        Ok(())
    }
}

/// Emit `node`'s outline in icon-box coordinates.
fn shape(node: roxmltree::Node<'_, '_>, ts: Affine) -> Result<IconPath, DecodeError> {
    let num = |name| Ok::<f64, DecodeError>(number(node, name)?.unwrap_or(0.0));
    let mut path = IconPath::new();
    match node.tag_name().name() {
        "path" => {
            let Some(d) = node.attribute("d") else {
                return Ok(path);
            };
            for seg in svgtypes::SimplifyingPathParser::from(d) {
                use svgtypes::SimplePathSegment as S;
                path = match seg.map_err(|_| attr_err(node, "d", d))? {
                    S::MoveTo { x, y } => {
                        let (x, y) = ts.apply(x, y);
                        path.move_to(x, y)
                    }
                    S::LineTo { x, y } => {
                        let (x, y) = ts.apply(x, y);
                        path.line_to(x, y)
                    }
                    S::CurveTo {
                        x1,
                        y1,
                        x2,
                        y2,
                        x,
                        y,
                    } => {
                        let (x1, y1) = ts.apply(x1, y1);
                        let (x2, y2) = ts.apply(x2, y2);
                        let (x, y) = ts.apply(x, y);
                        path.cubic_to(x1, y1, x2, y2, x, y)
                    }
                    S::Quadratic { x1, y1, x, y } => {
                        let (x1, y1) = ts.apply(x1, y1);
                        let (x, y) = ts.apply(x, y);
                        path.quad_to(x1, y1, x, y)
                    }
                    S::ClosePath => path.close(),
                };
            }
        }
        "rect" => {
            let (x, y, w, h) = (num("x")?, num("y")?, num("width")?, num("height")?);
            if w <= 0.0 || h <= 0.0 {
                return Ok(path);
            }
            // An absent rx/ry takes the other's value (SVG 1.1 §9.2).
            let (rx, ry) = match (number(node, "rx")?, number(node, "ry")?) {
                (None, None) => (0.0, 0.0),
                (Some(r), None) | (None, Some(r)) => (r, r),
                (Some(rx), Some(ry)) => (rx, ry),
            };
            let (rx, ry) = (rx.clamp(0.0, w / 2.0), ry.clamp(0.0, h / 2.0));
            if rx == 0.0 && ry == 0.0 && ts.is_axis_aligned() {
                let (x0, y0) = ts.apply(x, y);
                let (x1, y1) = ts.apply(x + w, y + h);
                path = path.rect(x0, y0, x1 - x0, y1 - y0);
            } else {
                path = rounded_rect(ts, x, y, w, h, rx, ry, path);
            }
        }
        "circle" => {
            let (cx, cy, r) = (num("cx")?, num("cy")?, num("r")?);
            if r <= 0.0 {
                return Ok(path);
            }
            if ts.is_similarity() {
                let (x, y) = ts.apply(cx, cy);
                let r = (r * ts.uniform_scale()) as f32;
                path = path.circle(x, y, r);
            } else {
                path = ellipse(ts, cx, cy, r, r, path);
            }
        }
        "ellipse" => {
            let (cx, cy, rx, ry) = (num("cx")?, num("cy")?, num("rx")?, num("ry")?);
            if rx > 0.0 && ry > 0.0 {
                path = ellipse(ts, cx, cy, rx, ry, path);
            }
        }
        "line" => {
            let (x1, y1) = ts.apply(num("x1")?, num("y1")?);
            let (x2, y2) = ts.apply(num("x2")?, num("y2")?);
            path = path.move_to(x1, y1).line_to(x2, y2);
        }
        name @ ("polyline" | "polygon") => {
            let Some(points) = node.attribute("points") else {
                return Ok(path);
            };
            let mut first = true;
            for (px, py) in svgtypes::PointsParser::from(points) {
                let (x, y) = ts.apply(px, py);
                path = if first {
                    path.move_to(x, y)
                } else {
                    path.line_to(x, y)
                };
                first = false;
            }
            if name == "polygon" && !first {
                path = path.close();
            }
        }
        _ => unreachable!("filtered by Lowering::node"),
    }
    Ok(path)
}

/// A (possibly rounded) rectangle as a closed path, for transforms that do
/// not keep it axis-aligned or for non-zero corner radii.
#[expect(
    clippy::too_many_arguments,
    reason = "SVG rect geometry: transform, origin, size and two corner radii"
)]
fn rounded_rect(
    ts: Affine,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    rx: f64,
    ry: f64,
    mut path: IconPath,
) -> IconPath {
    let (kx, ky) = (rx * KAPPA, ry * KAPPA);
    let (r, b) = (x + w, y + h);
    let mv = |p: IconPath, px, py| {
        let (px, py) = ts.apply(px, py);
        p.move_to(px, py)
    };
    let ln = |p: IconPath, px, py| {
        let (px, py) = ts.apply(px, py);
        p.line_to(px, py)
    };
    let cu = |p: IconPath, c1: (f64, f64), c2: (f64, f64), end: (f64, f64)| {
        let (a, b) = ts.apply(c1.0, c1.1);
        let (c, d) = ts.apply(c2.0, c2.1);
        let (e, f) = ts.apply(end.0, end.1);
        p.cubic_to(a, b, c, d, e, f)
    };
    let rounded = rx > 0.0 && ry > 0.0;
    path = mv(path, x + rx, y);
    path = ln(path, r - rx, y);
    if rounded {
        path = cu(path, (r - rx + kx, y), (r, y + ry - ky), (r, y + ry));
    }
    path = ln(path, r, b - ry);
    if rounded {
        path = cu(path, (r, b - ry + ky), (r - rx + kx, b), (r - rx, b));
    }
    path = ln(path, x + rx, b);
    if rounded {
        path = cu(path, (x + rx - kx, b), (x, b - ry + ky), (x, b - ry));
    }
    path = ln(path, x, y + ry);
    if rounded {
        path = cu(path, (x, y + ry - ky), (x + rx - kx, y), (x + rx, y));
    }
    path.close()
}

/// An ellipse as four cubic quadrants (clockwise from the rightmost point).
fn ellipse(ts: Affine, cx: f64, cy: f64, rx: f64, ry: f64, mut path: IconPath) -> IconPath {
    let (kx, ky) = (rx * KAPPA, ry * KAPPA);
    let (x0, y0) = ts.apply(cx + rx, cy);
    path = path.move_to(x0, y0);
    let quadrants = [
        ((cx + rx, cy + ky), (cx + kx, cy + ry), (cx, cy + ry)),
        ((cx - kx, cy + ry), (cx - rx, cy + ky), (cx - rx, cy)),
        ((cx - rx, cy - ky), (cx - kx, cy - ry), (cx, cy - ry)),
        ((cx + kx, cy - ry), (cx + rx, cy - ky), (cx + rx, cy)),
    ];
    for (c1, c2, p) in quadrants {
        let (a, b) = ts.apply(c1.0, c1.1);
        let (c, d) = ts.apply(c2.0, c2.1);
        let (e, f) = ts.apply(p.0, p.1);
        path = path.cubic_to(a, b, c, d, e, f);
    }
    path.close()
}

// ── Attribute helpers ───────────────────────────────────────────────────────

fn number(node: roxmltree::Node<'_, '_>, name: &'static str) -> Result<Option<f64>, DecodeError> {
    node.attribute(name)
        .map(|v| {
            svgtypes::Number::from_str(v)
                .map(|n| n.0)
                .map_err(|_| attr_err(node, name, v))
        })
        .transpose()
}

/// A plain or `px` length (root `width` / `height`); other units are rejected.
fn length(node: roxmltree::Node<'_, '_>, name: &'static str) -> Result<Option<f64>, DecodeError> {
    node.attribute(name)
        .map(|v| {
            let l = svgtypes::Length::from_str(v).map_err(|_| attr_err(node, name, v))?;
            match l.unit {
                svgtypes::LengthUnit::None | svgtypes::LengthUnit::Px => Ok(l.number),
                _ => Err(attr_err(node, name, v)),
            }
        })
        .transpose()
}

fn attr_err(node: roxmltree::Node<'_, '_>, name: &'static str, value: &str) -> DecodeError {
    DecodeError::Attribute {
        element: node.tag_name().name().to_owned(),
        name,
        value: value.to_owned(),
    }
}

fn unsupported(node: roxmltree::Node<'_, '_>, what: &str) -> DecodeError {
    DecodeError::Unsupported {
        element: node.tag_name().name().to_owned(),
        what: what.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use optics_ui::Ui;
    use optics_ui::sys::{
        optics_ui_icon_cmd, optics_ui_icon_cmd_kind as Kind, optics_ui_icon_paint,
        optics_ui_icon_run,
    };

    /// Register `icon` on a headless context and read back the registered
    /// command and run tables so assertions verify the exact stream optics-ui
    /// rasterises.
    fn inspect(icon: &VectorIcon) -> (Vec<optics_ui_icon_cmd>, Vec<optics_ui_icon_run>) {
        let mut ui = Ui::headless().expect("headless ui");
        let id = ui.register_icon(icon).expect("vector icon registers");
        // SAFETY: `ui` is live and `id` was just registered on it.
        let desc = unsafe {
            let ptr = optics_ui::sys::optics_ui_icon_info(ui.as_raw(), id.raw());
            assert!(!ptr.is_null(), "registered icon must have descriptor info");
            &*ptr
        };
        // SAFETY: descriptor slices live until `ui` is dropped or unregistered.
        let cmds = unsafe { std::slice::from_raw_parts(desc.cmds, desc.count as usize) }.to_vec();
        let runs =
            unsafe { std::slice::from_raw_parts(desc.runs, desc.run_count as usize) }.to_vec();
        (cmds, runs)
    }

    fn kinds(cmds: &[optics_ui_icon_cmd]) -> Vec<Kind> {
        cmds.iter().map(|c| c.kind).collect()
    }

    #[test]
    fn current_color_fill_is_theme_tinted() {
        let icon = decode(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">
                 <path fill="currentColor" d="M2 2H22V22Z"/>
               </svg>"#,
        )
        .unwrap();
        let (cmds, runs) = inspect(&icon);
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].color, 0);
        assert_eq!(runs[0].count as usize, cmds.len());
        assert_eq!(
            runs[0].paint,
            optics_ui_icon_paint::OPTICS_UI_ICON_PAINT_FILL
        );
    }

    #[test]
    fn same_colour_shapes_keep_independent_runs() {
        // Clockwise square under a counter-clockwise one: one merged non-zero
        // fill would cancel the overlap, unlike SVG's per-element fill.
        let icon = decode(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">
                 <path fill="currentColor" d="M2 2H12V12H2Z"/>
                 <path fill="currentColor" d="M6 6V16H16V6Z"/>
               </svg>"#,
        )
        .unwrap();
        let (_, runs) = inspect(&icon);
        assert_eq!(runs.len(), 2);
        assert_eq!((runs[0].first_cmd, runs[0].count), (0, 5));
        assert_eq!((runs[1].first_cmd, runs[1].count), (5, 5));
    }

    #[test]
    fn solid_colours_pack_straight_srgb_with_opacity() {
        let icon = decode(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">
                  <rect fill="#FF8000" x="0" y="0" width="4" height="4"/>
                  <rect fill="#FFFFFF" fill-opacity="0.25" x="4" y="4" width="4" height="4"/>
                </svg>"##,
        )
        .unwrap();
        let (_, runs) = inspect(&icon);
        assert_eq!(runs.len(), 2);
        assert_eq!(runs[0].color, 0xFFFF_8000);
        assert_eq!(runs[1].color, 0x40FF_FFFF, "25% white, straight sRGB");
    }

    #[test]
    fn plain_rect_and_circle_use_native_primitives() {
        let icon = decode(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">
                 <rect x="1" y="2" width="3" height="4"/>
                 <circle cx="12" cy="12" r="5"/>
               </svg>"#,
        )
        .unwrap();
        let (cmds, runs) = inspect(&icon);
        assert_eq!(
            kinds(&cmds),
            [
                Kind::OPTICS_UI_ICON_CMD_RECT,
                Kind::OPTICS_UI_ICON_CMD_CIRCLE
            ]
        );
        assert_eq!(&cmds[0].params[..4], &[1.0, 2.0, 3.0, 4.0]);
        assert_eq!(&cmds[1].params[..3], &[12.0, 12.0, 5.0]);
        assert_eq!(runs[0].color, 0xFF00_0000, "SVG initial fill is black");
    }

    #[test]
    fn rounded_or_rotated_rects_become_paths() {
        let icon = decode(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">
                 <rect x="2" y="2" width="20" height="20" rx="4"/>
                 <rect x="2" y="2" width="4" height="4" transform="rotate(45 4 4)"/>
               </svg>"#,
        )
        .unwrap();
        let (cmds, _) = inspect(&icon);
        let k = kinds(&cmds);
        assert_eq!(
            k.iter()
                .filter(|k| **k == Kind::OPTICS_UI_ICON_CMD_CUBIC)
                .count(),
            4
        );
        assert_eq!(
            k.iter()
                .filter(|k| **k == Kind::OPTICS_UI_ICON_CMD_CLOSE)
                .count(),
            2
        );
        assert!(!k.contains(&Kind::OPTICS_UI_ICON_CMD_RECT));
    }

    #[test]
    fn view_box_is_scaled_into_the_icon_box() {
        let icon = decode(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 48 24">
                 <path d="M0 0L48 24"/>
               </svg>"#,
        )
        .unwrap();
        let (cmds, _) = inspect(&icon);
        // Width 48 → 24 (scale 0.5); height 12 centred in 24 → y offset 6.
        assert_eq!(&cmds[0].params[..2], &[0.0, 6.0]);
        assert_eq!(&cmds[1].params[..2], &[24.0, 18.0]);
    }

    #[test]
    fn group_paint_and_transform_inherit() {
        let icon = decode(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">
                  <g fill="#00FF00" transform="translate(10 0)">
                    <polygon points="0,0 2,0 2,2"/>
                  </g>
                </svg>"##,
        )
        .unwrap();
        let (cmds, runs) = inspect(&icon);
        assert_eq!(runs[0].color, 0xFF00_FF00);
        assert_eq!(&cmds[0].params[..2], &[10.0, 0.0]);
        assert_eq!(cmds.last().unwrap().kind, Kind::OPTICS_UI_ICON_CMD_CLOSE);
    }

    #[test]
    fn stroke_only_shapes_are_stroke_runs() {
        let icon = decode(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor">
                 <line x1="1" y1="1" x2="23" y2="23"/>
               </svg>"#,
        )
        .unwrap();
        let (_, runs) = inspect(&icon);
        assert_eq!(runs.len(), 1);
        assert_eq!(
            runs[0].paint,
            optics_ui_icon_paint::OPTICS_UI_ICON_PAINT_STROKE
        );
    }

    #[test]
    fn unrepresentable_input_is_rejected() {
        let gradient = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">
                            <path fill="url(#g)" d="M0 0L1 1Z"/></svg>"#;
        assert!(matches!(
            decode(gradient),
            Err(DecodeError::Unsupported { .. })
        ));
        let text = r#"<svg xmlns="http://www.w3.org/2000/svg"><text>hi</text></svg>"#;
        assert!(matches!(decode(text), Err(DecodeError::Unsupported { .. })));
        assert_eq!(
            decode("<svg viewBox=\"0 0 24 24\"></svg>").unwrap_err(),
            DecodeError::Empty
        );
        assert_eq!(decode("<html/>").unwrap_err(), DecodeError::NotSvg);
        assert!(matches!(decode("not xml <<<"), Err(DecodeError::Xml(_))));
    }
}
