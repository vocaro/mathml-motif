//! Stretchy operators: MATH table size variants and glyph assemblies (MathML Core 3.3.1,
//! OpenType MathVariants), with drawn shapes for fonts that have neither. Ported from the Swift
//! engine's `Stretchy.swift`.

use std::collections::HashMap;
use std::f64::consts::PI;
use std::sync::OnceLock;

use super::{Context, Engine, MathBox};
use crate::display::{GlyphRun, Item};
use crate::font::{GlyphConstruction, Variant};
use crate::geometry::{Affine, Path, Point, Rect};
use crate::limits::EXTENT;
use crate::mathml::Node;
use crate::text::BaseDirection;

/// How far what stretches over or under a base stops short of each of its ends, in ems. Two of these
/// are the space between neighbors: a pixel or more in a script of 12-point text on a 2x screen.
const COVER_INSET: f64 = 0.04;

/// How much shorter than asked, or longer than its base, an assembly over or under a base can be, in ems.
const COVER_SLACK: f64 = 0.05;

/// Spacing accents whose wide forms the MATH table keys on the combining character.
const COMBINING_EQUIVALENTS: [(char, char); 9] =
    [('^', '\u{302}'), ('ˆ', '\u{302}'), ('~', '\u{303}'), ('˜', '\u{303}'), ('ˇ', '\u{30C}'), ('˘', '\u{306}'), ('¯', '\u{305}'), ('‾', '\u{305}'), ('_', '\u{332}')];

/// Long arrows, which a font may give no construction of their own, and the short arrow each is
/// a longer form of: stretched, the two are one arrow.
const SHORT_ARROWS: [(char, char); 8] = [('⟵', '←'), ('⟶', '→'), ('⟷', '↔'), ('⟸', '⇐'), ('⟹', '⇒'), ('⟺', '⇔'), ('⟻', '↤'), ('⟼', '↦')];

/// The combining accent for each arrow, which a font makes to go over letters.
const ACCENT_ARROWS: [(char, char); 8] =
    [('←', '\u{20D6}'), ('⟵', '\u{20D6}'), ('→', '\u{20D7}'), ('⟶', '\u{20D7}'), ('↔', '\u{20E1}'), ('⟷', '\u{20E1}'), ('↼', '\u{20D0}'), ('⇀', '\u{20D1}')];

/// Bars, which can be made any length.
const BARS: [char; 5] = ['‾', '¯', '_', '\u{305}', '\u{332}'];

fn lookup(table: &[(char, char)], key: char) -> Option<char> {
    table.iter().find(|&&(from, _)| from == key).map(|&(_, to)| to)
}

/// Vertical arrows as horizontal shapes turned a quarter turn counterclockwise. The upper shaft
/// becomes the left shaft, and a downward barb becomes a rightward one.
const HORIZONTAL_EQUIVALENTS: [(char, char); 15] = [
    ('↑', '→'),
    ('↓', '←'),
    ('↕', '↔'),
    ('⇑', '⇒'),
    ('⇓', '⇐'),
    ('⇕', '⇔'),
    ('↥', '↦'),
    ('↧', '↤'),
    ('⇅', '⇄'),
    ('⇈', '⇉'),
    ('⇊', '⇇'),
    ('↾', '⇁'),
    ('↿', '⇀'),
    ('⇂', '↽'),
    ('⇃', '↼'),
];

