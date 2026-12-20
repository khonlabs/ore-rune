use super::*;

#[track_caller]
fn assert_near(got: f32, want: f32) {
    assert!((got - want).abs() < 1e-4, "{got} for {want}");
}

#[test]
fn a_page_that_fits_its_pane_is_at_the_persons_scale() {
    assert_near(zoom(800.0, 600.0, 1.0), 1.0);
    assert_near(zoom(600.0, 600.0, 1.0), 1.0);
    assert_near(zoom(800.0, 600.0, 1.25), 1.25);
    assert_near(zoom(800.0, 200.0, 0.9), 0.9);
}

#[test]
fn a_page_wider_than_its_pane_shrinks_to_fit_as_far_as_it_reads() {
    assert_near(zoom(540.0, 600.0, 1.0), 0.9);
    assert_near(zoom(450.0, 600.0, 1.0), LEAST_FIT);
    assert_near(zoom(300.0, 600.0, 1.0), LEAST_FIT);
    // At a larger text scale the page fits less, and shrinks no further below that scale.
    assert_near(zoom(600.0, 600.0, 1.2), 1.0);
    assert_near(zoom(300.0, 600.0, 1.2), 0.9);
}

#[test]
fn a_page_not_measured_or_a_scale_not_read_leaves_the_zoom_alone() {
    assert_near(zoom(400.0, 0.0, 1.1), 1.1);
    assert_near(zoom(400.0, f32::NAN, 1.0), 1.0);
    assert_near(zoom(f32::INFINITY, 600.0, 1.0), 1.0);
    assert_near(zoom(400.0, 600.0, 0.0), LEAST_FIT);
    assert_near(zoom(-10.0, 600.0, 1.0), LEAST_FIT);
}
