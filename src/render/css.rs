//! Pure CSS emission for SSR blog pages.
//!
//! Translates validated `EmbedAppearance` tokens into `--statesu-internal-*`
//! custom properties and a clean, responsive base stylesheet. Mirrors the
//! variable precedence contract in `web/src/embed/appearance.js`:
//!   1. Host stylesheet overrides (`--statesu-*`, loaded after this `<style>`)
//!   2. Saved appearance tokens (`--statesu-internal-*`)
//!   3. Built-in defaults

use std::fmt::Write as _;

use crate::blog::appearance::{EmbedAppearance, ImageAlign, LinkDecoration, MarkdownGroup};

/// Builds the complete inline `<style>` body for an SSR page. Every emitted
/// token originates from the validated `EmbedAppearance` struct; no raw user
/// CSS ever enters this output.
pub fn page_stylesheet(appearance: Option<&EmbedAppearance>) -> String {
    let mut css = String::with_capacity(BASE_STYLESHEET.len() + 512);
    if let Some(app) = appearance {
        let vars = appearance_custom_properties(app);
        if !vars.is_empty() {
            css.push_str(":root {\n");
            css.push_str(&vars);
            css.push_str("}\n");
        }
    }
    css.push_str(BASE_STYLESHEET);
    if appearance
        .and_then(|app| app.markdown.as_ref())
        .and_then(|md| md.image_width)
        .is_some()
    {
        css.push_str(
            ".statesu-body img { width: var(--statesu-image-width, var(--statesu-internal-image-width)); }\n",
        );
    }
    css
}

/// Maps validated appearance tokens into `--statesu-internal-*` declarations.
fn appearance_custom_properties(appearance: &EmbedAppearance) -> String {
    let mut out = String::new();
    if let Some(colors) = &appearance.colors {
        push_var(&mut out, "text", colors.text.as_deref());
        push_var(&mut out, "background", colors.background.as_deref());
        push_var(&mut out, "link", colors.link.as_deref());
        push_var(&mut out, "muted", colors.muted.as_deref());
        push_var(&mut out, "border-color", colors.border.as_deref());
    }
    if let Some(typography) = &appearance.typography {
        if let Some(v) = typography.body_size {
            let _ = writeln!(
                out,
                "  --statesu-internal-body-size: {}rem;",
                percent_ratio(v)
            );
        }
        if let Some(v) = typography.heading_scale {
            let _ = writeln!(
                out,
                "  --statesu-internal-heading-scale: {};",
                percent_ratio(v)
            );
        }
        if let Some(v) = typography.line_height {
            let _ = writeln!(
                out,
                "  --statesu-internal-line-height: {};",
                percent_ratio(v)
            );
        }
    }
    if let Some(layout) = &appearance.layout {
        push_px(&mut out, "max-width", layout.max_width);
        push_px(&mut out, "padding", layout.padding);
        push_px(&mut out, "spacing", layout.spacing);
    }
    if let Some(decoration) = &appearance.decoration {
        push_px_u8(&mut out, "border-width", decoration.border_width);
        push_px_u8(&mut out, "corner-radius", decoration.corner_radius);
    }
    if let Some(md) = &appearance.markdown {
        emit_markdown_vars(&mut out, md);
    }
    out
}

