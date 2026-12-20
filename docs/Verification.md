# Implementation and acceptance checks

Each section links the code for a build phase and the checks that exercise it. Use a fresh test directory and test credentials. Keep test data out of a real register.

## 1. Native shell and local storage

The [workspace](../Cargo.toml) targets Rust 2024. The [Tauri host](../desktop/src/main.rs) embeds [the compiled Leptos client](../ui/src/lib.rs). The [opening sequence](../db/src/lib.rs) takes an exclusive per-profile file lock. [SQLite](../db/src/storage.rs) uses WAL, full synchronization, transactional [migrations](../db/migrations/0001_register.sql), and foreign keys. Individual sales keep immutable price and currency snapshots. Catalog records can acquire additional fields with their own revisions.

- Run `cargo test -p pos-db --test storage`. Check migration replay, a persisted setting and rejection of an invalid employee reference.
- Build the client, then `cargo build -p universal-pos`. Launch on Windows with an empty test profile and verify the bundled window and the creation of `data/register.sqlite`.
- Try a second launch against the same data folder. Verify only one process can write to it.

## 2. Accounts and access

[Shared permissions](../shared/src/access.rs) are checked in the [native session](../db/src/auth.rs) for each request. Only a successful credential check starts a session. The register hashes each four-digit PIN with Argon2id and an independent random salt. Failure counts persist across restarts. Limits use basis points, base-currency minor units and whole void counts.

- Run `cargo test -p pos-db --test access`. Verify single-owner initialization, the exclusive lock, the absence of secrets from the audit view, five failed attempts and blocked actions by a restricted user.
- In Users, save a role with only selling enabled, assign a new user and sign in as them. Try opening settings, editing prices and giving a discount. Verify automatic sign-in after the fourth digit and unlock with the same PIN. Check that disabled users and private photos stay off the sign-in screen.
- Test an older account with and without an unlock PIN. Verify the existing password still works until you set a replacement PIN in Users & roles.

## 3. Languages and layout

The [English](../i18n/en.json) and [Arabic](../i18n/ar.json) catalogs ship with [number, date, direction and currency helpers](../i18n/src/lib.rs). WebView2 shapes the bundled Noto Sans Arabic font. The document direction controls layout, while mixed values use directional isolation. An administrator can override labels or create another language without rebuilding.

- Run `cargo test -p pos-i18n` for catalog parity, overrides, number grouping and mixed text.
- In a fresh profile switch the wizard to Arabic, create the owner, lock, unlock by PIN and return to English. Verify the reversed navigation and controls. Test a new RTL language in Settings.

## 4. Catalog and settings

- Run `node scripts/management.mjs` to switch between Restaurant and Retail, check cashier sign-in by photo, sell an item and confirm the floor plan survives the switch. In a new Retail register, verify setup skips the table field and reports omit order types. Try switching modes while an order is held.

[Catalog edits](../db/src/catalog.rs) and [validation](../db/src/catalog/validate.rs) run in the same transaction as the audit entry. Currency amounts are minor units. An exchange rate is the number of target units for one base unit, stored to six decimals. The [photo decoder](../db/src/photos.rs) accepts JPEG, PNG and WebP up to 8 MiB and 24 MP and saves fresh JPEGs up to 1,600 pixels with 300-pixel thumbnails.

- Run `cargo test -p pos-db --test catalog` and `cargo test -p pos-core`. Check invalid content, path handling, stale edits, currency history and rounding.
- Use [Catalog](../ui/src/catalog.rs) to add an item with two names and a photo. Test file picker, Explorer drop, camera with permission, barcode lookup, archive and reactivation.
- In [Settings](../ui/src/settings.rs) add a currency, tax, discount, method, translated label and business logo. Verify saved data on restart. In [Users](../ui/src/access.rs) change a role, then inspect Audit log.

## 5. Floor plan and service types

[Floor layout](../ui/src/floor.rs) uses logical coordinates from 0 to 1,000 for each axis. [Pointer handling](../ui/public/floor.js) maps touch and mouse drags relative to available space. Cashiers use a group's primary table. Its capacity includes its attached tables. Two built-in service types can be renamed and disabled. Additional types use the table or counter workflow.

