# universal-pos
A universal, customizable point-of-sale system for retail, restaurants, and small businesses. Open source and adaptable to any industry.

## Download for Windows x64

[**Download the installer**](https://github.com/4hardin/universal-pos/releases/latest/download/Universal-POS-Setup-x64.exe) · [Standalone EXE](https://github.com/4hardin/universal-pos/releases/latest/download/Universal-POS-x64.exe) · [Release notes and checksums](https://github.com/4hardin/universal-pos/releases/latest)

Choose the installer for offline setup. It includes the Microsoft Edge WebView2 Runtime. The smaller standalone EXE uses the runtime already installed on your PC.

[Watch the 30-second demo](docs/launch/Universal-POS-30s.mp4?raw=true) · [Full walkthrough, storyboard and editable projects](docs/launch/)

## Sign in

Choose your name and enter your four-digit PIN. With one enabled account the keypad opens immediately. Five incorrect attempts lock that account for five minutes. An owner can add a sign-in photo or set a new PIN under **Users & roles**.

Older accounts can still use their existing password or PIN. Setting a new PIN replaces both. Backup restores require the existing password until the account switches to a four-digit PIN.

## Business type

Choose **Retail** or **Restaurant** during setup. Both support scanning, checkout, inventory, staff, payroll and reports. Restaurant adds tables, floor plans, dine-in, takeaway, order transfers and kitchen tickets.

New registers default to Retail. Existing registers keep Restaurant mode. To switch, finish or cancel current, open and held orders, then use **Settings → Business profile → Business type** as the owner. Sales history and restaurant settings stay on the register.

## Architecture map

Retail and Restaurant run in the same Windows app. Both use the same local database, so switching modes keeps sales history, stock and staff records together.

```mermaid
flowchart TD
    accTitle: Universal POS desktop architecture
    accDescr: Both modes use a Leptos interface in WebView2. Tauri sends commands to the register service, which checks access and manages SQLite, photos and backups. The host also handles exports and receipt printing.

    Retail([Retail]) --> UI["pos-ui<br/>Leptos in WebView2"]
    Restaurant([Restaurant]) --> UI
    UI -->|Tauri IPC| Host["desktop<br/>Tauri 2 host"]
    Host --> Output["Receipt printers<br/>PDF and CSV exports"]
    Host -->|Register commands| Register["pos-db<br/>Access control and sales<br/>Inventory, HR and reports"]
    Register -->|SQLx| Data[("SQLite<br/>register.sqlite")]
    Register --> Files["Photos and ZIP backups"]

    UI -.-> Libraries["Shared Rust crates<br/>pos-core · pos-shared<br/>pos-i18n"]
    Host -.-> Libraries
    Register -.-> Libraries

    classDef mode fill:#eeeaff,stroke:#7962d5,color:#332770
    classDef service fill:#5140bc,stroke:#7962d5,color:#fff
    classDef storage fill:#def5ed,stroke:#378574,color:#104b40
    class Retail,Restaurant mode
    class UI,Host,Register service
    class Data,Files storage
```

**Follow a checkout.** The [selling screen](ui/src/pos.rs) runs as WebAssembly. It previews the total and sends the cart through the [Tauri host](desktop/src/main.rs). The [register](db/src/auth.rs) checks the cashier’s permissions. The [checkout code](db/src/orders.rs) recalculates the bill and saves the sale, payments, stock changes and audit entry in one transaction.

Dashed arrows show shared code. [`pos-core`](core/src) handles money, sales and payroll calculations. [`pos-shared`](shared/src) defines the data types. [`pos-i18n`](i18n) provides English and Arabic translations, number formatting and text direction.

## Contributors

- [@4hardin](https://github.com/4hardin) — project owner and maintainer
- [OpenAI Codex](https://openai.com/codex/) — AI coding assistant for implementation, testing and documentation
- Contribution aer welcomed 
