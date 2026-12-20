//! What an `export model` component promises its composition: the shape and
//! access of each port, and its behavior contract (plan 0164). JSON
//! component descriptors were the older form of the same declarations and
//! are no longer read (#326).
use serde::Serialize;

#[derive(Clone, Serialize)]
pub(super) struct BehaviorContract {
    pub assumptions: Vec<String>,
    pub guarantees: Vec<String>,
    pub exercises: Vec<String>,
}

#[derive(Clone)]
pub(super) struct Contract {
    pub shape: idealis_model::Shape,
}

pub(super) fn shape_text(shape: &idealis_model::Shape) -> String {
    fn mult(mult: idealis_model::Mult) -> &'static str {
        match mult {
            idealis_model::Mult::Set => "set",
            idealis_model::Mult::Lone => "lone",
            idealis_model::Mult::One => "one",
            idealis_model::Mult::Some => "some",
        }
    }
    match shape {
        idealis_model::Shape::Unary {
            sig,
            mult: cardinality,
        } => format!("{} {sig}", mult(*cardinality)),
        idealis_model::Shape::Binary {
            from,
            to,
            mult: cardinality,
        } => format!("{from} -> {} {to}", mult(*cardinality)),
    }
}