impl Engine<'_> {
    /// An operator stretched to cover `ascent` and `descent`, centered on the math axis when
    /// symmetric. `minsize` and `maxsize` bound the size, relative to the natural size, and where
    /// the two disagree `minsize` holds. With nothing to cover, both extents are zero: the operator
    /// keeps its natural size unless `minsize` is more, and is then centered on the axis.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn stretch_vertically(
        &mut self,
        node: &Node,
        glyph: Option<u16>,
        character: Option<char>,
        natural: &MathBox,
        ascent: f64,
        descent: f64,
        symmetric: bool,
        context: &Context,
    ) -> Option<MathBox> {
        let axis = self.constant(|constants| constants.axis_height, context);
        let (mut top, mut bottom) = (ascent, descent);
        if symmetric {
            let half = (ascent - axis).max(descent + axis);
            top = axis + half;
            bottom = half - axis;
        }
        // TeX's \delimiterfactor and \delimitershortfall: a fence may fall a little short of its
        // content, so f(x) keeps ordinary parentheses.
        let mut target = ((top + bottom) * 0.901).max(top + bottom - context.font_size / 2.0);
        // MathML Core 3.2.4.3: a negative `minsize` is zero, and a `maxsize` less than `minsize` is `minsize`.
        let minimum = self.length(node.attributes.get("minsize"), context, Some(natural.height())).unwrap_or(0.0).max(0.0);
        target = target.max(minimum);
        if let Some(maximum) = node.attributes.get("maxsize").filter(|value| value.trim() != "infinity") {
            if let Some(limit) = self.length(Some(maximum), context, Some(natural.height())) {
                target = target.min(limit.max(minimum));
            }
        }
        target = target.min(200.0 * context.font_size);
        if target <= natural.height() {
            return None;
        }
        // Nothing to cover is nothing to center on: the `minsize` then goes half each side of the axis.
        let center = if top + bottom > 0.0 { (top - bottom) / 2.0 } else { axis };
        if let Some(stretched) = glyph.and_then(|glyph| self.stretched_glyph(glyph, true, target, context)) {
            return Some(centered(stretched, center));
        }
        let character = character?;
        let drawn = self
            .drawn_vertical_arrow(character, target, natural, context)
            .or_else(|| self.drawn_delimiter(directional_delimiter(character, context), target, context))?;
        Some(centered(drawn, center))
    }

    /// An operator stretched to `width`: a variant or assembly of its own glyph, of the combining
    /// accent it stands for or of the short arrow it is a long form of, else a drawn bar, arrow or
    /// brace.
    pub(crate) fn stretch_horizontally(&mut self, glyph: Option<u16>, character: Option<char>, natural: &MathBox, width: f64, context: &Context) -> Option<MathBox> {
        let target = width.min(EXTENT);
        if target <= natural.width {
            return None;
        }
        let mut candidates: Vec<u16> = glyph.into_iter().collect();
        let combining = character.and_then(|character| lookup(&COMBINING_EQUIVALENTS, character));
        if let Some(alternate) = combining.or_else(|| character.and_then(|character| lookup(&SHORT_ARROWS, character))).and_then(|equivalent| self.fonts.primary.glyph(equivalent)) {
            candidates.push(alternate);
        }
        for candidate in candidates {
            if self.fonts.table.as_ref().and_then(|table| table.construction(candidate, false, Some(context.font_size))).is_none() {
                continue;
            }
            let Some(mut stretched) = self.stretched_glyph(candidate, false, target, context) else { continue };
            // Keep the natural glyph's height: accents are designed to sit where they are.
            if Some(candidate) != glyph && combining.is_some() {
                if let (Some(ink), Some(stretched_ink)) = (natural.ink(), stretched.ink()) {
                    stretched = stretched.shifted(ink.y - stretched_ink.y);
                }
            }
            return Some(stretched);
        }
        self.drawn_horizontal(character?, target, natural, context)
    }

    /// The gap the font leaves between an accent and what it goes with: a glyph made to go over letters
    /// starts that far above the height the font makes accents for, and one made to go under them ends
    /// that far below the baseline. `None` where the glyph is not made as an accent, or would touch.
    pub(crate) fn accent_gap(&self, character: Option<char>, natural: &MathBox, context: &Context) -> Option<f64> {
        // A font can draw an overline far higher than the macron, for a base of any height.
        let over = character.and_then(|character| match character {
            '¯' | '‾' | '\u{305}' => Some('\u{304}'),
            '_' | '\u{332}' => None,
            _ => lookup(&COMBINING_EQUIVALENTS, character).or_else(|| lookup(&ACCENT_ARROWS, character)),
        });
        let scale = context.font_size / self.fonts.units_per_em;
        let made = over.and_then(|over| self.fonts.primary.glyph(over)).and_then(|glyph| self.fonts.primary.ink(glyph));
        let (bottom, top) = match made {
            Some(ink) => (ink.y * scale, (ink.y + ink.height) * scale),
            None => natural.ink().map(|ink| (ink.y, ink.max_y()))?,
        };
        let gap = (bottom - self.constant(|c| c.accent_base_height, context)).max(-top);
        (gap >= self.constant(|c| c.fraction_rule_thickness, context) / 2.0).then_some(gap)
    }

    /// The combining accent for a hat, tilde or arrow, at the natural glyph's height.
    pub(crate) fn small_accent(&mut self, character: Option<char>, natural: &MathBox, context: &Context) -> Option<MathBox> {
        let character = character.filter(|character| !BARS.contains(character))?;
        let combining = lookup(&COMBINING_EQUIVALENTS, character).or_else(|| lookup(&ACCENT_ARROWS, character))?;
        let accent = self.fonts.primary.glyph(combining)?;
        let accent = self.glyph_box(accent, context);
        let (ink, accent_ink) = (natural.ink()?, accent.ink()?);
        Some(accent.shifted(ink.y - accent_ink.y))
    }

    /// An operator that covers a base `width` wide without reaching past it: an assembly, else the
    /// longest variant that fits, else the shortest. An assembly stops short of both ends, as far as
    /// the font's parts allow, so that those of neighboring bases do not meet: a bar over *A* beside
    /// one over *B* must not look like one over *AB*. A bar always does. The variants, as of a hat or
    /// a brace, are few and have thin ends, so they can be as long as the base.
    pub(crate) fn stretch_over(&mut self, glyph: Option<u16>, character: Option<char>, natural: &MathBox, width: f64, context: &Context) -> Option<MathBox> {
        let width = width.min(EXTENT);
        let target = width - 2.0 * (context.font_size * COVER_INSET).min(width / 6.0);
        let shortest = target - context.font_size * COVER_SLACK;
        let bar = character.is_some_and(|character| BARS.contains(&character));
        let combining = character.and_then(|character| lookup(&COMBINING_EQUIVALENTS, character).or_else(|| lookup(&ACCENT_ARROWS, character)));
        let accent = combining.and_then(|combining| self.fonts.primary.glyph(combining));
        // An arrow's own glyph is for rows and labels: its parts make few lengths.
        for candidate in accent.into_iter().chain(glyph.filter(|_| combining.is_none())) {
            let Some(construction) = self.fonts.table.as_ref().and_then(|table| table.construction(candidate, false, Some(context.font_size))) else { continue };
            let assembly = self.assemble(&construction, false, target, context);
            let assembly = if bar {
                // The font's shortest bar can be longer than a letter: squeezed, it keeps its weight.
                assembly.and_then(|assembly| self.squeezed(assembly, target, context))
            } else {
                assembly
                    .filter(|assembly| assembly.width >= shortest && assembly.width <= width + context.font_size * COVER_SLACK)
                    .map(|assembly| self.outlined(assembly, context))
            };
            let stretched = match assembly {
                Some(assembly) => widened(assembly, width),
                None if bar => continue,
                None => {
                    let fits = |variant: &&Variant| self.points(variant.advance, context.font_size) <= width;
                    let variant = construction.variants.iter().filter(fits).last().or(construction.variants.first());
                    let Some(variant) = variant.map(|variant| variant.glyph) else { continue };
                    self.glyph_box(variant, context)
                }
            };
            // Keep the natural glyph's height: accents are designed to sit where they are.
            if let (Some(_), Some(ink), Some(stretched_ink)) = (combining, natural.ink(), stretched.ink()) {
                return Some(stretched.shifted(ink.y - stretched_ink.y));
            }
            return Some(stretched);
        }
        let stretched = if bar && target > 0.0 {
            self.drawn_horizontal(character?, target, natural, context)
        } else {
            // A drawn arrow or brace ends half a stroke inside its width at each end.
            self.stretch_horizontally(glyph, character, natural, (target + self.arrow_stroke_width(context)).min(width), context)
        }?;
        Some(if stretched.width >= shortest { widened(stretched, width) } else { stretched })
    }

    /// An assembled bar made exactly `width` long, as one outline.
    fn squeezed(&self, bar: MathBox, width: f64, context: &Context) -> Option<MathBox> {
        let mut bar = self.outlined(bar, context);
        let scale = width / bar.width;
        let [Item::Path { path, color, .. }] = bar.items.as_slice() else { return None };
        if !(scale.is_finite() && scale > 0.0) {
            return None;
        }
        let path = path.transformed(&Affine { a: scale, ..Affine::translation(0.0, 0.0) });
        bar.items = vec![Item::Path { path, line_width: 0.0, color: *color, fill: true }].into();
        bar.width = width;
        Some(bar)
    }

    /// A bar, arrow or brace drawn `width` long at the natural glyph's height.
    fn drawn_horizontal(&self, character: char, width: f64, natural: &MathBox, context: &Context) -> Option<MathBox> {
        let em = context.font_size;
        let stroke = self.stroke_width(context);
        let ink = natural.ink().unwrap_or_else(|| Rect::new(0.0, self.constant(|c| c.axis_height, context), 0.0, 0.0));
        let middle = ink.y + ink.height / 2.0;
        if let Some(shape) = arrow_shapes().get(&character) {
            return Some(self.drawn_arrow(shape, width, middle, context));
        }
        match character {
            _ if BARS.contains(&character) => {
                let mut result = MathBox::new(width, middle + stroke / 2.0, -middle + stroke / 2.0);
                result.items.push(Item::Rect(Rect::new(0.0, middle - stroke / 2.0, width, stroke), context.color));
                Some(result)
            }
            '⏞' | '⏟' => {
                let over = character == '⏞';
                let up = if over { 1.0 } else { -1.0 };
                let depth = (em * 0.3).min(width * 0.2) * up;
                let base = if over { ink.y } else { ink.max_y() };
                let curl = (width * 0.1).min(em * 0.3);
                let half = base + depth / 2.0;
                let mut path = Path::new();
                path.move_to(Point::new(stroke, base));
                path.quad_to(Point::new(stroke, half), Point::new(stroke + curl, half));
                path.line_to(Point::new(width / 2.0 - curl, half));
                path.quad_to(Point::new(width / 2.0, half), Point::new(width / 2.0, base + depth));
                path.quad_to(Point::new(width / 2.0, half), Point::new(width / 2.0 + curl, half));
                path.line_to(Point::new(width - stroke - curl, half));
                path.quad_to(Point::new(width - stroke, half), Point::new(width - stroke, base));
                let mut result = MathBox::new(width, base.max(base + depth) + stroke, -base.min(base + depth) + stroke);
                result.items.push(Item::Path { path, line_width: stroke, color: context.color, fill: false });
                Some(result)
            }
            _ => None,
        }
    }

    /// The smallest variant at least `size` long, else an assembly of exactly `size`, else the
    /// largest variant; `None` when the font has no construction for the glyph.
    pub(crate) fn stretched_glyph(&mut self, glyph: u16, vertical: bool, size: f64, context: &Context) -> Option<MathBox> {
        let construction = self.fonts.table.as_ref()?.construction(glyph, vertical, Some(context.font_size))?;
        if let Some(variant) = construction.variants.iter().find(|variant| self.points(variant.advance, context.font_size) >= size) {
            return Some(self.glyph_box(variant.glyph, context));
        }
        if let Some(assembly) = self.assemble(&construction, vertical, size, context) {
            return Some(assembly);
        }
        let largest = construction.variants.last()?.glyph;
        Some(self.glyph_box(largest, context))
    }

    /// Parts laid end to end with extenders repeated as needed, overlapping uniformly between the
    /// font's minimum connector overlap and what the connectors allow.
    fn assemble(&mut self, construction: &GlyphConstruction, vertical: bool, size: f64, context: &Context) -> Option<MathBox> {
        let parts = &construction.parts;
        if parts.is_empty() {
            return None;
        }
        let scale = context.font_size / self.fonts.units_per_em;
        let minimum_overlap = self.fonts.table.as_ref()?.min_connector_overlap() * scale;
        let fixed: Vec<_> = parts.iter().filter(|part| !part.is_extender).collect();
        let extenders: Vec<_> = parts.iter().filter(|part| part.is_extender).collect();
        let fixed_length: f64 = fixed.iter().map(|part| part.full_advance).sum::<f64>() * scale;
        let extender_length: f64 = extenders.iter().map(|part| part.full_advance).sum::<f64>() * scale;
        let longest = |repeats: usize| {
            let count = fixed.len() + repeats * extenders.len();
            fixed_length + repeats as f64 * extender_length - count.saturating_sub(1) as f64 * minimum_overlap
        };
        let mut repeats = 0;
        if !extenders.is_empty() && extender_length - extenders.len() as f64 * minimum_overlap > 0.0 {
            while longest(repeats) < size && repeats < 200 {
                repeats += 1;
            }
        }
        let sequence: Vec<_> = parts.iter().flat_map(|part| std::iter::repeat_n(part, if part.is_extender { repeats } else { 1 })).collect();
        if sequence.is_empty() {
            return None;
        }
        let total: f64 = sequence.iter().map(|part| part.full_advance).sum::<f64>() * scale;
        let mut overlap = minimum_overlap;
        if sequence.len() > 1 {
            let allowed = sequence
                .windows(2)
                .map(|pair| pair[0].end_connector.min(pair[1].start_connector) * scale)
                .fold(f64::MAX, f64::min);
            overlap = ((total - size) / (sequence.len() - 1) as f64).max(minimum_overlap).min(allowed.max(minimum_overlap));
        }
        let (mut glyphs, mut positions) = (Vec::new(), Vec::new());
        let mut ink: Option<Rect> = None;
        let (mut offset, mut width) = (0.0f64, 0.0f64);
        for (index, part) in sequence.iter().enumerate() {
            if index > 0 {
                offset -= overlap;
            }
            let rect = self.fonts.primary.ink(part.glyph).map(|ink| Rect::new(ink.x * scale, ink.y * scale, ink.width * scale, ink.height * scale));
            let advance = self.fonts.primary.advance(part.glyph).unwrap_or(0.0) * scale;
            // Vertical parts stack by their ink; horizontal parts by their origins.
            let position = if vertical { Point::new(0.0, offset - rect.map_or(0.0, |rect| rect.y)) } else { Point::new(offset, 0.0) };
            glyphs.push(part.glyph);
            positions.push(position);
            if let Some(rect) = rect {
                let placed = rect.offset(position.x, position.y);
                ink = Some(ink.map_or(placed, |ink| ink.union(&placed)));
            }
            width = width.max(advance);
            offset += part.full_advance * scale;
        }
        let bounds = ink.unwrap_or_default();
        let mut result = MathBox::new(if vertical { width } else { offset }, bounds.max_y(), -bounds.y);
        result.italic_correction = (construction.assembly_italics_correction * scale).max(0.0);
        let font = self.face_index(&self.fonts.primary.clone());
        result.items.push(Item::Glyphs(GlyphRun {
            font,
            size: context.font_size,
            glyphs,
            positions,
            color: context.color,
            ink: bounds,
            reflection_width: None,
            glyph_transform: None,
        }));
        Some(result)
    }

    /// Fences and bars are stroked a little heavier than the font's rules.
    fn stroke_width(&self, context: &Context) -> f64 {
        (self.constant(|constants| constants.fraction_rule_thickness, context) * 1.2).max(0.5)
    }

    /// Arrow shafts have the font's rule weight, with the same small-size visibility floor.
    fn arrow_stroke_width(&self, context: &Context) -> f64 {
        self.constant(|constants| constants.fraction_rule_thickness, context).max(0.5)
    }

    /// A fence, bar, angle bracket or radical sign drawn `height` tall, its ink from the baseline
    /// up; `None` for other characters.
    pub(crate) fn drawn_delimiter(&self, character: char, height: f64, context: &Context) -> Option<MathBox> {
        let em = context.font_size;
        let stroke = self.stroke_width(context);
        let pad = em * 0.06;
        let mut width = em * 0.33;
        let (top, bottom, middle) = (height - stroke / 2.0, stroke / 2.0, height / 2.0);
        let mut path = Path::new();
        let x = |width: f64, fraction: f64, mirrored: bool| pad + stroke / 2.0 + (if mirrored { 1.0 - fraction } else { fraction }) * (width - stroke);
        match character {
            '(' | ')' => {
                let m = character == ')';
                path.move_to(Point::new(x(width, 1.0, m), top));
                path.quad_to(Point::new(x(width, -1.0, m), middle), Point::new(x(width, 1.0, m), bottom));
            }
            '[' | ']' | '⌈' | '⌉' | '⌊' | '⌋' => {
                let m = "]⌉⌋".contains(character);
                let has_top = "[]⌈⌉".contains(character);
                let has_bottom = "[]⌊⌋".contains(character);
                path.move_to(Point::new(x(width, if has_top { 1.0 } else { 0.0 }, m), top));
                if has_top {
                    path.line_to(Point::new(x(width, 0.0, m), top));
                }
                path.line_to(Point::new(x(width, 0.0, m), bottom));
                if has_bottom {
                    path.line_to(Point::new(x(width, 1.0, m), bottom));
                }
            }
            '{' | '}' => {
                let m = character == '}';
                let curl = (height * 0.12).min(em * 0.3);
                let half = x(width, 0.5, m);
                path.move_to(Point::new(x(width, 1.0, m), top));
                path.quad_to(Point::new(half, top), Point::new(half, top - curl));
                path.line_to(Point::new(half, middle + curl));
                path.quad_to(Point::new(half, middle), Point::new(x(width, 0.0, m), middle));
                path.quad_to(Point::new(half, middle), Point::new(half, middle - curl));
                path.line_to(Point::new(half, bottom + curl));
                path.quad_to(Point::new(half, bottom), Point::new(x(width, 1.0, m), bottom));
            }
            '⟨' | '⟩' | '〈' | '〉' => {
                let m = character == '⟩' || character == '〉';
                path.move_to(Point::new(x(width, 1.0, m), top));
                path.line_to(Point::new(x(width, 0.0, m), middle));
                path.line_to(Point::new(x(width, 1.0, m), bottom));
            }
            '|' | '∣' | '‖' | '∥' => {
                let double = character == '‖' || character == '∥';
                width = if double { em * 0.25 } else { stroke };
                for fraction in if double { &[0.0, 1.0][..] } else { &[0.0][..] } {
                    path.move_to(Point::new(x(width, *fraction, false), top));
                    path.line_to(Point::new(x(width, *fraction, false), bottom));
                }
            }
            '√' => {
                width = em * 0.55 + height.min(em * 4.0) * 0.08;
                path.move_to(Point::new(pad, height * 0.45));
                path.line_to(Point::new(pad + width * 0.2, height * 0.55));
                path.line_to(Point::new(pad + width * 0.45, bottom));
                path.line_to(Point::new(pad + width, top));
                let mut result = MathBox::new(pad + width, height, 0.0);
                result.items.push(Item::Path { path, line_width: stroke, color: context.color, fill: false });
                return Some(result);
            }
            _ => return None,
        }
        let mut result = MathBox::new(width + 2.0 * pad, height, 0.0);
        result.items.push(Item::Path { path, line_width: stroke, color: context.color, fill: false });
        Some(result)
    }

    /// A vertical arrow whose stroked ink is exactly `height` tall, keeping its natural advance
    /// and ink's horizontal center: a harpoon's shaft lies to one side of that center.
    fn drawn_vertical_arrow(&self, character: char, height: f64, natural: &MathBox, context: &Context) -> Option<MathBox> {
        let equivalent = HORIZONTAL_EQUIVALENTS.iter().find(|&&(vertical, _)| vertical == character)?.1;
        let shape = arrow_shapes().get(&equivalent)?;
        let nominal = self.arrow_stroke_width(context);
        // At sub-point sizes the visibility floor can be taller than the whole arrow: leave room
        // for its shaft, then fit the shape and its stroke inside the height.
        let stroke = nominal.min(height / 2.0);
        let width = if stroke < nominal { 2.0 * nominal + 2.0 * context.font_size } else { height + nominal };
        let horizontal = self.drawn_arrow(shape, width, 0.0, context);
        let Some(Item::Path { path, color, fill, .. }) = horizontal.items.first() else { return None };
        let bounds = path.bounds()?;
        if bounds.width <= 0.0 {
            return None;
        }
        let scale = (height - stroke) / bounds.width;
        let middle = natural.ink().map_or(natural.width / 2.0, |ink| ink.x + ink.width / 2.0);
        let turn = Affine { a: 0.0, b: scale, c: -1.0, d: 0.0, tx: middle + bounds.y + bounds.height / 2.0, ty: stroke / 2.0 - bounds.x * scale };
        let mut result = MathBox::new(natural.width, height, 0.0);
        result.items.push(Item::Path { path: path.transformed(&turn), line_width: stroke, color: *color, fill: *fill });
        Some(result)
    }

    /// An arrow drawn `width` long, its ink centered on `middle` as the natural glyph's is. The
    /// single arrow sets the proportions: a head's arms run back a quarter em and out 0.15 em,
    /// and those of a double or triple arrow at the same slope, as far past its outer lines.
    pub(crate) fn drawn_arrow(&self, shape: &ArrowShape, width: f64, middle: f64, context: &Context) -> MathBox {
        let em = context.font_size;
        let stroke = self.arrow_stroke_width(context);
        // Between the lines of a double arrow, and the radius of a hook or a loop.
        let (pitch, curl) = (em * 0.2, em * 0.13);
        let outer_line = (shape.lines - 1) as f64 * pitch / 2.0;
        let head = em * 0.25 + outer_line / 0.6;
        let spread = head * 0.6;
        let (left, right) = (stroke, width - stroke);
        let mut path = Path::new();
        let arms = |path: &mut Path, x: f64, y: f64, facing: f64, up: bool, down: bool| {
            path.move_to(if up { Point::new(x - facing * head, y + spread) } else { Point::new(x, y) });
            if up {
                path.line_to(Point::new(x, y));
            }
            if down {
                path.line_to(Point::new(x - facing * head, y - spread));
            }
        };
        let draw = |path: &mut Path, end: End, x: f64, y: f64, facing: f64| match end {
            End::Plain => {}
            End::Head => arms(path, x, y, facing, true, true),
            End::TwoHeads => {
                arms(path, x, y, facing, true, true);
                arms(path, x - facing * head * 0.8, y, facing, true, true);
            }
            End::BarbUp => arms(path, x, y, facing, true, false),
            End::BarbDown => arms(path, x, y, facing, false, true),
            End::Tail => arms(path, x - facing * head, y, -facing, true, true),
            End::Bar => {
                path.move_to(Point::new(x, y + spread));
                path.line_to(Point::new(x, y - spread));
            }
            End::Hook | End::Loop => {
                // From the shaft up and round: a hook half way and back along the shaft, a loop
                // three quarters and down across it.
                let looped = end == End::Loop;
                path.move_to(Point::new(x - facing * curl, y));
                path.add_relative_arc(Point::new(x - facing * curl, y + curl), curl, -PI / 2.0, facing * PI * if looped { 1.5 } else { 1.0 });
                path.line_to(if looped {
                    Point::new(x - facing * 2.0 * curl, y - 2.0 * curl)
                } else {
                    Point::new(x - facing * 1.5 * curl, y + 2.0 * curl)
                });
            }
        };
        // How far short of its end a line `offset` from the middle of its shaft stops.
        let inset = |end: End, offset: f64| match end {
            End::Head => head * offset.abs() / spread,
            End::Tail => head,
            End::Hook | End::Loop => curl,
            _ => 0.0,
        };
        // Harpoons turn their barbs outwards and lie close; whole heads need room for their inner arms.
        let has_heads = shape.shafts.iter().any(|&(l, r)| l == End::Head || r == End::Head);
        let apart = if has_heads { spread } else { pitch / 2.0 };
        for (index, &(shaft_left, shaft_right)) in shape.shafts.iter().enumerate() {
            let y = if shape.shafts.len() == 1 {
                0.0
            } else if index == 0 {
                apart
            } else {
                -apart
            };
            for line in 0..shape.lines {
                let offset = (line as f64 - (shape.lines - 1) as f64 / 2.0) * pitch;
                let start = left + inset(shaft_left, offset);
                let end = right - inset(shaft_right, offset);
                path.move_to(Point::new(start, y + offset));
                if shape.wave {
                    // A head sits on a straight end and the shaft waves between, in half-waves of
                    // the length nearest 0.18 em that fills it, at most 200.
                    let from = start + if shaft_left == End::Plain { 0.0 } else { head };
                    let to = end - if shaft_right == End::Plain { 0.0 } else { head };
                    let waves = (to - from) / (em * 0.18);
                    let count = (if waves >= 2.0 { waves.min(200.0) } else { 2.0 }).round();
                    path.line_to(Point::new(from, y + offset));
                    for wave in 0..count as usize {
                        let rise = if wave % 2 == 0 { 0.15 } else { -0.15 } * em;
                        path.quad_to(
                            Point::new(from + (to - from) * (wave as f64 + 0.5) / count, y + offset + rise),
                            Point::new(from + (to - from) * (wave + 1) as f64 / count, y + offset),
                        );
                    }
                }
                path.line_to(Point::new(end, y + offset));
            }
            draw(&mut path, shaft_right, right, y, 1.0);
            draw(&mut path, shaft_left, left, y, -1.0);
        }
        if shape.negated {
            let reach = spread * 1.25;
            path.move_to(Point::new(width / 2.0 - reach / 2.0, -reach));
            path.line_to(Point::new(width / 2.0 + reach / 2.0, reach));
        }
        // The path is about its own middle line, and its ink goes where the glyph's is. The box
        // is a stroke beyond the path each way.
        let bounds = path.bounds().unwrap_or_default();
        let rise = middle - (bounds.y + bounds.height / 2.0);
        let mut result = MathBox::new(width, rise + bounds.max_y() + stroke, -(rise + bounds.y) + stroke);
        result.items.push(Item::Path { path: path.transformed(&Affine::translation(0.0, rise)), line_width: stroke, color: context.color, fill: false });
        result
    }
}

