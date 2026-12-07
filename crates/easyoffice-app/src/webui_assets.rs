//! Embedded static WebUI assets served by `--serve` (`http_server.rs`).
//! A unit test verifies every `./*.js`, `./*.css`, and `./*.svg` referenced in `ui/index.html`
//! resolves through [`static_asset`] so `--serve` never drifts from `ui/index.html`.

const HTML_CT: &str = "text/html; charset=utf-8";
const CSS_CT: &str = "text/css; charset=utf-8";
const JS_CT: &str = "application/javascript; charset=utf-8";
const SVG_CT: &str = "image/svg+xml; charset=utf-8";
const WOFF2_CT: &str = "font/woff2";

macro_rules! ui_binary_table {
    ($ct:expr; $($file:literal),* $(,)?) => {
        &[
            $( (concat!("/", $file), $ct, include_bytes!(concat!("../ui/", $file)) as &[u8]), )*
        ]
    };
}

macro_rules! ui_js_table {
    ($($file:literal),* $(,)?) => {
        &[
            $( (concat!("/", $file), JS_CT, include_str!(concat!("../ui/", $file))), )*
        ]
    };
}

macro_rules! ui_css_table {
    ($($file:literal),* $(,)?) => {
        &[
            $( (concat!("/", $file), CSS_CT, include_str!(concat!("../ui/", $file))), )*
        ]
    };
}

const INDEX_HTML: &str = include_str!("../ui/index.html");
const FRAME_PROBE_HTML: &str = include_str!("../ui/frame-probe.html");
/// The equation page of the word processor window (PD-405), shown in a sandboxed frame under a policy of its own.
const MATH_EDITOR_HTML: &str = include_str!("../ui/math-editor.html");
const FAVICON_SVG: &str = include_str!("../ui/favicon.svg");

const CSS_ASSETS: &[(&str, &str, &str)] = ui_css_table![
    "base.css",
    "board.css",
    "content.css",
    "copilot.css",
    "home.css",
    "math-editor.css",
    "menu-bar.css",
    "shell.css",
    "styles.css",
    "tokens.css",
    "toolbar.css",
];

