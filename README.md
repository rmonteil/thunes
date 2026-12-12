# Thunes

Desktop application (Ubuntu first, also macOS and Windows) to track your whole net worth:
Livret A, PEA, CTO, life insurance, crypto… with history, allocation, budget, scenario-based
projections and estate planning.

The application's user interface is in French, as it targets French savers and French tax rules.
Screen and button names below are given in French, followed by an English translation.

**Your data stays on your machine.** It is stored in an encrypted SQLite database
(SQLCipher, AES-256) whose key is derived from your master password with Argon2id.
No server, no online account.

## Application layout

A two-level menu, always visible: every page has exactly one place, a title and, below it,
the question it answers. The site map lives in `src/lib/pages.ts` (menu, breadcrumb,
Ctrl+K palette).

- **Accueil** (Home): net worth, savings, next deadline (each card leads to its page),
  « Ce qu'il manque » (what's missing: completeness rate and items to fill in, each with a link to
  the right screen; « Tout voir » for the full list) and financial health (score, savings rate,
  emergency fund, debt ratio, financial independence, key takeaways).
- **Patrimoine** (Net worth) › *Vue d'ensemble* (overview: net value, evolution, allocation),
  *Mes comptes* (my accounts: grouped by type, performance and fees, banks), *Immobilier et crédits*
  (real estate and loans), *Crypto* (positions, history, taxes). Clicking an account or a property
  opens its side sheet.
- **Budget** › *Vue d'ensemble* (actual vs. planned budget, « Mon budget » button),
  *Opérations* (transactions), *Salaire, factures et impôts* (payslips, or freelance invoices:
  receipts, URSSAF, flat-rate tax option, micro-business and VAT thresholds), *Compte commun*
  (joint account).
- **Objectifs** (Goals) › *Mon plan d'épargne* (savings plan: financial independence, runway,
  borrowing capacity, savings order), *Projections* (scenarios), *Plafonds et échéances*
  (ceilings and deadlines).
- **Famille** (Family) › *Mon foyer* (household: people, account holders), *Assurances vie*
  (life insurance beneficiary clauses), *Donations* (gifts), *Succession* (inheritance).
- **Réglages** (Settings) › sources and connections, categories, assumptions, backup and
  security, appearance and menu.

The menu adapts to the household: Crypto only shows up with a crypto account, Real estate with a
property or a loan, Joint account with a current account held by several people, Life insurance
with a contract, Gifts and Inheritance with a relative in the household. « Afficher les pages
masquées » (show hidden pages, or Settings › Appearance and menu) shows everything; Ctrl+K always
finds every page.

Navigation grammar: a **page** opens from the menu and has a breadcrumb; only a **sheet**
(account, property, person) opens on the side; a single tab style inside a page. The **Retour**
(Back) button (or Alt+←, or the mouse "back" button) returns to the previous page, even after
following a link. Statement import is a page (Ctrl+I).

The **+ Ajouter** (Add) button (Ctrl+N) starts from life events: "I received my pay", "I received
a statement", "I opened an account", "I'm buying a property", "I received my tax notice", "I made
a gift", "My family is changing"… and opens the right form in the right place. A file dropped
anywhere in the window goes to the import.

The **savings rate** shown everywhere is the same one: measured from transactions once there are
3 months of history, otherwise from the evolution of net worth, otherwise from the planned budget;
the screen always says where it comes from. The expenses used elsewhere (financial independence,
emergency fund) follow the same rule.

To try the app without your own data:
`cargo run -p thunes-core --example demo_vault -- ~/.local/share/fr.thunes.app`
creates a demo vault (password `demo1234`); only run it if no vault exists there yet.

## Install

