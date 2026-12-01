use super::*;
use project_map::UseRole;

fn deferred(reason: &str) -> Review<RouteDescription> {
    Review::Deferred {
        reason: reason.into(),
    }
}

#[test]
fn an_unreviewed_dependency_whose_routes_were_all_set_aside_is_set_aside_with_their_reasons() {
    let (a, b, again) = (
        deferred("Routine."),
        deferred("Logging."),
        deferred("Routine."),
    );
    assert_eq!(
        set_aside(Review::Unreviewed, &[&a, &b, &again]),
        deferred("Routine.\nLogging.")
    );
}

#[test]
fn a_dependency_with_a_route_not_set_aside_stays_unreviewed() {
    let a = deferred("Routine.");
    assert_eq!(
        set_aside(Review::Unreviewed, &[&a, &Review::Unreviewed]),
        Review::Unreviewed
    );
}

#[test]
fn a_dependency_with_no_route_stays_unreviewed() {
    assert_eq!(set_aside(Review::Unreviewed, &[]), Review::Unreviewed);
}

#[test]
fn a_judged_dependency_keeps_its_judgment_whatever_its_routes() {
    let judged = Review::Judged {
        judgment: RouteDescription {
            role: UseRole::DirectUse,
            other_roles: vec![],
        },
        reason: "Uses it.".into(),
        primary: CitationId("fact:use".into()),
        supporting: vec![],
    };
    let a = deferred("Routine.");
    assert_eq!(set_aside(judged.clone(), &[&a]), judged);
}
