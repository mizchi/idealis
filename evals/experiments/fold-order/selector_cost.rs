use rtlc::{SafetyBounds, SafetyProgram};
use serde_json::{Value, json};
use std::time::Instant;

fn literal(value: i64) -> Value {
    json!({"op":"literal","value":{"type":"int","value":value.to_string()}})
}

fn text(value: &str) -> Value {
    json!({"op":"data","value":{"type":"string","value":value}})
}

fn variant(tag: &str, value: i64) -> Value {
    json!({"op":"record","fields":[[tag, literal(value)]]})
}

#[derive(Clone, Copy)]
enum Case {
    VariantsOneSelected,
    VariantsAllSelected,
    IntegersOneSelected,
    IntegersAllSelected,
}

impl Case {
    fn label(self) -> &'static str {
        match self {
            Self::VariantsOneSelected => "variants-one-selected",
            Self::VariantsAllSelected => "variants-64-selected",
            Self::IntegersOneSelected => "integers-one-selected",
            Self::IntegersAllSelected => "integers-64-selected",
        }
    }

    fn elements(self) -> Vec<Value> {
        (0..64)
            .map(|n| match self {
                Self::VariantsOneSelected if n == 63 => variant("ClearX", n),
                Self::VariantsOneSelected => variant(&format!("Tag{n}"), n),
                Self::VariantsAllSelected => variant("ClearX", n),
                Self::IntegersOneSelected | Self::IntegersAllSelected => literal(n),
            })
            .collect()
    }

    fn body(self, accumulator: Value, element: Value) -> Value {
        let (condition, selected) = match self {
            Self::VariantsOneSelected | Self::VariantsAllSelected => (
                json!({"op":"eq","left":{"op":"variant-tag","argument":element.clone()},"right":text("ClearX")}),
                json!({"op":"at","target":element,"key":text("ClearX")}),
            ),
            Self::IntegersOneSelected => (
                json!({"op":"eq","left":element.clone(),"right":literal(63)}),
                element,
            ),
            Self::IntegersAllSelected => (
                json!({"op":"ge","left":element.clone(),"right":literal(0)}),
                element,
            ),
        };
        json!({"op":"if","condition":condition,"consequent":selected,"alternative":accumulator})
    }
}

fn program(states: i64, case: Case, version: u8) -> SafetyProgram {
    let bound = |slot: usize| json!({"op":"bound","slot":slot});
    let parameter = |slot: usize| json!({"op":"parameter","slot":slot});
    let (callback, definitions) = if version == 1 {
        (case.body(bound(0), bound(1)), json!(null))
    } else {
        (
            json!({"op":"call","definition":0,"arguments":[bound(0),bound(1)],"captures":[]}),
            json!([{"id":0,"parameterCount":2,"captureCount":0,"bodyKind":"expression","localScope":2,"body":case.body(parameter(0), parameter(1))}]),
        )
    };
    let fold = json!({"op":"fold","accumulator":0,"initial":literal(0),"collection":{"op":"set","values":case.elements()},"order":"set-members","body":callback});
    let read = json!({"op":"read","slot":0,"next":false});
    let next_value = json!({"op":"mod","left":{"op":"add","left":read,"right":{"op":"sub","left":fold,"right":literal(62)}},"right":literal(states)});
    let mut wire = json!({
        "format":"modelt.safety-program","version":version,"name":"Cost","variables":["x"],
        "initial":[{"name":"Init","steps":[{"kind":"assign","slot":0,"value":literal(0)}]}],
        "next":[{"name":"Next","steps":[{"kind":"assign","slot":0,"value":next_value}]}],
        "invariants":[{"name":"Safe","expression":{"op":"le","left":{"op":"read","slot":0,"next":false},"right":literal(states)}}],
        "assumptions":[],"checkDeadlock":false
    });
    if version == 2 {
        wire["definitions"] = definitions;
    }
    serde_json::from_value(wire).unwrap()
}

fn median(mut values: Vec<f64>) -> f64 {
    values.sort_by(|a, b| a.partial_cmp(b).unwrap());
    values[values.len() / 2]
}

fn main() {
    let bounds = SafetyBounds {
        max_depth: 1000,
        max_states: 10_000,
        max_work: 100_000_000,
        max_temporal_nodes: None,
    };
    println!("version states kind work median_us");
    for version in [1, 2] {
        for states in [1, 64] {
            for case in [
                Case::IntegersOneSelected,
                Case::VariantsOneSelected,
                Case::IntegersAllSelected,
                Case::VariantsAllSelected,
            ] {
                let program = program(states, case, version);
                let result = program.check(bounds).unwrap();
                assert_eq!(result.status, "complete");
                assert_eq!(result.states as i64, states);
                let times: Vec<f64> = (0..400)
                    .map(|_| {
                        let start = Instant::now();
                        let _ = program.check(bounds).unwrap();
                        start.elapsed().as_secs_f64() * 1e6
                    })
                    .collect();
                println!(
                    "v{version} {states} {} {} {:.1}",
                    case.label(),
                    result.work,
                    median(times)
                );
            }
        }
    }
}