- Add two tables, drag one and reopen the plan. Group one under the other, check seat totals, then unlink it.
- Disable an area and create a custom order type. Try disabling or grouping an occupied table. The [catalog rules](../db/src/catalog/validate.rs) should reject changes that would orphan an order.

## 6. Selling, transfers and receipts

[Checkout](../db/src/orders.rs) recalculates each item and tax in Rust, checks permissions, updates stock, saves tenders and audits the result in one transaction. The native service reserves tracked inventory on hold or send. Reopening an order uses the saved snapshot, and only added quantities reduce stock. Voids release reserved stock. A full refund optionally restocks. [Transfers](../db/src/orders/transfer.rs) keep the original amounts and [allocate tax and discounts](../core/src/sale.rs) to the last minor unit when moving part of a line. After splitting or merging, add more items as separate lines.

- Run `cargo test -p pos-db --test orders`, `cargo test -p pos-core`, then [the WebView2 journey](../scripts/e2e.mjs) with `node scripts/e2e.mjs`. Check stock after failed or retried payments, change, paid-table release, held orders, both transfer directions, split and merged totals, permission limits and the reopened database.
- Test [the register](../ui/src/pos.rs) with a scanner ending in Enter, different order types and a kitchen ticket. Verify English, Arabic and bilingual [receipts](../ui/src/receipts.rs) and open the exported PDF.
- In [printer tests](../desktop/src/output.rs) check the raster command sizes. For device acceptance use a Windows USB queue that supports RAW printing or a local ESC/POS test printer on TCP 9100. Check 58 and 80 mm widths, Arabic joining, logo, feed and cut.

## 7. Staff and payroll

[Employee, shift and attendance commands](../db/src/hr.rs) use the Windows local time zone. Completed shifts count on their clock-in day. [Payroll](../core/src/payroll.rs) uses each day's effective rate, the scheduled duration or standard day, and the configured overtime percentage. Monthly salaries use actual calendar days. Absence and lateness are shown separately. Deductions, bonuses and commissions are explicit dated entries. A reason is mandatory for each time correction and reward.

- Run `cargo test -p pos-db --test hr` and `cargo test -p pos-core`. Check leap month rounding, effective dates, clock overlap, absence, overtime and the correction log.
- In [Employees](../ui/src/hr.rs) add a profile and effective salary. Schedule a shift, clock in and out, correct a missed shift and record a commission. Verify the period totals and both CSV and PDF outputs.

## 8. Dashboard and reports

[The report service](../db/src/reports.rs) reads complete orders in batches and keeps currencies separate. Refunds reduce sales on the original payment date. A partial refund is allocated across line totals in minor units. For an item or category filter the matching share of a mixed payment is apportioned across the original positive tenders. The [dashboard](../ui/src/reports.rs) refreshes every 30 seconds. Users without Reports see their own sales only.

- Run the `reports_reconcile` test in [orders](../db/tests/orders.rs). Verify one partial refund across all breakdowns, SKU and type filters, daily sales and low-stock counts.
- Choose a month, comparison month and currency. Filter by item, category, cashier and service type. Compare the chart, the [CSV export](../desktop/src/csv.rs) and the PDF.

## 9. Touch, keyboard, motion and contrast

The [style sheet](../ui/public/style.css) defines light and dark palettes with tactile controls, localized layout, keyboard focus rings and larger touch targets. A system preference listener follows Windows theme changes. The [register](../ui/src/lib.rs) keeps product browsing and the bill in separate reactive regions so changing a quantity preserves the grid position. The [event bridge](../ui/public/start.js) debounces typing, preserves unfinished fields across locale changes and recognizes a scanner ending in Enter.

- Build the desktop app and run `node scripts/interaction.mjs`. Check all 12 main screens at 860 × 610 in Arabic. Toggle each preference, type an Arabic name, scan an exact barcode, press F2, F4, F8 and Ctrl+L, and compare both reduced-motion options.
- In Windows, test touch scrolling, quantity changes and floor dragging on the intended display. Verify both themes and each accent with the unit's normal DPI and scaling.
