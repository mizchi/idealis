//! Modules every model can `open` without the host supplying them. Written
//! for ralloy against the documented names of the Alloy library; only
//! modules without parameters fit the merge in `parser::Loader`.

/// The source of a built-in module, by path.
pub(crate) fn source(path: &str) -> Option<&'static str> {
    match path {
        "util/boolean" => Some(BOOLEAN),
        _ => None,
    }
}

/// Booleans as two atoms, with connectives as funs over them.
const BOOLEAN: &str = "
module util/boolean
abstract sig Bool {}
one sig True, False extends Bool {}
pred isTrue[b: Bool] { b in True }
pred isFalse[b: Bool] { b in False }
fun Not[b: Bool]: one Bool { Bool - b }
fun And[a: Bool, b: Bool]: one Bool { (a + b) in True => True else False }
fun Or[a: Bool, b: Bool]: one Bool { True in (a + b) => True else False }
fun Xor[a: Bool, b: Bool]: one Bool { a != b => True else False }
fun Nand[a: Bool, b: Bool]: one Bool { Not[And[a, b]] }
fun Nor[a: Bool, b: Bool]: one Bool { Not[Or[a, b]] }
";
