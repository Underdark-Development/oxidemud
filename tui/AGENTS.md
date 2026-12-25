# Spade TUI — UI/UX Rules

Scoped rules for `tui/` (Spade). Loaded alongside the root `AGENTS.md`.

- **Reuse shared components:** Prefer `crate::components` (`Chip`, `Button`, `ButtonRow`, `Checkbox`, `Dialog`, `Modal`, `TextInput`, `TextEditorModal`, `RecordModal`, `Tabs`, `ContextMenu`, `DropdownList`, `DiffView`, `Table`, `Tree`, `TooltipPopup`, `HintBar`, `LogStream`) over bespoke inline widgets.
- **Pill chips over brackets:** Render inline tags, flags, and role badges as space-padded colored pill chips (never literal `[tag]` brackets), with contrasting backgrounds on selected rows (`BG_DARK` on `SURFACE`).
- **Preserve table cell colors on selection:** In `ratatui::widgets::Table`, apply selection `bg` via `Row::style(...)` and leave `row_highlight_style` empty so Ratatui does not overwrite per-cell foreground colors or chip backgrounds.
- **Full-width sparkline tracks:** Pre-fill the full bar row width with `BG_DARK` before rendering a `Sparkline`, and slice trailing history to `area.width` so graphs span the full pane width before scrolling.
- **Modal & dialog hygiene:** Always `Clear` + fill modal backdrops with `BG_DARK` (no bleed-through), keep horizontal padding between buttons and borders, and align multi-row action buttons in clean columns with a divider above the footer.
- **Net-zero dirty tracking:** Compare edits against a clean baseline so reverting a change clears the dirty flag and does not prompt to save.
- **Focusable panes only:** Read-only panes (e.g., `System Health`) must not participate in `Tab` focus cycling or steal focus on click.
- **Non-blocking text editing:** Global navigation shortcuts (F-keys, menu shortcuts) and mouse click-away must remain usable while editing inline text fields.
- **Tiny-viewport dialog safety:** Guard row writes against viewport bounds and use `saturating_sub` (never unchecked `inner.height - 1`) in dialogs and overlays.
- **Top-level-only array matching:** In `dynamic_form.rs`, match `"slot"` as an array only at the top level (`field_name.trim() == "slot"`) so nested `equipment.slot` stays editable as a string.
- **Async & terminal lifecycle hygiene:** Keep the RAII `TerminalGuard` active for raw mode/mouse/alt-screen cleanup on panic; store `AbortHandle`s on `RpcClient` and abort them in `Drop`; bound WebSocket handshakes with a timeout.
