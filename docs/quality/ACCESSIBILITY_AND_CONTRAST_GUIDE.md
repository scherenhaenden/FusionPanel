# FusionPanel Accessibility & Contrast Guide (WCAG 2.1 AA)

## 1. Purpose & Compliance Baseline

FusionPanel's SvelteKit web console must meet **WCAG 2.1 Level AA** across all administrative, reseller, and tenant workflows. Accessibility is treated as a release-blocking quality gate alongside functional E2E tests and Rust workspace verification.

---

## 2. Core WCAG 2.1 AA Requirements for FusionPanel

1. **Perceivable:**
   - All non-text controls (icon-only action buttons, status badges, terminal toggles, chart legends) must have descriptive `aria-label` or visually hidden text (`sr-only`), and decorative icons (`lucide-svelte`) must use `aria-hidden="true"`.
   - Status and telemetry must never rely on color alone (e.g., pair green/amber/red node health dots with explicit text labels or distinct icons like `Healthy`, `Degraded`, `Offline`).
   - Text must remain readable and layouts must reflow cleanly without horizontal overflow at **200% browser zoom** and **320px** mobile viewport width.
2. **Operable:**
   - Every interactive workflow (navigation, modal dialogs, table sorting/filtering, backup/restore wizards, web SSH/terminal focus escape) must be **100% keyboard-operable** (`Tab`, `Shift+Tab`, `Enter`, `Space`, `Escape`, arrow keys for menus/tabs).
   - Modals and slide-over drawers must trap focus while open and restore focus to the triggering element on close.
   - Skip-to-main-content link must be the first focusable element on every page.
3. **Understandable:**
   - Every form input (`input`, `select`, `textarea`) must have a programmatic `<label for="...">` or `aria-labelledby`, clear validation error messages linked via `aria-describedby`, and `aria-invalid="true"` on error states.
   - Destructive actions (delete site, revoke token, cutover/rollback) must present explicit confirmation dialogs with clear action verbs.
4. **Robust:**
   - Use semantic HTML landmarks (`<header>`, `<nav>`, `<main>`, `<footer>`), proper heading hierarchy (`h1` → `h2` → `h3` without skipped levels), and valid ARIA roles/states (`aria-expanded`, `aria-live="polite"` for async job/toast notifications).

---

## 3. Light & Black (`dark`) Theme Contrast Ratios

FusionPanel supports both **Light** (`body` default) and **Black / Dark** (`html.dark`) themes in `frontend/src/app.css`. Both themes must strictly satisfy WCAG 2.1 AA contrast thresholds:

| Element Category | WCAG 2.1 AA Minimum Ratio | FusionPanel Design Rule |
| --- | --- | --- |
| **Normal Text** (`< 18pt` / `< 14pt` bold) | **`>= 4.5:1`** | Body copy, table cells, form labels, helper text, and inline links against their immediate surface background |
| **Large Text** (`>= 18pt` or `>= 14pt` bold) | **`>= 3.0:1`** | Page headings (`h1`/`h2`), KPI metric readouts, and section banners |
| **UI Components & Graphical Objects** | **`>= 3.0:1`** | Input borders, toggle switches, checkboxes, focus rings, chart series lines, and active tab indicators |
| **Brand & Interactive Buttons** | **`>= 4.5:1`** (text on button) / **`>= 3.0:1`** (button vs. adjacent bg) | `--brand-primary` (`#2563eb`) with white (`#ffffff`) text achieves **~5.17:1**; hover/active states (`brightness(0.9)`) must maintain `>= 4.5:1` |

### Theme Token Guardrails
- **Light Theme:** Avoid muted gray text lighter than `#6b7280` (`gray-500`) on `#ffffff` or `#f3f4f6` (`gray-100`) surfaces; prefer `gray-700` (`#374151`) or `gray-900` (`#111827`) for primary/secondary text.
- **Black / Dark Theme (`html.dark`):** Avoid low-contrast dark gray text on `#111827` (`gray-900`) or `#000000` surfaces; use `gray-100` (`#f3f4f6`) for primary text and `gray-300` (`#d1d5db`) or lighter for secondary labels.
- **White-Label / Custom Brand Overrides:** When resellers customize `--brand-primary`, the UI configuration validator should warn or auto-adjust foreground text (`#ffffff` vs. `#111827`) to preserve `>= 4.5:1` button label contrast.

---

## 4. Focus-Visible Rules

Keyboard navigation depends on unmistakable focus indicators across both themes:

1. **Never Remove Outlines Globally:** `outline: none` is prohibited unless replaced by an equivalent or stronger `:focus-visible` indicator.
2. **Use `:focus-visible` (Not `:focus` Alone):** Mouse clicks should not leave persistent focus rings, while keyboard navigation must always trigger a high-contrast ring.
3. **Standard Ring Specification (aligned with `frontend/src/app.css`):**
   - Minimum **2px solid** outline with **2px–3px `outline-offset`** (e.g., `.brand-button:focus-visible { outline: 2px solid var(--brand-primary); outline-offset: 3px; }`).
   - Focus ring color against the surrounding surface must meet **`>= 3.0:1`** contrast in both Light and Black (`html.dark`) themes.
   - Scrollable tables, code/log viewers, and sidebar nav containers must ensure `overflow` clipping never hides the focus ring.

---

## 5. `@axe-core/playwright` Verification Policy

Automated accessibility auditing with **`@axe-core/playwright`** is mandatory for frontend UI changes and release qualification:

### Scope & Ruleset
- **Tag Standard:** Run AxeBuilder with `['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa']` on every core route (Login/Passkey, Dashboard, Sites/Domains, Databases, Backups, Nodes/Jobs, Security/Audit, Settings/Reseller).
- **Theme Matrix:** Every audited route must be scanned in **both Light mode and Black (`html.dark`) mode**.
- **Interactive States:** Scans must include open modals/drawers, form validation error states, and expanded dropdown/navigation menus—not only initial static page loads.

### Enforcement & Exceptions
- **Zero Critical/Serious Violations:** Any `critical` or `serious` Axe violation (especially `color-contrast`, `label`, `button-name`, `aria-required-attr`, or `focus-order-semantics`) **fails the CI/release gate**.
- **Exceptions Process:** Known false positives or third-party widget limitations (e.g., `@xterm/xterm` internal canvas layers) may only be excluded with a scoped `.exclude()` selector, a documented justification comment, and a tracked follow-up issue. Global rule disabling (`disableRules(['color-contrast'])`) is prohibited.
- **Manual Spot-Checks:** Automated `@axe-core/playwright` checks cover ~30%–50% of WCAG criteria; PRs introducing complex interactive widgets (drag-and-drop, custom comboboxes, live charts) must also include a brief keyboard-only navigation and screen-reader sanity check.
