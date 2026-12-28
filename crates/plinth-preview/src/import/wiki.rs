//! Discover Wiki dependencies before ordinary Markdown links claim asset names.
use super::{ImportPlan, ImportWarning, relative_posix_path, source::*, unique_rel_path};
use pulldown_cmark::{Event, Parser, Tag, TagEnd};
use std::{
    collections::{HashMap, HashSet},
    path::Path,
};

pub(super) struct WikiImages<'a> {
    tree: &'a SourceTree,
    names: HashMap<String, Option<&'a str>>,
}

impl<'a> WikiImages<'a> {
    pub(super) fn new(tree: &'a SourceTree) -> Self {
        let mut names = HashMap::new();
        for path in tree.files.keys().filter(|p| is_image(p)) {
            names
                .entry(file_name_posix(path).to_lowercase())
                .and_modify(|v| *v = None)
                .or_insert(Some(path.as_str()));
        }
        Self { tree, names }
    }

    fn resolve(&self, dir: &str, target: &str) -> Result<&str, &'static str> {
        let missing = "Missing Wiki image";
        if let Some((path, _)) = resolve_source_target(dir, target)
            && let Some((key, _)) = self.tree.files.get_key_value(&path)
        {
            return Ok(key);
        }
        if target.contains('/') {
            return self
                .tree
                .files
                .get_key_value(target)
                .map(|(key, _)| key.as_str())
                .ok_or(missing);
        }
        self.names
            .get(&target.to_lowercase())
            .ok_or(missing)?
            .ok_or("Ambiguous Wiki image")
    }

    pub(super) fn collect(
        &self,
        doc: &str,
        text: &str,
        normalize: bool,
        used: &mut HashSet<String>,
        copied: &mut HashMap<String, String>,
        plan: &mut ImportPlan,
    ) -> String {
        if !text.contains("![[") {
            return text.into();
        }
        let mut code = false;
        let mut excluded = Parser::new(text)
            .into_offset_iter()
            .filter_map(|(event, range)| match event {
                Event::Start(Tag::CodeBlock(_)) => {
                    code = true;
                    Some(range)
                }
                Event::End(TagEnd::CodeBlock) => {
                    code = false;
                    None
                }
                Event::Code(_) => Some(range),
                _ if code => Some(range),
                _ => None,
            })
            .peekable();
        let dir = dir_of_posix(doc);
        let mut result = String::new();
        let mut cursor = 0;
        for (start, _) in text.match_indices("![[") {
            while excluded.peek().is_some_and(|r| r.end <= start) {
                excluded.next();
            }
            if start < cursor
                || excluded.peek().is_some_and(|r| r.contains(&start))
                || text[..start].ends_with('\\')
            {
                continue;
            }
            let tail = &text[start + 3..];
            let Some((inner, _)) = tail.split_once("]]") else {
                break;
            };
            if inner.contains(['\n', '[']) {
                continue;
            }
            let target = inner.split('|').next().unwrap_or_default().trim();
            if !is_image(target) {
                continue;
            }
            let src = match self.resolve(dir, target) {
                Ok(src) => src,
                Err(reason) => {
                    plan.warnings.push(ImportWarning {
                        path: doc.into(),
                        message: format!("{reason}: {target}"),
                    });
                    continue;
                }
            };
            let path = copied.entry(src.into()).or_insert_with(|| {
                let path = unique_rel_path(src, used);
                plan.assets
                    .insert(path.clone(), self.tree.files[src].clone());
                path
            });
            if !normalize {
                plan.wiki_paths.insert(path.clone());
            }
            if normalize {
                result.push_str(&text[cursor..start]);
                let url = crate::convert::destination(&relative_posix_path(dir, path));
                result.push_str(&format!("![]({url})"));
                cursor = start + inner.len() + 5;
                plan.links_rewritten += 1;
            } else if resolve_source_target(dir, target).is_none_or(|(p, _)| p != *path) {
                let offset = start + 3;
                result.push_str(&text[cursor..offset]);
                result.push_str(&relative_posix_path(dir, path));
                cursor = offset + inner.split('|').next().unwrap_or_default().len();
                plan.links_rewritten += 1;
            }
        }
        result.push_str(&text[cursor..]);
        result
    }
}

fn is_image(p: &str) -> bool {
    crate::image::is_image(Path::new(p)) || crate::image::is_svg(Path::new(p))
}
