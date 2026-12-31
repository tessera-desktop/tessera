//! Extract a representative glyph pair from each family's regular face on a
//! worker. Registered paths follow UI foreground color and scale without
//! consuming the text engine's limited set of custom families.
use portico_ui::{IconPath, VectorIcon};
use skrifa::{
    FontRef, MetadataProvider,
    instance::{LocationRef, Size},
    outline::{DrawSettings, OutlinePen},
};
use std::collections::BTreeMap;
use std::path::PathBuf;

pub(crate) type Samples = BTreeMap<String, VectorIcon>;
#[derive(Default)]
pub(super) struct Sources(BTreeMap<String, (u32, PathBuf, u32)>);

impl Sources {
    pub(super) fn consider(&mut self, name: &str, face: &str) {
        let mut fields = face.splitn(4, '\t');
        let (Some(weight), Some(slant), Some(index), Some(path)) =
            (fields.next(), fields.next(), fields.next(), fields.next())
        else {
            return;
        };
        let Ok(index) = index.parse::<u32>() else {
            return;
        };
        // Fontconfig regular roman has weight 80 and slant 0. Upper bits
        // in FC_INDEX denote named variations, not collection indices.
        let rank =
            weight.parse::<u32>().unwrap_or(80).abs_diff(80) + if slant == "0" { 0 } else { 500 };
        if self.0.get(name).is_none_or(|old| old.0 > rank) {
            self.0
                .insert(name.to_owned(), (rank, path.into(), index & 0xffff));
        }
    }

    pub(super) fn load(mut self) -> Samples {
        for alias in ["Sans", "Serif", "Monospace"] {
            if let Ok(result) = std::process::Command::new("fc-match")
                .args(["--format", "%{weight}\t%{slant}\t%{index}\t%{file}", alias])
                .output()
            {
                self.consider(alias, &String::from_utf8_lossy(&result.stdout));
            }
        }
        self.0
            .into_iter()
            .filter_map(|(name, (_, path, index))| {
                let meta = path.metadata().ok()?;
                if !meta.is_file() || meta.len() > 64 * 1024 * 1024 {
                    return None;
                }
                let data = std::fs::read(path).ok()?;
                Some((name, sample(&FontRef::from_index(&data, index).ok()?)?))
            })
            .collect()
    }
}

fn sample(face: &FontRef<'_>) -> Option<VectorIcon> {
    // Fit the ink, not the advances. A pair of available symbols gives
    // non-Latin and symbol-only families a sample without borrowing a font.
    let chars = face.charmap();
    let (first, second) = [
        ('A', 'a'),
        ('文', '字'),
        ('Α', 'α'),
        ('А', 'а'),
        ('א', 'ב'),
        ('अ', 'आ'),
        ('♥', '⚡'),
        ('★', '●'),
    ]
    .into_iter()
    .find_map(|(a, b)| Some((chars.map(a)?, chars.map(b)?)))?;
    let size = Size::unscaled();
    let location = LocationRef::default();
    let metrics = face.glyph_metrics(size, location);
    let a = metrics.bounds(first)?;
    let b = metrics.bounds(second)?;
    let advance = metrics.advance_width(first)?;
    let left = a.x_min.min(advance + b.x_min);
    let right = a.x_max.max(advance + b.x_max);
    let top = a.y_max.max(b.y_max);
    let bottom = a.y_min.min(b.y_min);
    if right <= left || top <= bottom {
        return None;
    }
    let scale = (22. / (right - left)).min(14. / (top - bottom));
    if !scale.is_finite() {
        return None;
    }
    let mut outline = Outline {
        path: IconPath::new(),
        left: 12. - (left + right) * scale / 2.,
        scale,
        baseline: 12. + (top + bottom) * scale / 2.,
    };
    let glyphs = face.outline_glyphs();
    for id in [first, second] {
        glyphs
            .get(id)?
            .draw(DrawSettings::unhinted(size, location), &mut outline)
            .ok()?;
        outline.left += advance * scale;
    }
    Some(VectorIcon::new().fill(outline.path))
}

struct Outline {
    path: IconPath,
    left: f32,
    baseline: f32,
    scale: f32,
}
impl Outline {
    fn x(&self, x: f32) -> f32 {
        self.left + x * self.scale
    }
    fn y(&self, y: f32) -> f32 {
        self.baseline - y * self.scale
    }
}
impl OutlinePen for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.path = std::mem::take(&mut self.path).move_to(self.x(x), self.y(y));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.path = std::mem::take(&mut self.path).line_to(self.x(x), self.y(y));
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.path =
            std::mem::take(&mut self.path).quad_to(self.x(x1), self.y(y1), self.x(x), self.y(y));
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.path = std::mem::take(&mut self.path).cubic_to(
            self.x(x1),
            self.y(y1),
            self.x(x2),
            self.y(y2),
            self.x(x),
            self.y(y),
        );
    }
    fn close(&mut self) {
        self.path = std::mem::take(&mut self.path).close();
    }
}

#[test]
fn prefers_regular_face_and_decodes_collection_index() {
    let mut sources = Sources::default();
    sources.consider("Demo", "80\t100\t0\titalic.ttf");
    sources.consider("Demo", "80\t0\t65538\tregular.ttc");
    sources.consider("Demo", "200\t0\t0\tbold.ttf");
    assert_eq!(sources.0["Demo"], (0, "regular.ttc".into(), 2));
}
