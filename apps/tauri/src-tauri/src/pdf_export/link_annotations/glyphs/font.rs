//! What a PDF font tells about each code it shows: the text it stands for (its ToUnicode
//! map), its advance and how far it reaches above and below the baseline.

use std::collections::HashMap;

use lopdf::{Dictionary, Document, Encoding, Object};

/// What a font tells about each code it shows.
pub(super) struct Font {
    /// Bytes per code: 2 for a Type 0 font, 1 otherwise.
    pub code_len: usize,
    /// The ToUnicode map, if the font has one.
    unicode: Option<Encoding<'static>>,
    /// Advance per code, in text space units at a font size of 1.
    widths: HashMap<u32, f32>,
    default_width: f32,
    /// How far glyphs reach above and below the baseline, at a font size of 1.
    pub ascent: f32,
    pub descent: f32,
}

impl Font {
    pub(super) fn read(document: &Document, font: &Dictionary) -> Font {
        let subtype = name(font, b"Subtype").unwrap_or_default();
        let unicode = to_unicode(document, font);
        let mut read = Font {
            code_len: 1,
            unicode,
            widths: HashMap::new(),
            default_width: 0.5,
            ascent: 0.8,
            descent: -0.2,
        };
        match subtype {
            b"Type3" => {
                let matrix = numbers(document, font.get(b"FontMatrix").ok())
                    .filter(|matrix| matrix.len() == 6)
                    .unwrap_or_else(|| vec![0.001, 0.0, 0.0, 0.001, 0.0, 0.0]);
                read.simple_widths(document, font, matrix[0]);
                // The glyph-space box, turned into text space by the font matrix (Skia's
                // flips y).
                if let Some(bbox) =
                    numbers(document, font.get(b"FontBBox").ok()).filter(|bbox| bbox.len() == 4)
                {
                    let one = bbox[1] * matrix[3];
                    let other = bbox[3] * matrix[3];
                    read.ascent = one.max(other);
                    read.descent = one.min(other);
                }
            }
            b"Type0" => {
                read.code_len = 2;
                read.default_width = 1.0;
                let descendant = font
                    .get_deref(b"DescendantFonts", document)
                    .and_then(Object::as_array)
                    .ok()
                    .and_then(|fonts| fonts.first())
                    .and_then(|font| document.dereference(font).ok())
                    .and_then(|(_, font)| font.as_dict().ok());
                if let Some(descendant) = descendant {
                    read.cid_widths(document, descendant);
                    read.descriptor_extent(document, descendant);
                }
            }
            _ => {
                read.simple_widths(document, font, 0.001);
                read.descriptor_extent(document, font);
            }
        }
        read
    }

    /// `/FirstChar` and `/Widths`, scaled to text space by `scale`.
    fn simple_widths(&mut self, document: &Document, font: &Dictionary, scale: f32) {
        let first = font.get(b"FirstChar").and_then(Object::as_i64).unwrap_or(0);
        if let Some(widths) = numbers(document, font.get(b"Widths").ok()) {
            for (offset, width) in widths.into_iter().enumerate() {
                if let Ok(code) = u32::try_from(first + offset as i64) {
                    self.widths.insert(code, width * scale);
                }
            }
        }
    }

    /// A CIDFont's `/W` (`c [w…]` and `c_first c_last w`) and `/DW`, in thousandths.
    fn cid_widths(&mut self, document: &Document, font: &Dictionary) {
        if let Ok(default) = font.get(b"DW").and_then(Object::as_float) {
            self.default_width = default / 1000.0;
        }
        let Ok(entries) = font.get_deref(b"W", document).and_then(Object::as_array) else {
            return;
        };
        let mut index = 0;
        while index + 1 < entries.len() {
            let Ok(first) = entries[index].as_i64() else {
                return;
            };
            if let Some(widths) = numbers(document, Some(&entries[index + 1])) {
                for (offset, width) in widths.into_iter().enumerate() {
                    if let Ok(code) = u32::try_from(first + offset as i64) {
                        self.widths.insert(code, width / 1000.0);
                    }
                }
                index += 2;
            } else if index + 2 < entries.len() {
                let (Ok(last), Ok(width)) =
                    (entries[index + 1].as_i64(), entries[index + 2].as_float())
                else {
                    return;
                };
                for code in first..=last.min(first + 0xFFFF) {
                    if let Ok(code) = u32::try_from(code) {
                        self.widths.insert(code, width / 1000.0);
                    }
                }
                index += 3;
            } else {
                return;
            }
        }
    }

    /// `/Ascent` and `/Descent` of the font's descriptor, in thousandths.
    fn descriptor_extent(&mut self, document: &Document, font: &Dictionary) {
        let Ok(descriptor) = font
            .get_deref(b"FontDescriptor", document)
            .and_then(Object::as_dict)
        else {
            return;
        };
        let ascent = descriptor.get(b"Ascent").and_then(Object::as_float);
        let descent = descriptor.get(b"Descent").and_then(Object::as_float);
        if let (Ok(ascent), Ok(descent)) = (ascent, descent) {
            if ascent > descent {
                self.ascent = ascent / 1000.0;
                self.descent = descent / 1000.0;
            }
        }
    }

    pub(super) fn width(&self, code: u32) -> f32 {
        self.widths
            .get(&code)
            .copied()
            .unwrap_or(self.default_width)
    }

    pub(super) fn text(&self, bytes: &[u8]) -> String {
        self.unicode
            .as_ref()
            .and_then(|encoding| encoding.bytes_to_string(bytes).ok())
            .unwrap_or_default()
    }
}

/// The font's ToUnicode map. lopdf reads `/Encoding` before `/ToUnicode`, and Skia's Type 3
/// encodings name glyphs (`/g1E`) rather than characters, so the map is read from a copy of
/// the font without its `/Encoding`.
fn to_unicode(document: &Document, font: &Dictionary) -> Option<Encoding<'static>> {
    if font.get(b"ToUnicode").is_err() {
        return None;
    }
    let mut only_map = font.clone();
    only_map.remove(b"Encoding");
    match only_map.get_font_encoding(document) {
        Ok(Encoding::UnicodeMapEncoding(map)) => Some(Encoding::UnicodeMapEncoding(map)),
        _ => None,
    }
}

pub(super) fn name<'a>(dictionary: &'a Dictionary, key: &[u8]) -> Option<&'a [u8]> {
    dictionary.get(key).and_then(Object::as_name).ok()
}

/// An array of numbers, through references.
pub(super) fn numbers(document: &Document, object: Option<&Object>) -> Option<Vec<f32>> {
    let (_, object) = document.dereference(object?).ok()?;
    object
        .as_array()
        .ok()?
        .iter()
        .map(|number| {
            document
                .dereference(number)
                .ok()
                .and_then(|(_, number)| number.as_float().ok())
        })
        .collect()
}
