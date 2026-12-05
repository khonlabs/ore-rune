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
│           ├── app.rs      struct App (state ของหน้าต่าง), Selection, scenes, perform(intent), setup/poll
│           ├── app/bodies  Document + รูปของเมลที่ reader แสดง (อ่าน body, decode รูป, fetch รูปจากเว็บ)
│           ├── hosts.rs    impl SidebarHost / MessageListHost / ReaderHost for App
│           └── shell/      view.rs (SplitView: sidebar | list | reader) · keys.rs (คีย์ทั้งหน้าต่าง)
├── features/               Tier 2: feature crate ละหนึ่งความสามารถ ห้าม depend กันเอง
│   ├── sidebar/            ore-feature-sidebar: unified scopes + mailbox ต่อ account + unread badge
│   ├── message-list/       ore-feature-message-list: virtual rows (cache ต่อ scope+revision), step(±1)
│   └── reader/             ore-feature-reader: conversation + actions (Archive/Trash, Read, Flag), เนื้อหาเมล
│                           (Document → El), ขออนุญาตโหลดรูปจากเว็บ, ถามก่อนเปิดลิงก์ที่หลอกตา
├── crates/                 Tier 3: ชั้นล่างที่ทุก feature ใช้ร่วม
│   ├── ore-core/           domain ล้วน (ไม่มี UI/GPU/IO): Account, Mailbox, Message, Scope, MailIntent,
│   │                       MailStore (index, threads, apply/undo, search), Document (เนื้อหาเมลที่แสดงได้อย่างปลอดภัย),
│   │                       SearchQuery, OutgoingMessage, fixture
│   ├── ore-mime/           รูปแบบเมล RFC 5322/MIME (ฟังก์ชันล้วนบน bytes): parser, body layout, HTML/text → Document,
│   │                       HTML → text, builder, mailto: — ใช้โดย app, persistence และ providers ไม่ใช่ feature
│   ├── ore-net/            request ไปเว็บ: HTTPS เท่านั้น, จำกัดเวลาและขนาด, บอก server ให้น้อยที่สุด (ureq + rustls)
│   └── ore-ui/             design system บน rune-kit: Theme/Scheme (ink + signal), 8pt grid, prose, icons, format, widgets
└── scripts/arch-check.sh   guardrails
```

ทิศทาง dependency:

```text
apps/desktop ──▶ features/* ──▶ crates/ore-ui ──▶ rune, rune-kit
      │              │
      ├──────────────┴────────▶ crates/ore-core ──▶ jiff
      ├─▶ crates/ore-mime ──────────▲
      └─▶ crates/ore-net ──▶ ureq (rustls, platform verifier)
```

`ore-ui` ไม่รู้จัก `ore-core` (ไม่รู้เรื่องเมล): feature แปลงค่า domain เป็น string/flag ให้ widget เอง

feature ไม่ depend `ore-mime` หรือ `ore-net`: สิ่งที่ feature ต้องใช้ (`OutgoingMessage`, `Prefill`, `Body`,
`Attachment`, `Document`) เป็น type ของ `ore-core` ส่วน `ore-mime` แปลง bytes ↔ type เหล่านั้นให้ชั้นที่คุยกับ disk
และ network, และ app เป็นคนอ่าน `Body` เป็น `Document` ให้ reader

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
- **Document:** `document::of_body(&Body)` อ่าน HTML (หรือ text เมื่อไม่มี HTML) เป็น `ore_core::Document` — ดูหัวข้อถัดไป

## เนื้อหาเมล (Document)

HTML ในเมลมาจากใครก็ได้ จึง **อ่าน ไม่ run**: `Document` บอกได้แค่สิ่งที่แสดงได้อย่างปลอดภัย

- **`ore_core::Document`** — block (ย่อหน้า, หัวข้อ, pre, quote, list, ตารางข้อมูล, แถวรูป, เส้นคั่น) ของ `Text`
  ที่มี style (หนา, เอียง, ขีดเส้นใต้, ขีดฆ่า, code) และลิงก์; ไม่มีสี ฟอนต์ script หรือขนาดใด ๆ นอกจากขนาดรูป
  - ลิงก์เป็น `Href` (web หรือ mail เท่านั้น); `Href::risks` บอกว่าลิงก์หลอกตาไหม (user name หน้า host, IDN,
    IP ตรง ๆ, ข้อความลิงก์เป็น address อื่น) โดยเทียบกับ `Document::link_texts`
  - รูปอ้าง `SourceId` ในตาราง `sources` ของ document (source เดียวโหลดครั้งเดียวแม้แสดงหลายที่):
    `Attached` (cid: ของเมลเอง), `Embedded` (data:), `Remote` (https: เสมอ — http ถูกเปลี่ยนเป็น https)
- **`ore_mime::document`** — tokenizer + CSS เท่าที่จำเป็น (ซ่อน, pre, หนา/เอียง) + flow → `Document`;
  linear ในขนาด input, nest ไม่เกิน `MAX_NESTING` 16, ตารางไม่เกิน `MAX_COLUMNS` 12 (กว้างกว่านั้นถือเป็นตารางจัดหน้า),
  รูปไม่เกิน `MAX_IMAGES` 256 source; web address ที่เขียนเป็นข้อความกลายเป็นลิงก์
- **reader (`features/reader`)** — `body.rs` วาด `Document` เป็น selection เดียวทั้งหน้า (copy เป็น plain text
  ย่อหน้าห่างกัน, list copy พร้อม marker); ระยะและตัวอักษรจาก `ore_ui::prose`; ลิงก์สี ink ขีดเส้นใต้จาง ๆ
  (ไม่ใช้ signal); ลิงก์ที่เสี่ยงขึ้น dialog บอกเหตุผล และแสดง address โดยเน้น host แบบ address bar ก่อนเปิด
  (`links.rs`; Cancel เป็นปุ่ม default ที่ Return/Space/Escape ไปถึง, เปิดลิงก์ได้ต้องกด Open Link เท่านั้น); รูปจากเว็บซ่อนไว้จนผู้ใช้กด
  Load Images ทีละข้อความ (ระหว่างนั้นแสดง alt text)
- **app (`app/bodies`)** — ผ่าน `ReaderHost::{document, picture}`:
  - body ไม่เกิน 64 KB อ่านใน frame ที่เปิด (~1 ms) ไม่ให้ preview กระพริบ; ยาวกว่านั้นอ่านบน worker
    (`rune::task::spawn`) ระหว่างนั้นแสดง preview
  - รูป decode บน image worker ของ Rune (`ImageCache::load_with_limits`, ไม่เกิน 4096 px ต่อด้าน / 16 Mpx);
    แต่ละรูปเป็น state machine `Slot` (Fetching → Decoding → Decoded | Missing)
  - รูปจากเว็บ fetch เฉพาะข้อความที่ผู้ใช้อนุญาต ผ่าน `ore_net::Fetch` ที่ inject ได้ (test ไม่ออกเน็ต) ทีละไม่เกิน
    4 request (`app/bodies/fetch.rs`); job ที่ยังรอของข้อความที่ปิดไปแล้วถูกทิ้ง
  - เก็บ Document + รูปของข้อความที่แสดงอยู่ และ 8 ข้อความล่าสุด; ที่เหลือปล่อย
- **`ore-net`** — `Web` (ureq agent เดียว): HTTPS เท่านั้นรวม redirect (ไม่เกิน 5), cert ตรวจแบบเดียวกับ browser
  ของ OS (platform verifier), timeout 30 s, รูปไม่เกิน 8 MB, ไม่ส่ง cookie หรือ referrer, user agent กลาง ๆ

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

**งานนอก UI thread:** `AppSpec::setup` ส่ง waker ให้ `App::setup`; worker ทำงานเสร็จแล้ว wake → `App::poll`
รับผลและเริ่มงานที่หน้าต่างต้องการตอนนี้ (เช่น body ของข้อความที่เพิ่งเปิด) → คืน `true` เฉพาะเมื่อสิ่งที่วาดเปลี่ยน
- handler ที่เปลี่ยน state ทำให้ `poll` รันซ้ำใน frame เดียวกันก่อน view commit: เปิดข้อความแล้วเห็นเนื้อหาทันที
- `--settle` snapshot รอจน `App::is_settled` (body อ่านครบ รูป decode ครบ)

**ต่อไป (providers):** sync worker นอก UI thread (`rune::task::serve`) → `ChangeSet` → `MailStore::apply` →
wake `poll` → view. เริ่มงานช้า (network, index) ใน `on_ready` หลัง frame แรกเสมอ

## Design system (`ore-ui`)

- **8pt grid** — ระยะทุกค่ามาจาก `ore_ui::space` (`XS`=4 half-step, `SM`=8, `MD`=16, `LG`=24, `XL`=32); test ตรวจว่าทุก token อยู่บน grid
- **สี (ink + signal)** — `Theme::ore()` สร้าง `Kit` จาก `PaletteSeed` ครั้งเดียวตอน launch (light: page #FFFFFF, ink #161616 · dark: page #161616, ink #F2F2F2)
  - **signal** vermilion (#D2460F / #E85A28) ใช้เฉพาะ unread dot และ flag
- **ตัวอักษร** — ใช้ `k.ty.*` ของ rune-kit (`ui`, `ui_medium`, `small`, `body`, `body_medium`)
- **prose** — `ore_ui::prose` สำหรับเนื้อหาที่อ่านยาว (เนื้อหาเมล): ระยะระหว่าง block/รายการ, หัวข้อ 3 ระดับ, pre
- **ไอคอน** — `ore_ui::icons` เป็น SVG 16pt `currentColor`
- **widgets** — `ore_ui::widgets`: empty state, unread dot และ `dialog_body` (เนื้อหาใน rune-kit `Dialog` เยื้องเท่า title/ปุ่ม
  ตาม `DialogMetrics::padding` เพราะ Dialog pad แค่ header กับ footer)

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
