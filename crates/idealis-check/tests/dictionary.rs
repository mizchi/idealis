//! A vocabulary names the model declarations its terms stand for; the model
//! and its composition never name the vocabulary (#326).
use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};

const MODEL: &str = r#"model Loan {
  enum Member = Ren
  var active: set Member
  init { active = Member }
  behavior close() { update { active = none } }
  reachable Closed { no active }
  scope steps = 2
}
"#;

const DESK: &str = r#"export model Desk {
  var held: set Member
  init { no held }
}
"#;

fn vocabulary(target: &str) -> String {
    format!(
        r#"vocabulary "lending" {{
  name = "Lending"
  term "active-member" {{
    kind = state
    model = [{{ path: "loan.ideal", name: "{target}" }}]
    name = {{ ja: "有効な会員", en: "Active member" }}
    description = {{ ja: "貸出資格がある会員。", en: "A member eligible to borrow." }}
  }}
  term "held-copy" {{
    kind = state
    model = [{{ path: "desk.ideal", name: "held" }}]
    name = "Held copy"
    description = "A copy the desk holds."
  }}
}}"#
    )
}

fn generate(directory: &Path, args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_idealis-check"))
        .current_dir(directory)
        .arg("generate")
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn a_vocabulary_resolves_its_bindings_in_the_linked_model() {
    let directory = std::env::temp_dir().join(format!("rcheck-dictionary-{}", std::process::id()));
    fs::create_dir_all(&directory).unwrap();
    fs::write(directory.join("loan.ideal"), MODEL).unwrap();
    fs::write(directory.join("desk.ideal"), DESK).unwrap();
    fs::write(
        directory.join("loan.project.ideal"),
        "import \"./loan.ideal\"\nimport { Desk } from \"./desk.ideal\"\n\
         instance front = Desk\ninstance back = Desk\n",
    )
    .unwrap();
    fs::write(directory.join("lending.spec.ideal"), vocabulary("active")).unwrap();

    let output = generate(
        &directory,
        &[
            "loan.project.ideal",
            "dictionary",
            "--spec",
            "lending.spec.ideal",
        ],
    );
    assert!(output.status.success(), "{output:?}");
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["id"], "lending");
    assert_eq!(
        report["terms"][0]["definition"]["ja"],
        "貸出資格がある会員。"
    );
    assert_eq!(report["terms"][0]["targets"], json!(["active"]));
    // A binding to a component file names the declaration in each instance.
    assert_eq!(
        report["terms"][1]["targets"],
        json!(["front_held", "back_held"])
    );

    let ir = generate(&directory, &["loan.project.ideal", "ir"]);
    assert!(ir.status.success(), "{ir:?}");
    let ir: Value = serde_json::from_slice(&ir.stdout).unwrap();
    assert!(ir.get("term_bindings").is_none(), "{ir}");

    let missing = generate(&directory, &["loan.project.ideal", "dictionary"]);
    assert_eq!(missing.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&missing.stderr)
            .contains("generate dictionary requires --spec FILE.spec.ideal")
    );

    for (target, expected) in [
        ("stale", "term active-member: loan.ideal declares no stale"),
        (
            "close",
            "term active-member expects state, but close is action",
        ),
    ] {
        fs::write(directory.join("lending.spec.ideal"), vocabulary(target)).unwrap();
        let rejected = generate(
            &directory,
            &[
                "loan.project.ideal",
                "dictionary",
                "--spec",
                "lending.spec.ideal",
            ],
        );
        assert_eq!(rejected.status.code(), Some(2), "{rejected:?}");
        let stderr = String::from_utf8_lossy(&rejected.stderr);
        assert!(stderr.contains(expected), "{stderr}");
    }
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn a_json_dictionary_has_terms_without_bindings() {
    let directory =
        std::env::temp_dir().join(format!("rcheck-dictionary-json-{}", std::process::id()));
    fs::create_dir_all(&directory).unwrap();
    fs::write(directory.join("loan.ideal"), MODEL).unwrap();
    fs::write(
        directory.join("dictionary.json"),
        json!({
            "id": "lending",
            "terms": [{
                "id": "active-member",
                "kind": "state",
                "name": {"en": "Active member"},
                "definition": {"en": "A member eligible to borrow."}
            }]
        })
        .to_string(),
    )
    .unwrap();
    let output = generate(
        &directory,
        &["loan.ideal", "dictionary", "--spec", "dictionary.json"],
    );
    assert!(output.status.success(), "{output:?}");
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["terms"][0]["targets"], json!([]));
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn a_composition_does_not_name_its_specification_or_dictionary() {
    let directory =
        std::env::temp_dir().join(format!("rcheck-dictionary-named-{}", std::process::id()));
    fs::create_dir_all(&directory).unwrap();
    fs::write(directory.join("loan.ideal"), MODEL).unwrap();
    for field in ["specification", "dictionary"] {
        fs::write(
            directory.join("loan.project.ideal"),
            format!("import \"./loan.ideal\"\n{field} = \"lending.spec.ideal\"\n"),
        )
        .unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_idealis-check"))
            .current_dir(&directory)
            .arg("loan.project.ideal")
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2));
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains(&format!(
                "loan.project.ideal:2:1: a composition does not name its {field}: \
                 the .spec.ideal file names the model, and commands take it with --spec"
            )),
            "{stderr}"
        );
    }
    fs::remove_dir_all(directory).unwrap();
}
