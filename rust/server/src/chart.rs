//! The shot chart as an SVG string: a line-by-line port of `backend/app/chart.py`, so the two
//! produce the same text for the same shots.

use hoops_core::court::{self, ARC_RADIUS, CORNER_DISTANCE, FREE_THROW_LINE_Y, HOOP_X, HOOP_Y, LANE_HALF_WIDTH, RESTRICTED_RADIUS};

use crate::db::ShotRow;

const SCALE: f64 = 10.0;
const COURT_WIDTH: f64 = 50.0;
const COURT_DEPTH: f64 = 47.0;
const MARK_RADIUS: f64 = 0.8;
const MADE_COLOR: &str = "#1a7f37";
const MISSED_COLOR: &str = "#cf222e";
const LINE_COLOR: &str = "#444";
const PADDING: i32 = 12;

fn px(value: f64) -> String {
    format!("{:.1}", value * SCALE)
}
fn sx(x: f64) -> String {
    px(x)
}
fn sy(y: f64) -> String {
    px(COURT_DEPTH - y)
}

fn court_lines() -> String {
    let corner_length = court::corner_length();
    let left_corner = HOOP_X - CORNER_DISTANCE;
    let right_corner = HOOP_X + CORNER_DISTANCE;
    let (lane_left, lane_right) = (HOOP_X - LANE_HALF_WIDTH, HOOP_X + LANE_HALF_WIDTH);
    let arc_radius = px(ARC_RADIUS);
    let restricted = px(RESTRICTED_RADIUS);
    let parts = [
        format!(
            "<rect x=\"0\" y=\"0\" width=\"{}\" height=\"{}\" fill=\"#f6f1e7\" stroke=\"{LINE_COLOR}\" stroke-width=\"3\"/>",
            px(COURT_WIDTH),
            px(COURT_DEPTH)
        ),
        format!(
            "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"none\" stroke=\"{LINE_COLOR}\" stroke-width=\"2\"/>",
            sx(lane_left),
            sy(FREE_THROW_LINE_Y),
            px(lane_right - lane_left),
            px(FREE_THROW_LINE_Y)
        ),
        format!(
            "<circle cx=\"{}\" cy=\"{}\" r=\"{}\" fill=\"none\" stroke=\"{LINE_COLOR}\" stroke-width=\"2\"/>",
            sx(HOOP_X),
            sy(FREE_THROW_LINE_Y),
            px(6.0)
        ),
        format!(
            "<path d=\"M {} {} A {restricted} {restricted} 0 0 1 {} {}\" fill=\"none\" stroke=\"{LINE_COLOR}\" stroke-width=\"2\"/>",
            sx(HOOP_X - RESTRICTED_RADIUS),
            sy(HOOP_Y),
            sx(HOOP_X + RESTRICTED_RADIUS),
            sy(HOOP_Y)
        ),
        format!(
            "<path d=\"M {} {} L {} {} A {arc_radius} {arc_radius} 0 0 1 {} {} L {} {}\" fill=\"none\" stroke=\"{LINE_COLOR}\" stroke-width=\"2\"/>",
            sx(left_corner),
            sy(0.0),
            sx(left_corner),
            sy(corner_length),
            sx(right_corner),
            sy(corner_length),
            sx(right_corner),
            sy(0.0)
        ),
        format!(
            "<circle cx=\"{}\" cy=\"{}\" r=\"{}\" fill=\"none\" stroke=\"#d9480f\" stroke-width=\"3\"/>",
            sx(HOOP_X),
            sy(HOOP_Y),
            px(0.75)
        ),
    ];
    parts.concat()
}

/// `xml.sax.saxutils.escape`: only & < > (the `&` first).
fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// XML 1.0 forbids these characters: one bad stored row must not break the chart for everyone.
fn clean(text: &str) -> String {
    text.chars()
        .map(|c| match c as u32 {
            0x00..=0x08 | 0x0b | 0x0c | 0x0e..=0x1f | 0xfffe | 0xffff => '\u{fffd}',
            _ => c,
        })
        .collect()
}

fn mark(shot: &ShotRow) -> String {
    let zone = court::zone_of(shot.x, shot.y).as_str();
    let verdict = if shot.made { "made" } else { "missed" };
    let title = format!("<title>{}: {verdict} from {zone}</title>", escape(&clean(&shot.player)));
    let (cx, cy) = (sx(shot.x), sy(shot.y));
    if shot.made {
        return format!(
            "<circle cx=\"{cx}\" cy=\"{cy}\" r=\"{}\" fill=\"{MADE_COLOR}\" fill-opacity=\"0.8\" stroke=\"#fff\">{title}</circle>",
            px(MARK_RADIUS)
        );
    }
    let d = MARK_RADIUS / 2f64.sqrt() * 1.4;
    let (x1, x2) = (sx(shot.x - d), sx(shot.x + d));
    let (y1, y2) = (sy(shot.y - d), sy(shot.y + d));
    format!(
        "<g stroke=\"{MISSED_COLOR}\" stroke-width=\"3\" stroke-linecap=\"round\">{title}<line x1=\"{x1}\" y1=\"{y1}\" x2=\"{x2}\" y2=\"{y2}\"/><line x1=\"{x1}\" y1=\"{y2}\" x2=\"{x2}\" y2=\"{y1}\"/></g>"
    )
}

pub fn render_chart(shots: &[ShotRow]) -> String {
    let marks: String = shots.iter().map(mark).collect();
    let width = COURT_WIDTH as i32 * SCALE as i32 + 2 * PADDING;
    let height = COURT_DEPTH as i32 * SCALE as i32 + 2 * PADDING;
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"{} {} {width} {height}\" width=\"{width}\" height=\"{height}\" role=\"img\" aria-label=\"Shot chart: green circles are made, red crosses are missed\">{}{marks}</svg>",
        -PADDING,
        -PADDING,
        court_lines()
    )
}
