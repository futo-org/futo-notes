//! The PDF's glyphs in the order they are drawn, each with the text it stands for and its box
//! in default user space. lopdf decodes the content streams; this follows only what places
//! text (the graphics state's matrix, the text operators and form XObjects) and reads each
//! font's ToUnicode map and widths (`font.rs`). WebKitGTK's Skia writes Type 3 fonts, one
//! glyph per `Tj`; simple and Type 0 (two-byte) fonts are read the same way.

mod font;

use std::collections::HashMap;

use lopdf::content::Content;
use lopdf::{Dictionary, Document, Object, ObjectId};

use font::{name, numbers, Font};

/// A box in a page's default user space (points, y up).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Rect {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
}

impl Rect {
    pub(crate) fn union(self, other: Rect) -> Rect {
        Rect {
            x0: self.x0.min(other.x0),
            y0: self.y0.min(other.y0),
            x1: self.x1.max(other.x1),
            y1: self.y1.max(other.y1),
        }
    }

    pub(crate) fn height(self) -> f32 {
        self.y1 - self.y0
    }
}

/// One drawn glyph.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Glyph {
    /// The page's index among the document's pages.
    pub page: usize,
    /// What it stands for (from the font's ToUnicode map); empty when the font has none.
    pub text: String,
    pub rect: Rect,
    /// Where its baseline starts: a line's glyphs share a baseline.
    pub origin: (f32, f32),
}

/// Deepest form XObject nesting followed.
const MAX_FORM_DEPTH: usize = 8;

/// Every glyph of `pages`, page by page, in drawing order. A page that cannot be read
/// contributes none (its links then go unmatched and are logged).
pub(crate) fn of_document(document: &Document, pages: &[ObjectId]) -> Vec<Glyph> {
    let mut glyphs = Vec::new();
    for (index, &page) in pages.iter().enumerate() {
        let Ok(content) = document.get_and_decode_page_content(page) else {
            continue;
        };
        let resources = page_resources(document, page);
        let mut reader = Reader {
            document,
            page: index,
            fonts: HashMap::new(),
            glyphs: &mut glyphs,
        };
        reader.run(&content, resources, IDENTITY, 0);
    }
    glyphs
}

/// The page's own `/Resources`, or the one it inherits.
fn page_resources(document: &Document, page: ObjectId) -> Option<&Dictionary> {
    match document.get_page_resources(page) {
        Ok((Some(own), _)) => Some(own),
        Ok((None, inherited)) => inherited
            .into_iter()
            .find_map(|id| document.get_dictionary(id).ok()),
        Err(_) => None,
    }
}

/// An affine matrix `[a b c d e f]`, as PDF writes one.
type Matrix = [f32; 6];

const IDENTITY: Matrix = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

/// `first` then `second` (PDF's row-vector order: a point maps through `first` first).
fn multiply(first: Matrix, second: Matrix) -> Matrix {
    let [a, b, c, d, e, f] = first;
    let [a2, b2, c2, d2, e2, f2] = second;
    [
        a * a2 + b * c2,
        a * b2 + b * d2,
        c * a2 + d * c2,
        c * b2 + d * d2,
        e * a2 + f * c2 + e2,
        e * b2 + f * d2 + f2,
    ]
}

fn apply(matrix: Matrix, (x, y): (f32, f32)) -> (f32, f32) {
    let [a, b, c, d, e, f] = matrix;
    (a * x + c * y + e, b * x + d * y + f)
}

fn translation(x: f32, y: f32) -> Matrix {
    [1.0, 0.0, 0.0, 1.0, x, y]
}

#[derive(Clone)]
struct GraphicsState {
    ctm: Matrix,
    font: Option<Vec<u8>>,
    size: f32,
    char_spacing: f32,
    word_spacing: f32,
    horizontal_scale: f32,
    leading: f32,
    rise: f32,
}

struct Reader<'a, 'g> {
    document: &'a Document,
    page: usize,
    /// Fonts by object (or, for one written inline, by resource name), read once.
    fonts: HashMap<FontKey, Font>,
    glyphs: &'g mut Vec<Glyph>,
}

