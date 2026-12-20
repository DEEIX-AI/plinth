//! 项目特有的源码约束。只跳过确定属于测试的节点，继续遍历同一文件中的生产代码。
//! 语法检查不做类型推导或宏展开。通用 API 禁用和依赖方向分别由 Clippy 和 Cargo 元数据检查。

use std::path::Path;

use proc_macro2::{Span, TokenStream, TokenTree};
use syn::parse::Parser;
use syn::punctuated::Punctuated;
use syn::visit::{self, Visit};
use syn::{Attribute, Expr, Meta, Token};

fn requires_test(meta: &Meta) -> bool {
    if meta.path().is_ident("test") {
        return true;
    }
    let Meta::List(list) = meta else { return false };
    let Ok(args) = list.parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated) else {
        return false;
    };
    (list.path.is_ident("all") && args.iter().any(requires_test))
        || (list.path.is_ident("any") && !args.is_empty() && args.iter().all(requires_test))
}

fn test_only(attrs: &[Attribute]) -> bool {
    attrs.iter().any(|a| {
        a.path().is_ident("test")
            || (a.path().is_ident("cfg")
                && a.parse_args::<Meta>().as_ref().is_ok_and(requires_test))
    })
}

fn redirect_flag(value: &str) -> bool {
    matches!(value, "--location" | "--location-trusted" | "--follow")
        || value.strip_prefix('-').is_some_and(|flags| {
            flags.contains('L') && flags.bytes().all(|b| b.is_ascii_alphabetic())
        })
}

fn unparen(expr: &Expr) -> &Expr {
    match expr {
        Expr::Paren(p) => unparen(&p.expr),
        Expr::Group(g) => unparen(&g.expr),
        _ => expr,
    }
}

fn partial_cmp(expr: &Expr) -> bool {
    match unparen(expr) {
        Expr::MethodCall(call) => call.method == "partial_cmp",
        Expr::Call(call) => matches!(unparen(&call.func), Expr::Path(p)
            if p.path.segments.last().is_some_and(|s| s.ident == "partial_cmp")),
        _ => false,
    }
}

const INSTALLER: &str = "plinth-app/src/updates/installer.rs";
const APPIMAGE: &str = "plinth-app/src/updates/appimage.rs";

#[derive(Default)]
struct Updater {
    passes_hash: bool,
    exclusive_create: bool,
}

struct Rules<'a> {
    file: &'a Path,
    logic: bool,
    check_scroll: bool,
    check_redirect: bool,
    updater: Updater,
    found: &'a mut Vec<String>,
}

impl Rules<'_> {
    fn report(&mut self, span: Span, rule: &str) {
        self.found.push(format!(
            "{}:{}: {rule}",
            self.file.display(),
            span.start().line
        ));
    }

    fn write(&mut self, expr: &Expr) {
        if self.check_scroll
            && let Expr::Field(field) = unparen(expr)
            && let syn::Member::Named(name) = &field.member
            && name == "scroll_line"
        {
            self.report(name.span(), "write scroll_line only in app/scroll");
        }
    }

    // 宏的参数未必是 Rust 表达式列表。无法解析时仍检查嵌套参数中的字符串字面量。
    fn macro_args(&mut self, tokens: TokenStream) {
        if let Ok(args) = Punctuated::<Expr, Token![,]>::parse_terminated.parse2(tokens.clone()) {
            for arg in args {
                self.visit_expr(&arg);
            }
        } else {
            for token in tokens {
                match token {
                    TokenTree::Group(group) => self.macro_args(group.stream()),
                    TokenTree::Literal(lit) if self.check_redirect => {
                        if let Ok(s) = syn::parse2::<syn::LitStr>(TokenTree::Literal(lit).into()) {
                            self.visit_lit_str(&s);
                        }
                    }
                    _ => {}
                }
            }
        }
    }
}

