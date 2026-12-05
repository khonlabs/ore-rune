# Ore (Rune) — Architecture

Rust 2024 · [Rune](https://github.com/anomalyco/rune) (GPU UI, pin `dev` rev) · rune-kit · macOS / Windows / Linux

โครงสร้างเอาแบบ progressive disclosure ของ [`opencode-rune`](https://github.com/anomalyco/opencode-rune):
เริ่มจากชั้นบนสุด ลงไปชั้นล่างเฉพาะตอนที่ feature ต้องการ

## หลักการ

1. **Local-first** — UI อ่านเมลจาก `MailStore` เท่านั้น ไม่เรียก network ตรง
2. **UI ส่ง intent ไม่ใช่ mechanics** — `MailIntent::one(Action::Archive, id)` → store ตัดสินเองตาม account:
   folder ย้ายไป mailbox ที่ role เป็น `Archive` (ไม่ว่าชื่ออะไร), label เอา label Inbox ออก
3. **Role-driven ไม่ใช่ name-driven** — พฤติกรรมผูกกับ `MailboxRole` ไม่ใช่ชื่อ mailbox
4. **Feature ไม่รู้จักกัน** — แต่ละ feature ประกาศ `*Host` trait ของตัวเอง; app เป็นที่เดียวที่ทุก feature มาเจอกัน
5. **ชั้น dependency ชี้ลงอย่างเดียว** — บังคับด้วย `scripts/arch-check.sh`

## โครงสร้าง

```text
ore-rune/
├── apps/
│   └── desktop/            ore-desktop: composition root (lib `ore_desktop` + binary `ore`)
│       └── src/
│           ├── main.rs     binary บาง ๆ: เรียก ore_desktop::run()
│           ├── lib.rs      AppSpec, window chrome, run()
│           ├── app.rs      struct App (state ของหน้าต่าง), Selection, scenes, perform(intent)
│           ├── hosts.rs    impl SidebarHost / MessageListHost / ReaderHost for App
│           └── shell/      view.rs (SplitView: sidebar | list | reader) · keys.rs (คีย์ทั้งหน้าต่าง)
├── features/               Tier 2: feature crate ละหนึ่งความสามารถ ห้าม depend กันเอง
│   ├── sidebar/            ore-feature-sidebar: unified scopes + mailbox ต่อ account + unread badge
│   ├── message-list/       ore-feature-message-list: virtual rows (cache ต่อ scope+revision), step(±1)
│   └── reader/             ore-feature-reader: conversation + actions (Archive/Trash, Read, Flag)
├── crates/                 Tier 3: ชั้นล่างที่ทุก feature ใช้ร่วม
│   ├── ore-core/           domain ล้วน (ไม่มี UI/GPU/IO): Account, Mailbox, Message, Scope, MailIntent,
│   │                       MailStore (index, threads, apply/undo, search), SearchQuery, OutgoingMessage, fixture
│   ├── ore-mime/           รูปแบบเมล RFC 5322/MIME (ฟังก์ชันล้วนบน bytes): parser, body layout, HTML → text,
│   │                       builder, mailto: — ใช้โดย persistence และ providers ไม่ใช่ feature
│   └── ore-ui/             design system บน rune-kit: Theme/Scheme (ink + signal), 8pt grid, icons, format, widgets
└── scripts/arch-check.sh   guardrails
```

ทิศทาง dependency:

```text
apps/desktop ──▶ features/* ──▶ crates/ore-ui ──▶ rune, rune-kit
      │              │
      ├──────────────┴────────▶ crates/ore-core ──▶ jiff
      └─▶ crates/ore-mime ──────────▲
```

`ore-ui` ไม่รู้จัก `ore-core` (ไม่รู้เรื่องเมล): feature แปลงค่า domain เป็น string/flag ให้ widget เอง

feature ไม่ depend `ore-mime`: สิ่งที่ feature ต้องใช้ (`OutgoingMessage`, `Prefill`, `Body`, `Attachment`) เป็น type
ของ `ore-core` ส่วน `ore-mime` แปลง bytes ↔ type เหล่านั้นให้ชั้นที่คุยกับ disk และ network

## Mail format (`ore-mime`)

เมลที่เข้ามาเป็นข้อมูลจากใครก็ได้ที่ส่งเมลได้ ทุก reader จึง lenient (อ่านเมลพัง ๆ ในโลกจริงได้) และ **linear ใน
ขนาด input เสมอ** ไม่ว่าจะถูกประดิษฐ์มาอย่างไร (encoded words ที่ไม่ปิด, tag ที่ไม่ปิด, multipart นับแสน part,
grapheme ที่มี combining mark นับแสน) — test ของแต่ละ module มี input แบบนี้ขนาด 1 MB

- **อ่าน:** `ParsedMessage::parse(&bytes)` → `part::parse` (tree ที่ยืม body จาก bytes ไม่ copy; จำกัด
  `MAX_DEPTH` 24 ชั้น, `MAX_PARTS` 1,000 node) → `Layout` ตัดสินจาก `Outline` (tree ที่ไม่มี body) ว่าแสดงอะไรและ
  อะไรเป็นไฟล์ → `content()` คืน `ore_core::Body` + preview + `Attachment` ที่ชื่อไฟล์ถูก sanitize แล้ว
  - `Layout` ใช้ร่วมกันทุก provider: IMAP BODYSTRUCTURE และ Gmail payload สร้าง `Outline` เองได้โดยไม่ต้องมี bytes
  - `HeaderSummary::of_message` อ่านแค่ header block (sync ไม่ต้อง parse ไฟล์แนบ)
- **เขียน:** `builder::build(&OutgoingMessage, Purpose, Stamp)` — `Stamp { date, unique }` มาจากผู้เรียก builder
  จึงไม่อ่านนาฬิกาหรือสุ่มเอง (bytes เดิมทุกครั้งสำหรับ stamp เดิม); ทุกค่าที่มาจากเมลขาเข้า (ชื่อ, id, ชื่อไฟล์)
  ผ่าน `single_line`/`addr_spec` ก่อนลง header และทุกบรรทัดไม่เกิน 998 octets
- **`mailto:`** อ่านได้แค่ to/cc/bcc/subject/body: link มาจากเว็บไหนก็ได้ จึงทำได้แค่เติม composer

## Feature pattern

feature ทุกตัวหน้าตาเดียวกัน:

```rust
pub trait SidebarHost: 'static {               // สิ่งที่ feature ต้องการจาก app — เท่านั้น
    fn store(&self) -> &MailStore;
    fn selected_scope(&self) -> Scope;
    fn select_scope(&mut self, scope: Scope, tx: &mut Tx);
}

pub fn view<H: SidebarHost>(host: &H, scheme: &Scheme) -> El   // generic เฉพาะที่ขอบ callback ของ El
```

- handler ใน view เป็น `move |host: &mut H, tx| host.select_scope(scope, tx)` — feature ไม่รู้ว่า `H` คือ `App`
- state ที่เป็นของ feature เอง (เมื่อมี) อยู่ใน struct ของ feature แล้ว host trait คืน `&FooState` / `&mut FooState`
- **พฤติกรรมที่มี mode/phase** (drag, request/retry, compose/send, sync) ต้องเป็น state machine ชัด ๆ:
  `enum State` ที่แต่ละ variant ถือเฉพาะข้อมูลที่ valid + `fn step(&mut State, Event) -> Effects` ที่คืน effect
  ไม่ทำเอง (`rune::machine`) — ห้ามใช้ `bool`/`Option`/timestamp หลายตัวประกอบกันแทน mode

### เพิ่ม feature ใหม่

1. `features/<id>/` → crate ชื่อ `ore-feature-<id>`, `#![forbid(unsafe_code)]`, depend ได้แค่ `ore-core`, `ore-ui`, `rune`, `rune-kit`
2. เพิ่มใน `members` และ `[workspace.dependencies]` ของ root `Cargo.toml`
3. ประกาศ `<Name>Host` trait + `view`
4. `apps/desktop/Cargo.toml` เพิ่ม dependency → `hosts.rs` เพิ่ม `impl <Name>Host for App` → วางใน `shell/view.rs`
5. `scripts/arch-check.sh`

## Data flow

**อ่าน:** `MailStore` → `*Host::store()` → `view` (ทุก frame ที่ state เปลี่ยน; idle window ไม่วาดอะไร)
- สิ่งที่ต้องรวมจากหลาย list (All Inboxes, All Mail) คำนวณครั้งเดียวต่อ `MailStore::revision()` ผ่าน `rune::Derived`
  (`message_list::rows`) ไม่ใช่ทุกแถว

**เขียน:** ปุ่ม/คีย์ → `MailIntent` → `ReaderHost::apply` → `App::perform` → `MailStore::apply` → `Undo`
- `perform` ดูแล selection: ถ้าเมลที่เปิดอยู่ออกจาก list ที่เปิด (archive) จะเปิดเมลที่เลื่อนขึ้นมาแทนที่แถวนั้น
- `Undo` ล่าสุดเก็บไว้ให้ ⌘Z; การ mark read เพราะเปิดอ่านไม่นับเป็นการกระทำที่ต้อง undo
- error จาก store ไม่ panic: กลายเป็น `App::notice` แสดงแถบล่างจน dismiss

**ต่อไป (providers):** sync worker นอก UI thread (`rune::task::serve`) → `ChangeSet` → `MailStore::apply` →
wake `poll` → view. เริ่มงานช้า (network, index) ใน `on_ready` หลัง frame แรกเสมอ

## Design system (`ore-ui`)

- **8pt grid** — ระยะทุกค่ามาจาก `ore_ui::space` (`XS`=4 half-step, `SM`=8, `MD`=16, `LG`=24, `XL`=32); test ตรวจว่าทุก token อยู่บน grid
- **สี (ink + signal)** — `Theme::ore()` สร้าง `Kit` จาก `PaletteSeed` ครั้งเดียวตอน launch (light: page #FFFFFF, ink #161616 · dark: page #161616, ink #F2F2F2)
  - **signal** vermilion (#D2460F / #E85A28) ใช้เฉพาะ unread dot และ flag
- **ตัวอักษร** — ใช้ `k.ty.*` ของ rune-kit (`ui`, `ui_medium`, `small`, `body`, `body_medium`)
- **ไอคอน** — `ore_ui::icons` เป็น SVG 16pt `currentColor`

## Rules (scripts/arch-check.sh)

1. Rune pin แค่ใน root `Cargo.toml`, rev เดียวกันทุกบรรทัด (รวม `[patch.crates-io]`)
2. `crates/` ห้าม depend `features/` หรือ `apps/`; feature ห้าม depend feature อื่นหรือ `apps/`
3. feature crate ชื่อ `ore-feature-<folder>`
4. ทุก crate ของ Ore มี `#![forbid(unsafe_code)]` (FFI ในอนาคตแยกเป็น leaf module ที่ allow เฉพาะจุด)
5. ไฟล์ `.rs` ไม่เกิน 800 บรรทัด (test อยู่ใน `tests.rs` ข้าง ๆ)

## Bump Rune

1. ดู `git show <rev>:Cargo.toml` ใน repo Rune → เทียบรายการ `[patch.crates-io]`
2. เปลี่ยน rev ทุกบรรทัดใน root `Cargo.toml` + toolchain ใน `rust-toolchain.toml` ให้ตรงกับ Rune
3. `cargo check` ต้องไม่มี `Patch ... was not used` → `scripts/arch-check.sh`
