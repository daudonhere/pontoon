# TODO — Pontoon · rewrite ke Rust

Nama project: **Pontoon** (sebelumnya `console-bridging`).
Keputusan: **rewrite penuh dari Bun/TypeScript ke Rust.**
Target produk: satu binary CLI/daemon yang mendeteksi CLI AI yang terpasang, membungkus modelnya, dan mengekspos endpoint OpenAI-compatible (URL + token) untuk aplikasi apa pun.

Prinsip produk: **chat-only**, **localhost**, **tidak menyimpan kredensial CLI**, **tidak membiarkan model menyentuh file**.

---

## Keputusan produk (final)

- [x] **Arah data**: bridge memanggil CLI, bukan CLI memanggil bridge. (Kebalikan 9router.)
- [x] **Skema id minimalis**: `pontoon/<driver>/<model-leaf>`.
  - Contoh: `pontoon/oc/big-pickle`, `pontoon/kilo/kilo-auto/free`, `pontoon/claude/sonnet-4-5`.
  - `<driver>` = id pendek tool: `oc`, `kilo`, `qwen`, `pi`, `omp`, `gemini`, `claude`, `codex`, `crush`, `aider`, dst.
  - `<model-leaf>` = id model tanpa prefix provider, selama unik di dalam driver itu.
  - **Tabrakan** (model leaf sama dari provider berbeda di driver yang sama): id memanjang jadi `pontoon/<driver>/<provider>/<model>`. Resolusi menerima kedua bentuk, jadi klien lama tetap jalan.
  - `pontoon list` menampilkan id kanonik + alias pendek.
- [x] **Model tool yang belum login tetap ditampilkan**, dengan status. Bukan disembunyikan.
- [x] **Eksekusi selalu lewat CLI.** Bridge tidak membaca OAuth token / keychain untuk memanggil provider langsung.
- [x] **Single API key** — satu `sk-pontoon-…` berlaku untuk semua driver, model, dan provider. Rotasi lewat `pontoon refresh`.
- [x] **TUI = monitoring** — read-only: driver, model, request aktif, log, throughput. Tidak ada prompt testing atau start/stop. Satu aksi opsional: rotate API key dengan konfirmasi.
- [x] **Nama project & binary: `pontoon`** — alias `bridge` opsional untuk kompatibilitas.

## Branding

- [x] Nama: **Pontoon** — metafora jembatan apung; prefix model `pontoon/`.
- [x] Binary `pontoon`; env prefix `PONTOON_`; config `~/.config/pontoon/`; state `~/.local/state/pontoon/`; cache `~/.cache/pontoon/`.
- [ ] Logo: wordmark huruf kecil "pontoon" dengan **senyum di bawah "oo"**.
- [ ] Versi terminal/ASCII untuk banner CLI:

```
pontoon
    ⌣⌣      (Unicode)
    \_/      (ASCII fallback)
```

- [ ] Turunkan dari logo: ikon aplikasi, warna aksen, dan panduan singkat di README.

## Status driver & model

| Status        | Arti                                                                  | Bisa dipakai?                          |
| ------------- | --------------------------------------------------------------------- | -------------------------------------- |
| `ready`       | tool terpasang, auth ok, minimal satu model pernah berhasil dipanggil | ya                                     |
| `listed`      | model terdeteksi dari katalog/config, belum diverifikasi              | ya, tapi bisa gagal dengan error jelas |
| `needs_login` | tool terpasang tapi auth belum ada                                    | tidak; balas 502 dengan pesan login    |
| `error`       | percobaan terakhir gagal                                              | tidak sampai diperbaiki                |
| `missing`     | binary tidak ditemukan                                                | tidak                                  |

## Alur produk (UX)

```
pontoon start      # daemon background: deteksi + cetak status
pontoon list       # tabel model dengan id kanonik
pontoon status     # URL + API key (masked) + kesehatan driver
pontoon detect     # paksa deteksi ulang
pontoon doctor     # diagnosis per driver
pontoon stop | restart | refresh
pontoon top        # dashboard monitoring (read-only)
```

Contoh `pontoon list`:

