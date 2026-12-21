//! What Windolive draws over the screen to show the person something: the
//! v1 drawing lines (`point X Y "label"`, `circle`, `arrow`, `highlight`,
//! `clear`) and the numbers on the front app's controls. A mark is a picture
//! only: it posts no input and never takes a click.

use crate::plan::Mapping;
use crate::privacy::CONTROLS;
use crate::protocol::AxElement;

/// A drawing line, in pixels of the frame the model looked at.
#[derive(Debug, Clone, PartialEq)]
pub enum Shape {
    Point {
        x: i64,
        y: i64,
        label: String,
    },
    /// `point #N "label"`: an element of the table the line names.
    Element {
        n: u32,
        label: String,
    },
    Circle {
        x: i64,
        y: i64,
        r: i64,
    },
    Arrow {
        x1: i64,
        y1: i64,
        x2: i64,
        y2: i64,
    },
    Highlight {
        x: i64,
        y: i64,
        w: i64,
        h: i64,
    },
    Clear,
}

/// A mark to draw, in global screen points.
#[derive(Debug, Clone, PartialEq)]
pub enum Mark {
    Point {
        x: f64,
        y: f64,
        label: String,
    },
    Circle {
        x: f64,
        y: f64,
        r: f64,
    },
    Arrow {
        x1: f64,
        y1: f64,
        x2: f64,
        y2: f64,
    },
    /// An outline, with words beside it (may be empty).
    Outline {
        rect: [f64; 4],
        label: String,
    },
    /// A control's number, on a badge at the control's corner.
    Number {
        n: u32,
        rect: [f64; 4],
    },
}

/// Longest label drawn: a few words, never a paragraph over the screen.
pub const MAX_LABEL_CHARS: usize = 60;

fn label(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).take(MAX_LABEL_CHARS).collect()
}

fn rect(m: &Mapping, x: i64, y: i64, w: i64, h: i64) -> [f64; 4] {
    let (sx, sy) = (m.region[2] / m.frame[0] as f64, m.region[3] / m.frame[1] as f64);
    [
        m.region[0] + x as f64 * sx,
        m.region[1] + y as f64 * sy,
        w as f64 * sx,
        h as f64 * sy,
    ]
}

impl Shape {
    /// The mark on the screen `m` shows. `table`: the elements `#N` is of.
    /// None: `clear`.
    pub fn on_screen(&self, m: &Mapping, table: Option<&[AxElement]>) -> Result<Option<Mark>, String> {
        Ok(Some(match self {
            Shape::Point { x, y, label: l } => {
                let (x, y) = m.to_global(*x, *y)?;
                Mark::Point { x, y, label: label(l) }
            }
            Shape::Element { n, label: l } => {
                let e = table
                    .and_then(|t| t.iter().find(|e| e.n == Some(*n)))
                    .ok_or("stale_target")?;
                Mark::Outline {
                    rect: rect(m, e.x, e.y, e.w, e.h),
                    label: label(l),
                }
            }
            Shape::Circle { x, y, r } => {
                let (x, y) = m.to_global(*x, *y)?;
                if *r <= 0 {
                    return Err("bad_command: circle needs a radius".into());
                }
                // At most the whole screen: the picture's size is bounded.
                let r = (*r).min(m.frame[0].max(m.frame[1]) as i64);
                Mark::Circle {
                    x,
                    y,
                    r: r as f64 * m.region[2] / m.frame[0] as f64,
                }
            }
            Shape::Arrow { x1, y1, x2, y2 } => {
                let ((x1, y1), (x2, y2)) = (m.to_global(*x1, *y1)?, m.to_global(*x2, *y2)?);
                Mark::Arrow { x1, y1, x2, y2 }
            }
            Shape::Highlight { x, y, w, h } => {
                m.to_global(*x, *y)?;
                if *w <= 0 || *h <= 0 {
                    return Err("bad_command: highlight needs a width and a height".into());
                }
                let w = (*w).min(m.frame[0] as i64 - x);
                let h = (*h).min(m.frame[1] as i64 - y);
                Mark::Outline {
                    rect: rect(m, *x, *y, w, h),
                    label: String::new(),
                }
            }
            Shape::Clear => return Ok(None),
        }))
    }
}

/// The numbers to draw on a table that was just sent: every control that can
/// be used now. The number is the element's own `n`, so "press 5" is
/// `press #5`.
pub fn numbers(table: &[AxElement], m: &Mapping) -> Vec<Mark> {
    table
        .iter()
        .filter(|e| e.enabled != Some(false) && CONTROLS.contains(&e.role.as_str()))
        .filter_map(|e| {
            Some(Mark::Number {
                n: e.n?,
                rect: rect(m, e.x, e.y, e.w, e.h),
            })
        })
        .collect()
}
