use super::*;

#[test]
fn each_refusal_is_of_the_kind_its_code_says() {
    for (error, suberror, kind) in [
        ("invalid_grant", None, Refusal::Ended),
        ("invalid_grant", Some("bad_token"), Refusal::Ended),
        ("invalid_grant", Some("message_only"), Refusal::StepWanted),
        ("invalid_grant", Some("additional_action"), Refusal::StepWanted),
        ("interaction_required", None, Refusal::StepWanted),
        ("interaction_required", Some("basic_action"), Refusal::StepWanted),
        ("login_required", None, Refusal::StepWanted),
        ("consent_required", None, Refusal::ConsentMissing),
        ("invalid_grant", Some("consent_required"), Refusal::ConsentMissing),
        ("interaction_required", Some("consent_required"), Refusal::ConsentMissing),
        ("unauthorized_client", None, Refusal::ShutOut),
        ("access_denied", None, Refusal::ShutOut),
        ("admin_policy_enforced", None, Refusal::ShutOut),
        ("temporarily_unavailable", None, Refusal::Busy),
        ("server_error", None, Refusal::Busy),
        ("invalid_client", None, Refusal::ClientGone),
        ("deleted_client", None, Refusal::ClientGone),
        ("invalid_scope", None, Refusal::Misasked),
        ("something_new", None, Refusal::Misasked),
    ] {
        assert_eq!(Refusal::of(error, suberror), kind, "{error} {suberror:?}");
    }
}

#[test]
fn the_person_signs_in_again_only_where_that_moves_the_account_on() {
    for (kind, theirs) in [
        (Refusal::Ended, true),
        (Refusal::StepWanted, true),
        (Refusal::ConsentMissing, true),
        (Refusal::ClientGone, true),
        (Refusal::ShutOut, false),
        (Refusal::Busy, false),
        (Refusal::Misasked, false),
    ] {
        let stops = kind.stops("Microsoft");
        assert!(stops.stops_all(), "{kind:?}");
        assert_eq!(stops.wants_sign_in(), theirs, "{kind:?}");
        assert!(stops.to_string().starts_with("Microsoft "), "{stops}");
    }
}