fn emit_markdown_vars(out: &mut String, md: &MarkdownGroup) {
    for (name, value) in [
        ("code-color", md.code_color.as_deref()),
        ("code-background", md.code_background.as_deref()),
        ("code-border-color", md.code_border_color.as_deref()),
        ("inline-code-color", md.inline_code_color.as_deref()),
        (
            "inline-code-background",
            md.inline_code_background.as_deref(),
        ),
        (
            "inline-code-border-color",
            md.inline_code_border_color.as_deref(),
        ),
        ("quote-color", md.quote_color.as_deref()),
        ("quote-background", md.quote_background.as_deref()),
        ("quote-border-color", md.quote_border_color.as_deref()),
        (
            "table-header-background",
            md.table_header_background.as_deref(),
        ),
        ("table-header-color", md.table_header_color.as_deref()),
        ("table-border-color", md.table_border_color.as_deref()),
        (
            "table-stripe-background",
            md.table_stripe_background.as_deref(),
        ),
        ("rule-color", md.rule_color.as_deref()),
        ("link-hover-color", md.link_hover_color.as_deref()),
    ] {
        push_var(out, name, value);
    }

    for (name, value) in [
        ("paragraph-spacing", md.paragraph_spacing),
        ("heading-spacing", md.heading_spacing),
        ("list-indent", md.list_indent),
        ("list-spacing", md.list_spacing),
        ("code-padding", md.code_padding),
        ("code-size", md.code_size),
        ("inline-code-size", md.inline_code_size),
        ("inline-code-padding", md.inline_code_padding),
        ("quote-padding", md.quote_padding),
        ("table-cell-padding", md.table_cell_padding),
        ("image-spacing", md.image_spacing),
        ("h1-size", md.h1_size),
        ("h2-size", md.h2_size),
        ("h3-size", md.h3_size),
        ("h4-size", md.h4_size),
        ("h5-size", md.h5_size),
        ("h6-size", md.h6_size),
        ("h1-spacing", md.h1_spacing),
        ("h2-spacing", md.h2_spacing),
        ("h3-spacing", md.h3_spacing),
        ("h4-spacing", md.h4_spacing),
        ("h5-spacing", md.h5_spacing),
        ("h6-spacing", md.h6_spacing),
    ] {
        push_px(out, name, value);
    }

    for (name, value) in [
        ("h1-weight", md.h1_weight),
        ("h2-weight", md.h2_weight),
        ("h3-weight", md.h3_weight),
        ("h4-weight", md.h4_weight),
        ("h5-weight", md.h5_weight),
        ("h6-weight", md.h6_weight),
    ] {
        if let Some(w) = value {
            let _ = writeln!(out, "  --statesu-internal-{name}: {w};");
        }
    }

    for (name, value) in [
        ("quote-border-width", md.quote_border_width),
        ("rule-width", md.rule_width),
        ("image-radius", md.image_radius),
        ("code-border-width", md.code_border_width),
        ("code-radius", md.code_radius),
        ("inline-code-border-width", md.inline_code_border_width),
        ("inline-code-radius", md.inline_code_radius),
    ] {
        push_px_u8(out, name, value);
    }

    if let Some(width) = md.image_width {
        let _ = writeln!(out, "  --statesu-internal-image-width: {width}%;");
    }
    if let Some(dec) = &md.link_decoration {
        push_var(out, "link-decoration", Some(link_decoration_str(dec)));
    }
    if let Some(dec) = &md.link_hover_decoration {
        push_var(out, "link-hover-decoration", Some(link_decoration_str(dec)));
    }
    if let Some(align) = &md.image_align {
        let (left, right) = match align {
            ImageAlign::Left => ("0", "auto"),
            ImageAlign::Center => ("auto", "auto"),
            ImageAlign::Right => ("auto", "0"),
        };
        push_var(out, "image-margin-left", Some(left));
        push_var(out, "image-margin-right", Some(right));
    }
}

fn link_decoration_str(value: &LinkDecoration) -> &'static str {
    match value {
        LinkDecoration::Underline => "underline",
        LinkDecoration::None => "none",
    }
}

fn push_var(out: &mut String, name: &str, value: Option<&str>) {
    if let Some(v) = value {
        let _ = writeln!(out, "  --statesu-internal-{name}: {v};");
    }
}

fn push_px(out: &mut String, name: &str, value: Option<u16>) {
    if let Some(v) = value {
        let _ = writeln!(out, "  --statesu-internal-{name}: {v}px;");
    }
}

fn push_px_u8(out: &mut String, name: &str, value: Option<u8>) {
    if let Some(v) = value {
        let _ = writeln!(out, "  --statesu-internal-{name}: {v}px;");
    }
}

fn percent_ratio(value: u16) -> String {
    let whole = value / 100;
    let frac = value % 100;
    if frac == 0 {
        whole.to_string()
    } else if frac.is_multiple_of(10) {
        format!("{whole}.{}", frac / 10)
    } else {
        format!("{whole}.{frac:02}")
    }
}