#[derive(Hash, PartialEq, Eq)]
enum FontKey {
    Object(ObjectId),
    Inline(Vec<u8>),
}

impl Reader<'_, '_> {
    fn run(
        &mut self,
        content: &Content,
        resources: Option<&Dictionary>,
        ctm: Matrix,
        depth: usize,
    ) {
        let mut state = GraphicsState {
            ctm,
            font: None,
            size: 0.0,
            char_spacing: 0.0,
            word_spacing: 0.0,
            horizontal_scale: 1.0,
            leading: 0.0,
            rise: 0.0,
        };
        let mut saved: Vec<GraphicsState> = Vec::new();
        let mut text_matrix = IDENTITY;
        let mut line_matrix = IDENTITY;
        let document = self.document;
        let fonts = resources
            .and_then(|resources| resources.get_deref(b"Font", document).ok())
            .and_then(|fonts| fonts.as_dict().ok());

        for operation in &content.operations {
            let operands = &operation.operands;
            let number = |index: usize| {
                operands
                    .get(index)
                    .and_then(|number| number.as_float().ok())
                    .unwrap_or(0.0)
            };
            match operation.operator.as_str() {
                "q" => saved.push(state.clone()),
                "Q" => {
                    if let Some(previous) = saved.pop() {
                        state = previous;
                    }
                }
                "cm" => {
                    let matrix = [
                        number(0),
                        number(1),
                        number(2),
                        number(3),
                        number(4),
                        number(5),
                    ];
                    state.ctm = multiply(matrix, state.ctm);
                }
                "BT" => {
                    text_matrix = IDENTITY;
                    line_matrix = IDENTITY;
                }
                "Tf" => {
                    state.font = operands
                        .first()
                        .and_then(|name| name.as_name().ok())
                        .map(<[u8]>::to_vec);
                    state.size = number(1);
                }
                "Tc" => state.char_spacing = number(0),
                "Tw" => state.word_spacing = number(0),
                "Tz" => state.horizontal_scale = number(0) / 100.0,
                "TL" => state.leading = number(0),
                "Ts" => state.rise = number(0),
                "Td" | "TD" => {
                    if operation.operator == "TD" {
                        state.leading = -number(1);
                    }
                    line_matrix = multiply(translation(number(0), number(1)), line_matrix);
                    text_matrix = line_matrix;
                }
                "Tm" => {
                    line_matrix = [
                        number(0),
                        number(1),
                        number(2),
                        number(3),
                        number(4),
                        number(5),
                    ];
                    text_matrix = line_matrix;
                }
                "T*" => {
                    line_matrix = multiply(translation(0.0, -state.leading), line_matrix);
                    text_matrix = line_matrix;
                }
                "Tj" | "'" | "\"" | "TJ" => {
                    if operation.operator != "Tj" && operation.operator != "TJ" {
                        if operation.operator == "\"" {
                            state.word_spacing = number(0);
                            state.char_spacing = number(1);
                        }
                        line_matrix = multiply(translation(0.0, -state.leading), line_matrix);
                        text_matrix = line_matrix;
                    }
                    let Some(key) = state
                        .font
                        .as_deref()
                        .and_then(|name| self.font_key(fonts, name))
                    else {
                        continue;
                    };
                    for operand in operands {
                        match operand {
                            Object::String(bytes, _) => {
                                self.show(&key, bytes, &state, &mut text_matrix);
                            }
                            Object::Array(parts) => {
                                for part in parts {
                                    if let Object::String(bytes, _) = part {
                                        self.show(&key, bytes, &state, &mut text_matrix);
                                    } else if let Ok(adjust) = part.as_float() {
                                        let move_by =
                                            -adjust / 1000.0 * state.size * state.horizontal_scale;
                                        text_matrix =
                                            multiply(translation(move_by, 0.0), text_matrix);
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                }
                "Do" if depth < MAX_FORM_DEPTH => {
                    let Some(name) = operands.first().and_then(|name| name.as_name().ok()) else {
                        continue;
                    };
                    self.form(resources, name, state.ctm, depth);
                }
                _ => {}
            }
        }
    }

    /// The key `name` (a `/Font` resource) is read under, reading it the first time.
    fn font_key(&mut self, fonts: Option<&Dictionary>, name: &[u8]) -> Option<FontKey> {
        let entry = fonts?.get(name).ok()?;
        let key = |entry: &Object| match entry {
            Object::Reference(id) => FontKey::Object(*id),
            _ => FontKey::Inline(name.to_vec()),
        };
        if !self.fonts.contains_key(&key(entry)) {
            let (_, font) = self.document.dereference(entry).ok()?;
            let font = Font::read(self.document, font.as_dict().ok()?);
            self.fonts.insert(key(entry), font);
        }
        Some(key(entry))
    }

    /// Records each glyph of `bytes` and moves the text matrix past it.
    fn show(
        &mut self,
        key: &FontKey,
        bytes: &[u8],
        state: &GraphicsState,
        text_matrix: &mut Matrix,
    ) {
        let Some(font) = self.fonts.get(key) else {
            return;
        };
        for code_bytes in bytes.chunks(font.code_len) {
            let code = code_bytes
                .iter()
                .fold(0u32, |code, &byte| code << 8 | u32::from(byte));
            let width = font.width(code);
            let advance = width * state.size;
            let to_user = multiply(*text_matrix, state.ctm);
            let corners = [
                (0.0, font.descent * state.size + state.rise),
                (
                    advance * state.horizontal_scale,
                    font.descent * state.size + state.rise,
                ),
                (0.0, font.ascent * state.size + state.rise),
                (
                    advance * state.horizontal_scale,
                    font.ascent * state.size + state.rise,
                ),
            ]
            .map(|corner| apply(to_user, corner));
            let mut rect = Rect {
                x0: corners[0].0,
                y0: corners[0].1,
                x1: corners[0].0,
                y1: corners[0].1,
            };
            for (x, y) in corners {
                rect = rect.union(Rect {
                    x0: x,
                    y0: y,
                    x1: x,
                    y1: y,
                });
            }
            self.glyphs.push(Glyph {
                page: self.page,
                text: font.text(code_bytes),
                rect,
                origin: apply(to_user, (0.0, state.rise)),
            });
            let mut spacing = state.char_spacing;
            if font.code_len == 1 && code == 32 {
                spacing += state.word_spacing;
            }
            let move_by = (advance + spacing) * state.horizontal_scale;
            *text_matrix = multiply(translation(move_by, 0.0), *text_matrix);
        }
    }

    /// Follows the form XObject drawn as `resource` under `ctm`.
    fn form(&mut self, resources: Option<&Dictionary>, resource: &[u8], ctm: Matrix, depth: usize) {
        let document = self.document;
        let Some(stream) = resources
            .and_then(|resources| resources.get_deref(b"XObject", document).ok())
            .and_then(|objects| objects.as_dict().ok())
            .and_then(|objects| objects.get_deref(resource, document).ok())
            .and_then(|object| object.as_stream().ok())
        else {
            return;
        };
        if name(&stream.dict, b"Subtype") != Some(b"Form".as_slice()) {
            return;
        }
        let Ok(content) = stream
            .decompressed_content()
            .or_else(|_| Ok::<_, lopdf::Error>(stream.content.clone()))
            .and_then(|bytes| Content::decode(&bytes))
        else {
            return;
        };
        let matrix = numbers(document, stream.dict.get(b"Matrix").ok())
            .and_then(|matrix| <[f32; 6]>::try_from(matrix).ok())
            .unwrap_or(IDENTITY);
        let own = stream
            .dict
            .get_deref(b"Resources", document)
            .and_then(Object::as_dict)
            .ok();
        self.run(
            &content,
            own.or(resources),
            multiply(matrix, ctm),
            depth + 1,
        );
    }
}
