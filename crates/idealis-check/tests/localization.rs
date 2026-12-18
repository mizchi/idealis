use serde_json::{Value, json};
use std::{fs, process::Command};

#[test]
fn projects_choose_required_translations_without_fabricating_them() {
    let dir = std::env::temp_dir().join(format!("idealis-localization-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let manifest = dir.join("model.project.json");
    fs::write(
        dir.join("model.ideal"),
        "model Loan {\n  description = { ja: \"貸出\" }\n}\n",
    )
    .unwrap();
    fs::write(
        dir.join("spec.ideal"),
        r#"
specification "loan" {
  name = { ja: "貸出" }
  model = "model.project.json"
  term "loan" {
    kind = concept
    name = "Loan"
    description = { ja: "貸出", "pt-BR": "Empréstimo" }
  }
  rule "LOAN" {
    text = { ja: "貸し出せる。" }
    terms = ["loan"]
    unformalized = "Draft"
  }
}
"#,
    )
    .unwrap();
    let project = |required: Value| {
        fs::write(
            &manifest,
            json!({
                "fragments": ["model.ideal"],
                "specification": "spec.ideal",
                "localization": { "required": required, "fallback": ["pt-BR", "ja"] }
            })
            .to_string(),
        )
        .unwrap();
        Command::new(env!("CARGO_BIN_EXE_idealis-check"))
            .arg("generate")
            .arg(&manifest)
            .arg("source-view")
            .output()
            .unwrap()
    };
    let draft = project(json!([]));
    assert!(
        draft.status.success(),
        "{}",
        String::from_utf8_lossy(&draft.stderr)
    );
    let view: Value = serde_json::from_slice(&draft.stdout).unwrap();
    assert_eq!(
        view["dictionary"]["terms"][0]["name"],
        json!({"default": "Loan"})
    );
    assert_eq!(view["localization"]["fallback"], json!(["pt-br", "ja"]));

    let strict = project(json!(["ja", "en"]));
    assert!(!strict.status.success());
    let diagnostics = String::from_utf8_lossy(&strict.stderr);
    assert!(diagnostics.contains("rule LOAN text"), "{diagnostics}");
    assert!(
        diagnostics.contains("missing translation en"),
        "{diagnostics}"
    );

    let duplicate = project(json!(["pt-BR", "pt-br"]));
    assert!(!duplicate.status.success());
    assert!(String::from_utf8_lossy(&duplicate.stderr).contains("duplicate language"));

    fs::write(
        &manifest,
        r#"{"fragments":["model.ideal"],"localization":{"required":["en"]}}"#,
    )
    .unwrap();
    let missing_description = Command::new(env!("CARGO_BIN_EXE_idealis-check"))
        .arg("generate")
        .arg(&manifest)
        .arg("source-view")
        .output()
        .unwrap();
    assert!(!missing_description.status.success());
    let diagnostics = String::from_utf8_lossy(&missing_description.stderr);
    assert!(diagnostics.contains("model.ideal:2:"), "{diagnostics}");
    assert!(
        diagnostics.contains("description: missing translation en"),
        "{diagnostics}"
    );
    fs::write(dir.join("model.ideal"), "model Loan {\n}\n").unwrap();
    fs::write(dir.join("component.ideal"), "// Empty component\n").unwrap();
    let manifest_with_names = |name: Value| {
        fs::write(
            &manifest,
            json!({
                "fragments": ["model.ideal", {"path":"component.ideal", "namespace":"worker"}],
                "localization": {"required":["pt-BR"]},
                "domains":[{"id":"lending","name":name,"models":["worker"]}]
            })
            .to_string(),
        )
        .unwrap();
        Command::new(env!("CARGO_BIN_EXE_idealis-check"))
            .arg("generate")
            .arg(&manifest)
            .arg("source-view")
            .output()
            .unwrap()
    };
    let localized = manifest_with_names(json!({"pt-BR":"Empréstimo"}));
    assert!(
        localized.status.success(),
        "{}",
        String::from_utf8_lossy(&localized.stderr)
    );
    let view: Value = serde_json::from_slice(&localized.stdout).unwrap();
    assert_eq!(view["domains"][0]["name"], json!({"pt-br":"Empréstimo"}));
    let duplicate = manifest_with_names(json!({"pt-BR":"Empréstimo","pt-br":"Empréstimo"}));
    assert!(!duplicate.status.success());
    assert!(String::from_utf8_lossy(&duplicate.stderr).contains("duplicate language"));
    fs::remove_dir_all(dir).unwrap();
}
