# Evidence

Evidence výroby: zařízení, typy zařízení s číslováním, zákazníci, tagy a tisk štítků.
Jedna binárka v Rustu obsahuje REST API, MCP server, CLI, migrace i zabudované webové UI
(Vue 3 + TypeScript).

## Model

- **Namespace** – plně izolovaný tenant (vlastní uživatelé, IdP, počítadla, typy, šablony,
  zákazníci, tagy, zařízení). **Namespace určuje doména**: každý má `public_url`, UI běží na `/`,
  API na `/api`. Zakládá se jen přes CLI.
- **Zákazník** – kód (do čísel přes `{CUST}`), název, IČO, DIČ, adresa, kontakt, poznámka.
- **Tag** – název + barva, zařízení jich má libovolně.
- **Počítadlo** – pořadové číslo `{seq}`; volitelně začíná znovu od 1 **každý rok** a/nebo
  **pro každého zákazníka** (oboje = zvlášť pro zákazníka a rok; pak zařízení musí mít zákazníka).
- **Typ zařízení** – vzor čísla + počítadlo. Sdílené počítadlo dává jednu posloupnost přes více
  typů (A001, B002, A003), vlastní počítadlo samostatnou (A001, B001), s resety např.
  `{CUST}-{YYYY}-{seq:03}` → ACME-2026-001, BETA-2026-001. Dva typy se stejným vzorem musí mít
  stejné počítadlo (jinak by se čísla opakovala).
  Zástupné symboly: `{seq}`, `{seq:N}`, `{YYYY}`, `{YY}`, `{MM}`, `{DD}`, `{CUST}`. Dále schéma parametrů (povinné/volitelné, `text | number | integer | bool |
  date | enum`, výchozí hodnoty, jednotky), povolené typy předků, šablony štítků (jedna výchozí).
- **Zařízení** – číslo podle typu (přidělí se při vytvoření), typ, popis, parametry (validované
  schématem typu), předek (kontrola cyklů a povolených typů), zákazník (výchozí od předka;
  u typů číslovaných podle zákazníka povinný a neměnný) a tagy.
- **Komentáře** – k zařízení, čas + autor + text v markdownu; komentovat může každý uživatel,
  upravit/smazat autor nebo admin.
