//! A replaceable set of agent annotations in primary-output logical pixels.
//! Interactive Ink has its own history. Agent updates never write to it.

use serde::{Deserialize, Serialize};
use tessera_primitives::{Point, Rect};

pub const MAX_MARKS: usize = 32;
pub const MAX_POINTS: usize = 256;
pub const MAX_TEXT_CHARS: usize = 160;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InkColor {
    White,
    Red,
    Amber,
    Mint,
    Sky,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "tool", rename_all = "snake_case", deny_unknown_fields)]
pub enum InkMark {
    Text {
        at: Point,
        text: String,
        color: InkColor,
    },
    Arrow {
        points: [Point; 2],
        color: InkColor,
    },
    Rect {
        points: [Point; 2],
        color: InkColor,
    },
    Pen {
        points: Vec<Point>,
        color: InkColor,
    },
    Highlighter {
        points: Vec<Point>,
        color: InkColor,
    },
}

/// Validate the entire replacement before changing any visible pixels.
pub fn validate_marks(marks: &[InkMark], bounds: Rect) -> Result<(), &'static str> {
    if marks.len() > MAX_MARKS {
        return Err("too many Ink marks");
    }
    for mark in marks {
        let points: &[Point] = match mark {
            InkMark::Text { at, text, .. } => {
                if text.trim().is_empty()
                    || text.chars().count() > MAX_TEXT_CHARS
                    || text.chars().any(char::is_control)
                {
                    return Err("expected a short, non-empty single line of Ink text");
                }
                std::slice::from_ref(at)
            }
            InkMark::Arrow { points, .. } => {
                if points[0] == points[1] {
                    return Err("Ink arrow needs two distinct points");
                }
                points
            }
            InkMark::Rect { points: [a, b], .. }
                if a.x.abs_diff(b.x) < 2 || a.y.abs_diff(b.y) < 2 =>
            {
                return Err("Ink rectangle needs two opposite corners at least 2px apart");
            }
            InkMark::Rect { points, .. } => points,
            InkMark::Pen { points, .. } | InkMark::Highlighter { points, .. } => {
                if !(1..=MAX_POINTS).contains(&points.len()) {
                    return Err("invalid Ink path length");
                }
                points
            }
        };
        if points.iter().any(|p| !bounds.contains(*p)) {
            return Err("Ink point outside primary output");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_batches_allow_empty_replacement_and_unicode() {
        let bounds = Rect::new(0, 0, 800, 600);
        let at = Point { x: 799, y: 599 };
        let color = InkColor::Red;
        let note = |text: &str| InkMark::Text {
            at,
            color,
            text: text.into(),
        };
        assert!(validate_marks(&[], bounds).is_ok());
        assert!(validate_marks(&[note("看这里")], bounds).is_ok());
        for text in [" ", "a\nb", &"字".repeat(MAX_TEXT_CHARS + 1)] {
            assert!(validate_marks(&[note(text)], bounds).is_err());
        }
        assert!(validate_marks(&vec![note("x"); MAX_MARKS + 1], bounds).is_err());
        for points in [
            vec![],
            vec![at; MAX_POINTS + 1],
            vec![Point { x: 800, y: 0 }],
            vec![Point { x: 0, y: -1 }],
        ] {
            assert!(validate_marks(&[InkMark::Pen { points, color }], bounds).is_err());
        }
        assert!(
            validate_marks(
                &[InkMark::Arrow {
                    points: [at, at],
                    color
                }],
                bounds
            )
            .is_err()
        );
        assert!(
            validate_marks(
                &[InkMark::Rect {
                    points: [at, Point { x: 799, y: 0 }],
                    color
                }],
                bounds
            )
            .is_err()
        );
    }
}