```
ID                              DRIVER  PROVIDER   STATUS
pontoon/oc/big-pickle          oc      opencode   ready
pontoon/kilo/kilo-auto/free    kilo    kilo       ready
pontoon/claude/sonnet-4-5      claude  anthropic  ready
pontoon/gemini/gemini-2.5-pro  gemini  google     needs_login
```

Klien lain memakai `base_url = http://127.0.0.1:8790/v1`, `api_key = sk-pontoon-…`,
`model = pontoon/<driver>/<model>`.

---

## Batasan wajib (non-negotiable)

- [ ] **Maksimal 300–350 baris per file.** Target normal ≤ 300; 350 adalah batas keras.
- [ ] **Modular**: satu file = satu tanggung jawab. Tidak ada "god module".
- [ ] **Dinamis**: daftar driver dan model berasal dari config, bukan `match`/`if` yang tersebar.
- [ ] **Tidak ada logika yang khas satu tool AI di core.** OpenCode/Kilo/Gemini dll hanya boleh muncul sebagai konfigurasi atau implementasi `Driver`, tidak di router/registry/server.
- [ ] **Tanpa duplikasi wiring**: penambahan driver baru tidak boleh mengubah `server.rs` atau `registry.rs`.
- [ ] **Line budget dijaga otomatis** (lihat task `scripts/check-size.sh`).

> Interpretasi "tanpa AI-centric": bridge tidak boleh mengasumsikan tool tertentu. Semua perbedaan tool diserap oleh `Driver` + config.

---

## Stack

```toml
tokio = { version = "1", features = ["full"] }
axum = "0.8"                  # router + SSE
reqwest = { version = "0.12", features = ["json", "rustls-tls"] }
serde = { version = "1", features = ["derive"] }
serde_json = "1"
tokio-stream = "0.1"
futures-util = "0.3"
clap = { version = "4", features = ["derive"] }
toml = "0.8"
anyhow = "1"
thiserror = "2"
tracing = "0.1"
tracing-subscriber = "0.3"
which = "7"
ratatui = "0.29"
crossterm = "0.28"
```

Dev: `insta` (snapshot parser), `wiremock` (fake OpenCode HTTP), `assert_cmd` (CLI), `tempfile`.
Tooling: `cargo fmt`, `cargo clippy -- -D warnings`, `cargo nextest`.

---

## Struktur target + budget baris

```
src/
  main.rs                 ~60    entrypoint, dispatch subcommand
  cli.rs                  ~250   clap definitions + handler
  config/
    mod.rs                ~120   load + merge env/TOML
    model.rs              ~200   struct config, defaults, validasi
  server/
    mod.rs                ~120   router, state, auth
    chat.rs               ~280   POST /v1/chat/completions (stream + non-stream)
    models.rs             ~120   GET /v1/models, /v1/models/{id}
    drivers.rs            ~100   GET /v1/drivers, /health
    sse.rs                ~150   encoder chunk OpenAI + stream helper
  registry.rs             ~220   gabung model, resolve id, cache
  catalog/
    mod.rs                ~120   baca tools.toml + validasi
    tools.toml            (data)  katalog driver, detection, parser, args
  driver/
    mod.rs                ~120   trait Driver, capabilities, status
    opencode.rs           ~300   driver HTTP
    kilo.rs               ~320   driver subprocess + JSONL
    command.rs            ~250   driver generik dari config
  parse/
    mod.rs                ~80    enum Parser + factory
    text.rs               ~60
    json_result.rs        ~110
    jsonl_kilo.rs         ~220
    jsonl_stream.rs       ~220
  prompt.rs               ~150   flatten OpenAI messages → prompt
  detect.rs               ~200   PATH + version + auth heuristic
  process.rs              ~180   spawn, kill tree, timeout, cap output
  error.rs                ~120   AppError → OpenAI error JSON
  tui/
    mod.rs                ~80    entry `pontoon top`
    dashboard.rs          ~300   layout + tick loop
    widgets.rs            ~220   tabel driver, log, sparkline
    state.rs              ~180   channel update model
tests/
  parsers/                fixture JSONL asli
  server.rs               integrasi fake driver
scripts/
  check-size.sh           ~40    gagal kalau ada file > 350 baris
```

