#[cfg(test)]
mod tests {
    use base_rs::common::Point;
    use same_rs::common::{Pair, Point as OwnPoint};
    use same_rs::user::User;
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

    #[test]
    fn schemas_and_crates_of_one_name_stay_apart() {
        let mut user = User::default();
        user.point.get_or_insert_default().x = Some(1i32);
        user.size.get_or_insert_default().w = Some(2i32);
        let pair = Pair::new(OwnPoint::new("own".to_owned()), user.point);
        assert_eq!(pair.own.and_then(|own| own.label).as_deref(), Some("own"));
        assert_eq!(pair.included.and_then(|point| point.x), Some(1i32));
        assert_eq!(user.size.and_then(|size| size.w), Some(2i32));
    }
}
