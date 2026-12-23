//! What the AI can draw, and how its tool arguments become shapes.
//!
//! Gemini gives positions as integers from 0 to 1000 with `y` first: `box_2d` is
//! `[ymin, xmin, ymax, xmax]` and points are `[y, x]`. Models are not always tidy, so parsing is
//! forgiving about order, range and number format, and drops anything it cannot place.

use crate::geom::{Area, P2};
use serde_json::Value;

/// Marks on screen at once. More than this stops being helpful.
pub const MAX_MARKS: usize = 8;
const MAX_LABEL: usize = 36;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Ink {
    #[default]
    Yellow,
    Blue,
    Red,
    Green,
    White,
}

impl Ink {
    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "blue" | "cyan" => Ink::Blue,
            "red" | "orange" => Ink::Red,
            "green" => Ink::Green,
            "white" => Ink::White,
            _ => Ink::Yellow,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarkKind {
    Circle,
    Frame,
    Arrow,
    Line,
    Path,
    TurnRight,
    TurnLeft,
    Check,
    Cross,
    Step(u8),
    Dot,
}

impl MarkKind {
    /// Drawn through points rather than around an area.
    pub fn is_stroke(self) -> bool {
        matches!(self, MarkKind::Arrow | MarkKind::Line | MarkKind::Path)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Mark {
    pub kind: MarkKind,
    pub ink: Ink,
    pub label: Option<String>,
    /// Words for the thing being marked, used to ask the second model for its exact place.
    pub target: Option<String>,
    pub area: Area,
    pub points: Vec<P2>,
}

fn number(v: &Value) -> Option<f32> {
    let n = match v {
        Value::Number(n) => n.as_f64()? as f32,
        Value::String(s) => s.trim().parse().ok()?,
        _ => return None,
    };
    n.is_finite().then(|| n.clamp(0.0, 1000.0))
}

fn text(v: Option<&Value>, max: usize) -> Option<String> {
    let s = v?.as_str()?.split_whitespace().collect::<Vec<_>>().join(" ");
    (!s.is_empty()).then(|| {
        if s.chars().count() > max {
            let cut: String = s.chars().take(max - 1).collect();
            format!("{}…", cut.trim_end())
        } else {
            s
        }
    })
}

/// `[ymin, xmin, ymax, xmax]` in 0..=1000 to frame space.
pub fn parse_box(v: &Value, aspect: f32) -> Option<Area> {
    let n: Vec<f32> = v.as_array()?.iter().map_while(number).collect();
    let [y0, x0, y1, x1] = n[..] else { return None };
    let place = |x: f32, y: f32| P2::new(x / 1000.0 * aspect, y / 1000.0);
    let area = Area { min: place(x0.min(x1), y0.min(y1)), max: place(x0.max(x1), y0.max(y1)) };
    // A hair-thin box is still a place: give it some body around its centre.
    let (c, s) = (area.center(), area.size());
    let half = P2::new(s.x.max(0.02) / 2.0, s.y.max(0.02) / 2.0);
    Some(Area { min: c - half, max: c + half })
}

/// `[[y, x], …]`, a flat `[y, x, y, x]`, or `[{"x":…, "y":…}]` to frame space.
fn parse_points(v: &Value, aspect: f32) -> Vec<P2> {
    let Some(list) = v.as_array() else { return vec![] };
    let place = |y: f32, x: f32| P2::new(x / 1000.0 * aspect, y / 1000.0);
    if !list.is_empty() && list.iter().all(|i| number(i).is_some()) {
        let n: Vec<f32> = list.iter().filter_map(number).collect();
        return n.chunks_exact(2).map(|c| place(c[0], c[1])).collect();
    }
    list.iter()
        .filter_map(|i| match i {
            Value::Array(a) => Some(place(number(a.first()?)?, number(a.get(1)?)?)),
            Value::Object(o) => Some(place(number(o.get("y")?)?, number(o.get("x")?)?)),
            _ => None,
        })
        .take(24)
        .collect()
}

fn parse_kind(m: &Value) -> MarkKind {
    let kind = m.get("kind").and_then(Value::as_str).unwrap_or("circle");
    match kind.trim().to_ascii_lowercase().as_str() {
        "box" | "frame" | "rectangle" => MarkKind::Frame,
        "arrow" => MarkKind::Arrow,
        "line" | "underline" => MarkKind::Line,
        "path" | "trace" | "polyline" => MarkKind::Path,
        "turn_right" | "clockwise" | "turn_cw" => MarkKind::TurnRight,
        "turn_left" | "counterclockwise" | "turn_ccw" => MarkKind::TurnLeft,
        "check" | "tick" => MarkKind::Check,
        "cross" | "x" => MarkKind::Cross,
        "dot" | "point" => MarkKind::Dot,
        "step" | "number" => {
            let n = m.get("step").and_then(number).unwrap_or(1.0);
            MarkKind::Step(n.clamp(1.0, 99.0) as u8)
        }
        _ => MarkKind::Circle,
    }
}

fn parse_mark(m: &Value, aspect: f32) -> Option<Mark> {
    let kind = parse_kind(m);
    let mut points = m.get("points").map(|p| parse_points(p, aspect)).unwrap_or_default();
    let area = m.get("box_2d").and_then(|b| parse_box(b, aspect)).or_else(|| match points[..] {
        [] => None,
        [p] => Some(Area::around(p, 0.045)),
        _ => Area::hull(&points),
    })?;

    if kind.is_stroke() && points.len() < 2 {
        // "Point an arrow at that box": come in from the roomier side.
        let (c, s) = (area.center(), area.size());
        let from_right = c.x < aspect / 2.0;
        let from_below = c.y < 0.5;
        let dir = P2::new(if from_right { 0.8 } else { -0.8 }, if from_below { 0.6 } else { -0.6 });
        let edge = s.x.max(s.y) * 0.5;
        points = vec![c + dir * (edge + 0.22), c + dir * edge];
    }
    if !kind.is_stroke() {
        points.clear();
    }
    let label = text(m.get("label"), MAX_LABEL);
    Some(Mark {
        kind,
        ink: m.get("color").and_then(Value::as_str).map(Ink::parse).unwrap_or_default(),
        target: text(m.get("target"), 120).or_else(|| label.clone()),
        label,
        area,
        points,
    })
}

/// Reads the arguments of a drawing call. `aspect` is the picture's width divided by its height.
pub fn parse_marks(args: &Value, aspect: f32) -> Vec<Mark> {
    match args.get("marks") {
        Some(Value::Array(list)) => {
            list.iter().take(MAX_MARKS).filter_map(|m| parse_mark(m, aspect)).collect()
        }
        // A single mark sent without the list around it.
        _ => parse_mark(args, aspect).into_iter().collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_a_typical_call() {
        let args = json!({"marks": [
            {"kind": "circle", "box_2d": [200, 457, 240, 563], "label": "Shut-off wheel", "color": "yellow"},
            {"kind": "arrow", "points": [[500, 800], [300, 600]], "color": "red"},
            {"kind": "step", "step": 2, "box_2d": [0, 0, 100, 100]}
        ]});
        let m = parse_marks(&args, 1.5);
        assert_eq!(m.len(), 3);
        assert_eq!(m[0].kind, MarkKind::Circle);
        assert!((m[0].area.center().x - 0.51 * 1.5).abs() < 1e-3);
        assert!((m[0].area.center().y - 0.22).abs() < 1e-3);
        assert_eq!(m[0].target.as_deref(), Some("Shut-off wheel"));
        assert_eq!((m[1].ink, m[1].points.len()), (Ink::Red, 2));
        assert_eq!(m[2].kind, MarkKind::Step(2));
    }

    #[test]
    fn forgives_untidy_numbers() {
        let args = json!({"marks": [
            {"kind": "CIRCLE", "box_2d": ["900", 700.5, 100, -40]},
            {"kind": "path", "points": [10, 20, 30, 40, 50, 60]},
            {"kind": "dot", "points": [{"x": 500, "y": 250}]}
        ]});
        let m = parse_marks(&args, 1.0);
        assert_eq!(m.len(), 3);
        assert!(m[0].area.min.dist(P2::new(0.0, 0.1)) < 1e-5);
        assert!(m[0].area.max.dist(P2::new(0.7005, 0.9)) < 1e-5);
        assert_eq!(m[1].points.len(), 3);
        assert!((m[2].area.center().x - 0.5).abs() < 1e-5);
    }

    #[test]
    fn drops_what_it_cannot_place() {
        let args = json!({"marks": [{"kind": "circle"}, {"kind": "box", "box_2d": [1, 2, 3]}, 7]});
        assert!(parse_marks(&args, 1.0).is_empty());
        assert!(parse_marks(&json!({}), 1.0).is_empty());
    }

    #[test]
    fn an_arrow_with_only_a_box_gets_a_tail_and_stops_at_the_edge() {
        let args = json!({"marks": [{"kind": "arrow", "box_2d": [100, 100, 200, 200]}]});
        let m = &parse_marks(&args, 1.6)[0];
        assert_eq!(m.points.len(), 2);
        let c = m.area.center();
        assert!(m.points[0].dist(c) > m.points[1].dist(c));
        assert!(m.points[1].dist(c) > 0.03);
    }

    #[test]
    fn long_labels_and_long_lists_are_cut() {
        let one = json!({"kind": "circle", "box_2d": [0, 0, 10, 10], "label": "a ".repeat(80)});
        let args = json!({"marks": vec![one; 30]});
        let m = parse_marks(&args, 1.0);
        assert_eq!(m.len(), MAX_MARKS);
        assert!(m[0].label.as_ref().unwrap().chars().count() <= MAX_LABEL);
    }
}