const JS_ASSETS: &[(&str, &str, &str)] = ui_js_table![
    "a11y-check-core.js",
    "a11y-check-doc.js",
    "a11y-check-slide.js",
    "a11y-check-ui.js",
    "app-palette.js",
    "app.js",
    "base-board-host.js",
    "base-cell-nav.js",
    "base-cell-select.js",
    "base-clipboard.js",
    "base-grid-size.js",
    "base-grid-window.js",
    "base-import.js",
    "base-model.js",
    "base-query-cache.js",
    "base-studio.js",
    "base-virtual.js",
    "board-router.js",
    "board-studio.js",
    "board-style-bar.js",
    "chart-kind-bubble.js",
    "chart-kind-combo.js",
    "chart-kind-doughnut.js",
    "chart-kind-radar.js",
    "chart-kind-stock.js",
    "color-picker.js",
    "command-history.js",
    "copilot-actions.js",
    "copilot-actuator.js",
    "copilot-agent-loop.js",
    "copilot-catalog.js",
    "copilot-composer-input.js",
    "copilot-context-compact.js",
    "copilot-cursor.js",
    "copilot-diff.js",
    "copilot-doc-html.js",
    "copilot-edit-mode.js",
    "copilot-ext-ops.js",
    "copilot-feedback.js",
    "copilot-ghost.js",
    "copilot-markdown.js",
    "copilot-model-ui.js",
    "copilot-perform-cite.js",
    "copilot-perform-ext.js",
    "copilot-perform-hwp.js",
    "copilot-perform-sheet.js",
    "copilot-perform-slide.js",
    "copilot-perform.js",
    "copilot-popup-menu.js",
    "copilot-preview.js",
    "copilot-real-doc.js",
    "copilot-real-ext.js",
    "copilot-real-sheet.js",
    "copilot-real-slide.js",
    "copilot-real-turn.js",
    "copilot-real.js",
    "copilot-session-anchor.js",
    "copilot-sheet-ops.js",
    "copilot-slide-read.js",
    "copilot-step-labels.js",
    "copilot-stream.js",
    "copilot-text.js",
    "copilot-thread-view.js",
    "copilot-timeline.js",
    "copilot-typing.js",
    "copilot-ui.js",
    "custom-select.js",
    "desktop-bridge.js",
    "doc-cite-format.js",
    "doc-cite-model.js",
    "doc-cite-ui.js",
    "doc-cite.js",
    "doc-clipboard-images.js",
    "doc-compare.js",
    "doc-design-ui.js",
    "doc-dialogs-ext.js",
    "doc-drop-cap.js",
    "doc-figures.js",
    "doc-font-defaults.js",
    "doc-font-dialog.js",
    "doc-font-styles.js",
    "doc-form-controls.js",
    "doc-format-tools.js",
    "doc-gen-list.js",
    "doc-hyphenation.js",
    "doc-image.js",
    "doc-ime.js",
    "doc-index.js",
    "doc-line-spacing.js",
    "doc-link.js",
    "doc-mailings-ui.js",
    "doc-mailmerge-data.js",
    "doc-math-convert.js",
    "doc-math-edit.js",
    "doc-notes-ui.js",
    "doc-notes.js",
    "doc-object-layer.js",
    "doc-open-type.js",
    "doc-options.js",
    "doc-page-frame.js",
    "doc-page-look.js",
    "doc-page-overlays.js",
    "doc-page-print.js",
    "doc-page-setup.js",
    "doc-pages-core.js",
    "doc-pages.js",
    "doc-para-border.js",
    "doc-paste-model.js",
    "doc-paste-sanitize.js",
    "doc-paste-special.js",
    "doc-paste.js",
    "doc-reading-mode.js",
    "doc-review-nav.js",
    "doc-review-pane-ui.js",
    "doc-runs-para.js",
    "doc-runs-ui.js",
    "doc-runs.js",
    "doc-status-text.js",
    "doc-styles.js",
    "doc-symbol-dialog.js",
    "doc-table-grid.js",
    "doc-table-runs.js",
    "doc-table-style.js",
    "doc-table-tab.js",
    "doc-table.js",
    "doc-templates.js",
    "doc-text-box-format.js",
    "doc-text-box.js",
    "doc-text-case.js",
    "doc-text-fx.js",
    "doc-toc.js",
    "doc-view-pages.js",
    "doc-word-blocks.js",
    "doc-word-columns.js",
    "doc-word-commands.js",
    "doc-word-count.js",
    "doc-word-fields.js",
    "doc-word-image.js",
    "doc-word-layout.js",
    "doc-word-math.js",
    "doc-word-model.js",
    "doc-word-tabs.js",
    "doc-wordart.js",
    "export-dialog.js",
    "file-open.js",
    "find-base.js",
    "find-core.js",
    "find-doc.js",
    "find-replace.js",
    "find-sheet.js",
    "frame-probe.js",
    "home-screen.js",
    "hwp-host.js",
    "hwp-print.js",
    "hwp-session.js",
    "icons.js",
    "ipc-transport.js",
    "layout-lint-ui.js",
    "math-editor.js",
    "menu-keyboard.js",
    "menu-kinds.js",
    "module-search.js",
    "native-menu-doc.js",
    "native-menu-hwp.js",
    "native-menu-sheet.js",
    "number-stepper.js",
    "office-password.js",
    "office-print.js",
    "office-props.js",
    "pages-commands.js",
    "pages-templates.js",
    "pages-thumbs.js",
    "pages-ui.js",
    "pdf-edit.js",
    "pii-dom-scrubber.js",
    "print-preview.js",
    "recent-documents-dialog.js",
    "ribbon-catalog.js",
    "ribbon-doc-effects.js",
    "ribbon-history.js",
    "save-payload-doc-meta.js",
    "save-payload-table.js",
    "save-payload.js",
    "sheet-a11y.js",
    "sheet-adv-filter.js",
    "sheet-analysis-ui.js",
    "sheet-bg-ui.js",
    "sheet-calc-options.js",
    "sheet-cell-edit.js",
    "sheet-cell-style-list.js",
    "sheet-cell-styles.js",
    "sheet-cell-write.js",
    "sheet-cf-bar-ui.js",
    "sheet-cf-presets.js",
    "sheet-cf-preview.js",
    "sheet-cf-quick-ui.js",
    "sheet-chart-data.js",
    "sheet-chart-format.js",
    "sheet-chart-svg.js",
    "sheet-chart-ui.js",
    "sheet-clear-ui.js",
    "sheet-clip-html.js",
    "sheet-clipboard.js",
    "sheet-col-fit.js",
    "sheet-color-ui.js",
    "sheet-consolidate-ui.js",
    "sheet-consolidate.js",
    "sheet-context-menu.js",
    "sheet-controller.js",
    "sheet-data-table-ui.js",
    "sheet-default-font.js",
    "sheet-delta.js",
    "sheet-dialog-kit.js",
    "sheet-dv-widgets.js",
    "sheet-edit-box.js",
    "sheet-equation-ui.js",
    "sheet-error-check.js",
    "sheet-fill-core.js",
    "sheet-fill-menu.js",
    "sheet-fill-series.js",
    "sheet-fill-ui.js",
    "sheet-filter-ui.js",
    "sheet-filter.js",
    "sheet-flash-fill.js",
    "sheet-forecast-ui.js",
    "sheet-format-painter.js",
    "sheet-format.js",
    "sheet-formula-bar.js",
    "sheet-formula-eval-ui.js",
    "sheet-formula-point.js",
    "sheet-formula-steps.js",
    "sheet-freeze.js",
    "sheet-goal-seek.js",
    "sheet-goto.js",
    "sheet-grid-layout-paint.js",
    "sheet-grid-selection.js",
    "sheet-grid-text.js",
    "sheet-grid.js",
    "sheet-hidden-rows.js",
    "sheet-history.js",
    "sheet-input.js",
    "sheet-layout-objects.js",
    "sheet-layout.js",
    "sheet-link-ui.js",
    "sheet-link.js",
    "sheet-look-ops.js",
    "sheet-look-ui.js",
    "sheet-look.js",
    "sheet-media-ui.js",
    "sheet-mouse.js",
    "sheet-multi-range.js",
    "sheet-names-ui.js",
    "sheet-names.js",
    "sheet-nav.js",
    "sheet-note-ui.js",
    "sheet-numfmt-display.js",
    "sheet-numfmt-ui.js",
    "sheet-numfmt.js",
    "sheet-object-arrange.js",
    "sheet-ops.js",
    "sheet-outline-ui.js",
    "sheet-outline.js",
    "sheet-page-print.js",
    "sheet-page.js",
    "sheet-paste-core.js",
    "sheet-paste-ui.js",
    "sheet-pick-list.js",
    "sheet-pivot-chart-ui.js",
    "sheet-pivot-model.js",
    "sheet-pivot-ops.js",
    "sheet-pivot-ui.js",
    "sheet-point-ui.js",
    "sheet-protect-ranges.js",
    "sheet-protect-ui.js",
    "sheet-protect.js",
    "sheet-ref-tokens.js",
    "sheet-refs.js",
    "sheet-remaining-ui.js",
    "sheet-row-fit.js",
    "sheet-row-height.js",
    "sheet-row-resize.js",
    "sheet-rules-ui.js",
    "sheet-rules.js",
    "sheet-scenario-ui.js",
    "sheet-select-pane.js",
    "sheet-selection-chrome.js",
    "sheet-shape-ui.js",
    "sheet-shortcuts.js",
    "sheet-size-dialogs.js",
    "sheet-slicer.js",
    "sheet-solver-ui.js",
    "sheet-sort-ui.js",
    "sheet-sort.js",
    "sheet-spark-paint.js",
    "sheet-spark-store.js",
    "sheet-spark-svg.js",
    "sheet-spark-ui.js",
    "sheet-special-cells.js",
    "sheet-spill.js",
    "sheet-store-scrub.js",
    "sheet-store.js",
    "sheet-structure.js",
    "sheet-subtotal-ui.js",
    "sheet-subtotal.js",
    "sheet-tab-menu.js",
    "sheet-tab-names.js",
    "sheet-tab-strip.js",
    "sheet-tab-ui.js",
    "sheet-table-bake.js",
    "sheet-table-dedupe.js",
    "sheet-table-gallery.js",
    "sheet-table-ops.js",
    "sheet-table-presets.js",
    "sheet-table-style-ui.js",
    "sheet-table-style.js",
    "sheet-table-totals.js",
    "sheet-table-ui.js",
    "sheet-tabs.js",
    "sheet-text-columns.js",
    "sheet-theme-ui.js",
    "sheet-trace-ui.js",
    "sheet-trace.js",
    "sheet-utils.js",
    "sheet-view-live.js",
    "sheet-view-options.js",
    "sheet-view-state.js",
    "sheet-view-ui.js",
    "sheet-watch.js",
    "sheet-whatif-engine.js",
    "sheet-zoom-selection.js",
    "shell-chrome.js",
    "slide-actions.js",
    "slide-anim-copy.js",
    "slide-anim-path.js",
    "slide-anim.js",
    "slide-canvas-controller.js",
    "slide-canvas.js",
    "slide-clipboard.js",
    "slide-colors.js",
    "slide-comments.js",
    "slide-compare.js",
    "slide-context-menu.js",
    "slide-crop.js",
    "slide-deck-lists.js",
    "slide-dialogs.js",
    "slide-ext.js",
    "slide-font-steps.js",
    "slide-font.js",
    "slide-format.js",
    "slide-fx.js",
    "slide-group.js",
    "slide-guides.js",
    "slide-handout.js",
    "slide-math.js",
    "slide-media.js",
    "slide-outline.js",
    "slide-overview.js",
    "slide-page.js",
    "slide-painter.js",
    "slide-parity-ui.js",
    "slide-preview.js",
    "slide-quick-styles.js",
    "slide-reading-view.js",
    "slide-rehearse.js",
    "slide-reset.js",
    "slide-section.js",
    "slide-select-objects.js",
    "slide-select-pane.js",
    "slide-show-anim.js",
    "slide-show-effects.js",
    "slide-show-setup.js",
    "slide-show-timing.js",
    "slide-shows.js",
    "slide-size.js",
    "slide-snap.js",
    "slide-stage-size.js",
    "slide-studio.js",
    "slide-svg.js",
    "slide-table-span.js",
    "slide-table.js",
    "slide-text-body.js",
    "slide-text-case.js",
    "slide-text-cols.js",
    "slide-textwarp-data.js",
    "slide-textwarp.js",
    "slide-themes.js",
    "slide-view-color.js",
    "slide-wordart.js",
    "split-compare.js",
    "text-case-core.js",
    "theme.js",
    "toolbar-scroll.js",
    "update-notice.js",
    "vendor/mathlive/mathlive.min.js",
    "window-bridge.js",
    "workspace-history.js",
    "workspace-panels.js",
    "workspace-scrub.js",
    "workspace-session-edit.js",
    "workspace-session.js",
    "workspace-tools.js",
    "zoom-range.js",
];

