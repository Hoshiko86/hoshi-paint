//! Paint.NET selection clipboard format.

#![cfg_attr(
    not(test),
    expect(dead_code, reason = "clipboard commands follow in SELJSON-3")
)]

use hoshi_core::geometry::Point;
use serde_json::Value;
use std::fmt::Write;
use thiserror::Error;

const MAX_POINTS: usize = 1_000_000;

/// Failures reading a selection from clipboard text.
#[derive(Debug, Error)]
pub(crate) enum SelectionJsonError {
    #[error("invalid selection json")]
    Json(#[from] serde_json::Error),
    #[error("invalid polygon list")]
    Shape,
    #[error("unpaired coordinate")]
    OddCount,
    #[error("invalid coordinate")]
    InvalidNumber,
    #[error("fewer than three distinct points")]
    TooFewPoints,
    #[error("selection point limit exceeded")]
    TooManyPoints,
}

/// Encodes open polygons with an explicit closing point on each path.
pub(crate) fn encode(polygons: &[Vec<Point>]) -> String {
    let paths: Vec<_> = polygons
        .iter()
        .map(|polygon| {
            let mut path = String::new();
            for point in polygon.iter().chain(polygon.first()) {
                if !path.is_empty() {
                    path.push(',');
                }
                // Formatting into a String is infallible.
                let _ = write!(path, "{},{}", point.x, point.y);
            }
            path
        })
        .collect();
    serde_json::json!({"polygonList": paths}).to_string()
}

/// Decodes finite polygon vertices, omitting one optional closing duplicate.
pub(crate) fn decode(text: &str) -> Result<Vec<Vec<Point>>, SelectionJsonError> {
    let value: Value = serde_json::from_str(text)?;
    let paths = value
        .get("polygonList")
        .and_then(Value::as_array)
        .ok_or(SelectionJsonError::Shape)?;

    // Check the entire list before allocating any vertex buffers.
    let mut remaining = MAX_POINTS;
    for path in paths {
        let path = path.as_str().ok_or(SelectionJsonError::Shape)?;
        let count = path.split(',').count();
        if !count.is_multiple_of(2) {
            return Err(SelectionJsonError::OddCount);
        }
        let pairs = count / 2;
        if pairs > remaining + 1 {
            return Err(SelectionJsonError::TooManyPoints);
        }
        let mut fields = path.split(',');
        let first = Point::new(number(fields.next())?, number(fields.next())?);
        let closed = if pairs > 1 {
            let y = number(fields.next_back())?;
            Point::new(number(fields.next_back())?, y) == first
        } else {
            false
        };
        remaining = remaining
            .checked_sub(pairs - usize::from(closed))
            .ok_or(SelectionJsonError::TooManyPoints)?;
    }
    paths.iter().map(parse_polygon).collect()
}

fn number(field: Option<&str>) -> Result<f64, SelectionJsonError> {
    field
        .and_then(|s| s.trim().parse::<f64>().ok())
        .filter(|n| n.is_finite())
        .ok_or(SelectionJsonError::InvalidNumber)
}

fn parse_polygon(path: &Value) -> Result<Vec<Point>, SelectionJsonError> {
    let path = path.as_str().ok_or(SelectionJsonError::Shape)?;
    let mut fields = path.split(',');
    let mut points = Vec::new();
    while let Some(x) = fields.next() {
        points.push(Point::new(number(Some(x))?, number(fields.next())?));
    }
    if points.first() == points.last() {
        points.pop();
    }
    let mut vertices = points.iter();
    let first = vertices.next().ok_or(SelectionJsonError::TooFewPoints)?;
    let second = vertices
        .find(|&p| p != first)
        .ok_or(SelectionJsonError::TooFewPoints)?;
    if !vertices.any(|p| p != first && p != second) {
        return Err(SelectionJsonError::TooFewPoints);
    }
    Ok(points)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rectangle() -> Vec<Point> {
        vec![
            Point::new(3., 4.),
            Point::new(9., 4.),
            Point::new(9., 19.),
            Point::new(3., 19.),
        ]
    }

    #[test]
    fn paint_net_rectangle_uses_integer_coordinates_and_closes_once() {
        let example = r#"{ "polygonList": [ "3,4,9,4,9,19,3,19,3,4" ] }"#;
        assert_eq!(decode(example).unwrap(), [rectangle()]);
        assert_eq!(
            encode(&[rectangle()]),
            r#"{"polygonList":["3,4,9,4,9,19,3,19,3,4"]}"#
        );
    }

    #[test]
    fn round_trips_single_and_multiple_polygons() {
        let triangle = vec![
            Point::new(-1.25, 0.1),
            Point::new(2.3, 4.5),
            Point::new(6.7, 8.9),
        ];
        for polygons in [
            vec![rectangle()],
            vec![triangle.clone()],
            vec![rectangle(), triangle],
        ] {
            assert_eq!(decode(&encode(&polygons)).unwrap(), polygons);
        }
    }

    #[test]
    fn accepts_whitespace_and_open_paths() {
        assert_eq!(
            decode(r#"{"polygonList":[" 3 , 4,9, 4 ,9,19,3,19 "]}"#).unwrap(),
            [rectangle()]
        );
    }

    #[test]
    fn rejects_invalid_json_and_shape() {
        assert!(matches!(decode("{"), Err(SelectionJsonError::Json(_))));
        for text in [
            "[]",
            "{}",
            r#"{"polygonList":1}"#,
            r#"{"polygonList":[42]}"#,
        ] {
            assert!(matches!(decode(text), Err(SelectionJsonError::Shape)));
        }
    }

    #[test]
    fn rejects_unpaired_invalid_and_nonfinite_coordinates() {
        assert!(matches!(
            decode(r#"{"polygonList":["0,1,2"]}"#),
            Err(SelectionJsonError::OddCount)
        ));
        for field in ["bad", "NaN", "inf", "-inf", "1e999", ""] {
            let text =
                serde_json::json!({"polygonList":[format!("0,0,1,{field},2,3")]}).to_string();
            assert!(matches!(
                decode(&text),
                Err(SelectionJsonError::InvalidNumber)
            ));
        }
    }

    #[test]
    fn requires_three_distinct_points() {
        for path in ["0,0", "0,0,0,0", "0,0,1,1,0,0,1,1,0,0"] {
            let text = serde_json::json!({"polygonList":[path]}).to_string();
            assert!(matches!(
                decode(&text),
                Err(SelectionJsonError::TooFewPoints)
            ));
        }
    }

    #[test]
    fn enforces_limit_across_polygons_before_building_vertices() {
        let large = "0,0,".repeat(MAX_POINTS - 5) + "1,1,2,2,0,0";
        let at_limit = serde_json::json!({"polygonList":[large,"0,0,1,1,2,2,0,0"]}).to_string();
        assert_eq!(decode(&at_limit).unwrap()[0].len(), MAX_POINTS - 3);
        let over = serde_json::json!({"polygonList":[large,"0,0,1,1,2,2,3,3"]}).to_string();
        assert!(matches!(
            decode(&over),
            Err(SelectionJsonError::TooManyPoints)
        ));
    }
}