impl<'ast> Visit<'ast> for Rules<'_> {
    fn visit_item(&mut self, item: &'ast syn::Item) {
        use syn::Item;
        let attrs = match item {
            Item::Fn(i) => &i.attrs,
            Item::Mod(i) => &i.attrs,
            Item::Impl(i) => &i.attrs,
            Item::Trait(i) => &i.attrs,
            Item::Const(i) => &i.attrs,
            Item::Static(i) => &i.attrs,
            Item::Macro(i) => &i.attrs,
            Item::Use(i) => &i.attrs,
            _ => return visit::visit_item(self, item),
        };
        if !test_only(attrs) {
            visit::visit_item(self, item);
        }
    }

    fn visit_impl_item_fn(&mut self, item: &'ast syn::ImplItemFn) {
        if !test_only(&item.attrs) {
            visit::visit_impl_item_fn(self, item);
        }
    }

    fn visit_trait_item_fn(&mut self, item: &'ast syn::TraitItemFn) {
        if !test_only(&item.attrs) {
            visit::visit_trait_item_fn(self, item);
        }
    }

    fn visit_item_fn(&mut self, item: &'ast syn::ItemFn) {
        // 仅 web::fetch 用于预设的可信地址。文档下载、POST 和共享命令构造器均须禁止自动跳转。
        let previous = self.check_redirect;
        if self.file.ends_with("src/web.rs") && item.sig.ident == "fetch" {
            self.check_redirect = false;
        }
        visit::visit_item_fn(self, item);
        self.check_redirect = previous;
    }

    fn visit_local(&mut self, local: &'ast syn::Local) {
        if !test_only(&local.attrs) {
            visit::visit_local(self, local);
        }
    }

    fn visit_stmt(&mut self, stmt: &'ast syn::Stmt) {
        let attrs = match stmt {
            syn::Stmt::Macro(m) => &m.attrs,
            syn::Stmt::Expr(Expr::MethodCall(m), _) => &m.attrs,
            syn::Stmt::Expr(Expr::Call(c), _) => &c.attrs,
            syn::Stmt::Expr(Expr::Block(b), _) => &b.attrs,
            _ => return visit::visit_stmt(self, stmt),
        };
        if !test_only(attrs) {
            visit::visit_stmt(self, stmt);
        }
    }

    fn visit_attribute(&mut self, _: &'ast Attribute) {}

    fn visit_macro(&mut self, m: &'ast syn::Macro) {
        self.macro_args(m.tokens.clone());
    }

    fn visit_lit_str(&mut self, s: &'ast syn::LitStr) {
        if self.check_redirect && redirect_flag(&s.value()) {
            self.report(s.span(), "curl auto-redirect bypasses per-hop validation");
        }
    }

    fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
        if self.file.starts_with("plinth-app/src")
            && !self.file.ends_with("src/web.rs")
            && let Expr::Path(func) = unparen(&call.func)
            && func
                .path
                .segments
                .last()
                .is_some_and(|s| s.ident == "new" || s.ident == "command")
            && let Some(Expr::Lit(lit)) = call.args.first().map(unparen)
            && let syn::Lit::Str(program) = &lit.lit
            && matches!(
                program.value().to_ascii_lowercase().as_str(),
                "curl" | "curl.exe"
            )
        {
            self.report(program.span(), "construct curl with crate::web::curl");
        }
        if self.file == Path::new(INSTALLER)
            && let Expr::Path(func) = unparen(&call.func)
            && let Some(segment) = func.path.segments.last()
            && segment.ident == "temp_dir"
        {
            self.report(
                segment.ident.span(),
                "stage the installer in a per-user private directory",
            );
        }
        visit::visit_expr_call(self, call);
    }

    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        if matches!(
            call.method.to_string().as_str(),
            "unwrap_or" | "unwrap_or_else" | "unwrap_or_default"
        ) && partial_cmp(&call.receiver)
        {
            self.report(
                call.method.span(),
                "use a total order instead of partial_cmp with a fallback",
            );
        }
        if let Some(Expr::Lit(literal)) = call.args.first().map(unparen) {
            match &literal.lit {
                syn::Lit::Str(value)
                    if call.method == "env"
                        && value.value() == "PLINTH_UPDATE_SHA256"
                        && call.args.len() == 2 =>
                {
                    self.updater.passes_hash = true
                }
                syn::Lit::Bool(value) if call.method == "create_new" && value.value => {
                    self.updater.exclusive_create = true;
                }
                _ => {}
            }
        }
        visit::visit_expr_method_call(self, call);
    }

    fn visit_expr_assign(&mut self, assign: &'ast syn::ExprAssign) {
        self.write(&assign.left);
        visit::visit_expr_assign(self, assign);
    }

    fn visit_expr_binary(&mut self, expr: &'ast syn::ExprBinary) {
        use syn::BinOp::*;
        if matches!(
            expr.op,
            AddAssign(_)
                | SubAssign(_)
                | MulAssign(_)
                | DivAssign(_)
                | RemAssign(_)
                | BitXorAssign(_)
                | BitAndAssign(_)
                | BitOrAssign(_)
                | ShlAssign(_)
                | ShrAssign(_)
        ) {
            self.write(&expr.left);
        }
        if matches!(expr.op, BitOr(_) | BitOrAssign(_)) && self.file == Path::new(APPIMAGE) {
            for operand in [&expr.left, &expr.right] {
                if let Expr::Lit(lit) = unparen(operand)
                    && let syn::Lit::Int(mask) = &lit.lit
                    && mask.base10_parse::<u32>().is_ok_and(|m| m & 0o077 != 0)
                {
                    self.report(
                        mask.span(),
                        "do not widen group or other AppImage permissions",
                    );
                }
            }
        }
        visit::visit_expr_binary(self, expr);
    }

    fn visit_expr_reference(&mut self, expr: &'ast syn::ExprReference) {
        if expr.mutability.is_some() {
            self.write(&expr.expr);
        }
        visit::visit_expr_reference(self, expr);
    }

    fn visit_path(&mut self, path: &'ast syn::Path) {
        if self.logic {
            for (part, next) in path.segments.iter().zip(path.segments.iter().skip(1)) {
                if part.ident == "view" && !allowed_view(&next.ident) {
                    self.report(next.ident.span(), "app logic depends on view");
                }
            }
        }
        visit::visit_path(self, path);
    }

    fn visit_use_path(&mut self, path: &'ast syn::UsePath) {
        if self.logic && path.ident == "view" && !allowed_import(&path.tree) {
            self.report(path.ident.span(), "app logic imports view");
        }
        visit::visit_use_path(self, path);
    }
}