const BINARY_ASSETS: &[(&str, &str, &[u8])] = ui_binary_table![
    WOFF2_CT;
    "vendor/mathlive/fonts/KaTeX_AMS-Regular.woff2",
    "vendor/mathlive/fonts/KaTeX_Caligraphic-Bold.woff2",
    "vendor/mathlive/fonts/KaTeX_Caligraphic-Regular.woff2",
    "vendor/mathlive/fonts/KaTeX_Fraktur-Bold.woff2",
    "vendor/mathlive/fonts/KaTeX_Fraktur-Regular.woff2",
    "vendor/mathlive/fonts/KaTeX_Main-Bold.woff2",
    "vendor/mathlive/fonts/KaTeX_Main-BoldItalic.woff2",
    "vendor/mathlive/fonts/KaTeX_Main-Italic.woff2",
    "vendor/mathlive/fonts/KaTeX_Main-Regular.woff2",
    "vendor/mathlive/fonts/KaTeX_Math-BoldItalic.woff2",
    "vendor/mathlive/fonts/KaTeX_Math-Italic.woff2",
    "vendor/mathlive/fonts/KaTeX_SansSerif-Bold.woff2",
    "vendor/mathlive/fonts/KaTeX_SansSerif-Italic.woff2",
    "vendor/mathlive/fonts/KaTeX_SansSerif-Regular.woff2",
    "vendor/mathlive/fonts/KaTeX_Script-Regular.woff2",
    "vendor/mathlive/fonts/KaTeX_Size1-Regular.woff2",
    "vendor/mathlive/fonts/KaTeX_Size2-Regular.woff2",
    "vendor/mathlive/fonts/KaTeX_Size3-Regular.woff2",
    "vendor/mathlive/fonts/KaTeX_Size4-Regular.woff2",
    "vendor/mathlive/fonts/KaTeX_Typewriter-Regular.woff2",
];

