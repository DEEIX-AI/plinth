//! 与 xtask/scripts/affected-crates.py 共享独立于登记清单的样例。空读者列表表示未知输入。
use super::*;
use plinth_config::files::canonicalize;
use proc_macro2::{TokenStream, TokenTree};
use std::collections::BTreeMap;
use syn::parse::Parser;
use syn::punctuated::Punctuated;

#[test]
fn registered_inputs_exist_in_the_checkout() {
    let root = root();
    for line in include_str!("../../../embedded-inputs.txt").lines() {
        let (_, input) = line.split_once(' ').unwrap();
        assert!(root.join(input).exists(), "missing embedded input: {input}");
    }
}

#[test]
fn fixtures_select_their_readers_and_downstream_packages() {
    let members = members(&root()).unwrap();
    let cases: BTreeMap<String, Vec<String>> =
        serde_json::from_str(include_str!("../../../tests/affected-inputs.json")).unwrap();
    for (file, readers) in cases {
        let path = PathBuf::from(&file);
        let owners: BTreeSet<_> = direct_readers(&members, &path).collect();
        assert_eq!(
            owners,
            readers.iter().map(String::as_str).collect(),
            "{file}"
        );
        if readers.is_empty() {
            for files in [
                vec![path.clone()],
                vec![path, "crates/plinth/src/main.rs".into()],
            ] {
                assert_eq!(affected(&members, &files).len(), members.len(), "{file}");
            }
            continue;
        }
        let dirs: Vec<_> = members
            .iter()
            .filter(|m| readers.contains(&m.name))
            .map(|m| m.dir.clone())
            .collect();
        let expected = affected(&members, &dirs);
        assert!(expected.len() < members.len(), "{file}");
        assert_eq!(affected(&members, &[path]), expected, "{file}");
    }
}

#[test]
fn unknown_testdata_cannot_be_hidden_by_a_known_change() {
    let members = members(&root()).unwrap();
    let files = [
        "crates/plinth-app/testdata/theme-reading.md".into(),
        "testdata/new-fixture.bin".into(),
    ];
    assert_eq!(affected(&members, &files).len(), members.len());
    assert!(affected(&members, &["testdata-notes/readme.md".into()]).is_empty());
}

#[test]
fn missing_crate_or_reader_cannot_be_masked_by_another_reader() {
    for missing in ["plinth-render", "plinth-theme"] {
        let mut members = members(&root()).unwrap();
        members.retain(|m| m.name != missing);
        let path = "crates/plinth-render/testdata/fonts/Inter-Regular.ttf".into();
        assert_eq!(
            affected(&members, &[path]).len(),
            members.len(),
            "{missing}"
        );
    }
}

// 只识别参数为字符串字面量的宏。递归处理其他宏内的调用，跳过注释、示例字符串和动态路径。
fn literal_inputs(stream: TokenStream, inputs: &mut Vec<String>) {
    let tokens: Vec<_> = stream.into_iter().collect();
    for (i, token) in tokens.iter().enumerate() {
        let TokenTree::Group(group) = token else {
            continue;
        };
        if let [.., TokenTree::Ident(name), TokenTree::Punct(bang)] = &tokens[..i]
            && bang.as_char() == '!'
            && matches!(
                name.to_string().as_str(),
                "include" | "include_str" | "include_bytes"
            )
            && let Ok(args) =
                Punctuated::<syn::LitStr, syn::Token![,]>::parse_terminated.parse2(group.stream())
            && args.len() == 1
        {
            inputs.push(args[0].value());
        } else {
            literal_inputs(group.stream(), inputs);
        }
    }
}

#[test]
fn literal_inputs_ignore_examples_and_find_nested_calls() {
    let source = r##"
        // include!("example.rs")
        const EXAMPLE: &str = "include_str!(\"example\")";
        assert_eq!(include_bytes! (r#"../a b"#,), data);
        include_str!(concat!(env!("OUT_DIR"), "generated"));
        include!("mod.rs");
    "##;
    let mut inputs = Vec::new();
    literal_inputs(source.parse().unwrap(), &mut inputs);
    assert_eq!(inputs, ["../a b", "mod.rs"]);
}

fn visit_rust_files(dir: &Path, visit: &mut impl FnMut(&Path)) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let entry = entry.unwrap();
        let kind = entry.file_type().unwrap();
        let path = entry.path();
        if kind.is_dir() && entry.file_name() != "target" {
            visit_rust_files(&path, visit);
        } else if kind.is_file() && path.extension().is_some_and(|ext| ext == "rs") {
            visit(&path);
        }
    }
}

#[test]
fn external_literal_inputs_are_registered_for_their_readers() {
    let root = canonicalize(root()).unwrap();
    let mut missing = BTreeSet::new();
    for member in members(&root).unwrap() {
        visit_rust_files(&root.join(&member.dir), &mut |path| {
            let source = std::fs::read_to_string(path).unwrap();
            if !source.contains("include") {
                return;
            }
            let mut inputs = Vec::new();
            let tokens = source
                .parse()
                .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            literal_inputs(tokens, &mut inputs);
            for input in inputs {
                let file = canonicalize(path.parent().unwrap().join(&input))
                    .unwrap_or_else(|e| panic!("{}: {input}: {e}", path.display()));
                let file = file.strip_prefix(&root).unwrap();
                if !file.starts_with(&member.dir)
                    && !global_input(file)
                    && !embedded_owners(file).any(|owner| owner == member.name)
                {
                    missing.insert(format!("{} {}", member.name, file.display()));
                }
            }
        });
    }
    assert!(
        missing.is_empty(),
        "xtask/embedded-inputs.txt 缺少 {missing:#?}"
    );
}