Catatan: `opencode.rs` dan `kilo.rs` sengaja di batas atas; kalau membengkak, pecah ke `driver/opencode/` dan `driver/kilo/` (mod + collect + models).

---

## Prinsip desain

- **`Driver` trait** — `id()`, `detect()`, `list_models()`, `chat()`, `capabilities()`.
- **Registry dari config** — `config.drivers[]` menentukan driver mana yang aktif dan urutannya.
- **Parser sebagai enum** — `Parser::Text | JsonResult | JsonlKilo | JsonlStream`; tidak ada plugin dinamis, tapi aman dan teruji.
- **Satu jalur data**: `ChatRequest → Driver::chat → Delta stream → SSE encoder`. Semua backend lewat jalur yang sama.
- **Error seragam** — semua driver memetakan error ke `AppError`, tidak ada `anyhow` bocor ke response.
- **Secret hanya dari env**, config TOML bebas dibaca/ditulis.
- **Tidak ada polling** — dashboard didorong `mpsc`, bukan loop tanya.
- **Katalog sebagai data** — `catalog/tools.toml` mendefinisikan binari, path config, cara discovery model, args, parser, dan capability. Menambah tool = edit TOML, bukan core.
- **Discovery bertingkat** — `command` (tool punya perintah/API list model) → `config` (baca config tool) → `static` (katalog bawaan) → `probe` (verifikasi saat dipakai). Tampilkan sumbernya di `pontoon list --explain`.
- **Resolusi id menerima beberapa bentuk** — id kanonik, bentuk panjang saat tabrakan, dan alias; semua dicocokkan ke katalog yang dimuat.

---

## Katalog tool target

Driver yang mau didukung (dari daftar 9router + permintaan user):

Claude Code · Codex CLI · OpenCode · Kilo Code · Gemini CLI · Qwen Code · Crush · Aider · Factory Droid · Amp CLI · Pi · Oh My Pi (`omp`) · OpenClaw · jcode · Devin CLI · Grok Build · ForgeCode · Copilot CLI · Cursor Agent.

Klasifikasi per entri katalog:

- `drive` — punya mode non-interaktif + pilih model + output terstruktur → bisa jadi backend.
- `detect-only` — terdeteksi, tapi tidak bisa dijadikan backend (mis. ekstensi IDE: Cline, Continue, Roo, Cursor IDE).
- `manual` — perlu langkah user; tampilkan panduan, jangan klaim bisa dipanggil.

Sudah terverifikasi punya jalur headless: **Claude Code, Gemini CLI, Codex CLI**.
Belum diverifikasi: sisanya (isi flag & parser saat verifikasi per tool).

## Urutan driver

1. **Batch 1** — OpenCode, Kilo Code (port dari versi Bun, sudah terbukti)
2. **Batch 2** — Claude Code, Codex CLI, Gemini CLI (headless terverifikasi, format output berbeda)
3. **Batch 3** — Qwen Code, Crush, Aider (pola CLI sederhana)
4. **Batch 4** — Factory Droid, Amp CLI, Pi, Oh My Pi, Copilot CLI, Cursor Agent, OpenClaw, jcode, Devin CLI, Grok Build, ForgeCode
5. **Detect-only** — Cline, Continue, Roo (ekstensi IDE, bukan backend)

Batch 2 selesai = arsitektur driver generik terbukti. Batch 3+ dianggap penambahan katalog, bukan perubahan desain.

---

## Cross-platform (Linux / Windows / macOS)

- [ ] Kill process tree: process group di Unix, Job Object / `taskkill /T` di Windows
- [ ] Path config: XDG (Linux), `%APPDATA%` / `%LOCALAPPDATA%` (Windows), `~/Library/Application Support` (macOS)
- [ ] Deteksi binary: npm global menghasilkan shim `.cmd` / `.exe` di Windows
- [ ] Signal & shutdown: SIGTERM/SIGINT vs console events
- [ ] Daemon background: pid file di Unix, proses background di Windows
- [ ] TUI: pastikan crossterm + UTF-8/ANSI jalan di Windows Terminal
- [ ] Build matrix 3 target + CI test di ketiganya

---

## Fase