/// Resolves a loopback `GET` route (`/` or `/filename.ext`) to `(content_type, body)`.
pub(crate) fn static_asset(route: &str) -> Option<(&'static str, &'static str)> {
    match route {
        "/" | "/index.html" => return Some((HTML_CT, INDEX_HTML)),
        "/frame-probe.html" => return Some((HTML_CT, FRAME_PROBE_HTML)),
        "/math-editor.html" => return Some((HTML_CT, MATH_EDITOR_HTML)),
        "/favicon.ico" | "/favicon.svg" => return Some((SVG_CT, FAVICON_SVG)),
        _ => {}
    }
    if let Ok(idx) = CSS_ASSETS.binary_search_by_key(&route, |&(p, _, _)| p) {
        let (_, ct, body) = CSS_ASSETS[idx];
        return Some((ct, body));
    }
    if let Ok(idx) = JS_ASSETS.binary_search_by_key(&route, |&(p, _, _)| p) {
        let (_, ct, body) = JS_ASSETS[idx];
        return Some((ct, body));
    }
    None
}

/// Resolves a loopback `GET` route for an embedded binary asset (such as bundled equation WOFF2 fonts).
pub(crate) fn static_binary_asset(route: &str) -> Option<(&'static str, &'static [u8])> {
    let idx = BINARY_ASSETS
        .binary_search_by_key(&route, |&(p, _, _)| p)
        .ok()?;
    let (_, ct, body) = BINARY_ASSETS[idx];
    Some((ct, body))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asset_tables_are_strictly_sorted_for_binary_search() {
        for pair in CSS_ASSETS.windows(2) {
            assert!(
                pair[0].0 < pair[1].0,
                "CSS_ASSETS out of order: {} >= {}",
                pair[0].0,
                pair[1].0
            );
        }
        for pair in JS_ASSETS.windows(2) {
            assert!(
                pair[0].0 < pair[1].0,
                "JS_ASSETS out of order: {} >= {}",
                pair[0].0,
                pair[1].0
            );
        }
        for pair in BINARY_ASSETS.windows(2) {
            assert!(
                pair[0].0 < pair[1].0,
                "BINARY_ASSETS out of order: {} >= {}",
                pair[0].0,
                pair[1].0
            );
        }
    }

    #[test]
    fn bundled_equation_katex_woff2_fonts_are_served_as_binary() {
        assert_eq!(BINARY_ASSETS.len(), 20);
        for &(route, expected_ct, expected_bytes) in BINARY_ASSETS {
            let (ct, bytes) = static_binary_asset(route).expect("font route is served");
            assert_eq!(ct, WOFF2_CT);
            assert_eq!(ct, expected_ct);
            assert_eq!(bytes.len(), expected_bytes.len());
            assert!(
                bytes.starts_with(b"wOF2"),
                "{route}: must be a valid WOFF2 binary"
            );
            assert!(static_asset(route).is_none());
        }
        assert!(static_binary_asset("/vendor/mathlive/PROVENANCE.json").is_none());
        assert!(static_binary_asset("/vendor/mathlive/LICENSE.txt").is_none());
        assert!(static_binary_asset("/vendor/mathlive/fonts/../PROVENANCE.json").is_none());
    }

    /// The equation dialog opens `math-editor.html` in a frame when it is first used (PD-405), and that page loads the vendored
    /// script by name. None of them is a `src` of `index.html`, so this test is what keeps `--serve` serving them. The size is
    /// the pinned one of `PROVENANCE.json`. The page has no inline script and no inline style (its policy allows the latter only
    /// for the library's own style sheet).
    #[test]
    fn the_equation_page_and_the_vendored_script_are_served() {
        let (content_type, body) =
            static_asset("/vendor/mathlive/mathlive.min.js").expect("the script is served");
        assert_eq!(content_type, JS_CT);
        assert_eq!(body.len(), 847_547);
        assert!(static_asset("/vendor/mathlive/PROVENANCE.json").is_none());
        let (content_type, page) = static_asset("/math-editor.html").expect("the page is served");
        assert_eq!(content_type, HTML_CT);
        for referenced in [
            "./vendor/mathlive/mathlive.min.js",
            "./math-editor.js",
            "./math-editor.css",
        ] {
            assert!(page.contains(referenced), "{referenced}");
            assert!(static_asset(&referenced[1..]).is_some(), "{referenced}");
        }
        assert!(
            !page.contains("<style") && !page.contains(" style=") && !page.contains("<script>")
        );
    }

    #[test]
    fn every_asset_referenced_by_index_html_is_served() {
        for needle in ["src=\"./", "href=\"./"] {
            let mut rest = INDEX_HTML;
            while let Some(pos) = rest.find(needle) {
                rest = &rest[pos + needle.len()..];
                let Some(end) = rest.find('"') else {
                    break;
                };
                let rel = &rest[..end];
                if rel.starts_with("hwp-studio/") {
                    continue;
                }
                let route = format!("/{rel}");
                assert!(
                    static_asset(&route).is_some(),
                    "ui/index.html references '{route}' which webui_assets::static_asset does not serve"
                );
            }
        }
    }
}
