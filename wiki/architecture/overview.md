---
sources:
  - Cargo.toml
  - scripts/arch-check.sh
---

# Ore (Rune) — Architecture

เกี่ยวข้อง: [แผนที่ crate](crates.md), [Feature pattern](features.md), [Data flow](data-flow.md)

Rust 2024 · [Rune](https://github.com/anomalyco/rune) (GPU UI, pin `dev` rev) · rune-kit · macOS / Windows / Linux

โครงสร้างเอาแบบ progressive disclosure ของ [`opencode-rune`](https://github.com/anomalyco/opencode-rune):
เริ่มจากชั้นบนสุด ลงไปชั้นล่างเฉพาะตอนที่ feature ต้องการ

Ore นี้มาแทน [Ore ตัวเดิม](https://github.com/khonlabs/Ore) (SwiftUI, macOS) ซึ่งหน้าอื่นเรียกว่า "ของเดิม" หรือ "ต้นฉบับ". การย้ายเสร็จแล้ว;
แผนและสิ่งที่ตั้งใจให้ต่างจากเดิมทีละข้ออยู่ใน `git show 19eaed7:docs/MIGRATION.md`

## หลักการ

1. **Local-first** — UI อ่านเมลจาก `MailStore` ใน memory เท่านั้น ไม่เรียก network หรือ disk ตรง; disk เป็นสำเนาที่
   thread ของมันเองเขียนตามหลัง (`ore-store`)
2. **UI ส่ง intent ไม่ใช่ mechanics** — `MailIntent::one(Action::Archive, id)` → store ตัดสินเองตาม account:
   folder ย้ายไป mailbox ที่ role เป็น `Archive` (ไม่ว่าชื่ออะไร), label เอา label Inbox ออก
3. **Role-driven ไม่ใช่ name-driven** — พฤติกรรมผูกกับ `MailboxRole` ไม่ใช่ชื่อ mailbox
4. **Feature ไม่รู้จักกัน** — แต่ละ feature ประกาศ `*Host` trait ของตัวเอง; app เป็นที่เดียวที่ทุก feature มาเจอกัน
5. **ชั้น dependency ชี้ลงอย่างเดียว** — บังคับด้วย `scripts/arch-check.sh`

ทิศทาง dependency:

```text
apps/desktop ──▶ features/* ──▶ crates/ore-ui ──▶ rune, rune-kit
      │              │
      ├──────────────┼────────▶ crates/ore-ai ──▶ ore-core, serde_json, percent-encoding, base64
      ├──────────────┼────────▶ crates/ore-calendar ──▶ ore-core, jiff, jiff-tzdb
      ├──────────────┴────────▶ crates/ore-core ──▶ jiff
      ├─▶ crates/ore-mime ──────────▲
      ├─▶ crates/ore-store ─────────┤ ──▶ rusqlite (SQLite bundled), ore-calendar, ore-ai, serde_json
      ├─▶ crates/ore-sync ──────────┘
      ├─▶ crates/ore-imap, ore-smtp ──▶ crates/ore-net
      ├─▶ crates/ore-oauth ──▶ crates/ore-net, ore-core, serde_json, sha2
      ├─▶ crates/ore-keychain ──▶ keyring-core + store ของแต่ละ platform
      ├─▶ crates/ore-update ──▶ rune-update (+ rune-core บน Windows; rev เดียวกับ rune)
      ├─▶ crates/ore-webview ──▶ ore-mime, ore-core, wry (macOS, Windows), raw-window-handle, serde_json
      ├─▶ rune-notify (notifications ของระบบ; rev เดียวกับ rune)
      └─▶ crates/ore-net ──▶ ureq, rustls (platform verifier)
```

`ore-ui` ไม่รู้จัก `ore-core` (ไม่รู้เรื่องเมล): feature แปลงค่า domain เป็น string/flag ให้ widget เอง

feature ไม่ depend `ore-imap`, `ore-keychain`, `ore-mime`, `ore-net`, `ore-oauth`, `ore-smtp`, `ore-store`, `ore-sync`, `ore-update` หรือ `ore-webview` (arch-check บังคับ): สิ่งที่ feature ต้องใช้ (`OutgoingMessage`, `Prefill`, `Body`,
`Attachment`, `Document`) เป็น type ของ `ore-core` ส่วน `ore-mime` แปลง bytes ↔ type เหล่านั้นให้ชั้นที่คุยกับ disk
และ network, และ app เป็นคนอ่าน `Body` เป็น `Document` ให้ reader

feature depend `ore-ai` ได้ เพราะมันเป็น domain ล้วนแบบ `ore-core`: feature สร้าง `Task` และแสดง `Text` / `Failure` ส่วน
การส่ง request, key ใน keychain และ worker เป็นของ app

## Rules (scripts/arch-check.sh)

1. Rune pin แค่ใน root `Cargo.toml`, rev เดียวกันทุกบรรทัด (รวม `[patch.crates-io]`)
2. `crates/` ห้าม depend `features/` หรือ `apps/`; feature ห้าม depend feature อื่น, `apps/`, `ore-imap`, `ore-keychain`,
   `ore-mime`, `ore-net`, `ore-oauth`, `ore-smtp`, `ore-store`, `ore-sync`, `ore-update` หรือ `ore-webview` (`ore-core`, `ore-calendar` และ
   `ore-ai` เป็น domain ล้วน ใช้ได้)
3. feature crate ชื่อ `ore-feature-<folder>`
4. ทุก crate ของ Ore มี `#![forbid(unsafe_code)]` (FFI ในอนาคตแยกเป็น leaf module ที่ allow เฉพาะจุด)
5. ไฟล์ `.rs` ไม่เกิน 800 บรรทัด (test อยู่ใน `tests.rs` ข้าง ๆ)