### Fase 0 — Spike (1–2 hari)

- [ ] `cargo new`, pasang stack minimal
- [ ] Server `axum` dengan `/health` + `/v1/models` statis
- [ ] SSE `/v1/chat/completions` dengan stream dummy
- [ ] Driver Kilo asli: spawn subprocess, parse JSONL, kirim delta
- [ ] Driver OpenCode asli: HTTP session + polling message
- [ ] Ukur: RSS idle, startup, LOC per file
- [ ] **Gate**: kalau spike terasa wajar, lanjut. Kalau tidak, evaluasi ulang keputusan Rust.

### Fase 1 — Core skeleton

- [ ] `error.rs`, `config/`, `driver/mod.rs`, `registry.rs`
- [ ] `server/mod.rs` + auth bearer + CORS
- [ ] `prompt.rs` (pindahkan `messagesToPrompt` + `contentToText` dari TS)
- [ ] `server/sse.rs` (format chunk OpenAI, `[DONE]`, usage opsional)
- [ ] Test unit untuk resolver id dan prompt flatten

### Fase 2 — Driver

- [ ] `driver/opencode.rs` (porting dari `src/backends/opencode.ts`)
- [ ] `driver/kilo.rs` (porting dari `src/backends/kilo.ts`)
- [ ] `parse/jsonl_kilo.rs` + fixture test dari `kiloModels.test.ts`
- [ ] `process.rs`: spawn, `start_new_session`, kill process group, timeout, cap output
- [ ] `driver/command.rs`: args template `{prompt}`/`{model}`, stdin vs argv
- [ ] `parse/jsonl_stream.rs`: parser generik untuk JSONL/stream-json
- [ ] Porting filter model (`opencodeModels.ts`, `kiloModels.ts`) + test
- [ ] Driver `command` generik diuji dengan 3 pilot terverifikasi: Claude Code, Gemini CLI, Codex CLI

### Fase 3 — Config + deteksi

- [ ] `pontoon.toml` (config runtime) + `catalog/tools.toml` (definisi tool): enabled, bin, args, parser, models, timeout, workdir
- [ ] `detect.rs`: `which` + `--version`, heuristik auth dari credential dir
- [ ] `GET /v1/drivers` dan `GET /health` per driver
- [ ] `pontoon doctor` dan `pontoon detect`
- [ ] Cache model ke `~/.cache/pontoon/models.json` + TTL
- [ ] Lazy discovery (on-demand / background), tidak pernah per request

### Fase 4 — CLI + TUI

- [ ] Subcommand: `serve`, `status`, `doctor`, `detect`, `models`, `top`, `start/stop/restart/refresh`
- [ ] Daemon + pid/log file (`~/.local/state/pontoon/`)
- [ ] `status`/`doctor` pakai tabel biasa (tanpa ratatui) agar startup tetap instan
- [ ] `tui/`: dashboard `ratatui` monitoring (driver, model, request log, throughput, active request)
- [ ] TUI read-only; satu aksi opsional: rotate API key dengan konfirmasi
- [ ] TUI membaca dari HTTP/state channel, bukan mengakses driver langsung
- [ ] Restore terminal saat panic/exit (guard `crossterm`)

### Fase 5 — Hardening

- [ ] Workdir throwaway per request untuk driver subprocess
- [ ] Flag deny tool / read-only per CLI (verifikasi satu per satu)
- [ ] Kill seluruh process tree saat abort/timeout
- [ ] Semaphore konkurensi global + per driver
- [ ] Batas prompt/output dengan error yang jelas
- [ ] `tracing` per driver + error terakhir di `/v1/drivers`
- [ ] Uji putus koneksi client saat streaming (cancel → child mati)

### Fase 6 — Migrasi

- [ ] Paritas perilaku dengan versi Bun (format SSE, id model, error)
- [ ] `scripts/check-size.sh` masuk CI/pre-commit
- [ ] Tulis ulang `README.md` (tidak Terax-specific)
- [ ] Arsipkan `TERAX-MODELS.md` sebagai contoh client
- [ ] Hapus source Bun setelah paritas terverifikasi

---

## Aturan anti-hardcode (checklist review)

