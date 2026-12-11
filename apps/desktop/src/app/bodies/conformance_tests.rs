//! End-to-end conformance tests for real-world HTML email idioms (`<thead>`/`<tbody>`/`<tfoot>`,
//! `<colgroup>`, `border-collapse`, CSS variables, logical properties, inline badge pills, greedy
//! `%` columns, and 50% `inline-block` multi-column blocks) across light/dark and wide/narrow.

use super::designed_tests::{WAYS, WIDE, holds, middle, named, near, read};

const CI_RUN: &str = include_str!("designed/ci-run.html");
const RECEIPT: &str = include_str!("designed/receipt.html");

#[test]
fn github_ci_run_keeps_thead_tbody_columns_inline_badge_and_cta_aligned() {
    for way in WAYS {
        let r = read(CI_RUN, way);
        let way_name = named(way);
        r.keeps_to_the_body(&way_name);

        // Card is centred inside the body.
        let card = r.within().into_iter().find(|e| e.border_color.is_some_and(|c| c.hex() == "#d0d7deff"));
        let card = card.expect("bordered CI card").rect;
        assert!(near(middle(card), middle(r.body().rect)), "{way_name}: {card:?} centred");

        // Inline pill badge `#47` sits on the same line as "Pull request  check summary".
        let summary = r.text("Pull request  check summary").rect;
        let badge = r.text("#47").rect;
        assert!(
            badge[1] >= summary[1] - 2.0 && badge[1] + badge[3] <= summary[1] + summary[3] + 2.0,
            "{way_name}: badge {badge:?} on line {summary:?}"
        );

        // Green CTA button with white text.
        let cta = r.box_of("#2da44e");
        let cta_label = r.text("View workflow run").rect;
        assert!(holds(cta, cta_label), "{way_name}: CTA label {cta_label:?} inside {cta:?}");
        assert!(r.inked("View workflow run", "#ffffff"), "{way_name}: white CTA ink");

        // Table header row: Status | Job | Annotations sit side-by-side on one row.
        let status = r.text("Status").rect;
        let job = r.text("Job").rect;
        let annotations = r.text("Annotations").rect;
        assert!(near(status[1], job[1]) && near(job[1], annotations[1]), "{way_name}: header row y aligned");
        assert!(status[0] < job[0] && job[0] < annotations[0], "{way_name}: header columns left-to-right");

        // All 3 CI jobs align directly under the `Job` column, stacking row by row.
        let win = r.text("CI / check (windows-latest)\nSucceeded in 15 minutes and 19 seconds").rect;
        let mac = r.text("CI / check (macos-latest)\nCancelled").rect;
        let lin = r.text("CI / check (ubuntu-latest)\nSucceeded in 2 minutes and 29 seconds").rect;
        for job_rect in [win, mac, lin] {
            assert!(holds(card, job_rect), "{way_name}: {job_rect:?} inside {card:?}");
            assert!(near(job_rect[0], job[0]), "{way_name}: {job_rect:?} aligned under Job {job:?}");
            assert!(job_rect[2] > 0.35 * card[2], "{way_name}: job column took wide room: {job_rect:?} in {card:?}");
        }
        assert!(win[1] > job[1] && mac[1] > win[1] && lin[1] > mac[1], "{way_name}: rows ordered top to bottom");

        // Annotation count `2` sits on the macos row under `Annotations`.
        let count = r.text("2").rect;
        assert!(near(count[1], mac[1]), "{way_name}: count {count:?} on macos row {mac:?}");
        assert!(count[0] >= annotations[0] - 0.5, "{way_name}: count {count:?} under Annotations {annotations:?}");
    }
}

#[test]
fn receipt_keeps_tfoot_at_bottom_right_aligned_prices_and_two_half_columns() {
    for way in WAYS {
        let r = read(RECEIPT, way);
        let way_name = named(way);
        r.keeps_to_the_body(&way_name);

        let panel = r.box_of("#ffffff");
        let pickup = r.text("Pickup\nNimman Soi 9").rect;
        let dropoff = r.text("Dropoff\nChiang Mai Gate").rect;
        if way.1 == WIDE {
            assert!(
                near(pickup[1], dropoff[1]) && dropoff[0] > middle(panel) - 1.0,
                "{way_name}: 50%+50% side by side"
            );
        }

        let base = r.text("Base fare and distance").rect;
        let booking = r.text("Booking fee").rect;
        let total = r.text("Total paid").rect;
        let base_amt = r.text("THB 120.00").rect;
        let total_amt = r.text("THB 145.00").rect;
        assert!(holds(panel, base) && holds(panel, total), "{way_name}: rows inside panel");
        assert!(base[1] < booking[1] && booking[1] < total[1], "{way_name}: tfoot 'Total paid' rendered last");
        let same_row = |a: [f32; 4], b: [f32; 4]| {
            (b[1] >= a[1] - 1.5 && b[1] + b[3] <= a[1] + a[3] + 1.5)
                || (a[1] >= b[1] - 1.5 && a[1] + a[3] <= b[1] + b[3] + 1.5)
        };
        assert!(
            same_row(base, base_amt) && same_row(total, total_amt),
            "{way_name}: amounts on their rows: {base:?} vs {base_amt:?}, {total:?} vs {total_amt:?}"
        );
        assert!(base_amt[0] > middle(panel) && total_amt[0] > middle(panel), "{way_name}: prices right-aligned");
        let line = r.text("THB 145.00").text_style.as_ref().expect("text style").line_height;
        assert!(total_amt[3] < 1.5 * line, "{way_name}: nowrap THB amount stayed on one line: {total_amt:?}");
    }
}