// 保留帧入口的两次绘制以及逻辑层持有的绘制缓存类型，禁止按前缀放行其他函数。
fn allowed_view(name: &syn::Ident) -> bool {
    matches!(
        name.to_string().as_str(),
        "draw" | "draw_window_frame" | "base" | "LineTokens" | "MinimapRows" | "RulerCache"
    )
}

fn allowed_import(tree: &syn::UseTree) -> bool {
    use syn::UseTree;
    match tree {
        UseTree::Path(p) => allowed_view(&p.ident),
        UseTree::Name(n) => allowed_view(&n.ident),
        UseTree::Rename(r) => allowed_view(&r.ident),
        UseTree::Group(g) => g.items.iter().all(allowed_import),
        UseTree::Glob(_) => false,
    }
}

fn check(file: &Path, text: &str, found: &mut Vec<String>) {
    let app = file.strip_prefix("plinth-app/src").ok();
    let logic = app.is_some_and(|p| p.starts_with("app") || p == Path::new("app.rs"));
    let check_scroll = app.is_some_and(|p| !p.starts_with("app/scroll"));
    let check_redirect =
        logic || app.is_some_and(|p| p.starts_with("web") || p == Path::new("web.rs"));
    if app.is_none() && !text.contains("partial_cmp") {
        return;
    }
    let syntax = syn::parse_file(text).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
    let mut rules = Rules {
        file,
        logic,
        check_scroll,
        check_redirect,
        updater: Updater::default(),
        found,
    };
    if !test_only(&syntax.attrs) {
        rules.visit_file(&syntax);
    }
    if file == Path::new(INSTALLER) && !rules.updater.passes_hash {
        rules.found.push(format!(
            "{}: missing installer hash environment variable",
            file.display()
        ));
    }
    if file == Path::new(APPIMAGE) && !rules.updater.exclusive_create {
        rules.found.push(format!(
            "{}: missing exclusive AppImage creation",
            file.display()
        ));
    }
}

#[test]
fn production_source_obeys_project_rules() {
    fn scan(root: &Path, dir: &Path, found: &mut Vec<String>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            let name = entry.file_name();
            if entry.file_type().unwrap().is_dir() {
                if name != "tests" && name != "snapshot" {
                    scan(root, &path, found);
                }
            } else if path.extension().is_some_and(|ext| ext == "rs") && name != "tests.rs" {
                check(
                    path.strip_prefix(root).unwrap(),
                    &std::fs::read_to_string(&path).unwrap(),
                    found,
                );
            }
        }
    }
    let dir = crate::root().join("crates");
    let mut found = Vec::new();
    scan(&dir, &dir, &mut found);
    assert!(found.is_empty(), "{}", found.join("\n"));
}