/// `covering` in the middle of a box as wide as the base it covers, if it is not wider.
fn widened(covering: MathBox, width: f64) -> MathBox {
    if covering.width >= width {
        return covering;
    }
    let mut result = MathBox::new(width, covering.ascent, covering.descent);
    result.add(&covering, Point::new((width - covering.width) / 2.0, 0.0));
    result
}

/// `box` moved vertically so its ink's middle is at `center`.
pub(super) fn centered(stretched: MathBox, center: f64) -> MathBox {
    let dy = center - (stretched.ascent - stretched.descent) / 2.0;
    stretched.shifted(dy)
}

/// The fence a drawn fallback draws in a right-to-left paragraph, where shaping already chose
/// the mirrored glyph.
fn directional_delimiter(character: char, context: &Context) -> char {
    if context.direction != BaseDirection::RightToLeft {
        return character;
    }
    const PAIRS: [(char, char); 7] = [('(', ')'), ('[', ']'), ('{', '}'), ('⌈', '⌉'), ('⌊', '⌋'), ('⟨', '⟩'), ('〈', '〉')];
    for (open, close) in PAIRS {
        if character == open {
            return close;
        }
        if character == close {
            return open;
        }
    }
    character
}

/// What ends one shaft of a drawn arrow.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum End {
    Plain,
    Head,
    TwoHeads,
    Tail,
    Bar,
    Hook,
    Loop,
    BarbUp,
    BarbDown,
}

