#[cfg(test)]
mod tests {
    use base_rs::dx::base::{Note, NoteArgs, Point, Unit};
    use chain_a_rs::dx::chain::A;
    use chain_rs::b_generated::dx::chain::B;
    use chain_rs::c_generated::dx::chain::{C, CArgs, root_as_c};
    use flatbuffers::FlatBufferBuilder;
    use same_a::dx::same::a::Point as IncludedPoint;
    use same_b::dx::same::b::Size;
    use same_rs::common_generated::dx::same::{Pair, Point as OwnPoint};
    use same_rs::user_generated::dx::same::{User, UserArgs, root_as_user};
    use shapes_rs::dx::api::{Shape, ShapeArgs, root_as_shape};
    use track_rs::dx::track::{Detail, Track, TrackArgs, root_as_track};

    #[test]
    fn crates_of_two_schemas_share_the_types_they_include() {
        let mut shapes = FlatBufferBuilder::new();
        let shape_offset = Shape::create(
            &mut shapes,
            &ShapeArgs {
                name: None,
                origin: Some(&Point::new(1.5, -2.0)),
            },
        );
        shapes.finish(shape_offset, None);
        let shape = root_as_shape(shapes.finished_data()).expect("shape");
        let origin = shape.origin().expect("origin");

        let mut tracks = FlatBufferBuilder::new();
        let points = tracks.create_vector(&[*origin, Point::new(3.0, 4.0)]);
        let text = tracks.create_string("start");
        let note_offset = Note::create(&mut tracks, &NoteArgs { text: Some(text) });
        let track_offset = Track::create(
            &mut tracks,
            &TrackArgs {
                start: Some(origin),
                points: Some(points),
                detail_type: Detail::dx_base_Note,
                detail: Some(note_offset.as_union_value()),
                ..Default::default()
            },
        );
        tracks.finish(track_offset, None);

        let track = root_as_track(tracks.finished_data()).expect("track");
        assert_eq!(track.start(), Some(origin));
        assert_eq!(track.points().expect("points").get(1).y(), 4.0);
        assert_eq!(track.unit(), Unit::Foot);
        let note = track.detail_as_dx_base_note().expect("note");
        assert_eq!(note.text(), Some("start"));
    }

    #[test]
    fn schemas_of_one_library_share_a_namespace_with_an_included_library() {
        let mut builder = FlatBufferBuilder::new();
        let b = B::new(&A::new(7));
        let c_offset = C::create(&mut builder, &CArgs { b: Some(&b) });
        builder.finish(c_offset, None);
        let c = root_as_c(builder.finished_data()).expect("c");
        assert_eq!(c.b().expect("b").a().x(), 7);
    }

    #[test]
    fn schemas_and_crates_of_one_name_stay_apart() {
        let args = UserArgs {
            point: Some(&IncludedPoint::new(1)),
            size: Some(&Size::new(2)),
        };
        let mut builder = FlatBufferBuilder::new();
        let user_offset = User::create(&mut builder, &args);
        builder.finish(user_offset, None);
        let user = root_as_user(builder.finished_data()).expect("user");
        let pair = Pair::new(&OwnPoint::new(3), user.point().expect("point"));
        assert_eq!((pair.own().y(), pair.included().x()), (3, 1));
        assert_eq!(user.size().expect("size").w(), 2);
    }
}
