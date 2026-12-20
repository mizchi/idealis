use serde_json::{Value, json};
use std::{fs, process::Command};

fn source_view(manifest: &std::path::Path) -> std::process::Output {
    specified_view(manifest, &[])
}

/// The view with the specification that names the model (#326).
fn specified_view(manifest: &std::path::Path, spec: &[&std::path::Path]) -> std::process::Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_idealis-check"));
    command.arg("generate").arg(manifest).arg("source-view");
    for spec in spec {
        command.arg("--spec").arg(spec);
    }
    command.output().unwrap()
}

#[test]
fn projects_choose_required_translations_without_fabricating_them() {
    let dir = std::env::temp_dir().join(format!("idealis-localization-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let manifest = dir.join("model.project.ideal");
    fs::write(
        dir.join("model.ideal"),
        "model Loan {\n  description = { ja: \"貸出\" }\n}\n",
    )
    .unwrap();
    fs::write(
        dir.join("main.spec.ideal"),
        r#"
specification "loan" {
  name = { ja: "貸出" }
  model = "model.project.ideal"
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
    let project = |required: &str| {
        fs::write(
            &manifest,
            format!(
                "import \"./model.ideal\"\n\
                 localization {{\n  required = [{required}]\n  fallback = [\"pt-BR\", ja]\n}}\n"
            ),
        )
        .unwrap();
        specified_view(&manifest, &[&dir.join("main.spec.ideal")])
    };
    let draft = project("");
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

    let strict = project("ja, en");
    assert!(!strict.status.success());
    let diagnostics = String::from_utf8_lossy(&strict.stderr);
    assert!(diagnostics.contains("rule LOAN text"), "{diagnostics}");
    assert!(
        diagnostics.contains("missing translation en"),
        "{diagnostics}"
    );

    let duplicate = project("\"pt-BR\", \"pt-br\"");
    assert!(!duplicate.status.success());
    assert!(String::from_utf8_lossy(&duplicate.stderr).contains("duplicate language"));

    fs::write(
        &manifest,
        "import \"./model.ideal\"\nlocalization {\n  required = [en]\n}\n",
    )
    .unwrap();
    let missing_description = source_view(&manifest);
    assert!(!missing_description.status.success());
    let diagnostics = String::from_utf8_lossy(&missing_description.stderr);
    assert!(diagnostics.contains("model.ideal:2:"), "{diagnostics}");
    assert!(
        diagnostics.contains("description: missing translation en"),
        "{diagnostics}"
    );
    fs::write(dir.join("model.ideal"), "model Loan {\n}\n").unwrap();
    fs::write(
        dir.join("component.ideal"),
        "// Empty component\nexport model Worker {\n}\n",
    )
    .unwrap();
    let manifest_with_names = |name: &str| {
        fs::write(
            dir.join("main.spec.ideal"),
            format!(
                "specification \"loan\" {{\n  name = {{ \"pt-BR\": \"Empréstimo\" }}\n  \
                 model = \"model.project.ideal\"\n  domain \"lending\" {{\n    name = {name}\n    \
                 context \"loans\" {{\n      name = {{ \"pt-BR\": \"Empréstimos\" }}\n      \
                 models = [worker]\n    }}\n  }}\n}}\n"
            ),
        )
        .unwrap();
        fs::write(
            &manifest,
            "import \"./model.ideal\"\nimport { Worker } from \"./component.ideal\"\n\
             instance worker = Worker\n\
             localization {\n  required = [\"pt-BR\"]\n}\n",
        )
        .unwrap();
        specified_view(&manifest, &[&dir.join("main.spec.ideal")])
    };
    let localized = manifest_with_names(r#"{ "pt-BR": "Empréstimo" }"#);
    assert!(
        localized.status.success(),
        "{}",
        String::from_utf8_lossy(&localized.stderr)
    );
    let view: Value = serde_json::from_slice(&localized.stdout).unwrap();
    assert_eq!(view["domains"][0]["name"], json!({"pt-br":"Empréstimo"}));
    let duplicate = manifest_with_names(r#"{ "pt-BR": "Empréstimo", "pt-br": "Empréstimo" }"#);
    assert!(!duplicate.status.success());
    // The specification parser refuses the second spelling of one language.
    assert!(String::from_utf8_lossy(&duplicate.stderr).contains("duplicate description for pt-br"));
    fs::remove_dir_all(dir).unwrap();
}