Installers for each version are on the
[Releases](https://github.com/rmonteil/thunes/releases/latest) page: `.deb` for Ubuntu, `.dmg` for
Mac (Intel and Apple Silicon), `-setup.exe` for Windows 10 and 11, `.apk` for Android phones.
After that, Thunes updates itself.

```bash
sudo apt install ./Thunes_0.93.0_amd64.deb   # Ubuntu
```

**Mac and Windows: unsigned app.** The Mac and Windows builds are not signed by Apple
(developer account at $99/year) nor by Microsoft: the system warns you on first launch.

- Mac: open Thunes, close the message, then **System Settings › Privacy & Security ›
  Open Anyway** (on older macOS: right-click Thunes › Open). If macOS says the app is "damaged":
  run `xattr -cr /Applications/Thunes.app` in the Terminal.
- Windows: on the "Windows protected your PC" screen › **More info › Run anyway**.

Reading scans and photos (OCR, optional, runs on your computer): installed with the `.deb` on
Ubuntu; on Mac `brew install tesseract tesseract-lang poppler` ([Homebrew](https://brew.sh));
on Windows, Tesseract from [Mannheim University](https://github.com/UB-Mannheim/tesseract/wiki)
(tick "French") and `winget install -e --id oschwartz10612.Poppler`.

Data lives in the app folder: `~/.local/share/fr.thunes.app/` (Ubuntu),
`~/Library/Application Support/fr.thunes.app/` (Mac), `%APPDATA%\fr.thunes.app\` (Windows).
For a backup, use Settings › Backup and security. **The password cannot be recovered.**

### Android

`Thunes_…_android.apk` on the same page (Android 7 or later). Thunes is not on the Play Store
(no developer account): open the file on the phone and allow your browser or file manager to
install apps when Android asks. Updates: Thunes says when a new version is out and opens its
page; Android installs it over the previous one, data kept. iPhone is not supported: Apple only
lets apps be installed for good through a paid developer account.

Everything the computer version does works on the phone, except what needs the computer itself:
system tray and launch at login, reading scans (OCR), launching Claude or ChatGPT.

### Same vault on several devices

Optional, and without any Thunes server: Settings › Security › *Synchroniser entre appareils*
keeps an encrypted copy of the vault (a regular `.thunes` backup) in a folder that your own
service syncs (Google Drive, Dropbox, OneDrive, Nextcloud, Syncthing…). On the other device,
*Ouvrir mon coffre depuis un autre appareil* on the opening screen, pick that file (on Android
the system picker lists Google Drive and other storage apps), type the password.

- Each device works on its own local vault. At opening, a newer copy written by another device
  replaces it; local changes are written to the copy a few seconds after they are made, when the
  app goes to the background and when it closes; the copy is checked again every 20 seconds.
- Who changed what is told by fingerprints (SHA-256 of the copy and of the local vault at the last
  exchange, in `synchro.json` next to the vault). If both sides changed, nothing is overwritten:
  the user picks the version that continues and the other one is kept as a separate vault.
- Linux has no official Google Drive app, and GNOME removed Google Drive from Files (GNOME 50):
  use `rclone mount`, or a service with Linux and Android apps (Dropbox, Nextcloud, Syncthing).

## Automatic sync

Settings › **Sources de données** (data sources). API keys are stored in the encrypted vault and
nowhere else. On unlock, Thunes syncs by itself if the last sync is more than 6 hours old; the
**Synchroniser** (Sync) button forces a sync.

- **Coinbase**: create a "Secret API Key" on the
  [developer portal](https://portal.cdp.coinbase.com/projects/api-keys) with **only the View
  permission**, then import its JSON file. Thunes adds up your balances and values them in euros
  with Coinbase's public rates (a single "Coinbase" account).
- **Banks** (BoursoBank, La Banque Postale…) through [Enable Banking](https://enablebanking.com),
  a licensed PSD2 aggregator, free for your own accounts ("restricted production"):
  1. create a *Production* application (key generated in the browser → `.pem` file) with an https
     redirect URL, for example `https://localhost/thunes`;
  2. activate it by linking your own accounts;
  3. in Thunes: application id + `.pem`, pick the bank, sign in on the bank's website, then paste
     the address of the redirect page (it contains the authorization code).

  Bank consent lasts up to 180 days (depending on the bank); Thunes tells you when to reconnect.
  Yomoni has no PSD2 access for life insurance: it stays manual.

  **Ignored accounts**: some banks (BoursoBank in particular) expose deferred-debit cards as
  accounts. Thunes recognizes them (PSD2 type `CARD`, label "Carte", "Visa"…, masked number) and
  ignores them by default: their purchases are already counted by the monthly debit on the current
  account. In Settings › Data sources, each connection lists the accounts it returns: « Ignorer »
  (ignore) removes an account and its history and the sync no longer recreates it; « Suivre »
  (follow) re-imports it entirely. Deleting a synced account also ignores it.

  **Transactions**: on the first connection, Thunes asks the bank for **all the history it is
  willing to provide** (Enable Banking's "longest" strategy, every page read), then only the last
  few days on each sync. PSD2 only guarantees 90 days; most banks give more on the first consent
  (often 13 to 24 months). The **Tout l'historique** (full history) button runs that full fetch
  again. With today's balance, Thunes rebuilds the balance at the end of every past month
  ("history" values, never replacing a value that was typed in or imported). A transaction already
  imported from a statement is recognized (same amount within 4 days) and not counted twice.

## Reminders and background

Settings › **Rappels et arrière-plan** (reminders and background; everything is optional and can
be turned off there).

- **Reminders**: desktop notifications drawn from "what's missing" (no second engine). The
  "coming up" section: PER contribution before December 31 (with the ceiling from the tax notice),
  income and crypto tax returns (forms 2086, 3916-bis) from April to June, 8 years of a life
  insurance contract and 5 years of a PEA (from an opening date entered by the user). Items already
  tracked are added: backup, bank consent to renew, connection in error, statements to import,
  work to resume, payslips to check. No notification between 9 pm and 8 am, the same item at most
  every 14 days; « C'est fait » (done) or « Ignorer » (ignore) stops it. A click reopens Thunes on
  "what's missing".
- **System tray**: closing the window keeps Thunes in the tray (open, sync, lock, quit). On
  Ubuntu, the icon goes through AppIndicator (`libayatana-appindicator3-1`, a package dependency);
  without it, closing quits as before.
- **Background sync**: every 6, 12 or 24 hours (banks limit to 4 accesses a day without the user
  present), including with the window closed.
- **Launch at login**: Thunes starts hidden (`--minimized`), vault locked.
- **Encrypted vault**: its key only exists in memory after the password is typed. With the window
  closed and background sync on, the vault stays open while Thunes runs; without it, closing the
  window locks it. With the vault locked, Thunes reads nothing: it keeps in plain text
  `rappels.json` (the **dates** of the next reminders, without subject or amount, replayed from
  "what's missing" over the next 62 days) and `arriere-plan.json` (the switches), and only says
  "a reminder is waiting for you".

## Local AI assistant (optional)

Off by default. Once turned on (the « Assistant » page, or Settings › Preferences), you ask
questions in French ("how much did I spend on restaurants in November?").

- **Everything stays on the computer**: the model runs in [Ollama](https://ollama.com) (MIT
  license, `http://127.0.0.1:11434`) or an OpenAI-compatible server such as `llama-server` from
  [llama.cpp](https://github.com/ggml-org/llama.cpp) (port 9931 by default) or LM Studio. Thunes
  refuses any address outside the loopback and never uses a proxy for these calls.
- **Facts, not invention**: the model only has access to read-only tools that call the same
  commands as the screens (net worth, budget, filtered transactions, income tax, PER, salary,
  investment income, projects, retirement, securities, crypto, estate, to-do) and to an exact
  calculator. Every number in the answer is compared with the data read; numbers that cannot be
  found are shown as « à vérifier » (to check). Every answer lists its sources, clickable to the
  relevant page.
- **Nothing is written**: the assistant changes nothing, the conversation stays in memory and
  disappears when the vault is locked.
- Recommended models (tool calling, Apache 2.0 license): `qwen3.5:9b` (6.6 GB), `qwen3.5:4b`
  (4.0 GB) for a small computer, `ministral-3:8b` (6.0 GB). A model without tool calling is refused.

## Transactions

Budget › **Opérations**: the full history of the accounts, filterable by person (scope bar),
account, category, period, direction, amount and text (label, payee, note), exportable to CSV.
Analyses (per month, per category, trends, payees) are in Budget › Overview, and a click on a
month or a category opens the matching transactions. History coverage per account, with
**missing months**, is in Settings › Data sources. On a joint account, a single person sees their
share. Each transaction's category changes in one click, alone or in bulk, and can become a rule
("always file this label this way"). Transfers between your own accounts are neutral and hidden.

**Categorization rules** (Settings › Categories, or « Créer une règle… » from a transaction): the
label or payee *contains*, *starts with*, *ends with*, *is exactly* or *contains the word* some
text (ignoring case and accents), optionally with a direction (in / out), an exact amount or a
range, an account and an exception ("unless it contains…"). A preview shows, before saving, the
matching transactions and their category before / after. When several rules match, the most
specific one wins; a category picked by hand beats every rule, unless you ask to re-file those
transactions too. Older rules stay valid ("contains").

## Value and amount invested

For each account, the **value** is today's balance (gains included). For investments (PEA, CTO,
life insurance, PER, crypto…), you can also enter the **total invested**: Thunes then shows the
unrealized gain (value − invested) and the performance, per account and in total. The last known
invested amount carries over to the following values, including synced ones.

## Stock positions (PEA, PEA-PME, brokerage account)

Optional: in the sheet of a PEA or a brokerage account, the **Lignes du portefeuille** (portfolio
positions) section accepts securities (name, ticker or ISIN code, checked against its check
digit), their quantity and their cost price. The account value is then computed every day:
quantities × latest prices + cash (a value typed in by hand on the same day takes precedence).

- **Prices**: Yahoo Finance (search by ISIN, daily history, no key), converted to euros with ECB
  rates, cached in the vault (`security_prices`), once a day. A price that can't be found is
  typed in by hand; prices from trade confirmations are used too.
- **Import**: BoursoBank trade confirmations and dividend statements (PDF, several at once), or a
  positions CSV (ISIN, quantity, average cost). Preview before saving: quantities before → after,
  average cost as a fee-inclusive weighted mean, already known trades ignored. Dividends are kept
  (`security_txs`, type `dividende`) for passive income tracking.
- **Allocation** (Net worth › My accounts): regions, countries, sectors and ongoing charges of
  funds. Built-in catalog of common ETFs and stocks (`securities/catalog.rs`); a fund takes the
  allocation of the index it tracks.
- **Compared with…**: the same contributions, on the same dates, put in a Livret A (official rates
  since 2008), indexed on inflation (Insee) or invested in an MSCI World ETF (iShares Core, in
  euros): value and annualized return (IRR), per account and in total.

## Passive income

**Budget › Revenus passifs** answers "how much does my wealth earn me without working?".

- **Savings account interest** computed the way banks do: by fortnight (1st-15th, 16th-end of
  month), a deposit earns from the next fortnight, a withdrawal stops earning from the start of
  its own, interest paid on December 31. Historical Livret A/LDDS and LEP rates, CEL at two
  thirds of the Livret A, PEL at the rate of its opening year (and 0 after 15 years), rate entered
  on the sheet for a bank savings account or a Livret jeune. The balance comes from the account's
  transactions, otherwise from its successive values; interest read on the year-end statement
  prevails.
- **Rent**: transactions filed under « Loyers » (or a received "LOYER" when the household rents
  out a property), otherwise the budgeted rent. **Dividends**: BoursoBank notices
  (`security_txs`), then transactions filed under « Dividendes » without duplicates, otherwise the
  budget.
- View per month (accrued interest), per year (current year estimated at December 31) and a
  10-year projection without new contributions; share of reference expenses covered, compared with
  the "possible" income from the plan (4% rule), and tips (fortnight deposit deadline, savings
  account below inflation, taxed interest, rent not found).

## Development

Requirements: stable Rust, Node 22, pnpm, and Tauri's system dependencies:

```bash
sudo apt install libwebkit2gtk-4.1-dev build-essential libxdo-dev libssl-dev \
  libayatana-appindicator3-dev librsvg2-dev
pnpm install
pnpm tauri dev          # run the app in development mode
cargo test --workspace  # core tests
pnpm test               # interface tests
pnpm tauri build        # builds .deb and .AppImage into target/release/bundle/
```

Android: JDK 17, the Android SDK and NDK (`ANDROID_HOME`, `NDK_HOME`), and the Rust targets
`aarch64-linux-android` (and `armv7-linux-androideabi` for releases). The Android project lives in
`src-tauri/gen/android` (committed; `MainActivity.kt` keeps the page clear of system bars).

```bash
pnpm tauri android build --debug --apk --target aarch64   # debug package for a 64-bit phone
pnpm tauri android dev                                    # run on a connected phone or emulator
```

Code, comments, commit messages and pull requests are in English; the user interface (labels,
help texts, notifications, error messages shown to the user) stays in French, and so do the
French words the parsers look for in real bank and tax documents. Values stored in the vault
(enum values, settings keys, table and column names) never change without a migration.

## Importing a statement

**+ Ajouter › Importer un relevé** (or Ctrl+I): drop a file (or dozens at once), Thunes reads it
and shows you a preview. **Nothing is saved before you click « Enregistrer » (save)**, and every
import can be undone afterwards.

| File | What is imported |
| --- | --- |
| OFX (BoursoBank, La Banque Postale) | transactions + exact end-of-period balance (the most reliable) |
| BoursoBank / La Banque Postale / other bank CSV | transactions + balance (columns recognized by name) |
| "date ; value ; invested" CSV | one value per line (handy for a history typed by hand) |
| PDF account statement (BoursoBank, La Banque Postale, other banks) | transactions + previous and new balance, account by account for a multi-account statement |
| PDF Yomoni / life insurance statement | contract value, total invested |

The review screen flags:
- **duplicates** (transactions already imported, even from another format);
- **balance consistency**: file balances recomputed to the cent from the transactions, or
  previous balance − debits + credits = new balance for a PDF statement;
- **differences with your data**: a value already typed in or synced that differs is not
  overwritten by default, you decide;
- assumed dates, multiple candidate amounts, dates in the future.

**Bulk import**: drop all your PDF statements at once. Each statement is checked (previous
balance + transactions = new balance, to the cent), transactions present on two overlapping
statements or already received from the bank are left out, and statements with the same account
number go to the same account. Statements in error are not ticked by default.

Reading PDFs: Thunes reads the position of the text to know whether an amount is in the Debit or
Credit column, glues back labels written over several lines and completes the year of "dd/mm"
dates. Without readable columns, the direction is inferred from the label then corrected to land
on the new balance. To check a statement without saving anything:
`cargo run --example read_statement -- statement.pdf` (`DETAIL=1` prints each transaction).

From the transactions, Thunes rebuilds the balance at the end of every month. For each amount
taken from a PDF, the sentence of the document that backs it is shown.

## Architecture

```
crates/thunes-core/   Pure Rust core, no Tauri: encrypted vault, model, migrations,
                      dashboard computations. Tested with `cargo test`.
crates/thunes-sync/   Coinbase and Enable Banking clients (JWTs signed locally),
                      tested against a fake HTTP server.
src-tauri/            Tauri 2 layer: exposes the core to the interface through commands.
src/                  SvelteKit interface (Svelte 5) + ECharts.
```

- Amounts are stored as **integer cents**, never as floats.
- Every account has **dated valuations**. Between two statements, the last known value carries
  over. A closed account no longer counts after its last statement.

### Real estate

- Each property has a sheet: type, use, town, area, purchase price and costs, share owned and
  optional loan. It counts in net worth as `(value − outstanding principal) × share`.
- **Estimated value**: purchase price × change in the town's median price per m² (or the
  département's if the town has too few sales), taken from the real DVF sales published on
  data.gouv.fr. A value typed in by hand (agency estimate…) becomes a new starting point.
- DVF files are downloaded on demand per département; only aggregated statistics are kept, in the
  encrypted vault.
- Gross and net **capital gain**: main home exemption, 7.5% / 15% flat allowances, holding period
  allowances, 19% income tax, 17.2% social charges, surtax above €50,000.
- **Loan**: one or several loans per property (bank loan, PTZ, employer loan, interest-only), with
  a real amortization schedule: for each installment, principal, interest and borrower insurance
  (rate on the borrowed or outstanding principal, or a monthly amount, cover share per borrower),
  partial or full deferral, tiers, application and guarantee fees, early repayments (same
  installment or same term), APR. The bank's schedule (PDF, CSV or text) can be imported: Thunes
  finds the columns itself (principal, interest, insurance, outstanding), checks that each row
  follows from the previous one and shows what it read before saving; it then prevails
  installment by installment.
- Repaid principal builds wealth (it counts as savings); **interest and insurance are costs**:
  they stay expenses in the budget and the savings rate, including when the installment is read
  from account statements.

## Projections

Goals › **Projections**. Each scenario defines a horizon, inflation, an optional goal, monthly
contributions per wrapper and, if needed, return and volatility assumptions. Thunes simulates
3,000 market paths (monthly log-normal, market factor shared by risky assets) and shows the median,
the 50% and 80% ranges, the probability of reaching the goal and the after-tax value if everything
were withdrawn, computed path by path. 2026 taxation: PEA 18.6% after 5 years (31.4% before),
brokerage account, crypto and bank savings accounts 31.4%, PEL/CEL 30%, life insurance 17.2% +
7.5% above €4,600 of gains after 8 years (12.8% above €150,000 of premiums, 30% before 8 years),
PER: deducted contributions taxed at the chosen bracket + 31.4% on gains. Age and fees of each
account come from the account's sheet; inflation follows the general assumption (Settings) unless
the scenario sets one. Livret A, LDDS, LEP and CEL follow the scenario's inflation; at the ceiling
(Livret A €22,950, PEA €150,000…), contributions spill over to the chosen wrapper. Real estate is
projected at gross value, minus the loan's outstanding principal, which follows the amortization
schedule (deferral, tiers and early repayments included). Variants (« + Variante ») are compared
on the same chart. Scenarios are saved in the encrypted vault.

## Joint account

Budget › **Compte commun**. Each month, everyone enters their income (prefilled from the previous
month or the planned budget), the joint account budget is set and Thunes computes everyone's
transfer: in proportion to income, equal shares, fixed shares (e.g. 70/30) or "equal money left to
live on". Option: deduct the balance already on the account above a cushion. Each transfer is
rounded up to the chosen unit. Saved months form the history; a credit of the same amount
(within €1) on the account is detected as "received".

The **recommended budget** comes from the account's actual expenses (synced or imported
transactions, internal transfers and members' contributions excluded): weighted average of the
last 6 months, recent trend (±10% at most), seasonality (same month last year, weighted half) and a
margin of half the monthly variability (15% at most), rounded to €10. It also flags a recurring
surplus or overrun compared with past budgets.

## Roadmap

1. ✅ Foundation and net worth view: encrypted vault, accounts, value entry, dashboard.
2. ✅ Verified import: OFX/CSV/PDF from BoursoBank, Banque Postale, Yomoni, with a review screen.
3. ✅ Projections: contributions, returns, inflation, taxation, scenarios and Monte Carlo.
4. ✅ Automatic sync: Coinbase API and banks through Enable Banking.
5. ✅ Full transaction history: sync of the whole bank history, Transactions page, bulk import of
   PDF statements (v0.9.0).
6. ✅ Redesign after domain and UX audits: five screens without duplicates, actual and planned
   budget together, single savings rate, Ctrl+K palette, fees and age in the account sheet
   (v0.10.0).
7. ✅ Accounts ignored by sync: deferred-debit cards are left out by default, each account returned
   by the bank can be ignored or followed again, and a deleted synced account is not recreated
   (v0.11.0).
8. ✅ Simpler navigation (v0.29.0): two-level menu, home, breadcrumb and Back button, menu adapted
   to the household, "+" button per life event.

## License

Thunes is free software: you can redistribute it and/or modify it under the terms of the
GNU General Public License as published by the Free Software Foundation, either version 3 of
the License, or (at your option) any later version. See [LICENSE](LICENSE).

Copyright (C) 2026 Robin Monteil.