const BASE_STYLESHEET: &str = r#"*, *::before, *::after { box-sizing: border-box; }
html { color-scheme: light dark; }
body {
  margin: 0;
  color: var(--statesu-text-color, var(--statesu-internal-text, #18181b));
  background-color: var(--statesu-background-color, var(--statesu-internal-background, #ffffff));
  font-family: var(--statesu-font-family, system-ui, -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, sans-serif);
  font-size: var(--statesu-body-size, var(--statesu-internal-body-size, 1rem));
  line-height: var(--statesu-line-height, var(--statesu-internal-line-height, 1.65));
  -webkit-font-smoothing: antialiased;
}
.statesu-shell {
  max-width: var(--statesu-max-width, var(--statesu-internal-max-width, 720px));
  margin: 0 auto;
  padding: var(--statesu-padding, var(--statesu-internal-padding, 2rem 1.25rem 4rem));
}
.statesu-header {
  display: flex;
  flex-wrap: wrap;
  align-items: baseline;
  justify-content: space-between;
  gap: 0.75rem 1.5rem;
  padding-bottom: 1.25rem;
  margin-bottom: 2rem;
  border-bottom: 1px solid var(--statesu-border-color, var(--statesu-internal-border-color, rgba(0, 0, 0, .12)));
}
.statesu-site-title {
  font-weight: 600;
  text-decoration: none;
  color: inherit;
}
.statesu-nav { display: flex; flex-wrap: wrap; gap: 1rem; }
.statesu-nav a {
  color: var(--statesu-muted-color, var(--statesu-internal-muted, inherit));
  text-decoration: none;
  opacity: 0.85;
}
.statesu-nav a:hover { opacity: 1; text-decoration: underline; }
.statesu-page {
  border-width: var(--statesu-border-width, var(--statesu-internal-border-width, 0));
  border-style: solid;
  border-color: var(--statesu-border-color, var(--statesu-internal-border-color, rgba(0, 0, 0, .15)));
  border-radius: var(--statesu-corner-radius, var(--statesu-internal-corner-radius, 0));
}
.statesu-post-list { list-style: none; padding: 0; margin: 0; }
.statesu-post-item {
  padding-block: 1.25rem;
  border-bottom: 1px solid var(--statesu-border-color, var(--statesu-internal-border-color, rgba(0, 0, 0, .1)));
}
.statesu-post-item:first-child { padding-top: 0; }
.statesu-post-item:last-child { border-bottom: 0; }
.statesu-post-item h2 { margin: 0 0 0.35rem; font-size: 1.25rem; }
.statesu-post-item h2 a { color: inherit; text-decoration: none; }
.statesu-post-item h2 a:hover { text-decoration: underline; }
.statesu-meta {
  display: block;
  font-size: 0.875rem;
  color: var(--statesu-muted-color, var(--statesu-internal-muted, currentColor));
  opacity: 0.72;
  margin-bottom: 0.5rem;
}
.statesu-excerpt { margin: 0.35rem 0 0; opacity: 0.9; }
.statesu-title {
  margin: 0 0 var(--statesu-spacing, var(--statesu-internal-spacing, 0.5rem));
  font-size: var(--statesu-heading-size, calc(1.85em * var(--statesu-heading-scale, var(--statesu-internal-heading-scale, 1))));
  line-height: 1.2;
}
.statesu-body { margin-top: 1.75rem; }
.statesu-body p { margin-block: var(--statesu-paragraph-spacing, var(--statesu-internal-paragraph-spacing, var(--statesu-spacing, var(--statesu-internal-spacing, 1em)))); }
.statesu-body :is(ul, ol) { padding-inline-start: var(--statesu-list-indent, var(--statesu-internal-list-indent, 1.5rem)); margin-block: var(--statesu-spacing, var(--statesu-internal-spacing, 1em)); }
.statesu-body li { margin-block: var(--statesu-list-spacing, var(--statesu-internal-list-spacing, 0.25em)); }
.statesu-body a:any-link {
  color: var(--statesu-link-color, var(--statesu-internal-link, #2563eb));
  text-decoration: var(--statesu-link-decoration, var(--statesu-internal-link-decoration, underline));
}
.statesu-body a:any-link:is(:hover, :focus-visible) {
  color: var(--statesu-link-hover-color, var(--statesu-internal-link-hover-color, var(--statesu-link-color, var(--statesu-internal-link, #1d4ed8))));
  text-decoration: var(--statesu-link-hover-decoration, var(--statesu-internal-link-hover-decoration, underline));
}
.statesu-body pre {
  overflow-x: auto;
  color: var(--statesu-code-color, var(--statesu-internal-code-color, inherit));
  background: var(--statesu-code-background, var(--statesu-internal-code-background, rgba(127, 127, 127, .08)));
  padding: var(--statesu-code-padding, var(--statesu-internal-code-padding, 1rem));
  font-size: var(--statesu-code-size, var(--statesu-internal-code-size, 0.9em));
  border: var(--statesu-code-border-width, var(--statesu-internal-code-border-width, 0)) solid var(--statesu-code-border-color, var(--statesu-internal-code-border-color, currentColor));
  border-radius: var(--statesu-code-radius, var(--statesu-internal-code-radius, 6px));
}
.statesu-body :not(pre) > code {
  color: var(--statesu-inline-code-color, var(--statesu-internal-inline-code-color, inherit));
  background: var(--statesu-inline-code-background, var(--statesu-internal-inline-code-background, rgba(127, 127, 127, .12)));
  font-size: var(--statesu-inline-code-size, var(--statesu-internal-inline-code-size, 0.9em));
  padding: var(--statesu-inline-code-padding, var(--statesu-internal-inline-code-padding, 0.15em 0.35em));
  border-radius: var(--statesu-inline-code-radius, var(--statesu-internal-inline-code-radius, 4px));
  border: var(--statesu-inline-code-border-width, var(--statesu-internal-inline-code-border-width, 0)) solid var(--statesu-inline-code-border-color, var(--statesu-internal-inline-code-border-color, currentColor));
}
.statesu-body blockquote {
  margin-inline: 0;
  color: var(--statesu-quote-color, var(--statesu-internal-quote-color, inherit));
  background: var(--statesu-quote-background, var(--statesu-internal-quote-background, transparent));
  border-inline-start: var(--statesu-quote-border-width, var(--statesu-internal-quote-border-width, 3px)) solid var(--statesu-quote-border-color, var(--statesu-internal-quote-border-color, rgba(127, 127, 127, .35)));
  padding: var(--statesu-quote-padding, var(--statesu-internal-quote-padding, 0.25rem 0 0.25rem 1rem));
}
.statesu-body table { display: block; max-width: 100%; overflow-x: auto; border-collapse: collapse; margin-block: 1.25em; }
.statesu-body :is(th, td) {
  padding: var(--statesu-table-cell-padding, var(--statesu-internal-table-cell-padding, 0.5rem 0.75rem));
  border: 1px solid var(--statesu-table-border-color, var(--statesu-internal-table-border-color, rgba(127, 127, 127, .25)));
}
.statesu-body th {
  color: var(--statesu-table-header-color, var(--statesu-internal-table-header-color, inherit));
  background: var(--statesu-table-header-background, var(--statesu-internal-table-header-background, rgba(127, 127, 127, .06)));
}
.statesu-body tbody tr:nth-child(even) { background: var(--statesu-table-stripe-background, var(--statesu-internal-table-stripe-background, transparent)); }
.statesu-body img {
  max-width: 100%;
  height: auto;
  display: block;
  margin-block: var(--statesu-image-spacing, var(--statesu-internal-image-spacing, 1.25em));
  margin-left: var(--statesu-image-margin-left, var(--statesu-internal-image-margin-left, auto));
  margin-right: var(--statesu-image-margin-right, var(--statesu-internal-image-margin-right, auto));
  border-radius: var(--statesu-image-radius, var(--statesu-internal-image-radius, 0));
}
.statesu-body img:where(:not([width])) {
  width: var(--statesu-image-width, var(--statesu-internal-image-width, auto));
}
.statesu-body hr {
  border: 0;
  border-top: var(--statesu-rule-width, var(--statesu-internal-rule-width, 1px)) solid var(--statesu-rule-color, var(--statesu-internal-rule-color, rgba(127, 127, 127, .25)));
  margin-block: 2rem;
}
.statesu-body h1 { font-size: var(--statesu-heading-size, var(--statesu-h1-size, var(--statesu-internal-h1-size, calc(2em * var(--statesu-heading-scale, var(--statesu-internal-heading-scale, 1)))))); font-weight: var(--statesu-h1-weight, var(--statesu-internal-h1-weight, 700)); margin-block: var(--statesu-h1-spacing, var(--statesu-internal-h1-spacing, var(--statesu-heading-spacing, var(--statesu-internal-heading-spacing, 1.4em 0.6em)))); }
.statesu-body h2 { font-size: var(--statesu-heading-size, var(--statesu-h2-size, var(--statesu-internal-h2-size, calc(1.5em * var(--statesu-heading-scale, var(--statesu-internal-heading-scale, 1)))))); font-weight: var(--statesu-h2-weight, var(--statesu-internal-h2-weight, 700)); margin-block: var(--statesu-h2-spacing, var(--statesu-internal-h2-spacing, var(--statesu-heading-spacing, var(--statesu-internal-heading-spacing, 1.4em 0.6em)))); }
.statesu-body h3 { font-size: var(--statesu-heading-size, var(--statesu-h3-size, var(--statesu-internal-h3-size, calc(1.17em * var(--statesu-heading-scale, var(--statesu-internal-heading-scale, 1)))))); font-weight: var(--statesu-h3-weight, var(--statesu-internal-h3-weight, 700)); margin-block: var(--statesu-h3-spacing, var(--statesu-internal-h3-spacing, var(--statesu-heading-spacing, var(--statesu-internal-heading-spacing, 1.2em 0.5em)))); }
.statesu-body h4 { font-size: var(--statesu-heading-size, var(--statesu-h4-size, var(--statesu-internal-h4-size, calc(1em * var(--statesu-heading-scale, var(--statesu-internal-heading-scale, 1)))))); font-weight: var(--statesu-h4-weight, var(--statesu-internal-h4-weight, 700)); margin-block: var(--statesu-h4-spacing, var(--statesu-internal-h4-spacing, var(--statesu-heading-spacing, var(--statesu-internal-heading-spacing, 1.1em 0.4em)))); }
.statesu-body h5 { font-size: var(--statesu-heading-size, var(--statesu-h5-size, var(--statesu-internal-h5-size, calc(0.83em * var(--statesu-heading-scale, var(--statesu-internal-heading-scale, 1)))))); font-weight: var(--statesu-h5-weight, var(--statesu-internal-h5-weight, 700)); margin-block: var(--statesu-h5-spacing, var(--statesu-internal-h5-spacing, var(--statesu-heading-spacing, var(--statesu-internal-heading-spacing, 1em 0.4em)))); }
.statesu-body h6 { font-size: var(--statesu-heading-size, var(--statesu-h6-size, var(--statesu-internal-h6-size, calc(0.67em * var(--statesu-heading-scale, var(--statesu-internal-heading-scale, 1)))))); font-weight: var(--statesu-h6-weight, var(--statesu-internal-h6-weight, 700)); margin-block: var(--statesu-h6-spacing, var(--statesu-internal-h6-spacing, var(--statesu-heading-spacing, var(--statesu-internal-heading-spacing, 1em 0.4em)))); }
.statesu-footer { margin-top: 3rem; padding-top: 1.25rem; border-top: 1px solid var(--statesu-border-color, var(--statesu-internal-border-color, rgba(0, 0, 0, .12))); font-size: 0.9rem; }
.statesu-footer a { color: inherit; }
@media (prefers-color-scheme: dark) {
  body {
    color: var(--statesu-text-color, var(--statesu-internal-text, #f4f4f5));
    background-color: var(--statesu-background-color, var(--statesu-internal-background, #09090b));
  }
  .statesu-body a:any-link {
    color: var(--statesu-link-color, var(--statesu-internal-link, #60a5fa));
  }
}
"#;

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn emits_internal_custom_properties_for_saved_appearance() {
        let mut app: EmbedAppearance = serde_json::from_value(json!({
            "version": 1,
            "colors": { "text": "#112233", "link": "#7c3aed" },
            "typography": { "body_size": 110, "line_height": 175 },
            "layout": { "max_width": 680 },
            "markdown": { "image_align": "left", "h2_weight": 600 }
        }))
        .unwrap();
        app.validate().unwrap();
        let css = page_stylesheet(Some(&app));
        assert!(css.contains("--statesu-internal-text: #112233;"));
        assert!(css.contains("--statesu-internal-body-size: 1.1rem;"));
        assert!(css.contains("--statesu-internal-line-height: 1.75;"));
        assert!(css.contains("--statesu-internal-max-width: 680px;"));
        assert!(css.contains("--statesu-internal-image-margin-left: 0;"));
        assert!(css.contains("--statesu-internal-image-margin-right: auto;"));
        assert!(css.contains("--statesu-internal-h2-weight: 600;"));
        // Without an explicit image_width override, pinned <img width="N"> gets
        // no CSS width declaration so the browser honors the HTML width hint.
        assert!(css.contains(
            ".statesu-body img:where(:not([width])) {\n  width: var(--statesu-image-width, var(--statesu-internal-image-width, auto));\n}"
        ));
        assert!(!css.contains(
            ".statesu-body img { width: var(--statesu-image-width, var(--statesu-internal-image-width)); }"
        ));

        // Explicit appearance image_width emits an override rule for all images.
        let mut with_width: EmbedAppearance = serde_json::from_value(json!({
            "version": 1,
            "markdown": { "image_width": 60 }
        }))
        .unwrap();
        with_width.validate().unwrap();
        let override_css = page_stylesheet(Some(&with_width));
        assert!(override_css.contains("--statesu-internal-image-width: 60%;"));
        assert!(override_css.contains(
            ".statesu-body img { width: var(--statesu-image-width, var(--statesu-internal-image-width)); }"
        ));
    }
}
