---
sources:
  - Cargo.toml
  - apps/desktop/src/lib.rs
  - scripts/arch-check.sh
---

# Ore (Rune) — Architecture

เกี่ยวข้อง: [แผนที่ crate](crates.md), [Feature pattern](features.md), [Data flow](data-flow.md)

Rust 2024 · [Rune](https://github.com/anomalyco/rune) (GPU UI, pin `dev` rev) · rune-kit · macOS / Windows / Linux

โครงสร้างเอาแบบ progressive disclosure ของ [`opencode-rune`](https://github.com/anomalyco/opencode-rune):
เริ่มจากชั้นบนสุด ลงไปชั้นล่างเฉพาะตอนที่ feature ต้องการ

Ore นี้มาแทน [Ore ตัวเดิม](https://github.com/khonlabs/Ore) (SwiftUI, macOS) ซึ่งหน้าอื่นเรียกว่า "ของเดิม" หรือ "ต้นฉบับ". การย้ายเสร็จแล้ว;
แผนและสิ่งที่ตั้งใจให้ต่างจากเดิมทีละข้ออยู่ใน `git show 19eaed7:docs/MIGRATION.md`

## อ่านโค้ดครั้งแรก

ทุกไฟล์บอกเรื่องของมันเองใน `//!` ที่หัวไฟล์ อ่านตามลำดับนี้แล้วเห็นทั้งแอป:

1. `apps/desktop/src/lib.rs` — `spec()` คือ Ore ทั้งตัว: `App::new` สร้าง state, `App::poll` ดูทุกอย่างใหม่ทุก frame, `shell::view` วาด, `shell::on_key` อ่านคีย์
2. `app.rs` — struct `App`: state ทั้งหมดของหน้าต่าง หนึ่ง field ต่อหนึ่งเรื่อง และแทบทุกเรื่องอยู่ในไฟล์ชื่อของมันใน `app/`
3. `app/poll.rs` — ขั้นของหนึ่ง frame และนาฬิกาเดียวที่ปลุกหน้าต่าง ([Data flow](data-flow.md))
4. `features/sidebar/src/lib.rs` — feature ที่เล็กพอจะอ่านจบในครั้งเดียว กับ `hosts/sidebar.rs` ที่ต่อมันเข้ากับ `App` ([Feature pattern](features.md))
5. `crates/ore-core/src/store.rs` — `MailStore`: เมลทั้งหมด และทางเดียวที่เมลเปลี่ยน

## จะแก้อะไร เริ่มที่ไหน

| จะเพิ่ม | เริ่มที่ | แล้วไปต่อที่ |
|---|---|---|
| สิ่งที่ทำกับเมลได้ | `Action` (`ore-core/src/intent.rs`) และที่ที่มันพาเมลไป (`store/apply.rs`); คำขอถึง server ตามมาจากที่นั้นเอง | `Command` ใน `features/reader/src/triage.rs`: toolbar, คีย์ และเมนูใช้ชุดเดียวกัน ([จัดการเมล](../mail/triage.md)) |
| คีย์ลัด | ตาราง `Binding` ของเจ้าของคำสั่ง ([คีย์ลัด](../app/shortcuts.md)); Settings › Shortcuts แสดงตามตารางเอง | `shell/menus.rs` ถ้ามันควรอยู่ใน [menu bar](../app/menu-bar.md) |
| ตัวเลือกใน Settings | `Choices` และ `Choice` (`features/settings/src/choices.rs`) | อ่านและเก็บใน `app/prefs.rs` แล้ววาดแถวในหน้าของมัน ([Settings](../app/settings.md)) |
| สิ่งที่ต้องอยู่ข้าม launch | journal ของ `MailStore` (`store/saving.rs`) | `ore-store`: migration ใน `schema.rs`, แล้ว `save.rs` กับ `load.rs` ([schema](../storage/schema.md)) |
| สิ่งที่รอเวลา | หนึ่งบรรทัดใน `next_due` (`app/poll.rs`) | ไม่มี: ทุก poll ดูเองว่าอะไรถึงเวลา |
| งานที่ช้า | `Workers` (`app/workers.rs`) | รับคำตอบใน `App::poll` และบอก `App::is_settled` ว่ายังรออยู่ |
| สิ่งที่ขอ server ได้ | trait `Session` (`ore-sync/src/session.rs`) | session ของแต่ละ provider รวมถึง demo server ที่ test ใช้ ([Sync ต่อ account](../sync/account-sync.md)) |
| หน้าตาใหม่ | scene ใน `app/scenes.rs` ให้ `--snap` ถ่ายได้ | สี ระยะ และ widget จาก `ore-ui` ([Design system](../design/design-system.md)) |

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
      │              ├────────▶ crates/ore-page ──▶ ore-layout ──▶ ore-core
      │              │                      └─────▶ ore-ui
      ├──────────────┼────────▶ crates/ore-ai ──▶ ore-core, serde_json, percent-encoding, base64
      ├──────────────┼────────▶ crates/ore-calendar ──▶ ore-core, jiff, jiff-tzdb
      ├──────────────┴────────▶ crates/ore-core ──▶ jiff
      ├─▶ crates/ore-store ──▶ ore-core, ore-calendar, ore-ai, rusqlite (SQLite bundled)
      ├─▶ crates/ore-sync ──▶ ore-core, ore-calendar, ore-mime, ore-imap, ore-smtp, ore-oauth, ore-keychain, ore-net
      ├─▶ crates/ore-mime ──▶ ore-core
      ├─▶ crates/ore-oauth ──▶ ore-core, ore-net
      ├─▶ crates/ore-keychain ──▶ ore-core, keyring-core + store ของแต่ละ platform
      ├─▶ crates/ore-net ──▶ ureq, rustls (platform verifier); ore-imap และ ore-smtp อยู่บนมัน
      ├─▶ crates/ore-update ──▶ rune-update (+ rune-core บน Windows; rev เดียวกับ rune)
      ├─▶ crates/ore-webview ──▶ ore-core, ore-mime, wry (macOS และ Windows เท่านั้น)
      └─▶ rune-notify (notifications ของระบบ; rev เดียวกับ rune)

apps/setup ──▶ crates/ore-update
apps/patch ──▶ rune-update
```

`ore-ui` ไม่รู้จัก `ore-core` (ไม่รู้เรื่องเมล): feature แปลงค่า domain เป็น string/flag ให้ widget เอง

feature depend ได้เฉพาะ domain ล้วน (`ore-core`, `ore-calendar`, `ore-ai`) และส่วน UI (`ore-ui`, `ore-page`): crate ที่คุยกับ disk, network, keychain, server หรือ web view ของระบบ
เป็นของ app (arch-check บังคับ). สิ่งที่ feature ต้องใช้ (`OutgoingMessage`, `Prefill`, `Body`, `Attachment`, `Document`) จึงเป็น type ของ `ore-core` ส่วน `ore-mime` แปลง bytes ↔ type
เหล่านั้นให้ชั้นที่คุยกับ disk และ network, และ app เป็นคนอ่าน `Body` เป็น `Document` ให้ reader. ผู้ช่วยก็แบ่งแบบเดียวกัน: feature สร้าง `Task` และแสดง `Text` / `Failure` ส่วน
การส่ง request, key ใน keychain และ worker เป็นของ app

กฎที่ตรวจได้อยู่ใน `scripts/arch-check.sh` กฎที่ต้องใช้วิจารณญาณอยู่ใน [AGENTS.md](../../AGENTS.md)