/// How a horizontal arrow is drawn: its shafts from the top down and what ends each, the lines a
/// shaft is made of, and whether it waves or is struck through.
#[derive(Clone, Debug)]
pub(crate) struct ArrowShape {
    pub shafts: Vec<(End, End)>,
    pub lines: usize,
    pub wave: bool,
    pub negated: bool,
}

/// Every horizontal arrow the operator dictionary calls stretchy, and the combining arrows.
pub(crate) fn arrow_shapes() -> &'static HashMap<char, ArrowShape> {
    static SHAPES: OnceLock<HashMap<char, ArrowShape>> = OnceLock::new();
    SHAPES.get_or_init(|| {
        let mut shapes = HashMap::new();
        let mut add = |left: &str, right: &str, both: &str, head: End, tail: End, lines: usize, wave: bool, negated: bool| {
            for (arrows, shaft) in [(left, (head, tail)), (right, (tail, head)), (both, (head, head))] {
                for arrow in arrows.chars() {
                    shapes.insert(arrow, ArrowShape { shafts: vec![shaft], lines, wave, negated });
                }
            }
        };
        use End::*;
        add("←⟵\u{20D6}", "→⟶\u{20D7}", "↔⟷\u{20E1}", Head, Plain, 1, false, false);
        add("↚", "↛", "↮", Head, Plain, 1, false, true);
        add("↜", "↝", "↭", Head, Plain, 1, true, false);
        add("↞", "↠", "", TwoHeads, Plain, 1, false, false);
        add("↢", "↣", "", Head, Tail, 1, false, false);
        add("↤⟻", "↦⟼", "", Head, Bar, 1, false, false);
        add("↩", "↪", "", Head, Hook, 1, false, false);
        add("↫", "↬", "", Head, Loop, 1, false, false);
        add("↼", "⇀", "", BarbUp, Plain, 1, false, false);
        add("↽", "⇁", "", BarbDown, Plain, 1, false, false);
        add("⇐⟸", "⇒⟹", "⇔⟺", Head, Plain, 2, false, false);
        add("⇍", "⇏", "⇎", Head, Plain, 2, false, true);
        add("⟽", "⟾", "", Head, Bar, 2, false, false);
        add("⇚", "⇛", "", Head, Plain, 3, false, false);
        // One arrow or harpoon over another.
        let (leftwards, rightwards) = ((Head, Plain), (Plain, Head));
        let pairs: [(char, Vec<(End, End)>); 6] = [
            ('⇄', vec![rightwards, leftwards]),
            ('⇆', vec![leftwards, rightwards]),
            ('⇇', vec![leftwards, leftwards]),
            ('⇉', vec![rightwards, rightwards]),
            ('⇋', vec![(BarbUp, Plain), (Plain, BarbDown)]),
            ('⇌', vec![(Plain, BarbUp), (BarbDown, Plain)]),
        ];
        for (arrow, shafts) in pairs {
            shapes.insert(arrow, ArrowShape { shafts, lines: 1, wave: false, negated: false });
        }
        shapes
    })
}
