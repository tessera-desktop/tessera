//! Check direct uses of Portico APIs in product code (ADR-0351).
//! Syntax only. Macro expansion and type resolution belong to the compiler.

use std::collections::BTreeSet;
use std::fs;

use proc_macro2::Span;
use syn::visit::{self, Visit};
use syn::{Attribute, Expr, ExprCall, ExprField, ExprMethodCall, ItemFn, ItemMod, Member, Path};

use crate::error::{Context, Result};
use crate::workspace::{self, Package};

pub(super) fn check(packages: &[Package], errors: &mut BTreeSet<String>) -> Result<()> {
    for package in packages {
        let name = package.name.as_str();
        // Include future hosts even when their names do not mention chrome.
        let uses_ui = package.dependencies.iter().any(|dep| {
            dep.kind() == "normal"
                && matches!(
                    dep.name.as_str(),
                    "portico-ui" | "tessera-design" | "tessera-shell"
                )
        });
        if !uses_ui && !name.starts_with("tessera-shell-") {
            continue;
        }
        let src = package.dir().join("src");
        if !src.is_dir() {
            continue;
        }
        for file in workspace::rust_files(&src)? {
            let relative = file.strip_prefix(&src)?;
            if relative.starts_with("tests")
                || relative.file_name().is_some_and(|n| n == "tests.rs")
            {
                continue;
            }
            let path = workspace::display(&file);
            let syntax = syn::parse_file(&fs::read_to_string(&file)?)
                .with_context(|| format!("parsing {path}"))?;
            Policy {
                path: &path,
                design: name == "tessera-design",
                errors,
            }
            .visit_file(&syntax);
        }
    }
    Ok(())
}

struct Policy<'a> {
    path: &'a str,
    design: bool,
    errors: &'a mut BTreeSet<String>,
}

impl Policy<'_> {
    fn report(&mut self, span: Span, message: &str) {
        let start = span.start();
        self.errors.insert(format!(
            "{}:{}:{}: {message} (ADR-0351)",
            self.path,
            start.line,
            start.column + 1
        ));
    }
}

fn test_only(attrs: &[Attribute]) -> bool {
    attrs.iter().any(|attr| {
        attr.path().is_ident("test")
            || (attr.path().is_ident("cfg")
                && attr.parse_args::<Path>().is_ok_and(|p| p.is_ident("test")))
    })
}

impl<'ast> Visit<'ast> for Policy<'_> {
    fn visit_item_mod(&mut self, item: &'ast ItemMod) {
        if !test_only(&item.attrs) {
            visit::visit_item_mod(self, item);
        }
    }

    fn visit_item_fn(&mut self, item: &'ast ItemFn) {
        if !test_only(&item.attrs) {
            visit::visit_item_fn(self, item);
        }
    }

    fn visit_expr_method_call(&mut self, call: &'ast ExprMethodCall) {
        if !self.design
            && matches!(
                call.method.to_string().as_str(),
                "with_bg_hover"
                    | "with_bg_pressed"
                    | "with_hover"
                    | "with_active"
                    | "approach"
                    | "set_caret_blink"
                    | "set_control_cursor_policy"
            )
        {
            self.report(
                call.method.span(),
                "use tessera_design::interaction for feedback, motion and control cursors",
            );
        }
        visit::visit_expr_method_call(self, call);
    }

    fn visit_expr_field(&mut self, field: &'ast ExprField) {
        if !self.design
            && let Member::Named(id) = &field.member
            && (id == "hover_t" || id == "active_t")
        {
            self.report(
                id.span(),
                "consume Portico feedback through interaction::Progress",
            );
        }
        visit::visit_expr_field(self, field);
    }

    fn visit_path(&mut self, path: &'ast Path) {
        let mut parts = path.segments.iter().rev();
        if let (Some(value), Some(ty)) = (parts.next(), parts.next())
            && value.ident == "Pointer"
            && (ty.ident == "CursorShape"
                || ty.ident == "Shape"
                || (ty.ident == "CursorHint"
                    && !(self.design && self.path.ends_with("/interaction.rs"))))
        {
            self.report(
                value.ident.span(),
                "let Portico choose the control cursor or use CursorShape::Link for a link",
            );
        }
        visit::visit_path(self, path);
    }

    fn visit_expr_call(&mut self, call: &'ast ExprCall) {
        // Ink can display user-provided RGBA content with a fixed alpha.
        if !(self.design && self.path.ends_with("/colors.rs"))
            && let Expr::Path(function) = &*call.func
        {
            let mut parts = function.path.segments.iter().rev();
            if let (Some(method), Some(ty)) = (parts.next(), parts.next())
                && ty.ident == "Color"
                && matches!(
                    method.ident.to_string().as_str(),
                    "rgba" | "rgb" | "from_raw" | "from_rgba"
                )
                && call
                    .args
                    .iter()
                    .take(3)
                    .any(|arg| matches!(arg, Expr::Lit(_)))
            {
                self.report(
                    method.ident.span(),
                    "define product colours in tessera-design/src/colors.rs",
                );
            }
        }
        visit::visit_expr_call(self, call);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_local_feedback_and_hands_but_allows_content_and_tests() {
        let file = syn::parse_file(
            r#"
            fn render() {
                let _ = portico_ui::Color::rgba(255, 255, 255, 4);
                let _ = style.with_bg_hover(x).with_bg_pressed(y);
                let _ = response.hover_t;
                let _ = Shape::Pointer;
                let _ = portico_ui::CursorHint::Pointer;
                let _ = frame.approach("row", 1., 17.);
                frame.set_control_cursor_policy(CursorPolicy::Auto);
                let _ = CursorShape::Link;
                let _ = Color::rgba(data[0], data[1], data[2], 120);
                // Shape::Pointer
                let _ = ".with_hover(x)";
            }
            #[cfg(test)] mod tests { fn test() { theme.with_active(y); } }
            #[test] fn test() { style.with_bg_hover(x); }
        "#,
        )
        .unwrap();
        let mut errors = BTreeSet::new();
        Policy {
            path: "sample.rs",
            design: false,
            errors: &mut errors,
        }
        .visit_file(&file);
        assert_eq!(errors.len(), 8, "{errors:?}");
        assert!(errors.iter().any(|e| e.starts_with("sample.rs:3:")));
    }
}