- **Přílohy** – soubory k zařízení, volitelně ke konkrétnímu komentáři; uložené v S3 bucketu
  (výchozí [Garage](https://garagehq.deuxfleurs.fr/)), stahují se vždy přes API.
- **Šablona štítku** – MiniJinja → SVG nebo HTML, filtry `qr` a `mermaid`
  (crate [`mermaid-svg`](https://crates.io/crates/mermaid-svg)), funkce `device_graph()`.
- **Audit** – každá změna se snímkem před/po a autorem (uživatel, token, CLI).

## Přihlášení a přístup

Každý namespace má vlastní uživatele, libovolný počet OIDC poskytovatelů (authorization code +
PKCE, session cookie) a volitelně přihlášení heslem. Druhý faktor: TOTP (s recovery kódy) nebo
WebAuthn/passkey, vynutitelný zvlášť pro heslo (nastavení namespace) a pro každý IdP
(`require_mfa`). WebAuthn RP ID, OIDC redirect URI (`<public_url>/api/auth/oidc/callback`)
a příznak `Secure` cookie se odvozují z domény namespace.

Role: `viewer`, `editor` (zařízení, zákazníci, tagy), `admin` (vše ostatní).

**Personal access tokeny** (`Authorization: Bearer evd_…`) pro skripty a MCP: vytváří si je
uživatel v UI (Účet → API tokeny) nebo admin přes CLI; scope `read` / `write`, nikdy víc, než
smí jejich uživatel.

## MCP server

`POST https://<doména namespace>/mcp` (Streamable HTTP, bezstavový) s hlavičkou
`Authorization: Bearer <token>`. Nástroje: hledání a detail zařízení, strom (mermaid),
historie, možní předci, vytvoření a úprava zařízení, typy se schématy, vzorem a náhledem dalšího
čísla, zjednodušený seznam zákazníků (jen čtení), tagy, komentáře (čtení a přidání) a seznam
příloh (jen metadata, obsah se přes MCP nepřenáší).

Připojení klienta (návod s doplněnou doménou je i v UI v Účet → API tokeny):

- **claude.ai** (web, desktop i mobil): *Settings → Connectors → Add custom connector*, URL
  `https://vyroba.acme.cz/mcp`, token jako Bearer token. claude.ai se připojuje ze serverů
  Anthropicu, doména musí být dostupná z internetu.
- **Claude Code**:

  ```sh
  claude mcp add --transport http evidence https://vyroba.acme.cz/mcp \
    --header "Authorization: Bearer evd_…"
  ```
- **Ostatní** (Cursor, VS Code, …): HTTP server s hlavičkou `Authorization: Bearer evd_…`, klienti
  jen se stdio přes `npx -y mcp-remote https://vyroba.acme.cz/mcp --header "Authorization: Bearer evd_…"`.

## Exporty a tisk štítků

V seznamu zařízení:

- **CSV** / **CSV pro Excel** – všechna zařízení podle aktuálního filtru včetně parametrů
  (`param.<klíč>`); varianta pro Excel má středníky a BOM. CSV se hodí i pro hromadný tisk
  v aplikaci Niimbot (import z Excelu).
- Štítky pro vybraná zařízení, nebo – když není nic vybráno – pro všechna podle filtru
  (max. 1000): **Tisknout štítky** (HTML z prohlížeče), **PDF A4** (štítky jako rámečky
  s ořezovými čarami), **PDF na štítkovač** (stránka = štítek, pro tiskárny s ovladačem: Niimbot
  B1/B21/B3S, Brother QL, Zebra, Dymo; tisk v měřítku 100 %) a **ZIP** se štítky jako SVG/HTML
  a černobílými PNG v 203 dpi (8 bodů/mm) – pro aplikaci Niimbot (vložení obrázku), NiimBlue
  a další štítkovače bez ovladače.

PDF generuje služba [mdcast](https://github.com/xmiksay/mdcast) (`EVIDENCE_MDCAST_URL`,
`EVIDENCE_MDCAST_TOKEN`; bez ní je PDF vypnuté). PDF i PNG umí jen SVG šablony; velikost štítku
je `width_mm`/`height_mm` šablony, jinak velikost SVG.

## Záloha a obnova

Admin → **Záloha** (nebo `evidence ns export|import`) stáhne zip se všemi daty organizace
včetně souborů příloh a obnoví ho – obnova **nahradí** data organizace obsahem zálohy (stejná
ID), uživatelé, nastavení a audit zůstanou. Kopii organizace na stejném serveru vytvoříte obnovou
s volbou *Přidělit nová ID* (`--new-ids`). Formát a pravidla: [docs/BACKUP.md](docs/BACKUP.md).

## Vývoj

```sh
docker compose up -d postgres garage
scripts/garage-dev.sh                          # layout, bucket `evidence`, klíč z .env.example
cp .env.example .env
(cd web && npm install && npm run build)       # UI se zabuduje do binárky
cargo run -- migrate up
cargo run -- ns create acme "ACME s.r.o." --url http://localhost:8080
cargo run -- user --ns acme create admin --role admin   # vypíše vygenerované heslo
cargo run -- serve                             # http://localhost:8080
```

Další namespace lokálně např. `--url http://beta.localhost:8080` (prohlížeče směrují
`*.localhost` na 127.0.0.1). UI s hot reloadem: `cd web && npm run dev`
(proxy `/api` a `/mcp` → `localhost:8080`). V debug buildu se `web/dist` čte z disku,
v release se zabuduje – před `cargo build --release` spusťte `npm run build`.

Testy: `cargo test` (jednotkové) a `scripts/smoke.sh` (end-to-end CLI + REST + PAT + MCP
proti prázdné databázi v `$DATABASE_URL` – **databázi smaže**; přílohy testuje, jen když je
nastaven `EVIDENCE_S3_BUCKET`).

### Úložiště příloh (S3)

| Proměnná | Výchozí | |
|---|---|---|
| `EVIDENCE_S3_BUCKET` | – | bez bucketu jsou přílohy vypnuté |
| `EVIDENCE_S3_ENDPOINT` | – (AWS) | např. `http://garage:3900` |
| `EVIDENCE_S3_REGION` | `garage` | region Garage (`s3_region` v `garage.toml`) |
| `EVIDENCE_S3_ACCESS_KEY_ID`, `EVIDENCE_S3_SECRET_ACCESS_KEY` | – | jinak `AWS_*` |
| `EVIDENCE_S3_PREFIX` | – | prefix klíčů; objekty jsou `<prefix>/<namespace>/devices/<id>/<uuid>` |
| `EVIDENCE_S3_VIRTUAL_HOSTED` | `false` | path-style (Garage) / virtual-hosted požadavky |
| `EVIDENCE_MAX_UPLOAD_MB` | `50` | max. velikost jednoho uploadu |
| `EVIDENCE_MAX_RESTORE_MB` | `2048` | max. velikost zálohy nahrané k obnově přes UI |

Garage: `garage bucket create evidence`, `garage key create evidence`,
`garage bucket allow --read --write evidence --key evidence`.

PDF export lokálně: `docker run --rm -p 8081:8080 -e MDCAST_BIND=0.0.0.0:8080 -e MDCAST_TOKEN=dev ghcr.io/xmiksay/mdcast`
a v `.env` `EVIDENCE_MDCAST_URL=http://localhost:8081`, `EVIDENCE_MDCAST_TOKEN=dev`.

## Docker

```sh
docker build -t evidence .
docker run -e DATABASE_URL=postgres://… -p 8080:8080 evidence            # serve (migruje)
docker run --rm -e DATABASE_URL=postgres://… evidence ns create acme "ACME" --url https://vyroba.acme.cz
```

Nebo celý stack: `docker compose --profile app up --build`.
Za reverzní proxy nastavte `EVIDENCE_TRUST_FORWARDED_HOST=true`, pokud proxy nepředává `Host`.

## CI/CD (GitHub Actions)

- `ci.yml` (push na `master`, PR): build a typová kontrola UI → `cargo fmt --check`, clippy
  s `-D warnings`, testy, smoke test proti PostgreSQL → Docker image.
- **Push do `master`** publikuje `ghcr.io/xmiksay/evidence:master-YYYYMMDD-HHMMSS-<sha>`
  (čas commitu v UTC, řaditelné abecedně – pro Argo CD Image Updater strategii `alphabetical`
  s `allow-tags: regexp:^master-[0-9]{8}-[0-9]{6}-[0-9a-f]{7}$`) a pohyblivý tag `master`.
- **Git tag** ve tvaru `YYYY.M.N` (např. `2026.11.1`; validní semver → strategie `semver`)
  publikuje přes `release.yml` image `:2026.11.1` a `:latest`. Samotný release (nasazení)
  se řeší v jiném repozitáři.
- **Verze** je v `Cargo.toml` a `web/package.json` (+ lock soubory) a musí se shodovat –
  hlídá to `scripts/check-version.sh` v CI. Tag musí odpovídat této verzi, jinak se image
  nevydá: nejdřív PR se zvýšením verze (`cargo` + `npm version X --no-git-tag-version`),
  po mergi tag na `master`.

Verze je zapečená v binárce (`evidence --version`, log při startu, MCP) i v OCI labelech image
(`org.opencontainers.image.version|revision|created`). Pro Kubernetes: `/healthz` (liveness),
`/readyz` (ověří databázi), korektní ukončení na SIGTERM.

## CLI

Namespace se zadává `--ns <slug>` nebo `EVIDENCE_NS`. Výstupy jsou JSON.

```sh
evidence ns create acme "ACME s.r.o." --url https://vyroba.acme.cz
evidence ns set acme --local-require-mfa true
evidence ns export acme -o acme.zip [--with-audit]           # záloha dat a příloh
evidence ns import acme acme.zip [--yes] [--new-ids]         # bez --yes jen kontrola
evidence idp --ns acme add --slug google --name Google --issuer https://accounts.google.com \
    --client-id … --client-secret … --auto-provision --default-role viewer
evidence user --ns acme link-idp jan google <sub>
evidence token --ns acme create --user jan --name mcp --scope write --days 90

evidence customer put --code ACME --name "ACME s.r.o." --ico 12345678
evidence tag put servis --color "#e11d48"

evidence counter create global
evidence template put --name "Štítek 60x30" --file examples/label-60x30.svg --width-mm 60 --height-mm 30
# bez --counter dostane typ vlastní počítadlo pojmenované podle kódu
evidence type put --code ZAK --name Zakázka --pattern "{CUST}-{YYYY}-{seq:03}" --yearly --per-customer \
    --templates "Štítek 60x30"
evidence type next ZAK --customer ACME
evidence type put --code PLC --name "Řídicí jednotka" --pattern "A{seq:03}" --counter global \
    --params examples/params-plc.json \
    --parents ZAK --templates "Štítek 60x30"

evidence device create --type ZAK --customer ACME --tag servis --description "Lis"   # → ACME-2026-001
evidence device create --type PLC --parent ACME-2026-001 -p voltage=24 -p color=red  # zákazník od předka
evidence device update A001 -p voltage=230 --tag "Nová linka" --untag servis
evidence device update A001 --new-number A001b      # ruční přepsání čísla (musí být jedinečné)
evidence counter set-value global 120                # další číslo bude 121; 0 = vynulovat
evidence counter set-value ZAK 0 --year 2026 --customer ACME
evidence device label A001 -o a001.svg
evidence device graph A001 --tree --svg -o strom.svg
evidence comment add A001 "**Revize** OK"          # bez textu se čte ze stdin
evidence comment list A001
evidence attachment upload A001 foto.jpg protokol.pdf --comment 7
evidence attachment list A001
evidence attachment download 3 -o foto.jpg
evidence audit --entity device
```

## Šablony štítků

```jinja
<svg xmlns="http://www.w3.org/2000/svg" width="60mm" height="30mm" viewBox="0 0 60 30">
  {{ device.number | qr(size=26, x=2, y=2) }}
  <text x="30" y="9" font-size="5">{{ device.number }}</text>
  <text x="30" y="15" font-size="3.5">{{ device.params.voltage }} V</text>
  {% if customer %}<text x="30" y="25" font-size="3">{{ customer.name }}</text>{% endif %}
</svg>
```

Kontext: `device` (vč. `params`, `device_type`, `parent`, `customer`, `tags`, `ancestors`,
`children`), `customer` (plné údaje), `namespace`, `now`, `width_mm`, `height_mm`.

- `qr(size|width|height, x, y, ec="L|M|Q|H")` – vloží `<svg>` s QR kódem.
- `mermaid(...)` – vykreslí mermaid zdroj na SVG se stejnými argumenty umístění,
  např. `{{ device_graph() | mermaid(width="100%") }}`.

Hodnoty se automaticky escapují. Tisk více štítků: `POST /api/labels` nebo výběr v seznamu.

## Struktura

```
src/
  main.rs         start serveru / CLI
  cli.rs          příkazy CLI
  api/            REST (axum): auth, account + tokeny, data; namespace podle domény
  mcp.rs          MCP server (Streamable HTTP, Bearer PAT)
  auth/           hesla, session, TOTP, WebAuthn, OIDC, PAT, krátkodobé flow
  service/        doménová logika sdílená API, MCP a CLI (+ audit)
  numbering.rs    vzory čísel a atomické přidělování z počítadel (rok × zákazník)
  params.rs       schéma a validace parametrů
  labels.rs       MiniJinja + QR + mermaid
  migration/      SeaORM migrace (SQL)
  entity/         SeaORM entity
web/              Vue 3 + TS SPA
docs/API.md       popis REST API, tokenů a MCP
scripts/smoke.sh  end-to-end test
```