#[test]
fn test_items_do_not_hide_later_production_code() {
    let mut found = Vec::new();
    check(
        Path::new("plinth-app/src/app.rs"),
        r##"
        #[cfg(test)]
        mod early { fn mock() { curl().arg("-L"); a.partial_cmp(&b).unwrap_or(Equal); } }
        #[cfg(test)] mod fixtures;
        #[test] fn helper() { let _ = "--location"; }
        impl X {
            #[cfg(all(test, unix))] fn mock() { use view::hidden; }
            #[cfg(any(test, windows))]
            fn sort() {
                (a.partial_cmp(
                    &b
                )).unwrap_or(Equal);
                PartialOrd::partial_cmp(&a, &b).unwrap_or_else(|| Equal);
            }
        }
        #[cfg(not(test))]
        fn download() {
            curl().arg("https://example.org").args([
                r"--location", "-f\x4c", "--location-trusted"
            ]);
            let flags = vec!["-fsSL"];
            Command::new(
                "curl"
            );
            web::command("curl.exe");
        }
        fn tail() {
            doc.scroll_line
                -= 1;
            std::mem::swap(&mut
                doc.scroll_line, &mut row);
            crate::view::
                draw_private();
            use crate::view::{draw, hidden};
        }
    "##,
        &mut found,
    );
    let count = |pattern: &str| found.iter().filter(|s| s.contains(pattern)).count();
    assert_eq!(count("partial_cmp"), 2, "{found:?}");
    assert_eq!(count("construct curl"), 2, "{found:?}");
    assert_eq!(count("auto-redirect"), 4, "{found:?}");
    assert_eq!(count("scroll_line"), 2, "{found:?}");
    assert_eq!(count("view"), 2, "{found:?}");
}

#[test]
fn rules_ignore_comments_unrelated_calls_and_authorized_paths() {
    let mut found = Vec::new();
    check(
        Path::new("plinth-app/src/app/good.rs"),
        r#"
        fn good() {
            // curl().arg("-L"); doc.scroll_line = 1;
            /* a.partial_cmp(&b).unwrap_or(Equal) */
            let _ = "view::hidden --location";
            let _ = a.partial_cmp(&b); other.unwrap_or(Equal);
            use crate::view::{base, draw, draw_window_frame};
            if row == doc.scroll_line { view::draw() }
        }
    "#,
        &mut found,
    );
    check(
        Path::new("plinth-app/src/app/scroll/mod.rs"),
        "fn set() { doc.scroll_line = 1; }",
        &mut found,
    );
    let web = Path::new("plinth-app/src/web.rs");
    check(
        web,
        r#"fn fetch() { curl().arg("--location"); }"#,
        &mut found,
    );
    assert!(found.is_empty(), "{found:?}");
    check(
        web,
        r#"fn fetch_public_to_file_with() { curl().arg("-L"); }"#,
        &mut found,
    );
    assert_eq!(found.len(), 1);
}

#[test]
fn updater_checks_use_production_calls_and_ignore_comments() {
    let mut found = Vec::new();
    check(
        Path::new(INSTALLER),
        r#"
        // cmd.env("PLINTH_UPDATE_SHA256", hash);
        fn stage() {
            #[cfg(test)] cmd.env("PLINTH_UPDATE_SHA256", hash);
            std::env::temp_dir()
                .join("plinth-update");
        }
    "#,
        &mut found,
    );
    check(
        Path::new(APPIMAGE),
        r#"
        #[cfg(test)] fn sample() { opts.create_new(true); }
        fn stage() {
            let _ = "create_new(true)";
            let mode = original
                | (0o755);
        }
    "#,
        &mut found,
    );
    assert_eq!(found.len(), 4, "{found:?}");
    found.clear();
    check(
        Path::new(INSTALLER),
        r#"fn stage() { cmd.env(
        "PLINTH_UPDATE_SHA256", &prepared.sha256,
    ); }"#,
        &mut found,
    );
    check(
        Path::new(APPIMAGE),
        "fn stage() { opts.create_new(\ntrue); mode |= 0o700; }",
        &mut found,
    );
    assert!(found.is_empty(), "{found:?}");
}
