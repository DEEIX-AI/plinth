//! Export only translatable interface text, without private code, paths or call sites.
use fluent_syntax::{ast, parser, serializer};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

#[path = "../support/calls.rs"]
mod calls;
#[path = "../src/variables.rs"]
mod variables;

#[derive(Debug)]
struct Message {
    domain: String,
    value: String,
    args: BTreeSet<String>,
}

fn messages(dir: &Path) -> BTreeMap<String, Message> {
    let mut result = BTreeMap::new();
    for file in std::fs::read_dir(dir).unwrap() {
        let path = file.unwrap().path();
        if !path.extension().is_some_and(|ext| ext == "ftl") {
            continue;
        }
        let domain = path.file_stem().unwrap().to_str().unwrap();
        let text = std::fs::read_to_string(&path)
            .unwrap()
            .replace("\r\n", "\n");
        let resource = parser::parse(text.as_str()).expect("valid built-in messages");
        for entry in resource.body {
            let ast::Entry::Message(mut msg) = entry else {
                continue;
            };
            let id = msg.id.name;
            let mut args = BTreeSet::new();
            variables::pattern_vars(msg.value.as_ref().unwrap(), &mut args);
            // Do not include internal comments. Keep Fluent selectors and escaping intact.
            msg.comment = None;
            let line = serializer::serialize(&ast::Resource {
                body: vec![ast::Entry::Message(msg)],
            });
            let value = line.split_once('=').unwrap().1.trim().to_owned();
            let record = Message {
                domain: domain.into(),
                value,
                args,
            };
            assert!(result.insert(id.to_owned(), record).is_none(), "{id}");
        }
    }
    result
}

fn main() {
    let out = std::env::args_os()
        .nth(1)
        .expect("provide the baseline.json output path");
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let en = messages(&root.join("locales/en-US"));
    let zh = messages(&root.join("locales/zh-CN"));
    assert!(en.keys().eq(zh.keys()), "built-in catalogs differ");
    let args = en
        .iter()
        .map(|(id, msg)| (id.clone(), msg.args.clone()))
        .collect();
    let (used, public) = calls::check(root.parent().unwrap(), &args);
    let mut entries = BTreeMap::new();
    for (id, msg) in &en {
        // Reference-only messages (e.g. common-trash) also belong to a translator's bundle.
        if used.contains(id) && !public.contains(id) {
            continue;
        }
        let other = &zh[id];
        assert_eq!(other.domain, msg.domain, "{id}");
        assert_eq!(other.args, msg.args, "{id}");
        let mut row = json!({
            "domain": msg.domain, "args": msg.args,
            "en-US": msg.value, "zh-CN": other.value
        });
        if !used.contains(id) {
            row["referenceOnly"] = json!(true);
        }
        entries.insert(id, row);
    }
    let baseline = json!({"schema":1, "plinth": include_str!("../../../VERSION").trim(),
        "hostTotal": en.len(), "messages": entries});
    std::fs::write(out, serde_json::to_string_pretty(&baseline).unwrap() + "\n").unwrap();
    println!("Exported {} of {} messages", entries.len(), en.len());
}
