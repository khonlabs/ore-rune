# Ore (Rune) — Architecture

Rust 2024 · [Rune](https://github.com/anomalyco/rune) (GPU UI, pin `dev` rev) · rune-kit · macOS / Windows / Linux

โครงสร้างเอาแบบ progressive disclosure ของ [`opencode-rune`](https://github.com/anomalyco/opencode-rune):
เริ่มจากชั้นบนสุด ลงไปชั้นล่างเฉพาะตอนที่ feature ต้องการ

## หลักการ

1. **Local-first** — UI อ่านเมลจาก `MailStore` ใน memory เท่านั้น ไม่เรียก network หรือ disk ตรง; disk เป็นสำเนาที่
   thread ของมันเองเขียนตามหลัง (`ore-store`)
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
│           ├── app.rs      struct App (state ของหน้าต่าง), Mail (Opening/Open/Failed), scope + selection, scenes,
│           │               choose(event), perform(intent), setup/poll/close
│           ├── app/disk    thread เก็บเมลลง disk: เปิด/โหลดไฟล์, เขียน Changes ตามหลัง, อ่าน body, หาคำใน body,
│           │               ตัด excerpt, เขียนไฟล์แนบออก, ปิดตอน quit
│           ├── app/files   ไฟล์แนบที่เปิดและบันทึก: `Transfers` (state machine ต่อการเปิด/บันทึก), เขียนทั้งก้อน,
│           │               ย้ายไปที่ผู้ใช้เลือกบน thread ของมันเอง, ติด mark ของระบบ (quarantine)
│           ├── app/mail    state machine ของ `Mail` (Opening → Open | Unopened → ConfirmingStartOver …)
│           ├── app/bodies  Document + รูปของเมลที่ reader แสดง (ขอ body จาก disk, decode รูป, fetch รูปจากเว็บ)
│           ├── app/history History: การเปลี่ยนที่ undo ได้ (ใหม่สุดท้าย, เก็บ 100) ระบุด้วย `ChangeId`
│           ├── app/notices Notices: บอกว่าการเปลี่ยนทำอะไร (+ Undo) และอะไรผิดพลาด จับเวลาด้วย rune-kit `ToastStack`
│           ├── app/wake    Wake: ปลุกหน้าต่างจาก thread อื่น
│           ├── hosts.rs    impl SidebarHost / MessageListHost / ReaderHost for App
│           ├── shell/      view.rs (SplitView: sidebar | list | reader) · keys.rs (คีย์ทั้งหน้าต่าง: ⌘F, ⌘Z, ⌘A, ↑/↓, ⇧↑/⇧↓, คีย์เดี่ยว)
│           │               · keys/latin.rs (คีย์บน layout ที่ไม่ใช่ละติน) · notices.rs (แถบ notice ใต้ content)
│           │               · unopened.rs (หน้าเปิดเมลไม่ได้)
│           └── testing.rs  (test เท่านั้น) Ore ในหน้าต่าง headless: window, settle, click, press, reading …
├── features/               Tier 2: feature crate ละหนึ่งความสามารถ ห้าม depend กันเอง
│   ├── sidebar/            ore-feature-sidebar: unified scopes + mailbox ต่อ account + unread badge
│   ├── message-list/       ore-feature-message-list: virtual rows (cache ต่อ scope หรือการค้นหา + revision), เลือกแถว
│   │                       (คลิก/⌘/⇧, ↑/↓, ⇧↑/⇧↓, ⌘A), คลิกขวาขอ context menu, ช่องค้นหา (state machine `Search`),
│   │                       excerpt ของแถวบนจอ
│   └── reader/             ore-feature-reader: conversation (เปิดขยาย/ยุบทีละข้อความหรือทั้งหมด), เนื้อหาเมล (Document → El), ขออนุญาตโหลดรูปจากเว็บ,
│                           ถามก่อนเปิดลิงก์ที่หลอกตา, ไฟล์แนบ (เปิด, บันทึก, ถามก่อนเปิดไฟล์เสี่ยง), triage (`Command`: Archive/Junk/Trash/Move to…/Delete Forever,
│                           Read, Flag — ปุ่ม toolbar, คีย์เดี่ยว, context menu ของแถว), หลายข้อความ (กองการ์ด + ปุ่มหลัก)
├── crates/                 Tier 3: ชั้นล่างที่ทุก feature ใช้ร่วม
│   ├── ore-core/           domain ล้วน (ไม่มี UI/GPU/IO): Account, Mailbox, Message, Scope, MailIntent,
│   │                       MailStore (index, threads, apply/undo, search), Selection (state machine ของแถวที่เลือก),
│   │                       Document (เนื้อหาเมลที่แสดงได้อย่างปลอดภัย),
│   │                       SearchQuery (+ excerpt รอบคำที่ค้นเจอ), OutgoingMessage, filename (ชื่อไฟล์ที่ปลอดภัย
│   │                       และชื่อบน disk ตาม platform), file_risk (ไฟล์แนบที่ควรถามก่อนเปิด), Platform, fixture
│   ├── ore-mime/           รูปแบบเมล RFC 5322/MIME (ฟังก์ชันล้วนบน bytes): parser, body layout, HTML/text → Document,
│   │                       HTML → text, builder, mailto: — ใช้โดย app, persistence และ providers ไม่ใช่ feature
│   ├── ore-net/            request ไปเว็บ: HTTPS เท่านั้น, จำกัดเวลาและขนาด, บอก server ให้น้อยที่สุด (ureq + rustls)
│   ├── ore-store/          เมลบน disk: SQLite ไฟล์เดียว (bundled), schema + migration, save(Changes) / load / body /
│   │                       write_file / search_bodies / search_text
│   └── ore-ui/             design system บน rune-kit: Theme/Scheme (ink + signal), 8pt grid, prose, icons, format, widgets
└── scripts/arch-check.sh   guardrails
```

ทิศทาง dependency:

```text
apps/desktop ──▶ features/* ──▶ crates/ore-ui ──▶ rune, rune-kit
      │              │
      ├──────────────┴────────▶ crates/ore-core ──▶ jiff
      ├─▶ crates/ore-mime ──────────▲
      ├─▶ crates/ore-store ─────────┘ ──▶ rusqlite (SQLite bundled)
      └─▶ crates/ore-net ──▶ ureq (rustls, platform verifier)
```

`ore-ui` ไม่รู้จัก `ore-core` (ไม่รู้เรื่องเมล): feature แปลงค่า domain เป็น string/flag ให้ widget เอง

feature ไม่ depend `ore-mime`, `ore-net` หรือ `ore-store` (arch-check บังคับ): สิ่งที่ feature ต้องใช้ (`OutgoingMessage`, `Prefill`, `Body`,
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
- **app (`app/bodies`)** — ผ่าน `ReaderHost::{reading, picture}`:
  - body ขอจาก disk thread ตอนข้อความถูกแสดง (`Stage`: Fetching → Parsing → Read | Unavailable); reader เห็นเป็น
    `Reading`: Pending (ยังไม่แสดงอะไร ไม่ให้หน้ากระโดดจาก preview เป็น body), Read (Document),
    Unavailable (ไม่มี body ที่บันทึกไว้หรืออ่านไม่ได้ — แสดง preview แทน)
  - body ไม่เกิน 64 KB แปลงเป็น Document ใน frame ที่มาถึง (~1 ms); ยาวกว่านั้นแปลงบน worker (`rune::task::spawn`)
  - รูป `cid:` มาจาก `InlineImage` ที่มากับ body ซึ่งเก็บไว้คู่กับ Document
  - รูป decode บน image worker ของ Rune (`ImageCache::load_with_limits`, ไม่เกิน 4096 px ต่อด้าน / 16 Mpx);
    แต่ละรูปเป็น state machine `Slot` (Fetching → Decoding → Decoded | Missing)
  - รูปจากเว็บ fetch เฉพาะข้อความที่ผู้ใช้อนุญาต ผ่าน `ore_net::Fetch` ที่ inject ได้ (test ไม่ออกเน็ต) ทีละไม่เกิน
    4 request (`app/bodies/fetch.rs`); job ที่ยังรอของข้อความที่ปิดไปแล้วถูกทิ้ง
  - เก็บ Document + รูปของข้อความที่แสดงอยู่ และ 8 ข้อความล่าสุด; ที่เหลือปล่อย
- **`ore-net`** — `Web` (ureq agent เดียว): HTTPS เท่านั้นรวม redirect (ไม่เกิน 5), cert ตรวจแบบเดียวกับ browser
  ของ OS (platform verifier), timeout 30 s, รูปไม่เกิน 8 MB, ไม่ส่ง cookie หรือ referrer, user agent กลาง ๆ

## Conversation (`reader/conversation`, `reader/card`)

reader แสดงทั้ง conversation ของเมลที่เปิด เก่าสุดก่อน (`MailStore::conversation`: ไม่รวมเมลใน Trash/Junk ยกเว้นตัวที่เปิด)

- **`Fold`** — แต่ละข้อความเป็น `Open` (ตัวที่เปิด: เต็มเสมอ ไม่มีอะไรยุบมัน) | `OpenedUp` | `Closed` (บรรทัดเดียว:
  ผู้ส่ง วันที่ ต้นข้อความ จุด unread และคลิปเมื่อมีไฟล์); `Reader::fold` ตัดสินจาก `opened: HashMap<MessageId, bool>` (สิ่งที่
  คนเลือกเอง) ไม่งั้นตาม unread; `reader::shown` (ข้อความที่ไม่ `Closed`) คือ body ที่ app ไปอ่านมา
- **เปิด/ยุบ** — กด header ของข้อความ (pointer) หรือ chevron ของมัน (`IconButton` ที่ keyboard และ assistive technology ถึง,
  มี `expanded`; ลูกศรหมุนกลับหัวแทนการเปลี่ยนไอคอน); Expand All / Collapse All ใต้หัวเรื่อง และคีย์ `;` / `:` แบบ Gmail
  (`reader::on_key` → `expand_all`, false เมื่อไม่มีอะไรเปลี่ยน)
- **header** — avatar (`Address::initials`: อักษรแรกของคำแรกกับคำสุดท้ายของชื่อ หรือของ address ก่อน `@`/`+`, ข้ามสระหน้า
  ของไทย/ลาว; `widgets::avatar` เป็นวงกลมสีกลาง ไม่ใช้สีต่อคน ตามหลัก ink + signal), ชื่อ, `<address>`, วันที่, แล้ว
  To / Cc / Bcc (รู้เฉพาะเมลที่ส่งจากที่นี่) / Reply-To (เมื่อไม่ใช่ผู้ส่ง) ครบทุก address และเลือก copy ได้
- **เริ่มใหม่ทุกครั้ง** — `App::show` เรียก `Reader::leave` เมื่อเมลที่เปิดเปลี่ยน: จบคำถามที่ค้าง ลืมการเปิด/ยุบ (consent รูป
  จากเว็บยังอยู่); scroll viewport ใช้ key ตามเมลที่เปิด (`reader-{id}`) เมลใหม่จึงเป็นหน้าใหม่ที่เริ่มบนสุดเสมอ
- **เมลหาย** — เมลที่เปิดหายจาก store ระหว่างเปิด (เช่นถูกลบจากเครื่องอื่น) แสดง "Message unavailable" และ toolbar ว่าง

## ไฟล์แนบ (`reader/files`, `app/files`)

bytes ของไฟล์อยู่ในตาราง `file` ของ mail file (หรือใน save ที่ยังไม่ได้เขียน) ซึ่งมีแต่ disk thread ที่อ่าน: เปิดหรือบันทึก
จึงเริ่มด้วย disk thread เขียนไฟล์ออกมาก่อนเสมอ

- **ชื่อบน disk** — `Attachment::file_name(Platform)` (`filename::on_disk`): ชื่อที่ clean แล้ว, ไม่มีชื่อ → "attachment",
  บน Windows แทนตัวที่ file system ไม่รับ (`<>"|?*`) ด้วย `-` และใส่ `_` หน้าชื่อ device (`CON`, `nul.txt`); chip,
  การประเมินความเสี่ยง และไฟล์ที่เขียนใช้ชื่อเดียวกันนี้ เพราะนามสกุลของมันคือสิ่งที่ระบบใช้เลือก app ที่เปิด
- **reader** — chip ต่อไฟล์ (ไอคอน · ชื่อ · ขนาด · ปุ่ม Save; tooltip บอกชื่อตามที่ส่งมาเมื่อการ clean เปลี่ยนมัน):
  กด chip = เปิด, ปุ่ม = บันทึก, context menu มีทั้งสอง; ระหว่างบันทึก `Loader` ขนาดเท่าปุ่มแทนที่ปุ่ม (เปิดเขียน copy
  ใน disk เครื่องเองเสร็จในไม่กี่ ms จึงไม่แสดง); ไฟล์ที่ `file_risk::assess` บอกว่าเสี่ยง (run code, ไม่ใช่ชนิดที่ผู้ส่งบอก,
  เปิดเป็นหน้าเว็บ) ขึ้น dialog บอกเหตุผล — Cancel เป็น default เปิดได้ต้องกด Open Anyway เท่านั้น
  (`reader::ask_before_opening` เปิดคำถามโดยไม่เปิดไฟล์ สำหรับ scene `open-file`)
- **`Transfers`** (`app/files.rs`) — state machine ต่อการเปิด/บันทึกหนึ่งครั้ง (`TransferId`):
  `step(&mut Transfers, Event) -> Effect`
  - เปิด: `Opening { copy }` → disk เขียน `<cache>/Files/Opened/<message>-<part>/<ชื่อ>` → `Effect::Open` →
    `tx.open_path`; เปิดซ้ำระหว่างกำลังเปิดไม่ทำอะไร, เปิดอีกครั้งเขียนทับ copy เดิม (ไฟล์หนึ่งมี copy เดียว)
  - บันทึก: ถามที่ก่อน (`tx.save_file`, เริ่มที่ Downloads, dialog ถามเรื่องเขียนทับเอง) → `Writing` → disk เขียน
    `<cache>/Files/Saving/<id>` → `Moving` → thread ของมันเอง (`rune::task::spawn`) ย้ายไปที่ที่เลือก: rename ใน disk
    เดียวกัน, copy เมื่อข้าม disk — share ที่ช้าหรือค้างจึงไม่ถ่วง thread ที่เก็บเมล; บันทึกไฟล์เดียวกันสองที่คือสองครั้ง
  - ผิดพลาด (ไม่มีไฟล์ในเครื่อง, เขียนไม่ได้, ไม่มี folder ของผู้ใช้) → `Effect::Tell` เป็น notice "Couldn’t open/save “ชื่อ”: …"
- **เขียนทั้งก้อนหรือไม่เขียนเลย** (`files/write.rs`) — ไฟล์ใหม่ (`.ore-*.part`, permission ตาม umask แบบไฟล์ทั่วไป)
  ข้างปลายทางแล้ว rename ทับ: app ที่เปิด copy เดิมอยู่ยังเห็นของเดิม และไม่มีไฟล์ครึ่ง ๆ
- **mark ของระบบ** (`files/quarantine.rs`) — ทุกไฟล์ที่เขียนติด mark ว่ามาจากที่อื่น: `com.apple.quarantine` บน macOS
  (Gatekeeper ถามก่อน app/script จากไฟล์นี้ run), Mark of the Web (`Zone.Identifier`, zone 3) บน Windows; Linux ไม่มี;
  disk ที่เก็บ mark ไม่ได้ก็ยังเก็บไฟล์ได้
- **ล้างตอนเริ่ม** — `Disk::empty` เป็น job แรกหลังเปิด: ลบ `Opened` และ `Saving` ที่ run ก่อนเขียนไว้ ก่อนเขียนอะไรใหม่
  (copy มีไว้ดู ไฟล์ที่จะเก็บต้อง Save…)

## เมลบน disk (`ore-store`, `app/disk`)

memory ถือสิ่งที่หน้าต่างวาด (account, mailbox, header ของเมล); disk ถือ fact ทั้งหมดรวม body. ส่วนที่คำนวณได้
(conversation, list ของแต่ละ mailbox) คำนวณใหม่ตอนโหลด ไม่เก็บ จึงไม่มีทางค้าง

- **`MailStore` จด journal** — id ของ record ที่เปลี่ยน + body และไฟล์แนบที่เพิ่งมา (`set_body`, `set_file`);
  `take_changes()` อ่านแต่ละ record ตามที่เป็น *ตอนนี้* เป็น `Changes` (เมลที่ read, flag แล้ว archive ใน frame เดียว
  เขียนครั้งเดียว); store ไม่เก็บ body หรือ bytes ของไฟล์เอง
- **`ore_store::Database`** — SQLite ไฟล์เดียว (WAL, `synchronous=normal`, foreign keys): `save(&Changes)` ใน
  transaction เดียว (record update ที่เดิม ไม่ลบแล้วสร้างใหม่ — body และการ file ไม่หาย), `load()` → `Saved` →
  `MailStore::restore`, `body(id)` อ่านทีละ body
  - ไฟล์แนบ: ตาราง `file` (message, part → BLOB) เป็นที่เดียวที่ bytes อยู่ ไม่ว่ามากับเมลทั้งฉบับ (ore-mime
    `Content::files`) หรือ provider ดึงทีละ part ภายหลัง; `write_file(id, part, &mut impl Write)` อ่านด้วย incremental
    blob I/O ทีละช่วง ไฟล์ใหญ่จึงไม่เคยอยู่ใน memory ทั้งก้อน; ลบเมล → ไฟล์ไปด้วย (`ON DELETE CASCADE`)
  - schema เป็น `STEPS` ของ migration; `user_version` บอกว่าไฟล์อยู่ version ไหน — ไฟล์จาก Ore ที่ใหม่กว่าถูกปฏิเสธ
    โดยไม่แตะ; ค่าที่ไม่รู้จัก (tag, flag, list) เป็น `Error::Corrupt` ไม่เดา
  - kind เก็บเป็น tag คงที่ (`codec::Tagged`, match ครบทุก variant) ไม่ใช้ชื่อที่แสดงผู้ใช้ ไม่ใช้ตัวเลข
- **disk thread (`app/disk.rs`)** — `rune::task::serve` ทำ job ทีละอันตามลำดับที่ส่ง (Open → Empty → Save → Body
  → WriteFile → Close): body และไฟล์ที่ขอหลัง save จึงเจอเสมอ
  - `App::poll` ทุก frame: รับผลจาก disk → ส่ง `take_changes()` ไป save → ค่อยขอ body (หลัง save ใน queue)
  - save ที่ fail (disk เต็ม) ถูกเก็บไว้ใน thread แล้ว merge กับ save ถัดไป (record ที่ใหม่กว่าทับ); ระหว่างนั้น body
    อ่านจากที่ยังไม่ได้เขียน; บอกผู้ใช้ครั้งเดียวตอนเริ่ม fail (`notice`)
  - `on_quit` / `on_close` → `App::close`: save ที่เหลือแล้วรอไฟล์ปิดไม่เกิน 5 s — ครั้งเดียวที่ UI thread รอ disk
- **เปิดเมล** — หน้าต่างเปิดด้วย `Mail::Opening` (store ว่าง, หน้าต่างว่างไว้แทนที่จะบอกว่าไม่มีเมล); disk thread เปิดไฟล์
  `AppDirs::new("com.khonlabs.ore").data()/Mail.sqlite`, โหลดและ restore แล้วส่ง store มา → `Mail::Open`;
  เปิดไม่ได้ → `Mail::Unopened { path, why }` แสดงเหตุผลแทนเมล โดยไม่แตะไฟล์ (เก็บเมลไม่ได้เลย เช่นไม่มี data folder
  หรือ thread หยุด → `Mail::Failed(why)` ซึ่งไม่มีอะไรให้ทำต่อ)
- **เปิดไม่ได้แล้วทำอะไรได้** — `app/mail.rs`: `step(&mut Mail, MailEvent) -> MailEffect`; ผู้ใช้เลือกได้เฉพาะตอน
  `Unopened` และไฟล์ไม่เปลี่ยนจนกว่าเขาจะขอ:
  - Show in Finder/Explorer/Folder → `tx.reveal_path`
  - Try Again → `Opening` + `MailEffect::Open(path)` → `Disk::open` (สิ่งที่ขวางอาจหายไปแล้ว)
  - Start Over… → `ConfirmingStartOver` (dialog; Cancel เป็น default, Escape = เก็บไฟล์) → ยืนยัน →
    `MailEffect::StartOver(path)` → `Disk::start_over(path, stamp)`: `Database::set_aside` ย้ายไฟล์ + `-wal`/`-shm`/
    `-journal` ไป `Backups/Mail <yyyy-mm-dd hh.mm.ss>[ n]` ข้างไฟล์ (ย้ายครบหรือไม่ย้ายเลย: ย้ายไม่ได้กลางทางก็ย้ายคืน)
    แล้วเปิดไฟล์ใหม่ว่าง ๆ; ย้ายไม่ได้ → กลับ `Unopened` พร้อมเหตุผล ไม่มีอะไรถูกลบ
- **ค้นหาใน body** — `MailStore::search` ตรวจ header ใน memory และถาม `BodyIndex` เรื่อง body; ความหมายของ
  "body มีคำนี้" นิยามครั้งเดียวที่ `ore-core` (`Folded` + `Reach`: Prefix/Whole ตามขอบคำ, ไทยหาได้ทุกที่ในคำ) และ
  `BodyTexts` (ใน memory) คือคำตอบอ้างอิง. บน disk `Database::search_bodies(query.body_needles())` → `BodyHits`
  ต้องตอบเหมือนกันทุกกรณี (test เทียบทุก needle × ทุกเมล):
  - search text ของเมล = `body.plain` หรือ preview จนกว่า body จะมา; `save` index ใหม่เมื่อ preview เปลี่ยน (ไม่มี body)
    หรือ body มา, ลบเมลก็ลบจาก index; v2 migration index เมลที่มีอยู่แล้ว
  - `IndexText::of` (core) ให้ 2 อย่าง: คำที่ fold แล้วคั่นด้วย space → `search_words` (FTS5 contentless,
    tokenizer `ascii` ที่ตัดแค่ space จึงตัดคำตรงกับ core ทุกตัว) และ Thai runs → `search_thai` (FTS5 `trigram`)
  - `Needle::lookup` (core) บอกวิธีหา: `Word` (prefix/whole token) และ `Thai` (trigram ≥ 3 ตัวอักษร, สั้นกว่านั้น `instr`
    บน Thai ที่เก็บไว้) ตอบตรงเป๊ะ; `Words` (phrase) และ `ThaiRuns` (ไทยปนตัวอื่น) แค่คัดเมลที่ *อาจ* มี แล้วอ่าน text
    มาตรวจด้วย `Needle::is_in` — index ไม่เคยตัดสินเกินที่มันรู้
  - การ fold: ตัวอักษรในช่วงที่ normalizer บอกว่าเป็น NFD อยู่แล้วไม่ต้อง decompose ทีละตัว, ไทยไม่มี case/decomposition
    จึงผ่านตรง (test เทียบกับนิยามทีละตัว); ตำแหน่งต้นฉบับ (`Traced`) เก็บเฉพาะตอน mark คำที่ตรง
- **search text ทีละเมล** — `Database::search_text(id)` (`body.plain` หรือ preview) ให้ excerpt ตัดจาก text เดียวกับที่ค้น
- **demo** — snapshot/scripted run (`rune::is_headless()`) และ `--demo` ใน debug build เปิด demo accounts
  ใน database ใน memory: ไม่อ่านหรือเปลี่ยนเมลจริงของใคร; store สร้างทันทีจึงใช้กับ scene ได้

## ค้นหา (`message-list`)

ช่องค้นหาอยู่บนสุดของ list (⌘F เข้า, Return ไปที่ผลลัพธ์โดยเปิดอันแรกถ้ายังไม่ได้เปิดอันไหน แล้ว ↑/↓ เลื่อนต่อ,
Escape ล้างช่อง ถ้าว่างแล้วก็ออกจากช่อง) รับ operator แบบ Gmail (`SearchQuery::parse`) และค้นขณะพิมพ์

- **state machine** — `search::Search`: `Off` | `Finding { query, asked, shown }` | `Found(Found)`;
  event `Typed` / `Found` / `Changed`, effect `Find(BodySearch)` ที่ host ส่งให้ disk (`find_in_bodies`)
  - ระหว่างรอ list แสดงผลเดิม (หรือ scope) ต่อจนคำตอบของคำค้นล่าสุดมา: ไม่กระพริบเป็นว่างระหว่างพิมพ์
  - รับคำตอบเฉพาะ `answered == asked` (needles + `text_revision`) — คำตอบของคำค้นเก่าหรือ text เก่าทิ้งไป
  - คำค้นที่ไม่มีคำให้หาใน body (เช่น `is:unread`) เป็น `Found` ทันทีโดยไม่ถาม disk
- **text ของเมลเปลี่ยน** — `MailStore::text_revision()` ขยับเมื่อสิ่งที่ search อ่านเปลี่ยน (เมลใหม่, preview, body,
  `replace`) แต่ไม่ขยับกับ read/flag/การ file; `App::poll` เรียก `message_list::refresh` → หาใหม่เฉพาะเมื่อจำเป็น
- **disk** — `find_in_bodies` / `cut_excerpts` ส่ง `take_changes()` ไป save ก่อนเสมอ (disk ทำตามลำดับ จึงเห็นการเปลี่ยนล่าสุด);
  `Job::Find { nth }` ถูกข้ามถ้ามี find ใหม่กว่าถูกขอแล้วก่อนถึงคิว (`AtomicU64` ร่วมกับ thread) — พิมพ์เร็วไม่ทำให้คิวยาว
- **แถว** — `rows` เป็น `Derived` ที่ key ด้วย `Listing` (`Scope` | `Search { query, found_at, area }`) + `revision()`;
  ผลค้นหา = `MailStore::search(query, area, now, tz, hits)` เรียงใหม่สุดก่อน; title ของ toolbar เป็น "Search"
- **ค้นที่ไหน** — All Mail เป็นค่าเริ่ม; เปิด scope อื่นอยู่ก็เลือก "Search in" (SegmentedControl) เป็น scope นั้นได้; `in:` ใน
  คำค้นชนะเสมอ; เลือก scope ใน sidebar คือไปที่ scope นั้น จึงจบการค้นหา; ไม่เจอ → "No Results" (ค้นแค่ scope ก็บอกให้ลอง All Mail)
- **excerpt** — แถวที่อยู่บนจอ (`on_visible_rows`) ขอ excerpt รอบคำแรกที่เจอ (`ore_core::search::excerpt`: ย้อนไม่เกิน 24
  grapheme ไปต้นคำ, ยาวไม่เกิน 200, ขึ้นต้น "…" เมื่อเริ่มกลางข้อความ) แทน preview; `Excerpts` จำต่อชุดคำ ขอแต่ละเมลครั้งเดียว
  และทิ้งคำตอบของชุดคำเก่า; คำที่เจอเป็นตัวหนา (`widgets::marked_text`) ทั้งผู้ส่ง หัวเรื่อง และบรรทัด body

## เลือกเมล (`ore_core::selection`, `message-list`, `reader/several`, `reader/menu`)

แถวที่เลือกเป็น state machine ใน `ore-core` (ไม่รู้จัก UI): `Selection` = `None` | `One(id)` (เปิดใน reader) |
`Several { messages, anchor, focus }`; `step(&mut Selection, Event, rows) -> Effect` อ่าน event เทียบกับแถวที่ list แสดง
(`message_list::rows`) แบบ list ของระบบ

- **Event** — `Choose` (คลิก) · `Toggle` (⌘-คลิก: เพิ่มหรือเอาออก แล้วเป็น anchor) · `ExtendTo` (⇧-คลิก: วาดช่วงจาก anchor
  ใหม่แทนช่วงเดิม แต่คงแถวที่ ⌘ เลือกไว้) · `Step(±1)` (↑/↓; จากหลายแถวไปใต้แถวล่างสุดหรือเหนือแถวบนสุด) · `ExtendBy(±1)`
  (⇧↑/⇧↓ ขยับปลายช่วง) · `All` (⌘A) · `These` (undo เลือกสิ่งที่เอาคืนมา) · `Changed { fallback }` (หลังการเปลี่ยน: ทิ้งที่ออกจาก
  list ไม่เหลือก็ไป fallback) · `Relisted` (list แสดงชุดใหม่ เช่นค้นหา: หลายแถวเหลือเฉพาะที่แสดง แต่ข้อความที่เปิดคงเปิด) ·
  `Clear` (เปิด scope อื่น)
- **Effect** — `None` (ข้อความชุดเดิม แม้ anchor หรือ focus ขยับ) | `Left` | `Opened(id)`; `App::choose` เป็นที่เดียวที่รัน
  `step`: `Left`/`Opened` → `Reader::leave`, `Opened` → mark read — ⌘-คลิกข้อความที่สองหรือ undo จึงไม่ mark read
- **fallback** — `Selection::fallback(rows)`: แถวแรกที่ไม่ได้เลือกใต้แถวที่เลือกตัวล่างสุด ไม่มีก็แถวใกล้สุดด้านบน;
  `perform` หาไว้ก่อน apply แล้วส่ง `Changed { fallback }` — archive หลายข้อความแล้วแถวใต้มันเปิดต่อ
- **list** — listbox `multiselectable` แถวเป็น option ที่ `checked`; `virtual_selected_row` ตาม `Selection::focus` (ข้อความที่เปิด
  หรือปลายช่วงที่ ⇧ วาดล่าสุด) จึงเลื่อนมาให้เห็นเสมอ; ⌘A ของหน้าต่างเลือกทุกแถว เว้นแต่ช่องพิมพ์หรือข้อความที่ลากเลือกใช้มันอยู่
- **หลายข้อความ (`reader/several`)** — reader แสดงกองการ์ด (ใหม่สุดบน อีกไม่เกินสองแผ่นข้างใต้), "N messages selected"
  และปุ่มหลักสองแถว (ทางเข้าหรือกลับ + Trash หรือลบถาวร / Read + Flag) ที่ reader แคบสุดก็พอดี; toolbar มีครบรวม Move to…
- **context menu (`reader/menu`)** — คลิกขวา, ⌃-คลิก หรือปุ่ม Menu บนแถว → `MessageListHost::open_menu` → `reader::open_menu`:
  ทำกับทุกข้อความที่เลือกถ้าแถวนั้นถูกเลือกอยู่ ไม่งั้นทำกับแถวนั้นแถวเดียว (`Selection::menu_targets`) โดยไม่เปลี่ยนสิ่งที่เลือก
  — ข้อความที่เปิดยังเปิด เมลที่ยังไม่อ่านก็ยังไม่อ่าน; แถวที่เมนูทำกับมันมีกรอบ (`Reader::menu_messages`); รายการเหมือน toolbar
  (filing, Move to ▸ เป็น submenu, Read, Flag) พร้อมคีย์ของมัน; เมนูวางที่จุดที่กด ไม่มี trigger ของตัวเอง ปิดแล้ว focus
  กลับไปที่เดิม ไม่ตกไปที่ช่องค้นหา

## จัดการเมล (`reader/triage`)

ปุ่มบน toolbar และคีย์เดี่ยวเรียก `reader::run(host, Command, tx)` ตัวเดียวกันกับข้อความที่เลือกทั้งหมด คีย์จึงทำสิ่งเดียวกับปุ่ม
เสมอ (tooltip บอกคีย์); context menu เรียก `run_on` กับข้อความของมัน

- **`Command`** — Archive, Junk, Trash, MoveToInbox, MarkRead, ToggleFlag, MoveTo, DeleteForever; `outcome` (ล้วน) ตัดสินว่า
  จบเป็น `Apply(MailIntent)` | `Ask(Asking)` | `Nothing` ตามที่ที่ทุกข้อความอยู่ (`discarded`: ทุกอันอยู่ Trash หรือทุกอันอยู่ Junk
  — ปนกันหรือมีอันที่เก็บไว้ได้ทางเข้าแบบเมลปกติ): Junk ใน Junk คือกลับ Inbox, Trash ใน Trash คือถามก่อนลบถาวร; Read ถ้ามีอัน
  ไหนยังไม่อ่าน, Flag ถ้ามีอันไหนยังไม่ flag; ทั้งหมดเป็น `MailIntent` เดียว undo ทีเดียว; `reader::ask` เปิดคำถามหรือเมนู
  โดยไม่ทำอะไร (scene `move-to`, `delete-forever` ไม่มี `Tx`)
- **toolbar** — เมลปกติ: Archive · Junk · Trash · Move to…; ใน Junk: Not Junk · Trash · Delete Forever…; ใน Trash:
  Move to Inbox · Delete Forever…; แล้วตามด้วย Read/Unread · Flag
- **`Asking`** — สิ่งที่ reader รอคำตอบ: `OpenLink` | `OpenFile` | `FileMenu` | `MoveTo(ids)` | `DeleteForever(ids)` |
  `Menu` ทีละอย่าง overlay จึงไม่ซ้อนกัน;
  ระหว่างถาม คีย์เดี่ยวของหน้าต่างไม่ทำงาน (rune ส่งคีย์ที่ modal ไม่ได้ใช้ขึ้นไปถึง `on_key`); คำถามเป็นเรื่องของสิ่งที่ reader
  แสดง จึงจบเมื่อสิ่งที่เลือกเปลี่ยน — `App::choose` เรียก `Reader::leave`
- **Move to…** — rune-kit `Menu` ของ mailbox ที่รับเมลที่ย้ายมา (`MailboxRole::takes_moved_mail`: ไม่ใช่ All Mail, Flagged,
  Important, Drafts, Sent) ใน account เดียวกับทุกข้อความ และไม่ใช่ที่ที่ทุกข้อความอยู่แล้ว (`MailStore::move_targets`; ข้าม account
  ก็ย้ายไม่ได้) เรียงและเยื้องแบบ sidebar; store ก็ปฏิเสธ `Move` ไปที่อื่น (`StoreError::NotMovedInto`); บัญชี label: ย้ายออกจาก
  label ที่เปิดอยู่ด้วย (`Move { from }`)
- **Delete Forever** — เฉพาะเมลใน Trash/Junk; Dialog ที่ Cancel เป็นปุ่ม default (Return = เก็บไว้) บอกหัวเรื่องเมื่อมีข้อความเดียว
  และจำนวนเมื่อหลายข้อความ
- **คีย์เดี่ยว** แบบ Gmail (e ! # i ⇧I ⇧U s v, ⌫ = Trash; `;` `:` เปิด/ยุบทั้ง conversation) — `shell/keys` อ่านด้วย `latin::shortcut_char`: layout ที่พิมพ์ตัวละติน
  ใช้ตัวที่พิมพ์ (E ของ Dvorak คือ E), layout อื่นเช่นไทยใช้ตัวของ US keyboard ที่ตำแหน่งนั้น (`tx.physical_key()`) — ตัดสิน
  ต่อ layout ด้วย `tx.key_base()` ไม่ใช่ต่อตัวอักษร: Shift-1 บนไทยพิมพ์ "+" แต่คือ "!"
- **คลิกไม่เอาโฟกัส** — `shell::view` เรียก `cx.keyboard_focus_only()`: ปุ่มที่คลิกไม่รับ keyboard focus (แบบ AppKit)
  คีย์เดี่ยวและ ⌘Z หลังคลิกจึงยังเป็นของหน้าต่าง และปุ่มที่หายไปพร้อมสิ่งที่มันทำ (Trash, Undo บน notice) ไม่ทิ้งโฟกัสให้ตกไป
  ที่ช่องค้นหา; text field และ list ยังรับโฟกัสเมื่อคลิก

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

**เขียน:** ปุ่ม/คีย์ → `MailIntent` → `ReaderHost::apply` → `App::perform` → `MailStore::apply` → `Undo` → `History`
- `perform` ดูแล selection: หา fallback ก่อน apply แล้วส่ง `Changed { fallback }` — ข้อความที่เลือกที่ออกจาก list (archive)
  หลุดไป ไม่เหลือก็เปิดแถวที่เลื่อนขึ้นมาแทนที่
- การเปลี่ยนทุกครั้งที่ undo ได้เข้า `History` (การ mark read เพราะเปิดอ่านไม่นับ); ⌘Z เอาอันใหม่สุดคืน, ปุ่ม Undo บน
  notice เอาคืนเฉพาะการเปลี่ยนที่ notice นั้นบอก (`ChangeId`) แม้มีการเปลี่ยนอื่นตามมา — ปลอดภัยเพราะ `MailStore::undo`
  คืนเฉพาะส่วนที่ยังเป็นอย่างที่การเปลี่ยนนั้นทิ้งไว้ (mailbox และ flag ทีละตัว) จึงไม่ทับการเปลี่ยนที่ใหม่กว่า
- error จาก store และจาก disk/ลิงก์ไม่ panic: กลายเป็น notice ปัญหา (`Notice::Problem`) อยู่จนผู้ใช้ปิด

**บันทึก:** `MailStore` จด journal → `App::poll` ส่ง `take_changes()` ให้ disk thread ทุก frame ที่มีการเปลี่ยน
(write-behind) → `App::close` ตอน quit/close เขียนที่เหลือ

**งานนอก UI thread:** `AppSpec::setup` ส่ง waker ให้ `App::setup`; disk thread หรือ worker ทำงานเสร็จแล้ว wake →
`App::poll` รับผลและเริ่มงานที่หน้าต่างต้องการตอนนี้ (เช่น body ของข้อความที่เพิ่งเปิด) → คืน `true` เฉพาะเมื่อสิ่งที่วาดเปลี่ยน
- `--settle` snapshot รอจน `App::is_settled` (เมลเปิดแล้ว, body มาครบ, รูป decode ครบ, ผลค้นหาและ excerpt มาครบ)

**ต่อไป (providers):** sync worker นอก UI thread (`rune::task::serve`) → `ChangeSet` → `MailStore::apply` →
wake `poll` → view. เริ่มงานช้า (network, index) ใน `on_ready` หลัง frame แรกเสมอ

## Notices (`app/notices`, `shell/notices`)

- **สองชนิด** — `Changed { what, change }` ("Archived", "Moved to Japan 2027" จาก `what_changed` เฉพาะ action ที่ย้ายเมล
  — read/flag เห็นอยู่แล้วที่แถว) ปิดเองหลัง 8 วินาที; `Problem(why)` อยู่จนปิด (role `alert`); ชนิดละอันเดียว อันใหม่แทนที่
- **เวลา** — rune-kit `ToastStack` (key = ชนิด): หยุดเดินขณะ pointer อยู่บน notice หรือหน้าต่างถูกซ่อน
  (`tx.window_visible()`), เดินต่อจากที่เหลือ; `App::poll` ปลุกหน้าต่างด้วย `tx.wake_at_key` ตอน `next_due` (ไม่มีก็ยกเลิก)
- **พูดได้ทุกที่** — `Notices::say` เก็บไว้ แล้ว `poll` (ซึ่ง rune เรียกหลังทุก handler ก่อนวาด) แสดงด้วยนาฬิกาของ frame นั้น
  โค้ดที่ไม่มี `Tx` (เช่น error ใน `open_message`) จึงบอกได้โดยไม่ต้องลากนาฬิกาผ่านทุกชั้น
- **เอาคืน** — การเปลี่ยนที่ถูก undo (⌘Z หรือปุ่ม) ปิด notice ของมันด้วย (`withdraw`) แม้ยังไม่ทันแสดง; ปุ่ม Undo บอกคีย์
  (`mod+z`: ⌘Z / Ctrl+Z) เฉพาะเมื่อการเปลี่ยนนั้นเป็นอันใหม่สุด เพราะคีย์เอาคืนอันใหม่สุดเสมอ
- **วาง** — ลอยกลางล่างของ content pane (layer ใน `main` ไม่ใช่ทั้งหน้าต่าง) ใต้ dialog; มีแต่ตัว notice ที่รับ pointer

## Design system (`ore-ui`)

- **8pt grid** — ระยะทุกค่ามาจาก `ore_ui::space` (`XS`=4 half-step, `SM`=8, `MD`=16, `LG`=24, `XL`=32); test ตรวจว่าทุก token อยู่บน grid
- **สี (ink + signal)** — `Theme::ore()` สร้าง `Kit` จาก `PaletteSeed` ครั้งเดียวตอน launch (light: page #FFFFFF, ink #161616 · dark: page #161616, ink #F2F2F2)
  - **signal** vermilion (#D2460F / #E85A28) ใช้เฉพาะ unread dot และ flag
- **ตัวอักษร** — ใช้ `k.ty.*` ของ rune-kit (`ui`, `ui_medium`, `small`, `body`, `body_medium`)
- **prose** — `ore_ui::prose` สำหรับเนื้อหาที่อ่านยาว (เนื้อหาเมล): ระยะระหว่าง block/รายการ, หัวข้อ 3 ระดับ, pre
- **ไอคอน** — `ore_ui::icons` เป็น SVG 16pt `currentColor`
- **widgets** — `ore_ui::widgets`: empty state, unread dot, avatar (initials บนวงกลม `layer_02`, ซ่อนจาก assistive technology เพราะชื่ออยู่ข้าง ๆ), `marked_text` (คำที่ค้นเจอเป็นตัวหนา) และ `dialog_body` (เนื้อหาใน rune-kit `Dialog` เยื้องเท่า title/ปุ่ม
  ตาม `DialogMetrics::padding` เพราะ Dialog pad แค่ header กับ footer)

## Rules (scripts/arch-check.sh)

1. Rune pin แค่ใน root `Cargo.toml`, rev เดียวกันทุกบรรทัด (รวม `[patch.crates-io]`)
2. `crates/` ห้าม depend `features/` หรือ `apps/`; feature ห้าม depend feature อื่น, `apps/`, `ore-mime`, `ore-net`
   หรือ `ore-store`
3. feature crate ชื่อ `ore-feature-<folder>`
4. ทุก crate ของ Ore มี `#![forbid(unsafe_code)]` (FFI ในอนาคตแยกเป็น leaf module ที่ allow เฉพาะจุด)
5. ไฟล์ `.rs` ไม่เกิน 800 บรรทัด (test อยู่ใน `tests.rs` ข้าง ๆ)

## Bump Rune

1. ดู `git show <rev>:Cargo.toml` ใน repo Rune → เทียบรายการ `[patch.crates-io]`
2. เปลี่ยน rev ทุกบรรทัดใน root `Cargo.toml` + toolchain ใน `rust-toolchain.toml` ให้ตรงกับ Rune
3. `cargo check` ต้องไม่มี `Patch ... was not used` → `scripts/arch-check.sh`