- [ ] Nama tool AI tidak muncul di `server/`, `registry.rs`, `prompt.rs`
- [ ] Menambah driver = edit `pontoon.toml` (+ `driver/command.rs` kalau perlu parser baru)
- [ ] Tidak ada `match` besar berisi daftar CLI
- [ ] Tidak ada path/kredensial tool yang di-hardcode; semua lewat config/env
- [ ] Tidak ada `unwrap()`/`expect()` di jalur request
- [ ] Semua file ≤ 350 baris

---

## Keputusan yang masih terbuka

- [x] Skema id minimalis + status untuk tool belum login → lihat "Keputusan produk"
- [x] Arah data: bridge memanggil CLI, bukan sebaliknya
- [x] Target platform: **Linux, Windows, macOS** (wajib tangani kill process tree & path config per OS)
- [x] Scope TUI: **monitoring read-only** + aksi opsional rotate API key
- [x] Urutan driver: batch 1 (OpenCode, Kilo) → batch 2 (Claude, Codex, Gemini) → batch 3 (Qwen, Crush, Aider) → batch 4
- [x] Multi-token: **single token**, satu key untuk semua model/provider
- [x] Nama project & binary: `pontoon`

## Verifikasi per tool (diisi saat implementasi)

Untuk setiap tool di katalog, catat:

- [ ] binary + `--version`
- [ ] path config (untuk deteksi installed/configured)
- [ ] cara list model (command / API / config / static)
- [ ] flag prompt non-interaktif, stdin vs argv
- [ ] flag pilih model
- [ ] format output + parser yang dipakai
- [ ] flag deny tool / read-only / sandbox (wajib)
- [ ] batas prompt & timeout
- [ ] fixture output asli untuk test

---

## Risiko

1. **Async ownership** di jalur streaming + subprocess + shared state — sumber bug utama.
2. **Output CLI heterogen** — parse longgar dulu (`serde_json::Value`), jangan struct ketat.
3. **`kill_on_drop` tidak cukup** — child yang exit tetap harus di-reap; agent CLI bisa punya anak sendiri, perlu kill process group.
4. **Discovery model tidak universal** — sebagian auto, sebagian statis dari config. Jangan janji auto-detect semua.
5. **Tool use / efek samping** — CLI agent headless bisa menulis file; alasan utama tetap chat-only.
6. **Scope creep TUI** — ratatui mudah bikin ketagihan; jaga tetap read-only dulu.

---

## Status implementasi (Rust rewrite)

- [x] `cargo init` + seluruh module tree Rust (setiap file ≤350 baris, dicek `scripts/check-size.sh`)
- [x] Katalog data `src/catalog/tools.toml` (19 tools) + override `~/.config/pontoon/tools.toml`
- [x] Driver OpenCode (HTTP) dan Kilo (subprocess JSONL) — terverifikasi end-to-end
- [x] Driver generik untuk Claude Code, Codex CLI, Gemini CLI, Qwen Code (katalog + parser)
- [x] Registry model `pontoon/<driver>/<leaf>` + fallback provider + alias lama
- [x] Server axum: `/v1/models`, `/v1/models/{id}`, `/v1/chat/completions` (SSE), `/health`, `/api/status`, `/api/key/rotate`
- [x] CLI: start/serve/stop/restart/status/list/detect/doctor/refresh/logs/top
- [x] TUI read-only (drivers, model count, request metrics, rotate key dengan konfirmasi)
- [x] API key tunggal `sk-pontoon-...` (0600, constant-time), XDG paths
- [x] Stream + non-stream diuji lewat Kilo dan OpenCode; usage OpenCode terbaca
- [x] README, LICENSE (Apache-2.0), .gitignore, `scripts/check-size.sh`
- [ ] Verifikasi langsung Claude/Codex/Gemini/Qwen di mesin yang punya CLI-nya
- [ ] Tambah fixture test parser untuk output asli tiap CLI
- [x] Milestone repo: `git init` (sha256) → merge history remote → push `main` ke `git@github.com:daudonhere/pontoon.git`
- [x] Daemon baru berjalan di `http://127.0.0.1:8790/v1`; daemon Bun lama dihentikan
