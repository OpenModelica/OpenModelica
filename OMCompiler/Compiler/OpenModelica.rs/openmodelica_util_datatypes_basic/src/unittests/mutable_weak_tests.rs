use crate::Mutable::{self, Mutable as Cell};
use crate::MutableWeak::{self, MutableWeak as Weak, Roots, downgrade, upgrade};
use metamodelica::gc::{MMTrace, MMVisitor};

/// As the top node of the frontend: it is in a cell of the set that it holds.
#[derive(Clone)]
struct Scope(#[allow(dead_code)] Option<Roots>);

impl MMTrace for Scope {
    fn mm_accept(&self, _: &mut dyn MMVisitor) -> Result<(), ()> {
        Ok(())
    }
}

fn scope() -> (Roots, Weak<Scope>) {
    let roots = MutableWeak::newRoots();
    let cell: Cell<Scope> = Mutable::create(Scope(Some(roots.clone())));
    MutableWeak::root(cell.clone());
    (roots, downgrade(cell))
}

fn alive(node: &Weak<Scope>) -> bool {
    upgrade(node.clone()).is_ok()
}

#[test]
fn release_empties_all_sets_but_one() {
    let (_, first) = scope();
    let (cached, second) = scope();
    let (_, third) = scope();
    MutableWeak::useRoots(cached.clone());
    let (_, fourth) = scope();
    assert!([&first, &second, &third, &fourth].into_iter().all(alive));

    MutableWeak::releaseRoots(cached.clone());
    assert!(alive(&second));
    assert!(![&first, &third, &fourth].into_iter().any(alive));

    MutableWeak::root(Mutable::create(Scope(None)));
    assert_eq!(MutableWeak::numRoots(cached.clone()), 2);

    let (_, fifth) = scope();
    MutableWeak::clearRoots();
    assert!(!alive(&second) && !alive(&fifth));
    assert_eq!(MutableWeak::numRoots(cached), 0);
}

#[test]
fn a_disowned_set_is_never_emptied() {
    let (_, replaced) = scope();
    let (_, handed_out) = scope();
    MutableWeak::disown_roots();
    MutableWeak::clearRoots();
    assert!(alive(&handed_out));
    assert!(!alive(&replaced));
}
