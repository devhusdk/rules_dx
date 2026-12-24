#[cfg(test)]
mod tests {
    use base_rs::common::Point;
    use shapes_rs::color::Color;
    use shapes_rs::shape::Shape;
    use track_rs::track::Track;

    #[test]
    fn crates_of_two_schemas_share_the_type_they_include() {
        let shape = Shape::new(
            "circle".to_owned(),
            Point::new(Some(1.5f64.into()), Some((-2.0f64).into())),
            Color::BLUE,
        );
        let track = Track::new(shape.origin.into_iter().collect::<Vec<_>>());
        let points = track.points.expect("points");
        assert_eq!(points.len(), 1);
        assert_eq!(points[0].x.map(f64::from), Some(1.5f64));
        assert_eq!(points[0].y.map(f64::from), Some(-2.0f64));
    }
}
